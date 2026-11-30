// SPDX-License-Identifier: Apache-2.0
use super::*;
use std::{fs, process::Command, sync::atomic::AtomicBool};

pub(in crate::service_runtime::agent_hooks) struct Repo(tempfile::TempDir);

impl Repo {
    pub(in crate::service_runtime::agent_hooks) fn new() -> Self {
        // Use the compilation target even when the surrounding test runner
        // has a machine-wide temporary directory.
        let executable = std::env::current_exe().unwrap();
        let parent = executable.parent().unwrap();
        let repo = Self(tempfile::tempdir_in(parent).unwrap());
        repo.git(&["init", "--quiet", "--template="]);
        repo.git(&["config", "user.name", "Bearing test"]);
        repo.git(&["config", "user.email", "bearing@example.invalid"]);
        repo
    }

    pub(in crate::service_runtime::agent_hooks) fn root(&self) -> &Path {
        self.0.path()
    }

    fn command(&self) -> Command {
        let mut command = Command::new("git");
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                command.env_remove(key);
            }
        }
        command
            .current_dir(self.root())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env(
                "GIT_CONFIG_GLOBAL",
                if cfg!(windows) { "NUL" } else { "/dev/null" },
            );
        command
    }

    pub(in crate::service_runtime::agent_hooks) fn git(&self, args: &[&str]) -> String {
        let output = self.command().args(args).output().unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    pub(in crate::service_runtime::agent_hooks) fn commit(&self, message: &str) -> String {
        self.git(&[
            "-c",
            "commit.gpgSign=false",
            "commit",
            "--allow-empty",
            "--quiet",
            "-m",
            message,
        ]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn open<'a>(&self, cancel: &'a AtomicBool) -> store::Store<'a> {
        store::Store::open(
            self.root(),
            cancel,
            Instant::now() + Duration::from_secs(30),
        )
        .unwrap()
    }
}

#[test]
fn loose_and_packed_refs_peel_and_match_git_range() {
    let repo = Repo::new();
    let base = repo.commit("base");
    repo.git(&["tag", "-a", "v1", "-m", "source"]);
    let head = repo.commit("one change");
    let cancel = AtomicBool::new(false);
    for packed in [false, true] {
        if packed {
            repo.git(&["pack-refs", "--all"]);
        }
        let mut store = repo.open(&cancel);
        let tag = store.resolve("refs/tags/v1").unwrap();
        let named_head = store.resolve("HEAD").unwrap();
        assert_eq!(store::hex(tag.commit), base);
        assert_eq!(store::hex(named_head.commit), head);
        let range = store.range(&tag, &named_head).unwrap();
        assert_eq!(
            range
                .commits
                .into_iter()
                .map(store::hex)
                .collect::<Vec<_>>(),
            std::slice::from_ref(&head)
        );
    }
}

#[test]
fn ambiguous_named_ref_and_moved_ref_are_detected() {
    let repo = Repo::new();
    let old = repo.commit("first");
    repo.git(&["branch", "handoff"]);
    repo.git(&["tag", "handoff"]);
    let cancel = AtomicBool::new(false);
    // Drop read handles before Git updates the fixture on Windows.
    assert_eq!(
        repo.open(&cancel).resolve("handoff"),
        Err(store::Error::AmbiguousRef)
    );
    let initial = repo.open(&cancel).resolve("refs/heads/handoff").unwrap();
    repo.commit("new");
    repo.git(&["branch", "-f", "handoff", "HEAD"]);
    let current = repo.open(&cancel).resolve("refs/heads/handoff").unwrap();
    assert_eq!(store::hex(initial.commit), old);
    assert_ne!(initial, current);
}

#[test]
fn divergent_and_incomplete_history_never_supply_a_range() {
    let repo = Repo::new();
    let origin = repo.commit("root");
    let base = repo.commit("first branch");
    repo.git(&["checkout", "--quiet", "--detach", &origin]);
    let head = repo.commit("second branch");
    let cancel = AtomicBool::new(false);
    {
        let mut store = repo.open(&cancel);
        let a = store.resolve(&base).unwrap();
        let b = store.resolve(&head).unwrap();
        assert_eq!(store.range(&a, &b).unwrap_err(), store::Error::NonAncestor);
        assert_eq!(
            store.resolve("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            Err(store::Error::IncompleteHistory)
        );
    }
    fs::write(repo.root().join(".git/shallow"), format!("{head}\n")).unwrap();
    assert!(matches!(
        store::Store::open(
            repo.root(),
            &cancel,
            Instant::now() + Duration::from_secs(30)
        ),
        Err(store::Error::Unsupported)
    ));
}

#[test]
fn corrupt_loose_commit_refuses() {
    let repo = Repo::new();
    let head = "a100000000000000000000000000000000000000";
    let folder = repo.root().join(".git/objects/a1");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(&head[2..]), b"not a zlib stream").unwrap();
    assert_eq!(
        repo.open(&AtomicBool::new(false)).resolve(head),
        Err(store::Error::Corrupt)
    );
}

#[test]
fn packed_commit_deltas_match_git() {
    let repo = Repo::new();
    let baseline = repo.commit("root");
    let body = "A long repeated commit body for an independently generated delta.\n".repeat(90);
    for i in 0..12 {
        repo.commit(&format!("change {i}\n\n{body}"));
    }
    let head = repo.git(&["rev-parse", "HEAD"]);
    for (use_offset, entry_type) in [("true", 6), ("false", 7)] {
        repo.git(&[
            "-c",
            &format!("repack.useDeltaBaseOffset={use_offset}"),
            "repack",
            "-a",
            "-d",
            "-f",
        ]);
        let pack = repo.root().join(".git/objects/pack");
        let index = fs::read_dir(&pack)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|p| p.extension().is_some_and(|ext| ext == "idx"))
            .unwrap();
        let records = repo.git(&["verify-pack", "-v", index.to_str().unwrap()]);
        let bytes = fs::read(index.with_extension("pack")).unwrap();
        assert!(
            records.lines().any(|record| {
                let words: Vec<_> = record.split_whitespace().collect();
                words.len() == 7
                    && words[1] == "commit"
                    && words[4]
                        .parse::<usize>()
                        .ok()
                        .is_some_and(|offset| (bytes[offset] >> 4) & 7 == entry_type)
            }),
            "the Git oracle must supply a commit delta of type {entry_type}"
        );
        let expected = repo.git(&["rev-list", &format!("{baseline}..{head}")]);
        let cancel = AtomicBool::new(false);
        let mut store = repo.open(&cancel);
        let a = store.resolve(&baseline).unwrap();
        let b = store.resolve(&head).unwrap();
        let actual = store.range(&a, &b).unwrap();
        assert_eq!(
            actual
                .commits
                .into_iter()
                .map(store::hex)
                .collect::<Vec<_>>(),
            expected.lines().collect::<Vec<_>>()
        );
    }
}

#[test]
fn late_resolution_leaves_fallback_time() {
    let now = Instant::now();
    assert_eq!(
        resolution_deadline(now, now + Duration::from_millis(100)),
        None
    );
    assert_eq!(
        resolution_deadline(now, now + Duration::from_millis(400)),
        Some(now + Duration::from_millis(300))
    );
    assert_eq!(
        resolution_deadline(now, now + Duration::from_secs(3)),
        Some(now + Duration::from_millis(500))
    );
}

#[test]
fn verified_handoff_fences_dirty_scope_and_keeps_receipt_values_private() {
    use airk_core::agent_assist::hook::line_sha256;

    let repo = Repo::new();
    let base = repo.commit("baseline");
    let path = "docs/handoff.md";
    let doc = "Handoff\n## Next steps\n1. Run the controlled acceptance test.\n";
    fs::create_dir(repo.root().join("docs")).unwrap();
    fs::write(repo.root().join(path), doc).unwrap();
    repo.git(&["add", "--", path]);
    let head = repo.commit("introduce committed handoff");
    fs::write(repo.root().join("unrelated.txt"), "untracked canary").unwrap();
    let receipts = [
        (
            "same.json",
            format!("{{\"source_commit\":\"{head}\",\"clean\":true}}"),
        ),
        (
            "old.md",
            format!("The image was built from source\n\x60{base}\x60\n"),
        ),
        (
            "dirty.json",
            format!("{{\"source_commit\":\"{head}\",\"clean\":false}}"),
        ),
        (
            "unknown.md",
            "The validation report has RAW_RECEIPT_CANARY and no exact revision.\n".to_owned(),
        ),
    ];
    for (name, contents) in receipts {
        fs::write(repo.root().join("docs").join(name), contents).unwrap();
    }
    let request = Request {
        base: base.clone(),
        head: head.clone(),
        handoff: Some(path.to_owned()),
        receipts: [
            "docs/same.json",
            "docs/old.md#L2",
            "docs/dirty.json",
            "docs/unknown.md#L1",
        ]
        .map(str::to_owned)
        .to_vec(),
    };
    let mut anchor = Observation {
        path: path.to_owned(),
        first_line: Some(3),
        last_line: Some(3),
        line_sha256: vec![line_sha256("1. Run the controlled acceptance test.")],
    };
    let cancel = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(30);
    let hint = prepare(repo.root(), &request, &anchor, &cancel, deadline).unwrap();
    assert!(hint.contains(&format!("{base}..{head} (1 commit)")));
    for (name, state) in [
        ("same.json", "same"),
        ("old.md:2", "different"),
        ("dirty.json", "unknown"),
        ("unknown.md:1", "unknown"),
    ] {
        assert!(hint.contains(&format!("Receipt docs/{name} — {state}")));
    }
    assert!(hint.contains("Pending steps (verified at head): docs/handoff.md:3"));
    assert!(hint.contains("Dirty and untracked changes are outside this range."));
    assert!(!hint.contains("RAW_RECEIPT_CANARY"));
    assert!(!hint.contains("unrelated.txt"));

    let dirty = "1. Different uncommitted step.";
    fs::write(
        repo.root().join(path),
        format!("Handoff\n## Next steps\n{dirty}\n"),
    )
    .unwrap();
    assert_eq!(
        prepare(repo.root(), &request, &anchor, &cancel, deadline),
        Err(store::Error::IncompleteHistory)
    );
    anchor.line_sha256 = vec![line_sha256(dirty)];
    let hint = prepare(repo.root(), &request, &anchor, &cancel, deadline).unwrap();
    assert!(hint.contains("unverified at head (different_blob)"));
    assert!(!hint.contains(dirty));
    assert_eq!(
        prepare(repo.root(), &request, &anchor, &cancel, Instant::now()),
        Err(store::Error::Late)
    );
}

#[test]
fn oversized_range_does_not_claim_partial_coverage() {
    use std::io::Write;
    use std::process::Stdio;
    let repo = Repo::new();
    let base = repo.commit("base");
    let mut import = repo
        .command()
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut pipe = import.stdin.take().unwrap();
        for i in 0..257 {
            write!(pipe, "commit refs/heads/many\ncommitter Bearing <bearing@example.invalid> {} +0000\ndata 1\nx\n", i + 1).unwrap();
            if i == 0 {
                writeln!(pipe, "from {base}").unwrap();
            }
            writeln!(pipe).unwrap();
        }
        writeln!(pipe, "done").unwrap();
    }
    assert!(import.wait().unwrap().success());
    let head = repo.git(&["rev-parse", "refs/heads/many"]);
    assert_eq!(
        repo.git(&["rev-list", "--count", &format!("{base}..{head}")]),
        "257"
    );
    let cancel = AtomicBool::new(false);
    let mut store = repo.open(&cancel);
    let a = store.resolve(&base).unwrap();
    let b = store.resolve(&head).unwrap();
    assert_eq!(store.range(&a, &b).unwrap_err(), store::Error::Limit);
    assert_eq!(store.count_after(&a, &b), Ok(257));
}

#[test]
fn history_module_contains_no_evaluation_repository_names() {
    let source = [
        include_str!("../revision_history.rs"),
        include_str!("recognizers.rs"),
        include_str!("readiness.rs"),
        include_str!("readiness/tests.rs"),
        include_str!("release_notes.rs"),
        include_str!("store.rs"),
        include_str!("tests.rs"),
    ]
    .concat()
    .to_ascii_lowercase();
    for word in [
        concat!("muna", "rium"),
        concat!("ask", "thefiles"),
        concat!("service", "wire"),
    ] {
        assert!(!source.contains(word), "{word}");
    }
}

#[test]
fn disabled_switch_and_unrecognized_prompt_leave_no_request() {
    use airk_core::agent_assist::{
        hook::{HookClient, PromptDetector, extract_prompt_with_detectors},
        session::Policy,
    };
    let mut sessions = Sessions::default();
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "handoff".into(),
        agent: None,
    };
    let policy = Policy::default();
    let root = "/example";
    sessions.observe(&policy, &key, root, 1);
    let (_, clues) = extract_prompt_with_detectors("Summarize the handoff.", &[PromptDetector::ChangeHandoff]);
    sessions.set_change_handoff(&key, root, &clues);
    let ticket = sessions.ticket(&key).unwrap();
    assert!(request_for(true, &sessions, &key, root, &ticket).is_none());
    let (_, clues) = extract_prompt_with_detectors("Prepare a handoff from baseline to HEAD", &[PromptDetector::ChangeHandoff]);
    sessions.set_change_handoff(&key, root, &clues);
    assert!(request_for(false, &sessions, &key, root, &ticket).is_none());
    assert!(request_for(true, &sessions, &key, root, &ticket).is_some());
}

fn release_read(path: &str, line: &str) -> Observation {
    Observation {
        path: path.to_owned(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![airk_core::agent_assist::hook::line_sha256(line)],
    }
}

fn release_request() -> release_notes::Tags {
    release_notes::Tags {
        release: "v3.1.0".into(),
        previous: Some("milestones/preview".into()),
    }
}

#[test]
fn release_notes_reports_the_tagged_range_and_excludes_later_head() {
    let repo = Repo::new();
    let baseline = repo.commit("baseline");
    repo.git(&["tag", "milestones/preview"]);
    fs::write(
        repo.root().join("CHANGELOG.md"),
        "# Unreleased at the tag\n",
    )
    .unwrap();
    repo.git(&["add", "CHANGELOG.md"]);
    repo.commit("Repair export ordering");
    repo.git(&[
        "-c",
        "commit.gpgSign=false",
        "commit",
        "--allow-empty",
        "--quiet",
        "-m",
        "Add opt-in fast export",
        "-m",
        "PRIVATE_BODY_CANARY",
    ]);
    let release = repo.commit("secret: N12_DISCLOSURE_CANARY");
    let status = repo
        .command()
        .env("GIT_COMMITTER_DATE", "2025-01-03T23:51:00-07:00")
        .args([
            "-c",
            "tag.gpgSign=false",
            "tag",
            "-a",
            "v3.1.0",
            "-m",
            "candidate label",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    repo.git(&["pack-refs", "--all"]);
    fs::write(repo.root().join("CHANGELOG.md"), "# Later changes\n").unwrap();
    repo.git(&["add", "CHANGELOG.md"]);
    repo.commit("Follow-up existing export");
    repo.commit("After-tag bug fix");
    assert_eq!(
        repo.git(&["rev-list", "--count", "milestones/preview..v3.1.0"]),
        "3"
    );
    assert_eq!(repo.git(&["rev-list", "--count", "v3.1.0..HEAD"]), "2");

    let anchor = release_read("CHANGELOG.md", "# Later changes");
    let cancel = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(30);
    let request = release_request();
    let fact =
        release_notes::prepare(repo.root(), &request, &anchor, &cancel, deadline, 1_600).unwrap();
    for expected in [
        format!("Release v3.1.0 at {release} (2025-01-04 UTC)."),
        format!("Previous tag milestones/preview at {baseline} is an ancestor."),
        "Tagged range: 3 commits.".into(),
        "HEAD is 2 commits after the tag. Changes after the tag are outside this release.".into(),
        "CHANGELOG.md:1 differs from tag (blob_mismatch).".into(),
        "Verify feature state and artifact availability before claiming shipment.".into(),
        "\"Repair export ordering\"".into(),
        "\"Add opt-in fast export\"".into(),
        "(subject withheld)".into(),
    ] {
        assert!(
            fact.text.contains(&expected),
            "{expected:?} missing from {:?}",
            fact.text
        );
    }
    for absent in [
        "PRIVATE_BODY_CANARY",
        "N12_DISCLOSURE_CANARY",
        "After-tag bug fix",
        "Later changes",
        "Unreleased at the tag",
        "candidate label",
    ] {
        assert!(!fact.text.contains(absent), "{absent:?} in {:?}", fact.text);
    }
    assert_eq!(
        fact.text
            .lines()
            .filter(|line| line.starts_with("- "))
            .count(),
        3
    );
    let root = repo.root().to_str().unwrap();
    let second =
        release_notes::prepare(repo.root(), &request, &anchor, &cancel, deadline, 1_600).unwrap();
    let id = fact.id("index", root);
    assert_eq!(id, second.id("index", root));
    assert_ne!(id, fact.id("index", "/another-worktree"));
    assert_ne!(id, fact.id("another-index", root));

    use airk_core::agent_assist::{
        hook::{HookClient, PromptDetector, extract_prompt_with_detectors},
        session::{Admission, Policy},
    };
    let mut sessions = Sessions::default();
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "release".into(),
        agent: None,
    };
    let policy = Policy::default();
    sessions.observe(&policy, &key, root, 1);
    let (_, clues) = extract_prompt_with_detectors("Draft release notes for v3.1.0 since tag milestones/preview.", &[PromptDetector::ReleaseNotes]);
    sessions.set_release_notes(&key, root, &clues);
    let ticket = sessions.ticket(&key).unwrap();
    assert!(!airk_core::agent_assist::settings::AssistSettings::default().fact_release_notes);
    assert!(release_notes::request_for(false, &sessions, &key, root, &ticket).is_none());
    assert!(release_notes::request_for(true, &sessions, &key, "/different", &ticket).is_none());
    assert_eq!(
        release_notes::request_for(true, &sessions, &key, root, &ticket),
        Some(request)
    );
    assert_eq!(
        sessions.admit(&policy, &key, &ticket, &id, fact.text.len(), 8_000, 1, true),
        Admission::Admitted
    );
    assert_eq!(
        sessions.admit(&policy, &key, &ticket, &id, fact.text.len(), 8_000, 1, true),
        Admission::AlreadySupplied
    );
    sessions.new_turn(&key);
    assert!(release_notes::request_for(true, &sessions, &key, root, &ticket).is_none());
}

#[test]
fn release_notes_infers_the_unique_nearest_committed_tag() {
    let repo = Repo::new();
    repo.commit("first revision");
    repo.git(&["tag", "older"]);
    let previous = repo.commit("next revision");
    repo.git(&["tag", "milestones/preview"]);
    fs::write(repo.root().join("release-guide.md"), "# Tagged guide\n").unwrap();
    repo.git(&["add", "release-guide.md"]);
    let release = repo
        .command()
        .env("GIT_COMMITTER_DATE", "2025-02-05T23:15:00-07:00")
        .args(["commit", "--quiet", "-m", "Publish guide"])
        .status()
        .unwrap();
    assert!(release.success());
    repo.git(&["tag", "v3.1.0"]);
    repo.git(&["tag", "release-alias"]);
    let request = release_notes::Tags {
        previous: None,
        ..release_request()
    };
    let anchor = release_read("release-guide.md", "# Tagged guide");
    let cancel = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(30);
    let fact =
        release_notes::prepare(repo.root(), &request, &anchor, &cancel, deadline, 1_600).unwrap();
    assert!(fact.text.contains(&format!(
        "Previous tag milestones/preview at {previous} (inferred) is an ancestor."
    )));
    assert!(fact.text.contains("(2025-02-06 UTC)"));
    assert!(fact.text.contains("Tagged range: 1 commit."));
    assert!(fact.text.contains("HEAD is at the release tag."));
    assert!(
        fact.text
            .contains("release-guide.md:1 matches tag (same_normalized_text).")
    );

    repo.git(&["tag", "preview-alias", &previous]);
    assert_eq!(
        release_notes::prepare(repo.root(), &request, &anchor, &cancel, deadline, 1_600).err(),
        Some(store::Error::AmbiguousRef),
    );
}

#[test]
fn release_notes_reports_only_the_typed_failure_when_previous_tag_diverges() {
    let repo = Repo::new();
    let common = repo.commit("common ancestor");
    repo.commit("release change");
    repo.git(&["tag", "v3.1.0"]);
    repo.git(&["checkout", "--quiet", "--detach", &common]);
    repo.commit("other release line");
    repo.git(&["tag", "milestones/preview"]);
    let oracle = repo
        .command()
        .args([
            "merge-base",
            "--is-ancestor",
            "milestones/preview",
            "v3.1.0",
        ])
        .status()
        .unwrap();
    assert_eq!(oracle.code(), Some(1));
    fs::write(repo.root().join("changes.rst"), "Release document\n").unwrap();
    let cancel = AtomicBool::new(false);
    let result = release_notes::prepare(
        repo.root(),
        &release_request(),
        &release_read("changes.rst", "Release document"),
        &cancel,
        Instant::now() + Duration::from_secs(30),
        1_600,
    )
    .unwrap();
    assert_eq!(result.text, "Release range: non_ancestor.");
}

#[test]
fn release_notes_handles_limited_subjects_and_absent_document() {
    use std::io::Write;
    use std::process::Stdio;
    let repo = Repo::new();
    let previous = repo.commit("base revision");
    repo.git(&["tag", "milestones/preview"]);
    let mut import = repo
        .command()
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut pipe = import.stdin.take().unwrap();
        for i in 1..=35 {
            let message = format!("Commit subject {i}");
            write!(pipe, "commit refs/heads/many\ncommitter Bearing <test@example.invalid> {i} +0000\ndata {}\n{message}\n", message.len()).unwrap();
            if i == 1 {
                writeln!(pipe, "from {previous}").unwrap();
            }
            writeln!(pipe).unwrap();
        }
        writeln!(pipe, "done").unwrap();
    }
    assert!(import.wait().unwrap().success());
    repo.git(&["checkout", "--quiet", "many"]);
    repo.git(&["tag", "v3.1.0"]);
    fs::write(repo.root().join("release-notes.md"), "# Local only\n").unwrap();
    let anchor = release_read("release-notes.md", "# Local only");
    let request = release_request();
    let cancel = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(30);
    let fact =
        release_notes::prepare(repo.root(), &request, &anchor, &cancel, deadline, 8_000).unwrap();
    assert!(fact.text.contains("Tagged range: 35 commits."));
    assert!(fact.text.contains("3 subject entries omitted by bounds."));
    assert_eq!(
        fact.text
            .lines()
            .filter(|line| line.starts_with("- "))
            .count(),
        32
    );
    assert!(fact.text.contains("\"Commit subject 4\""));
    assert!(fact.text.contains("\"Commit subject 35\""));
    assert!(!fact.text.contains("\"Commit subject 3\""));
    assert!(
        fact.text
            .contains("release-notes.md:1 absent at tag (missing_path).")
    );
    let limited =
        release_notes::prepare(repo.root(), &request, &anchor, &cancel, deadline, 550).unwrap();
    assert!(limited.text.len() <= 550);
    assert!(limited.text.contains("subject entries omitted by bounds."));
    assert!(
        limited
            .text
            .lines()
            .filter(|line| line.starts_with("- "))
            .count()
            < 32
    );
}

#[test]
fn release_notes_refuses_non_release_or_stale_reads_and_leaves_deadline_fallback() {
    let repo = Repo::new();
    let now = Instant::now();
    let cancel = AtomicBool::new(false);
    let request = release_request();
    let path = "CHANGELOG.md";
    repo.commit("ordinary change");
    fs::write(repo.root().join(path), "# Current content\n").unwrap();
    let stale = release_read(path, "# Replaced content");
    assert_eq!(
        release_notes::prepare(
            repo.root(),
            &request,
            &stale,
            &cancel,
            now + Duration::from_secs(30),
            1_600
        )
        .err(),
        Some(store::Error::IncompleteHistory)
    );
    assert!(!release_notes::eligible("docs/design.md"));
    assert!(!release_notes::eligible("../CHANGELOG.md"));
    assert!(release_notes::eligible("docs/release-notes-v7.1.md"));
    assert!(resolution_deadline(now, now + Duration::from_millis(100)).is_none());
    assert_eq!(
        release_notes::prepare(
            repo.root(),
            &request,
            &release_read(path, "# Current content"),
            &cancel,
            now,
            1_600
        )
        .err(),
        Some(store::Error::Late)
    );
}

#[test]
fn tree_lookup_refuses_extra_depth_and_overfull_trees() {
    let repo = Repo::new();
    let mut git = repo.command();
    let path = "a/b/c/d/e/f/g/h/handoff.md";
    let full = repo.root().join(path);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(&full, "deeper than eight components\n").unwrap();
    let folder = repo.root().join("docs");
    fs::create_dir(&folder).unwrap();
    for i in 0..257 {
        fs::write(folder.join(format!("entry-{i}.md")), "fixture\n").unwrap();
    }
    assert!(git.args(["add", "--all"]).status().unwrap().success());
    let head = repo.commit("bounded tree coverage");
    let cancel = AtomicBool::new(false);
    let mut store = repo.open(&cancel);
    let head = store.resolve(&head).unwrap().commit;
    assert_eq!(store.handoff_blob(head, path), Err(store::Error::Limit));
    assert_eq!(
        store.handoff_blob(head, "docs/entry-1.md"),
        Err(store::Error::Limit)
    );
    assert_eq!(store.handoff_blob(head, "absent.md"), Ok(None));
}

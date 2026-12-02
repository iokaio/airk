// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::agent_assist::hook::Observation;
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

    pub(in crate::service_runtime::agent_hooks) fn command(&self) -> Command {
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
        let mut store = store::Store::open_verified(
            repo.root(),
            &cancel,
            Instant::now() + Duration::from_secs(30),
        )
        .unwrap();
        let a = store.resolve(&baseline).unwrap();
        let b = store.resolve(&head).unwrap();
        let actual = store.range(&a, &b).unwrap();
        assert!(
            actual
                .commits
                .iter()
                .all(|&id| store.commit_proof(id).is_some())
        );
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
    use crate::service_runtime::agent_hooks::{
        Wording,
        budget::{ScanBudget, StopToken},
    };
    use airk_core::agent_assist::{hook::line_sha256, session::HandoffRequest};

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
        ("old.md", format!("Built from:\n\x60{base}\x60\n")),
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
    let request = HandoffRequest {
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
    let prepare = |anchor: &Observation, cutoff: Instant, max_bytes: usize| {
        let scan = ScanBudget::new(StopToken::new(&cancel, Some(cutoff)), handoff::SCAN_LIMITS);
        let wording = Wording {
            wiki: false,
            max_bytes,
            ..Wording::default()
        };
        handoff::prepare(repo.root(), &request, anchor, &scan, cutoff, wording)
    };
    let fact = prepare(&anchor, deadline, 4096).unwrap();
    let hint = fact.text();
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
    assert!(prepare(&anchor, deadline, 4096).is_none());
    anchor.line_sha256 = vec![line_sha256(dirty)];
    let fact = prepare(&anchor, deadline, 4096).unwrap();
    assert!(fact.text().contains("unverified at head (different_blob)"));
    assert!(!fact.text().contains(dirty));
    assert!(prepare(&anchor, Instant::now(), 4096).is_none());
    assert!(prepare(&anchor, deadline, 80).is_none());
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
        include_str!("finding.rs"),
        include_str!("finding/tests.rs"),
        include_str!("handoff.rs"),
        include_str!("handoff/tests.rs"),
        include_str!("readiness.rs"),
        include_str!("readiness/catalog.rs"),
        include_str!("readiness/tests.rs"),
        include_str!("release_notes.rs"),
        include_str!("release_notes/tests.rs"),
        include_str!("verified.rs"),
        include_str!("revert.rs"),
        include_str!("revert/tests.rs"),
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

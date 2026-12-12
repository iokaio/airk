// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::service_runtime::agent_hooks::{budget::StopToken, revision_history::tests::Repo};
use airk_core::agent_assist::{
    hook::{HookClient, PromptDetector, extract_prompt_with_detectors, line_sha256},
    session::{Admission, Policy, PromptFinish, PromptUpdate, TaskInstall},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const PATH: &str = "CHANGELOG.md";
const HEADING: &str = "## [3.1.0] — unreleased";
const OVERSIZED_FACT_BYTES: usize = 3000;

fn open(path: &str, line: &str) -> Observation {
    Observation {
        path: path.to_owned(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![line_sha256(line)],
    }
}

fn tags(previous: Option<&str>) -> ReleaseNotesRequest {
    ReleaseNotesRequest {
        release: "v3.1.0".into(),
        previous: previous.map(str::to_owned),
    }
}

fn fact(
    repo: &Repo,
    request: &ReleaseNotesRequest,
    anchor: &Observation,
    max_bytes: usize,
    wiki: bool,
) -> Option<Fact> {
    observed_fact(repo, request, anchor, max_bytes, wiki, None)
}

fn observed_fact(
    repo: &Repo,
    request: &ReleaseNotesRequest,
    anchor: &Observation,
    max_bytes: usize,
    wiki: bool,
    refusal: Option<&mut Refusal>,
) -> Option<Fact> {
    let stop = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(30);
    let scan = ScanBudget::new(StopToken::new(&stop, Some(deadline)), SCAN_LIMITS);
    prepare(
        repo.root(),
        request,
        anchor,
        &scan,
        deadline,
        Wording {
            max_bytes,
            wiki,
            ..Wording::default()
        },
        refusal,
    )
}

fn git_diagnostic(repo: &Repo, args: &[&str]) -> String {
    match repo.command().args(args).output() {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        Ok(output) => format!(
            "git {args:?} exited {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        Err(error) => format!("git {args:?} could not start: {error}"),
    }
}

fn failed_fact_report(
    repo: &Repo,
    request: &ReleaseNotesRequest,
    anchor: &Observation,
    original: &Refusal,
) -> String {
    let describe = |refusal: &Refusal| match refusal {
        Some((step, error)) => format!("{step}: {error}"),
        None => "no refusal recorded".into(),
    };
    let mut replay = None;
    let replay = if observed_fact(
        repo,
        request,
        anchor,
        OVERSIZED_FACT_BYTES,
        false,
        Some(&mut replay),
    )
    .is_some()
    {
        "succeeded".to_owned()
    } else {
        describe(&replay)
    };

    // Use explicit formats so the failure report never prints commit subjects.
    let git = git_diagnostic(repo, &["--version"]);
    let commits = git_diagnostic(
        repo,
        &["log", "--all", "--format=%H author=%aI committer=%cI"],
    );
    let tags = git_diagnostic(
        repo,
        &[
            "for-each-ref",
            "--format=%(refname) %(objecttype) %(objectname) tagger=%(taggerdate:iso-strict) created=%(creatordate:iso-strict)",
            "refs/tags",
        ],
    );
    format!(
        "First refusal: {}\nReplay: {replay}\nGit: {git}\nCommit timestamps:\n{commits}\nTag timestamps:\n{tags}",
        describe(original)
    )
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn commit_document(repo: &Repo, text: &str) {
    write(repo.root(), PATH, text);
    repo.git(&["add", PATH]);
}

#[test]
fn tagged_range_uses_verified_ids_and_distinguishes_tagger_date_from_publication() {
    let repo = Repo::new();
    let base = repo.commit("base");
    repo.git(&["tag", "milestones/preview"]);
    commit_document(&repo, &format!("{HEADING}\n- At the tag.\n"));
    let first = repo.commit("ARBITRARY_SUBJECT_CANARY_IN_RELEASE");
    let release = repo.commit("credential: RELEASE_CANARY");
    let created = repo
        .command()
        .env("GIT_COMMITTER_DATE", "2025-01-03T23:51:00-07:00")
        .args([
            "-c",
            "tag.gpgSign=false",
            "tag",
            "-a",
            "v3.1.0",
            "-m",
            "annotated label",
        ])
        .status()
        .unwrap();
    assert!(created.success());
    repo.git(&["pack-refs", "--all"]);
    commit_document(&repo, &format!("{HEADING}\n- Modified afterward.\n"));
    let later = repo.commit("Later unshipped change");
    repo.commit("Follow-up");
    let anchor = open(PATH, HEADING);
    let request = tags(Some("milestones/preview"));
    let plain = fact(&repo, &request, &anchor, 1800, false).unwrap();
    let text = plain.text.text();
    assert_eq!(
        repo.git(&["rev-list", "--count", "milestones/preview..v3.1.0"]),
        "2"
    );
    assert_eq!(repo.git(&["rev-list", "--count", "v3.1.0..HEAD"]), "2");
    for expected in [
        format!("Release v3.1.0 at {release} (tagger date 2025-01-04 UTC)."),
        format!("Previous tag milestones/preview at {base} is an ancestor."),
        "Tagged range: 2 commits.".into(),
        "HEAD is 2 commits after the tag. Changes after the tag are outside this release.".into(),
        "CHANGELOG.md:1 differs from tag (blob_mismatch).".into(),
        format!("Commit IDs: {release} {first}"),
    ] {
        assert!(
            text.contains(&expected),
            "{expected:?} missing from {text:?}"
        );
    }
    for absent in [
        later.as_str(),
        "ARBITRARY_SUBJECT_CANARY_IN_RELEASE",
        "RELEASE_CANARY",
        "Later unshipped change",
        "annotated label",
    ] {
        assert!(!text.contains(absent));
    }

    let wiki = fact(&repo, &request, &anchor, 1800, true).unwrap();
    assert!(wiki.text.text().contains("[[CHANGELOG.md]]:1"));
    let root = repo.root().to_str().unwrap();
    assert_eq!(plain.id("index", root), wiki.id("index", root));
    assert_ne!(plain.id("index", root), wiki.id("index", "/different"));
}

#[test]
fn inferred_tag_is_a_unique_older_stable_ancestor() {
    let repo = Repo::new();
    repo.commit("oldest");
    repo.git(&["tag", "v2.0.0"]);
    let previous = repo.commit("last stable");
    repo.git(&["tag", "v3.0.0"]);
    repo.commit("pre-release");
    repo.git(&["tag", "v3.1.0-rc1"]);
    repo.commit("other tags");
    repo.git(&["tag", "nightly"]);
    repo.git(&["tag", "v9.0.0"]);
    commit_document(&repo, &format!("{HEADING}\n"));
    repo.commit("release");
    repo.git(&["tag", "v3.1.0"]);
    let anchor = open(PATH, HEADING);
    let text = fact(&repo, &tags(None), &anchor, 1800, false).unwrap().text;
    assert!(text.text().contains(&format!(
        "Previous tag v3.0.0 at {previous} (inferred) is an ancestor."
    )));
    assert!(text.text().contains("(commit date "));
    assert!(text.text().contains("HEAD is at the release tag."));
    assert!(
        text.text()
            .contains("CHANGELOG.md:1 matches tag (same_normalized_text).")
    );
    repo.git(&["tag", "v2.9.0", &previous]);
    assert!(fact(&repo, &tags(None), &anchor, 1800, false).is_none());
}

#[test]
fn release_document_must_uniquely_name_the_release_outside_hidden_text() {
    let repo = Repo::new();
    repo.commit("base");
    repo.git(&["tag", "v3.0.0"]);
    commit_document(&repo, &format!("{HEADING}\n"));
    repo.commit("release");
    repo.git(&["tag", "v3.1.0"]);
    let request = tags(None);
    let check = |path, line| fact(&repo, &request, &open(path, line), 1800, false).is_none();
    let document = format!("{HEADING}\n");
    write(repo.root(), "vendor/widget/CHANGELOG.md", &document);
    write(repo.root(), "release-notes-template.md", &document);
    assert!(check("vendor/widget/CHANGELOG.md", HEADING));
    assert!(check("release-notes-template.md", HEADING));
    assert!(check(PATH, "# An outdated read"));
    for (first, rest) in [
        ("# Separate Release 8.0.0", String::new()),
        ("~~~", format!("{HEADING}\n~~~\n")),
        (HEADING, format!("{HEADING}\n")),
    ] {
        write(repo.root(), PATH, &format!("{first}\n{rest}"));
        assert!(check(PATH, first));
    }
}

#[test]
fn explicit_non_ancestor_previous_yields_only_the_typed_result() {
    let repo = Repo::new();
    let fork = repo.commit("fork");
    repo.git(&["switch", "-c", "divergent"]);
    repo.commit("independent line");
    repo.git(&["tag", "v3.0.0"]);
    repo.git(&["switch", "--detach", &fork]);
    commit_document(&repo, &format!("{HEADING}\n"));
    repo.commit("release");
    repo.git(&["tag", "v3.1.0"]);
    let result = fact(
        &repo,
        &tags(Some("v3.0.0")),
        &open(PATH, HEADING),
        1800,
        false,
    )
    .unwrap();
    assert_eq!(result.text.text(), "Release range: non_ancestor.");
}

#[test]
fn oversized_details_omit_commit_ids_and_never_quote_commit_subjects() {
    let repo = Repo::new();
    repo.commit("base");
    repo.git(&["tag", "v3.0.0"]);
    for idx in 0..34 {
        repo.commit(&format!("SUBJECT_CANARY_{idx}"));
    }
    repo.git(&["tag", "v3.1.0"]);
    write(repo.root(), PATH, &format!("{HEADING}\n"));
    let anchor = open(PATH, HEADING);
    let request = tags(None);
    let mut first_refusal = None;
    let result = observed_fact(
        &repo,
        &request,
        &anchor,
        OVERSIZED_FACT_BYTES,
        false,
        Some(&mut first_refusal),
    )
    .unwrap_or_else(|| {
        panic!(
            "{}",
            failed_fact_report(&repo, &request, &anchor, &first_refusal)
        )
    });
    let text = result.text.text();
    assert!(text.contains("Tagged range: 34 commits."));
    assert!(text.contains("absent at tag (missing_path)"));
    assert!(text.contains("2 commit IDs omitted by bounds."));
    assert!(!text.contains("SUBJECT_CANARY"));
    assert_eq!(
        text.lines()
            .find_map(|line| line.strip_prefix("Commit IDs: "))
            .unwrap()
            .split_ascii_whitespace()
            .count(),
        32
    );
    assert!(fact(&repo, &request, &anchor, 80, false).is_none());
}

#[test]
fn failed_fact_reports_the_original_refusal_and_git_metadata() {
    let repo = Repo::new();
    let base = repo.commit("DIAGNOSTIC_SUBJECT_CANARY");
    repo.git(&["tag", "v3.0.0"]);
    write(repo.root(), PATH, &format!("{HEADING}\n"));
    let anchor = open(PATH, HEADING);
    let request = tags(None);

    let mut refusal = None;
    assert!(
        observed_fact(
            &repo,
            &request,
            &anchor,
            OVERSIZED_FACT_BYTES,
            false,
            Some(&mut refusal)
        )
        .is_none()
    );
    let report = failed_fact_report(&repo, &request, &anchor, &refusal);
    assert!(report.contains("First refusal: Store::release_tag: MissingRef"));
    assert!(report.contains("Replay: Store::release_tag: MissingRef"));
    assert!(report.contains(&repo.git(&["--version"])));
    assert!(report.contains(&repo.git(&["log", "-1", "--format=%H author=%aI committer=%cI"])));
    let committed_at = repo.git(&["log", "-1", "--format=%cI"]);
    assert!(report.contains(&format!(
        "refs/tags/v3.0.0 commit {base} tagger= created={committed_at}"
    )));
    assert!(!report.contains("DIAGNOSTIC_SUBJECT_CANARY"));

    repo.commit("release");
    repo.git(&["tag", "v3.1.0"]);
    let report = failed_fact_report(&repo, &request, &anchor, &refusal);
    assert!(report.contains("First refusal: Store::release_tag: MissingRef"));
    assert!(report.contains("Replay: succeeded"));
}

#[test]
fn release_tag_case_collisions_and_expired_workers_are_silent() {
    let repo = Repo::new();
    let previous = repo.commit("base");
    repo.git(&["tag", "v3.0.0"]);
    commit_document(&repo, &format!("{HEADING}\n"));
    repo.commit("release");
    repo.git(&["tag", "v3.1.0"]);
    repo.git(&["pack-refs", "--all"]);
    let anchor = open(PATH, HEADING);
    let request = tags(Some("v3.0.0"));
    assert!(fact(&repo, &request, &anchor, 1800, false).is_some());
    let cutoff = Instant::now();
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, Some(cutoff)), SCAN_LIMITS);
    assert!(
        prepare(
            repo.root(),
            &request,
            &anchor,
            &scan,
            cutoff,
            Wording::default(),
            None,
        )
        .is_none()
    );

    write(
        repo.root(),
        ".git/refs/tags/V3.1.0",
        &format!("{previous}\n"),
    );
    assert!(fact(&repo, &request, &anchor, 1800, false).is_none());
}

#[test]
fn release_slot_is_switch_root_turn_and_edit_scoped() {
    let mut sessions = Sessions::default();
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "release".into(),
        agent: None,
    };
    let policy = Policy::default();
    let root = "/root";
    let (_, clues) = extract_prompt_with_detectors(
        "Draft release notes for v3.1.0 since v3.0.0.",
        &[PromptDetector::ReleaseNotes],
    );
    let update = |now| PromptUpdate {
        policy: &policy,
        now,
        ordinary_enabled: true,
        tasks: vec![TaskInstall {
            root,
            payload: TaskPayload::release_notes(&clues).unwrap(),
        }],
    };
    let permit = sessions.begin_hook_prompt(&key, root, &policy, 1).unwrap();
    assert_eq!(
        sessions.finish_hook_prompt(&key, permit, update(1)),
        PromptFinish::Tasks
    );
    let ticket = sessions.ticket(&key).unwrap();
    assert!(request_for(false, &sessions, &key, root, &ticket).is_none());
    assert!(request_for(true, &sessions, &key, "/other", &ticket).is_none());
    assert_eq!(
        request_for(true, &sessions, &key, root, &ticket).map(|(_, request)| request),
        Some(&tags(Some("v3.0.0")))
    );
    assert_eq!(
        sessions.admit(&policy, &key, &ticket, "n12:verified", 320, 8_000, 1, true),
        Admission::Admitted
    );
    assert_eq!(
        sessions.admit(&policy, &key, &ticket, "n12:verified", 320, 8_000, 1, true),
        Admission::AlreadySupplied
    );
    let later = sessions.begin_hook_prompt(&key, root, &policy, 2).unwrap();
    assert!(request_for(true, &sessions, &key, root, &ticket).is_none());
    sessions.task_boundary(&key, airk_core::agent_assist::session::TaskBoundary::Edit);
    assert_eq!(
        sessions.finish_hook_prompt(&key, later, update(2)),
        PromptFinish::Ordinary
    );
    let ticket = sessions.ticket(&key).unwrap();
    assert!(request_for(true, &sessions, &key, root, &ticket).is_none());
}

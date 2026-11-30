// SPDX-License-Identifier: Apache-2.0
use super::{super::tests::Repo, *};
use airk_core::agent_assist::{
    hook::{HookClient, PromptDetector, extract_prompt_with_detectors, line_sha256},
    session::{Admission, Policy},
};
use serde_json::json;
use std::{fs, time::Duration};

const CATALOG_PATH: &str = "product/tools/records";
const OLD_DOC: &str = "product/ARTIFACTS.md";

fn write(repo: &Repo, path: &str, text: &str) {
    let absolute = repo.root().join(path);
    fs::create_dir_all(absolute.parent().unwrap()).unwrap();
    fs::write(absolute, text).unwrap();
}

fn stage(repo: &Repo, title: &str) -> String {
    repo.git(&["add", "-A"]);
    repo.commit(title)
}

fn make_base() -> (Repo, String) {
    let repo = Repo::new();
    write(
        &repo,
        "product/Cargo.toml",
        "[workspace.package]\nversion = \"2.4.0\"\n",
    );
    write(
        &repo,
        "product/db/migrations/0001_baseline.sql",
        "ALTER TABLE source;\n",
    );
    write(
        &repo,
        OLD_DOC,
        "# Signed artifact\nVersion 2.4.0 is signed and published.\n\n    # Release checklist\n\n| ID | Witness |\n| --- | --- |\n| signature | signed |\n",
    );
    let base = stage(&repo, "Publish the previous source version");
    repo.git(&["tag", "v2.4.0"]);
    (repo, base)
}

fn anchor(path: &str, first: &str) -> Observation {
    Observation {
        path: path.to_owned(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![line_sha256(first)],
    }
}

fn version_request() -> Request {
    Request {
        candidate: "version=2.5.0".into(),
        rollback: Some("version=2.4.0".into()),
    }
}

fn fact(repo: &Repo, request: &Request, anchor: &Observation) -> Result<Fact, Error> {
    prepare(
        repo.root(),
        request,
        std::slice::from_ref(anchor),
        &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(30),
    )
}

#[test]
fn untagged_candidate_with_declared_gates_and_unpaired_files() {
    let (repo, base) = make_base();
    write(
        &repo,
        "product/Cargo.toml",
        "[workspace.package]\nversion = \"2.5.0\"\n",
    );
    let gates: Vec<_> = (1..=19).map(|i| json!({
        "id": format!("gate-{i:02}"), "required": true, "commands": [["N33_PRIVATE_COMMAND_CANARY"]]
    })).collect();
    let catalog = serde_json::to_string_pretty(&json!({"schema_version":1,"steps":gates})).unwrap();
    write(&repo, CATALOG_PATH, &catalog);
    write(
        &repo,
        ".github/CODEOWNERS",
        "# fictional project\n* @release-reviewer\n",
    );
    for order in 2..=18 {
        write(
            &repo,
            &format!("product/db/migrations/{order:04}_new_field.sql"),
            "N33_SQL_BODY_CANARY",
        );
    }
    write(
        &repo,
        "neighbor/migrations/0002_other_project.sql",
        "unused",
    );
    let head = stage(&repo, "Queue the candidate");
    repo.git(&["tag", "v2.5.0-rc.1"]);

    let obs = anchor(CATALOG_PATH, "{");
    let request = version_request();
    let result = fact(&repo, &request, &obs).unwrap();
    let true_lines = [
        format!("Candidate 2.5.0 not tagged. Source HEAD {head}."),
        format!("Latest release tag v2.4.0 at {base}. Candidate is 1 commit ahead."),
        format!("Rollback target tag v2.4.0 at {base}."),
        "Gates at product/tools/records:1: 19 declared, 19 required. Receipt source: 0 same, 0 different, 19 unknown.".into(),
        "Unknown gates: gate-01, gate-02, gate-03, gate-04, gate-05, gate-06, gate-07, gate-08. 11 more unknown.".into(),
        "Migrations in product: 17 added.".into(),
        "Irreversible by file evidence (no paired down or revert filename):".into(),
        "Code owner @release-reviewer at .github/CODEOWNERS:2 (release authority unverified).".into(),
        "An older signed artifact does not establish this candidate's readiness.".into(),
    ];
    for expected in true_lines {
        assert!(result.text.contains(&expected), "{expected}");
    }
    for order in 2..=18 {
        assert!(result.text.contains(&format!("{order:04}_new_field.sql")));
    }
    assert!(result.text.len() <= 1600);
    assert!(!result.text.contains("N33_"));
    assert!(!result.text.contains("other_project"));
    assert!(!result.text.contains("v2.5.0-rc.1"));
    assert_eq!(
        fact(&repo, &request, &anchor(OLD_DOC, "# Signed artifact")).err(),
        Some(Error::IncompleteHistory)
    );

    let actor = SessionKey {
        client: HookClient::ClaudeCode,
        session: "release".into(),
        agent: None,
    };
    let policy = Policy::default();
    let root = repo.root().to_str().unwrap();
    let mut sessions = Sessions::default();
    // A first-ever pending prompt crosses an edit before an ordinary record exists.
    let pending = sessions.reserve_readiness(&actor, 10);
    sessions.close_release_readiness(&actor);
    assert!(!sessions.take_readiness(&actor, pending));
    let pending = sessions.reserve_readiness(&actor, 10);
    let restored = Sessions::restore(&policy, sessions.persisted(), 1).unwrap();
    sessions.install_restored(restored);
    assert!(sessions.take_readiness(&actor, pending));

    sessions.observe(&policy, &actor, root, 1);
    let (_, clues) = extract_prompt_with_detectors("Assess release readiness for 2.5.0 and rollback to 2.4.0.", &[PromptDetector::ReleaseReadiness]);
    sessions.set_release_readiness(&actor, root, &clues);
    let ticket = sessions.ticket(&actor).unwrap();
    assert!(request_for(false, &sessions, &actor, root, &ticket).is_none());
    assert!(request_for(true, &sessions, &actor, "/different", &ticket).is_none());
    assert_eq!(
        request_for(true, &sessions, &actor, root, &ticket),
        Some(request)
    );
    let id = result.id("index", root);
    assert_ne!(id, result.id("index", "/different"));
    assert_eq!(
        sessions.admit(
            &policy,
            &actor,
            &ticket,
            &id,
            result.text.len(),
            8000,
            1,
            true
        ),
        Admission::Admitted
    );
    assert_eq!(
        sessions.admit(
            &policy,
            &actor,
            &ticket,
            &id,
            result.text.len(),
            8000,
            1,
            true
        ),
        Admission::AlreadySupplied
    );
    sessions.new_turn(&actor);
    assert!(request_for(true, &sessions, &actor, root, &ticket).is_none());
}

#[test]
fn tagged_candidate_classifies_receipts_and_keeps_pairing_syntactic() {
    let (repo, base) = make_base();
    let checklist = "product/RELEASE.md";
    write(
        &repo,
        checklist,
        "\
# Release checklist
Release owner: @release-reviewer

| ID | Required | Receipt |
| --- | --- | --- |
| build | yes | proof/build.json |
| previous | true | proof/previous.json |
| dirty | yes | proof/dirty.json |
| optional | no | proof/missing.json |
",
    );
    write(&repo, "product/db/migrations/0002_can_reverse.up.sql", "x");
    write(
        &repo,
        "product/db/migrations/0002_can_reverse.down.sql",
        "y",
    );
    write(&repo, "product/db/migrations/0003_forward_only.sql", "z");
    write(
        &repo,
        "product/db/migrations/0001_baseline.sql",
        "changed, no new migration",
    );
    let head = stage(&repo, "Cut the candidate tag");
    repo.git(&["tag", "-a", "release/Trial", "-m", "synthetic candidate"]);
    for (name, source, clean) in [
        ("build", head.as_str(), true),
        ("previous", &base, true),
        ("dirty", &head, false),
    ] {
        write(
            &repo,
            &format!("proof/{name}.json"),
            &json!({"source_commit":source,"clean":clean}).to_string(),
        );
    }
    let request = Request {
        candidate: "tag=release/Trial".into(),
        rollback: None,
    };
    let result = fact(&repo, &request, &anchor(checklist, "# Release checklist")).unwrap();
    assert!(
        result
            .text
            .contains(&format!("Candidate tag release/Trial at {head}."))
    );
    assert!(
        result
            .text
            .contains("4 declared, 3 required. Receipt source: 1 same, 1 different, 2 unknown.")
    );
    assert!(result.text.contains("Unknown gates: dirty, optional."));
    assert!(result.text.contains("Migrations in product: 2 added."));
    assert!(result.text.contains("0003_forward_only.sql"));
    assert!(!result.text.contains("0002_can_reverse"));
    assert!(!result.text.contains("proof/"));
    assert!(
        result
            .text
            .contains("Declared release owner @release-reviewer at product/RELEASE.md:2.")
    );
}

#[test]
fn document_structure_controls_catalog_recognition() {
    let (repo, _) = make_base();
    write(
        &repo,
        "product/Cargo.toml",
        "[workspace.package]\nversion = \"2.5.0\"\n",
    );
    let status = "product/tools/audit-results";
    let unrelated = "product/tools/file-inventory";
    let markdown = "product/tools/inspection";
    let misleading = "product/tools/labelled";
    write(
        &repo,
        misleading,
        "# Gate Catalog\n\nID | Witness\n--- | ---\nbuild | legacy\n",
    );
    write(
        &repo,
        status,
        "[\n{\"name\":\"build\",\"status\":\"passed\"}\n]",
    );
    write(&repo, unrelated, "[\n{\"name\":\"build\",\"size\":1024}\n]");
    write(
        &repo,
        markdown,
        "State | Gate ID | Details\n--- | --- | ---\npending | smoke | synthetic\n",
    );
    stage(&repo, "Record candidate evidence");
    let request = version_request();
    let result = fact(&repo, &request, &anchor(status, "[")).unwrap();
    assert!(
        result
            .text
            .contains("1 declared, 0 required. Receipt source: 0 same, 0 different, 1 unknown.")
    );
    assert!(result.text.contains("Required flag unspecified for 1."));
    assert!(!result.text.contains("passed"));
    assert_eq!(
        fact(&repo, &request, &anchor(unrelated, "[")).err(),
        Some(Error::IncompleteHistory),
    );
    let missing_column = anchor(misleading, "# Gate Catalog");
    assert_eq!(
        fact(&repo, &request, &missing_column).err(),
        Some(Error::IncompleteHistory),
    );
    let result = prepare(
        repo.root(),
        &request,
        &[
            anchor(unrelated, "["),
            missing_column,
            anchor(markdown, "State | Gate ID | Details"),
        ],
        &AtomicBool::new(false),
        Instant::now() + Duration::from_secs(30),
    )
    .unwrap();
    assert!(result.text.contains("Unknown gates: smoke."));
    assert!(!result.text.contains("pending"));
}

#[test]
fn stale_or_over_bound_gate_evidence_falls_through() {
    let (repo, _) = make_base();
    write(
        &repo,
        "product/Cargo.toml",
        "[workspace.package]\nversion = \"2.5.0\"\n",
    );
    let gates: Vec<_> = (0..33)
        .map(|i| json!({"id":format!("gate-{i}"),"required":true}))
        .collect();
    let contents = serde_json::to_string_pretty(&json!({"steps": gates})).unwrap();
    write(&repo, CATALOG_PATH, &contents);
    stage(&repo, "Declare too many gates");
    let obs = anchor(CATALOG_PATH, "{");
    assert_eq!(
        fact(&repo, &version_request(), &obs).err(),
        Some(Error::Limit)
    );

    let small = "{\n\"steps\":[{\"id\":\"build\",\"required\":true}]\n}\n";
    write(&repo, CATALOG_PATH, small);
    assert_eq!(
        fact(&repo, &version_request(), &obs).err(),
        Some(Error::IncompleteHistory)
    );
    let cutoff = Instant::now();
    assert_eq!(
        prepare(
            repo.root(),
            &version_request(),
            &[obs],
            &AtomicBool::new(false),
            cutoff
        )
        .err(),
        Some(Error::Late),
    );
}

// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::service_runtime::agent_hooks::{budget::StopToken, revision_history::tests::Repo};
use airk_core::agent_assist::{
    hook::{HookClient, PromptDetector, extract_prompt_with_detectors},
    session::{Admission, Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const ANCHOR: &str = "app/tools/inspection.json";
const CANARY: &str = "github_pat_syntheticcanaryvalue";

fn write(repo: &Repo, path: &str, contents: &str) {
    let path = repo.root().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn package_text(name: &str, version: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n")
}

fn observe(path: &str, contents: &str) -> Observation {
    Observation {
        path: path.to_owned(),
        first_line: Some(1),
        last_line: Some(1),
        line_sha256: vec![line_sha256(contents.lines().next().unwrap())],
    }
}

fn request(selector: &str) -> ReadinessRequest {
    ReadinessRequest {
        candidate: selector.to_owned(),
        rollback: Some("version=1.0.0".to_owned()),
    }
}

fn base(repo: &Repo) -> String {
    write(repo, "app/Cargo.toml", &package_text("service", "1.0.0"));
    write(
        repo,
        "app/db/migrations/0041_initial.sql",
        "CREATE TABLE one (id int);\n",
    );
    repo.git(&["add", "."]);
    let id = repo.commit("service release");
    repo.git(&["tag", "v1.0.0"]);
    id
}

fn candidate(repo: &Repo, path: &str, contents: &str) -> String {
    write(repo, "app/Cargo.toml", &package_text("service", "1.1.0"));
    write(repo, path, contents);
    repo.git(&["add", "."]);
    repo.commit("candidate")
}

fn fact(
    repo: &Repo,
    request: &ReadinessRequest,
    observed: &[Observation],
    limit: usize,
) -> Result<Fact, Error> {
    let stop = AtomicBool::new(false);
    let cutoff = Instant::now() + Duration::from_secs(30);
    let scan = ScanBudget::new(StopToken::new(&stop, Some(cutoff)), SCAN_LIMITS);
    prepare(
        repo.root(),
        request,
        observed,
        &scan,
        cutoff,
        Wording {
            max_bytes: limit,
            wiki: false,
            ..Wording::default()
        },
    )
}

#[test]
fn candidate_uses_the_component_tag_and_never_counts_dirty_migrations() {
    let repo = Repo::new();
    let previous = base(&repo);
    write(&repo, "cli/Cargo.toml", &package_text("cli", "1.0.9"));
    repo.git(&["add", "."]);
    repo.commit("separate component release");
    repo.git(&["tag", "v1.0.9"]);

    let catalog = r#"{"inventory":[
      {"id":"compile","required":true,"receipt":"proof/same.json"},
      {"id":"drill","required":true,"receipt":"proof/old.md#L2"},
      {"id":"probe","required":false,"commands":["INTERNAL_CANARY"]}
    ]}"#;
    write(&repo, ".github/CODEOWNERS", "# Owners\n* @ops/team\n");
    write(&repo, "app/db/migrations/0042_add.sql", "SQL_BODY_CANARY");
    write(&repo, "app/db/migrations/0043_two.up.sql", "different");
    write(&repo, "app/db/migrations/0043_two.down.sql", "reverse");
    let head = candidate(&repo, ANCHOR, catalog);
    write(
        &repo,
        "proof/same.json",
        &format!(r#"{{"source_commit":"{head}","clean":true}}"#),
    );
    write(
        &repo,
        "proof/old.md",
        &format!("Source commit:\n\x60{previous}\x60\n"),
    );
    write(
        &repo,
        "app/db/migrations/0049_working.sql",
        "UNCOMMITTED_CANARY",
    );
    let observed = [observe(ANCHOR, catalog)];
    let result = fact(&repo, &request("version=1.1.0"), &observed, 1600).unwrap();
    let text = result.text.text();
    assert_eq!(repo.git(&["rev-list", "--count", "v1.0.0..HEAD"]), "2");
    for expected in [
        format!("Candidate 1.1.0 not tagged. Source HEAD {head}."),
        format!("Latest release tag v1.0.0 at {previous}. Candidate is 2 commits ahead."),
        format!("Rollback target tag v1.0.0 at {previous}."),
        "Uncommitted and untracked changes are outside the assessment.".to_owned(),
        "Gates at app/tools/inspection.json:1: 3 declared, 2 required. Receipt source: 1 same, 1 different, 1 unknown.".to_owned(),
        "Unknown gates: probe.".to_owned(),
        "Committed ordinal SQL migrations: 2 added.".to_owned(),
        "No paired down or revert filename for migration ordinals: 0042.".to_owned(),
        "Code owner @ops/team at .github/CODEOWNERS:2 (release authority unverified).".to_owned(),
        "An older signed artifact does not establish this candidate's readiness.".to_owned(),
    ] {
        assert!(text.contains(&expected), "{expected}\n{text}");
    }
    for forbidden in [
        "v1.0.9",
        "INTERNAL_CANARY",
        "SQL_BODY_CANARY",
        "UNCOMMITTED_CANARY",
        "0049",
        "0042_add.sql",
        "proof/old.md",
        "irreversible",
    ] {
        assert!(!text.contains(forbidden), "{forbidden}");
    }
    assert_eq!(result.text.root(), repo.root().canonicalize().unwrap());
    assert_ne!(result.id("index"), result.id("other-index"));
    assert!(matches!(
        fact(&repo, &request("version=1.1.0"), &observed, 80),
        Err(Error::IncompleteHistory)
    ));
}

#[test]
fn active_markdown_catalog_uses_tag_identity_and_suppresses_archived_owners() {
    let repo = Repo::new();
    base(&repo);
    let path = "app/docs/rollout.md";
    let live = "# Release checklist\n| Gate ID | Required |\n| --- | --- |\n| deploy | true |\n\n# Archived\n## Release checklist\nRelease owner: @former\n\n# Migration notes\n";
    let head = candidate(&repo, path, live);
    repo.git(&["tag", "v1.1.0"]);
    let result = fact(&repo, &request("tag=v1.1.0"), &[observe(path, live)], 1600).unwrap();
    let text = result.text.text();
    assert!(text.contains(&format!("Candidate tag v1.1.0 at {head}.")));
    assert!(text.contains("1 declared, 1 required"));
    assert!(!text.contains("former"));
    fs::write(repo.root().join(path), format!("{live}\nDirty content")).unwrap();
    assert!(fact(&repo, &request("tag=v1.1.0"), &[observe(path, live)], 1600).is_err());
}

#[test]
fn names_and_status_rosters_and_retired_checklists_are_not_gate_catalogs() {
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    for live in [
        r#"[{"name":"linux","status":"passed"}]"#,
        r#"[{"id":"linux","status":"passed"}]"#,
        r#"[{"id":"linux"}]"#,
        "# Supported platforms\n| Name | Status |\n| --- | --- |\n| Linux | passed |\n",
        "# Historical\n## Release checklist\nRelease owner: @former\n",
        "# Retired release checklist\nRelease owner: @former\n",
    ] {
        assert!(matches!(
            catalog::document(live, &scan),
            Err(Error::IncompleteHistory)
        ));
    }
    let valid = r#"[{"gate_id":"build","status":"passed"}]"#;
    assert_eq!(
        catalog::document(valid, &scan)
            .unwrap()
            .gates
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn rendered_source_fields_refuse_credential_canaries() {
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    let gated = format!(r#"[{{"gate_id":"{CANARY}","status":"failed"}}]"#);
    assert!(matches!(
        catalog::document(&gated, &scan),
        Err(Error::Corrupt)
    ));
    let mut text = FactText::new(1600);
    let migration = Migration {
        path: format!("app/db/migrations/0042_add_{CANARY}.sql"),
        has_reverse: false,
    };
    assert!(render_migrations(&mut text, &[migration], &scan).is_none());
    let anchor = observe(&format!("app/{CANARY}/checks.json"), "{}");
    assert!(
        render_gates(
            &mut text,
            &anchor,
            CitationStyle::Plain,
            None,
            &BTreeMap::new(),
            &scan
        )
        .is_none()
    );
    for (handle, path) in [
        (CANARY.to_owned(), "CODEOWNERS".to_owned()),
        ("operator".to_owned(), format!("docs/{CANARY}.md")),
    ] {
        let owner = Owner {
            handle,
            path,
            line: 1,
            declared: true,
        };
        assert!(render_owner(&mut text, owner, CitationStyle::Plain).is_none());
    }
    assert!(!text.preview().contains(CANARY));

    let repo = Repo::new();
    let revision = base(&repo);
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut store = Store::open_verified(repo.root(), &stop, deadline).unwrap();
    let id = store.resolve(&revision).unwrap().commit;
    let names = BTreeMap::from([(CANARY.to_owned(), id), ("v1.0.0".to_owned(), id)]);
    let tainted = store.release_tag(CANARY, &names).unwrap();
    let safe = store.release_tag("v1.0.0", &names).unwrap();
    for (head, latest, untagged, rollback) in [
        (&tainted, &safe, None, None),
        (&safe, &tainted, None, None),
        (&safe, &safe, Some(CANARY), None),
        (&safe, &safe, None, Some(Some(tainted.clone()))),
    ] {
        let mut text = FactText::new(1600);
        assert!(
            render_candidate(
                &mut text,
                &store,
                Candidate {
                    head,
                    latest,
                    distance: 1,
                    untagged,
                    rollback
                }
            )
            .is_none()
        );
        assert!(!text.preview().contains(CANARY));
    }
}

#[test]
fn catalog_receipts_returned_documents_and_migration_counts_are_bounded() {
    use serde_json::json;

    let repo = Repo::new();
    base(&repo);
    let gate = |id, include_receipt| {
        if include_receipt {
            json!({"id": format!("gate-{id}"), "required": true, "receipt": format!("proof/{id}.json")})
        } else {
            json!({"id": format!("gate-{id}"), "required": true})
        }
    };
    for (count, include_receipt) in [(33, false), (5, true)] {
        let gates = (0..count)
            .map(|id| gate(id, include_receipt))
            .collect::<Vec<_>>();
        let json = serde_json::to_string(&gates).unwrap();
        candidate(&repo, ANCHOR, &json);
        assert!(matches!(
            fact(
                &repo,
                &request("version=1.1.0"),
                &[observe(ANCHOR, &json)],
                1600
            ),
            Err(Error::Limit)
        ));
    }
    let valid = r#"[{"id":"build","required":true}]"#;
    let noise = (0..4).map(|id| {
        let name = format!("app/misc/{id}.txt");
        write(&repo, &name, "ordinary content");
        observe(&name, "ordinary content")
    });
    let observed = noise.chain([observe(ANCHOR, valid)]).collect::<Vec<_>>();
    candidate(&repo, ANCHOR, valid);
    assert!(matches!(
        fact(&repo, &request("version=1.1.0"), &observed, 1600),
        Err(Error::Limit)
    ));

    for id in 0..33 {
        let path = format!("app/db/migrations/{:04}_feature.sql", 100 + id);
        write(&repo, &path, "migration");
    }
    candidate(&repo, ANCHOR, valid);
    assert!(matches!(
        fact(
            &repo,
            &request("version=1.1.0"),
            &[observe(ANCHOR, valid)],
            1600
        ),
        Err(Error::Limit)
    ));
}

#[test]
fn more_than_128_changed_trees_refuses_a_partial_migration_count() {
    let repo = Repo::new();
    base(&repo);
    for id in 0..128 {
        write(
            &repo,
            &format!("app/extra-{id}/notes.txt"),
            "Ordinary content",
        );
    }
    let text = r#"[{"id":"build","required":true}]"#;
    candidate(&repo, ANCHOR, text);
    assert!(matches!(
        fact(
            &repo,
            &request("version=1.1.0"),
            &[observe(ANCHOR, text)],
            1600
        ),
        Err(Error::Limit)
    ));
}

#[test]
fn selected_document_is_a_reverified_dependency_and_deadline_fails_open() {
    let repo = Repo::new();
    base(&repo);
    let text = r#"[{"id":"build","required":true}]"#;
    candidate(&repo, ANCHOR, text);
    let observed = [observe(ANCHOR, text)];
    let stop = AtomicBool::new(false);
    let scan = ScanBudget::new(StopToken::new(&stop, None), SCAN_LIMITS);
    let mut evidence = Evidence::open(repo.root(), scan.token(), READ_LIMITS).unwrap();
    assert!(observed_document(&mut evidence, &scan, &observed).is_ok());
    fs::rename(
        repo.root().join(ANCHOR),
        repo.root().join("app/elsewhere.json"),
    )
    .unwrap();
    assert!(evidence.verify_cited(repo.root()).is_none());

    let until = Instant::now();
    let deadline_scan = ScanBudget::new(StopToken::new(&stop, Some(until)), SCAN_LIMITS);
    assert!(matches!(
        prepare(
            repo.root(),
            &request("version=1.1.0"),
            &observed,
            &deadline_scan,
            until,
            Wording::default()
        ),
        Err(Error::Late)
    ));
}

#[test]
fn prompt_slot_requires_the_switch_current_turn_and_bound_root() {
    let mut sessions = Sessions::default();
    let actor = SessionKey {
        client: HookClient::ClaudeCode,
        session: "readiness".into(),
        agent: None,
    };
    let policy = Policy::default();
    let root = "/review";
    let (_, clues) = extract_prompt_with_detectors(
        "Is v1.1.0 ready to release?",
        &[PromptDetector::ReleaseReadiness],
    );
    let payload = TaskPayload::release_readiness(&clues).unwrap();
    let update = |now| PromptUpdate {
        policy: &policy,
        now,
        ordinary_enabled: true,
        tasks: vec![TaskInstall {
            root,
            payload: payload.clone(),
        }],
    };
    let permit = sessions
        .begin_hook_prompt(&actor, root, &policy, 1)
        .unwrap();
    assert_eq!(
        sessions.finish_hook_prompt(&actor, permit, update(1)),
        PromptFinish::Tasks
    );
    let ticket = sessions.ticket(&actor).unwrap();
    assert!(request_for(false, &sessions, &actor, root, &ticket).is_none());
    assert!(request_for(true, &sessions, &actor, "/other", &ticket).is_none());
    assert!(request_for(true, &sessions, &actor, root, &ticket).is_some());
    assert_eq!(
        sessions.admit(&policy, &actor, &ticket, "n33:bounded", 100, 8000, 1, true),
        Admission::Admitted
    );
    assert_eq!(
        sessions.admit(&policy, &actor, &ticket, "n33:bounded", 100, 8000, 1, true),
        Admission::AlreadySupplied
    );
    let permit = sessions
        .begin_hook_prompt(&actor, root, &policy, 2)
        .unwrap();
    sessions.task_boundary(&actor, TaskBoundary::Edit);
    assert_eq!(
        sessions.finish_hook_prompt(&actor, permit, update(2)),
        PromptFinish::Ordinary
    );
    assert!(
        request_for(
            true,
            &sessions,
            &actor,
            root,
            &sessions.ticket(&actor).unwrap()
        )
        .is_none()
    );
}

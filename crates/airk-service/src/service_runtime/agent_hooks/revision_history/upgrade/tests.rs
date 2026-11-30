// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use crate::service_runtime::agent_hooks::revision_history::tests::Repo;
use airk_core::agent_assist::{
    hook::{HookClient, line_sha256},
    session::{Policy, PromptFinish, PromptUpdate, TaskBoundary, TaskInstall},
};
use std::{fs, sync::atomic::AtomicBool, time::Duration};

const GUIDE_PATH: &str = "app/docs/guides/upgrade.md";
const GUIDE: &str = "# Upgrade from 2.0.0 to 2.2.0\n\nTake a backup before upgrading.\nUpgrade to 2.1.0 first.\nKeep a snapshot and test the restore.\nA fresh install of 2.2.0 runs all migrations from empty.\n> rollback example without standing\n";
const OLD_PATH: &str = "app/migrations/0100_init.sql";
const PAIRED_PATH: &str = "app/migrations/0101_expand.up.sql";
const DOWN_PATH: &str = "app/migrations/0101_expand.down.sql";
const FINAL_PATH: &str = "app/migrations/0105_catalog.sql";

fn write(repo: &Repo, path: &str, text: &str) {
    let destination = repo.root().join(path);
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::write(destination, text).unwrap();
    repo.git(&["add", "--", path]);
}

fn mark(repo: &Repo, tag: &str) -> String {
    let commit = repo.commit(tag);
    repo.git(&["tag", "-a", tag, "-m", "annotated release witness"]);
    commit
}

fn request() -> Request {
    Request {
        from: "2.0.0".into(),
        to: "2.2.0".into(),
    }
}

fn observation(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.to_owned(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .lines()
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn open(repo: &Repo, anchor: &Observation, max_bytes: usize) -> Result<String, Error> {
    let cancel = AtomicBool::new(false);
    let deadline = Instant::now() + Duration::from_secs(30);
    let scan = ScanBudget::new(StopToken::new(&cancel, Some(deadline)), SCAN_LIMITS);
    prepare(
        repo.root(),
        &request(),
        anchor,
        &scan,
        deadline,
        max_bytes,
        CitationStyle::Plain,
    )
    .map(VerifiedFact::into_text)
}

fn history() -> (Repo, [String; 3]) {
    let repo = Repo::new();
    write(&repo, OLD_PATH, "create table old_rows(id int);\n");
    let old = mark(&repo, "v2.0.0");
    write(&repo, PAIRED_PATH, "alter table old_rows add name text;\n");
    write(&repo, DOWN_PATH, "alter table old_rows drop name;\n");
    let intermediate = mark(&repo, "v2.1.0");
    write(&repo, FINAL_PATH, "create table catalog(id int);\n");
    write(&repo, GUIDE_PATH, GUIDE);
    let new = mark(&repo, "v2.2.0");
    (repo, [old, intermediate, new])
}

#[test]
fn tagged_rehearsal_reports_both_peels_migrations_recovery_and_required_intermediate() {
    let (repo, peeled_commits) = history();
    let observed = observation(GUIDE_PATH, GUIDE, 2, 7);
    let actual = open(&repo, &observed, 1600).unwrap();
    assert_eq!(
        actual,
        format!(
            "Upgrade tag path\n- v2.0.0\n- v2.1.0\n- v2.2.0\nMigrations added in range: 2\n- {PAIRED_PATH}:1\n- {FINAL_PATH}:1 (irreversible by file evidence)\nRecovery cues\n- {GUIDE_PATH}:3\n- {GUIDE_PATH}:5\nRequired intermediate v2.1.0 at {GUIDE_PATH}:4.\nFresh install of v2.2.0 runs all migrations from empty. Upgrade-only steps do not apply to it."
        )
    );
    for id in peeled_commits {
        assert!(!actual.contains(&id));
    }
}

#[test]
fn public_candidate_without_a_destination_tag_is_silent() {
    let repo = Repo::new();
    write(&repo, OLD_PATH, "create table old_rows(id int);\n");
    mark(&repo, "v2.0.0");
    let guide = "# Upgrade to 2.2.0 (unreleased)\n\nTake a backup before upgrading.\n";
    write(&repo, GUIDE_PATH, guide);
    write(&repo, FINAL_PATH, "create table catalog(id int);\n");
    repo.commit("untagged candidate");
    let observed = observation(GUIDE_PATH, guide, 1, 3);
    assert_eq!(open(&repo, &observed, 1600), Err(Error::MissingRef));
}

#[test]
fn fresh_install_or_unscoped_request_has_no_upgrade_fact() {
    let mut sessions = Sessions::default();
    let key = SessionKey {
        client: HookClient::ClaudeCode,
        session: "upgrade".into(),
        agent: None,
    };
    let policy = Policy::default();
    sessions.observe(&policy, &key, "/work", 100);
    let permit = sessions
        .begin_hook_prompt(&key, "/work", &policy, 100)
        .unwrap();
    let ticket = sessions.ticket(&key).unwrap();
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_none());
    let finish = sessions.finish_hook_prompt(
        &key,
        permit,
        PromptUpdate {
            policy: &policy,
            now: 100,
            ordinary_enabled: true,
            tasks: vec![TaskInstall {
                root: "/work",
                payload: TaskPayload::UpgradeGuide {
                    from: "2.0.0".into(),
                    to: "2.2.0".into(),
                },
            }],
        },
    );
    assert_eq!(finish, PromptFinish::Tasks);
    let ticket = sessions.ticket(&key).unwrap();
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_some());
    assert!(requested(false, &sessions, &key, "/work", &ticket).is_none());
    assert!(requested(true, &sessions, &key, "/other", &ticket).is_none());
    sessions.task_boundary(&key, TaskBoundary::Edit);
    assert!(requested(true, &sessions, &key, "/work", &ticket).is_none());
}

#[test]
fn dirty_guide_and_unobserved_recovery_do_not_supply_live_claims() {
    let (repo, _) = history();
    let only_intermediate = observation(GUIDE_PATH, GUIDE, 4, 4);
    let text = open(&repo, &only_intermediate, 1600).unwrap();
    assert!(!text.contains("Recovery cues"));
    assert!(!text.contains("runs all migrations"));
    let only_recovery = observation(GUIDE_PATH, GUIDE, 3, 3);
    let text = open(&repo, &only_recovery, 1600).unwrap();
    assert!(text.lines().any(|line| line == "- v2.1.0"));
    assert!(!text.contains("Required intermediate"));
    let changed = GUIDE.replace("Take a backup", "Take a second backup");
    fs::write(repo.root().join(GUIDE_PATH), &changed).unwrap();
    let live = observation(GUIDE_PATH, &changed, 3, 5);
    assert_eq!(open(&repo, &live, 1600), Err(Error::IncompleteHistory));
    let mismatched = observation(GUIDE_PATH, GUIDE, 3, 5);
    assert_eq!(
        open(&repo, &mismatched, 1600),
        Err(Error::IncompleteHistory)
    );
}

#[test]
fn addition_budget_and_migration_inventory_are_fail_open() {
    let (repo, _) = history();
    assert_eq!(
        open(&repo, &observation(GUIDE_PATH, GUIDE, 1, 7), 128),
        Err(Error::IncompleteHistory)
    );
    for id in 0..33 {
        write(
            &repo,
            &format!("app/migrations/02{id:02}_extra.sql"),
            "drop table extra;\n",
        );
    }
    repo.git(&["tag", "-d", "v2.2.0"]);
    mark(&repo, "v2.2.0");
    assert_eq!(
        open(&repo, &observation(GUIDE_PATH, GUIDE, 1, 7), 8192),
        Err(Error::Limit)
    );
}

#[test]
fn recovery_prose_migration_payload_and_commit_subject_stay_out_of_hints() {
    let (repo, _) = history();
    let canary = "sk_live_N13CANARY";
    let changed = GUIDE.replace(
        "Take a backup before upgrading.",
        &format!("Take a backup for {canary}."),
    );
    write(&repo, GUIDE_PATH, &changed);
    write(
        &repo,
        FINAL_PATH,
        &format!("-- {canary}\ncreate table catalog(id int);\n"),
    );
    repo.git(&["tag", "-d", "v2.2.0"]);
    repo.commit(&format!("backup {canary}"));
    repo.git(&["tag", "v2.2.0"]);
    let observed = observation(GUIDE_PATH, &changed, 1, 7);
    let text = open(&repo, &observed, 1600).unwrap();
    assert!(!text.contains(canary));
    assert!(!text.contains(&format!("{GUIDE_PATH}:3")));
    assert!(text.contains(&format!("{GUIDE_PATH}:5")));
}

#[test]
fn a_versioned_migration_directory_listing_is_an_anchor() {
    let (repo, _) = history();
    let listing_path = "app/migrations/README.md";
    let listing = "# Migration directory\n\nList of SQL files for this release.\n";
    write(&repo, listing_path, listing);
    repo.git(&["tag", "-d", "v2.2.0"]);
    mark(&repo, "v2.2.0");
    let evidence = open(&repo, &observation(listing_path, listing, 1, 3), 1600).unwrap();
    assert!(evidence.contains("Migrations added in range: 2"));
    assert!(evidence.contains(&format!("{FINAL_PATH}:1")));
}
#[test]
fn a_migration_path_with_dirty_bytes_declines_delivery() {
    let (repo, _) = history();
    fs::write(
        repo.root().join(FINAL_PATH),
        "create table different(id int);\n",
    )
    .unwrap();
    let observed = observation(GUIDE_PATH, GUIDE, 1, 7);
    assert_eq!(open(&repo, &observed, 1600), Err(Error::IncompleteHistory));
}

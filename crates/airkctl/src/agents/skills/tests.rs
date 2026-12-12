// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::workbench_skills::SkillAction;
use std::fs;

#[cfg(target_os = "macos")]
use airk_ipc::test_support::PrivateTempDir as SkillScratch;
#[cfg(not(target_os = "macos"))]
use tempfile::TempDir as SkillScratch;

struct Fixture {
    _dir: SkillScratch,
    home: PathBuf,
    state: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = SkillScratch::new().unwrap();
        let home = dir.path().join("profile");
        let state = dir.path().join("state");
        for path in [&home, &state] {
            #[cfg(windows)]
            airk_ipc::endpoint::create_root(path).unwrap();
            #[cfg(unix)]
            {
                let root = airk_process::directory::OpenedDirectory::open(dir.path()).unwrap();
                airk_ipc::endpoint::create_root_at(&root, path.file_name().unwrap()).unwrap();
            }
        }
        Self {
            _dir: dir,
            home,
            state,
        }
    }
    fn home(&self) -> PathBuf {
        self.home.join(".agents/skills")
    }
    fn change(&self, activity: &catalog::Activity, action: SkillAction) -> SkillChange {
        let row = lifecycle::inspect(&self.state, &self.home(), activity).unwrap();
        SkillChange {
            agent: AgentCli::Codex,
            skill: row.skill,
            action,
            expected_revision: row.revision,
        }
    }
    fn apply(&self, activity: &catalog::Activity, action: SkillAction) {
        lifecycle::apply(
            &self.state,
            &self.home(),
            activity,
            &self.change(activity, action),
        )
        .unwrap();
    }
}

fn search() -> catalog::Activity {
    catalog::catalog()
        .1
        .into_iter()
        .find(|a| a.id == "airk-workbench-search")
        .unwrap()
}

#[test]
fn profile_skills_install_update_remove_and_restore_exact_bytes() {
    let fixture = Fixture::new();
    let mut activity = search();
    let stub = fixture.home().join(&activity.id).join("SKILL.md");
    let first = fixture.change(&activity, SkillAction::Install);
    lifecycle::apply(&fixture.state, &fixture.home(), &activity, &first).unwrap();
    assert!(lifecycle::apply(&fixture.state, &fixture.home(), &activity, &first).is_err());
    let original = fs::read(&stub).unwrap();
    assert!(String::from_utf8_lossy(&original).contains("airk help workbench-search"));
    activity.topic = "workbench-evidence".into();
    assert_eq!(
        lifecycle::inspect(&fixture.state, &fixture.home(), &activity)
            .unwrap()
            .status,
        SkillStatus::Outdated
    );
    fixture.apply(&activity, SkillAction::Update);
    assert_ne!(fs::read(&stub).unwrap(), original);
    fixture.apply(&activity, SkillAction::Restore);
    assert_eq!(fs::read(&stub).unwrap(), original);
    fixture.apply(&activity, SkillAction::Remove);
    assert!(!stub.exists());
    fixture.apply(&activity, SkillAction::Restore);
    assert_eq!(fs::read(&stub).unwrap(), original);
}

#[test]
fn profile_skills_do_not_adopt_matching_unmanaged_stubs_or_customized_files() {
    let fixture = Fixture::new();
    let activity = search();
    let target = fixture.home().join(&activity.id);
    let old = fixture.change(&activity, SkillAction::Install);
    fs::create_dir_all(&target).unwrap();
    fs::write(target.join("SKILL.md"), activity.stub()).unwrap();
    assert_eq!(
        lifecycle::inspect(&fixture.state, &fixture.home(), &activity)
            .unwrap()
            .status,
        SkillStatus::Unmanaged
    );
    assert!(lifecycle::apply(&fixture.state, &fixture.home(), &activity, &old).is_err());
    assert_eq!(
        fs::read_to_string(target.join("SKILL.md")).unwrap(),
        activity.stub()
    );
    let fixture = Fixture::new();
    let target = fixture.home().join(&activity.id);
    fixture.apply(&activity, SkillAction::Install);
    let remove = fixture.change(&activity, SkillAction::Remove);
    fs::write(target.join("notes.txt"), "user note").unwrap();
    assert!(lifecycle::apply(&fixture.state, &fixture.home(), &activity, &remove).is_err());
    assert!(target.join("SKILL.md").exists());
    fs::remove_file(target.join("notes.txt")).unwrap();
    fs::write(target.join("SKILL.md"), "user edits").unwrap();
    assert_eq!(
        lifecycle::inspect(&fixture.state, &fixture.home(), &activity)
            .unwrap()
            .status,
        SkillStatus::LocallyModified
    );
    assert!(lifecycle::apply(&fixture.state, &fixture.home(), &activity, &remove).is_err());
    assert_eq!(
        fs::read_to_string(target.join("SKILL.md")).unwrap(),
        "user edits"
    );
}

#[test]
fn profile_skills_refuse_a_linked_stub_and_preserve_the_other_name() {
    let fixture = Fixture::new();
    let activity = search();
    fixture.apply(&activity, SkillAction::Install);
    let file = fixture.home().join(&activity.id).join("SKILL.md");
    let alias = fixture.home.join("user-file.md");
    let remove = fixture.change(&activity, SkillAction::Remove);
    fs::hard_link(&file, &alias).unwrap();
    assert!(lifecycle::apply(&fixture.state, &fixture.home(), &activity, &remove).is_err());
    assert_eq!(fs::read_to_string(alias).unwrap(), activity.stub());
}

#[test]
fn profile_skills_roster_and_shared_readers_match_independent_release_expectations() {
    let (base, rows) = catalog::catalog();
    assert!(base.contains("read_document"));
    for guide in ["context", "brief", "briefs"] {
        let stub = rows
            .iter()
            .find(|row| row.id == format!("airk-workbench-{guide}"))
            .unwrap()
            .stub();
        assert!(
            stub.contains("read_document"),
            "document guidance missing from {guide}"
        );
    }
    let mut ids: Vec<_> = rows
        .iter()
        .map(|r| r.id.trim_start_matches("airk-workbench-"))
        .collect();
    ids.sort_unstable();
    let mut expected = vec![
        "help-chat",
        "search",
        "context",
        "conflict-investigation",
        "brief",
        "packet-preview",
        "conversation",
        "client-and-permission",
        "run-activity",
        "read-record",
        "local-records",
        "impact",
        "workbench-help",
        "architect",
        "developer",
        "qa",
        "writer",
        "code",
        "documents",
        "evidence",
        "curate-history",
        "child-control",
        "briefs",
        "decisions",
        "notes",
        "change-report",
        "transfer-records",
        "workspaces",
        "manage-indexes",
        "manage-agents",
        "manage-service",
        "jobs-logs-usage",
        "conversation-settings",
        "local-scoring",
        "connect-editor",
    ];
    expected.sort_unstable();
    assert_eq!(ids, expected);
    let help = rows
        .iter()
        .find(|row| row.id == "airk-workbench-workbench-help")
        .unwrap();
    assert_eq!(help.name, "Help");
    assert_eq!(help.topic, "workbench-open-help");
    let f = Fixture::new();
    let profiles = Profiles {
        home: f.home.clone(),
        claude_config: None,
        copilot_home: None,
    };
    assert_eq!(
        readers(&profiles, AgentCli::Codex, &f.home()),
        [
            AgentCli::Codex,
            AgentCli::Copilot,
            AgentCli::Grok,
            AgentCli::Gemini
        ]
    );
}

#[test]
fn profile_skills_crash_before_initial_publication_can_be_reviewed_and_retried() {
    let f = Fixture::new();
    let activity = search();
    let install = f.change(&activity, SkillAction::Install);
    let error = failure(
        lifecycle::apply_with(&f.state, &f.home(), &activity, &install, || {
            anyhow::bail!("interrupted after durable intent")
        })
        .unwrap_err(),
    );
    assert_eq!(error.code, "workbench_skill_publication_unconfirmed");
    assert!(error.uncertain && error.detail.contains("interrupted after durable intent"));
    assert!(
        error
            .recovery_locations
            .contains(&f.home().join(&activity.id).display().to_string())
    );
    assert_eq!(
        error_line(error.clone()).native,
        Some(serde_json::json!(error))
    );
    assert!(!f.home().join(&activity.id).exists());
    let next = f.change(&activity, SkillAction::Install);
    assert_ne!(next.expected_revision, install.expected_revision);
    lifecycle::apply(&f.state, &f.home(), &activity, &next).unwrap();
    assert_eq!(
        fs::read_to_string(f.home().join(&activity.id).join("SKILL.md")).unwrap(),
        activity.stub()
    );
}

#[test]
fn profile_skills_retains_concurrent_editor_bytes_and_refuses_further_actions() {
    let f = Fixture::new();
    let mut activity = search();
    f.apply(&activity, SkillAction::Install);
    activity.topic = "workbench-context".into();
    let stub = f.home().join(&activity.id).join("SKILL.md");
    let update = f.change(&activity, SkillAction::Update);
    let problem = failure(
        lifecycle::apply_with(&f.state, &f.home(), &activity, &update, || {
            fs::write(&stub, "concurrent user bytes")?;
            Ok(())
        })
        .unwrap_err(),
    );
    assert_eq!(problem.code, "workbench_skill_publication_unconfirmed");
    assert!(problem.uncertain && problem.detail.contains("Concurrent edit preserved"));
    assert!(
        problem
            .recovery_locations
            .iter()
            .any(|p| p.contains(".airk-stage-"))
    );
    assert_eq!(
        error_line(problem.clone()).native,
        Some(serde_json::json!(problem))
    );
    let row = lifecycle::inspect(&f.state, &f.home(), &activity).unwrap();
    assert_eq!(row.status, SkillStatus::LocallyModified);
    assert!(row.actions.is_empty());
    let journal = journal::Journal::open(&f.state, stub.parent().unwrap(), false).unwrap();
    let record = journal.records.last().unwrap();
    let held = f
        .home()
        .join(format!(".airk-stage-{}", record.transaction))
        .join("candidate");
    assert_eq!(fs::read_to_string(held).unwrap(), activity.stub());
    assert_eq!(fs::read_to_string(stub).unwrap(), "concurrent user bytes");
}

#[test]
fn profile_skills_shared_home_uses_one_lock_and_refuses_stale_writes_without_creating_state() {
    let f = Fixture::new();
    let activity = search();
    let mut install = f.change(&activity, SkillAction::Install);
    let revision = std::mem::take(&mut install.expected_revision);
    assert!(lifecycle::apply(&f.state, &f.home(), &activity, &install).is_err());
    assert!(!f.state.join("agent-skill-receipts-v1").exists());
    install.expected_revision = revision;
    let held = journal::Journal::open(&f.state, &f.home().join(&activity.id), true).unwrap();
    assert!(lifecycle::apply(&f.state, &f.home(), &activity, &install).is_err());
    drop(held);
    lifecycle::apply(&f.state, &f.home(), &activity, &install).unwrap();
    let mut second = install;
    second.agent = AgentCli::Gemini;
    assert!(lifecycle::apply(&f.state, &f.home(), &activity, &second).is_err());
}

#[test]
fn profile_skills_cli_arguments_use_the_reviewed_personal_home() {
    use clap::Parser;

    #[derive(Parser)]
    struct Skills {
        #[command(flatten)]
        command: Command,
    }

    let fixture = Fixture::new();
    let profiles = Profiles::isolated(fixture.home.clone());
    let run = |args: &[&str]| {
        Skills::try_parse_from(args).unwrap().command.run_in(
            &profiles,
            &fixture.state,
            crate::workbench::skill_executable,
        )
    };
    let list = run(&["skills", "list", "--agent", "gemini"]).unwrap();
    let expected = inventory(
        &profiles,
        &fixture.state,
        AgentCli::Gemini,
        crate::workbench::skill_executable,
    )
    .unwrap();
    assert_eq!(list, serde_json::to_value([&expected]).unwrap());
    let row = expected
        .skills
        .iter()
        .find(|row| row.skill == search().id)
        .unwrap();
    let change = |action: &str, revision: &str| {
        run(&[
            "skills",
            action,
            "--agent",
            "gemini",
            "--skill",
            &row.skill,
            "--expected-revision",
            revision,
        ])
    };
    let installed = change("install", &row.revision).unwrap();
    let stub = fixture
        .home
        .join(".gemini/skills")
        .join(&row.skill)
        .join("SKILL.md");
    let original = fs::read(&stub).unwrap();
    assert!(String::from_utf8_lossy(&original).contains("airk help workbench-search"));
    assert!(change("remove", &row.revision).is_err());
    let revision = |result: &serde_json::Value| {
        result["skills"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["skill"] == row.skill)
            .unwrap()["revision"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let removed = change("remove", &revision(&installed)).unwrap();
    assert!(!stub.exists());
    change("restore", &revision(&removed)).unwrap();
    assert_eq!(fs::read(stub).unwrap(), original);
}

// SPDX-License-Identifier: Apache-2.0
use super::*;

fn fake_python() -> PathBuf {
    std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
        .filter(|path| path.is_absolute())
        .find_map(|path| {
            path.join("python.exe")
                .canonicalize()
                .ok()
                .filter(|exe| exe.is_file())
        })
        .expect("the Windows Workbench probe fixture requires Python")
}

fn fake_script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/dev/workbench-probes/fake_client.py")
        .canonicalize()
        .unwrap()
}

pub(super) fn prepare_codex(root: &Path, scenario: &str) -> Prepared {
    let script = fake_script();
    let mut prepared = prepare(root, scenario);
    prepared.launch.environment.remove(FIXTURE_ROLE);
    prepared
        .launch
        .environment
        .insert("PYTHONIOENCODING".into(), "utf-8".into());
    prepared.launch.executable = fake_python();
    prepared.launch.codex = true;
    prepared.launch.fixture_args = Some(vec![
        "-B".into(),
        script.to_str().unwrap().into(),
        "--codex-fixture".into(),
        scenario.into(),
    ]);
    prepared.adapter_version = crate::workbench::codex::ADAPTER_VERSION.into();
    prepared
}

fn start(mode: &str) -> Value {
    let mut frame = start_body(2);
    frame["send"]["adapter_id"] = json!("codex");
    frame["send"]["edit_mode"] = json!(mode);
    if mode == "read_only" {
        frame["send"]["turn_kind"] = json!("read_only");
    }
    frame
}

fn wait_settled(host: &mut Host<'_>) {
    wait_for_event(host, |host| !turn(host, 2).active());
}

#[test]
fn workbench_codex_launch_leaves_profile_and_credential_selection_to_the_cli() {
    let args = crate::workbench::codex::arguments();
    assert!(args.ends_with(&["app-server".into(), "--listen".into(), "stdio://".into()]));
    assert!(
        args.iter()
            .all(|arg| !arg.contains("sqlite_home") && !arg.contains("credentials_store"))
    );
    let environment = claude::client_environment("codex").unwrap();
    for key in ["SystemDrive", "ProgramData", "ALLUSERSPROFILE"] {
        let parent = std::env::var(key).expect("Windows system folder environment");
        let child = environment
            .iter()
            .find_map(|(name, value)| name.eq_ignore_ascii_case(key).then_some(value.as_str()));
        assert_eq!(child, Some(parent.as_str()), "{key}");
    }
    assert_eq!(
        environment.get("CODEX_HOME").map(String::as_str),
        std::env::var("CODEX_HOME").ok().as_deref()
    );
    assert!(claude::checked_profile(Path::new("relative-profile")).is_err());
    let profile = airk_ipc::test_support::PrivateTempDir::new().unwrap();
    assert!(claude::checked_profile(profile.path()).is_ok());
    assert!(environment.keys().all(|key| !matches!(
        key.to_ascii_uppercase().as_str(),
        "CLAUDE_CONFIG_DIR"
            | "COPILOT_HOME"
            | "CODEX_SQLITE_HOME"
            | "CODEX_ACCESS_TOKEN"
            | "ANTHROPIC_API_KEY"
            | "OPENAI_BASE_URL"
    )));
}

#[test]
fn workbench_codex_streams_the_frozen_packet_and_relays_one_current_choice() {
    let expected = snapshot("fixture prompt", FIXTURE_ROUTE).2;
    for scenario in [
        "full-access",
        "automatic",
        "read-only",
        "approve",
        "deny",
        "outside",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("workspace");
        std::fs::create_dir(&root).unwrap();
        let admission = |_: TurnKey| Ok(prepare_codex(&root, scenario));
        let mut host = Host::new(OwnerKind::VscodePanel, &admission).unwrap();
        hello(&mut host, "vscode_panel");
        let mode = match scenario {
            "full-access" => {
                assert_eq!(
                    request(&mut host, 8, start("full_access")).unwrap()["code"],
                    super::super::super::permissions::ACK_REQUIRED
                );
                assert!(host.turns.is_empty());
                host.permission_reader = |host, query| {
                    let review = fixture_permission(host, query)?;
                    let mut policy = review.policy;
                    policy.full_access_acknowledged = true;
                    Ok(policy.review(query.draft, &[PermissionLevel::FullAccess]))
                };
                "full_access"
            }
            "automatic" => "automatic",
            "read-only" => "read_only",
            _ => "ask_before_editing",
        };
        assert_eq!(
            request(&mut host, 9, start(mode)).unwrap()["status"],
            "turn"
        );
        if mode == "ask_before_editing" {
            wait_for_event(&mut host, |host| turn(host, 2).approval.is_some());
            let active = turn(&host, 2);
            let permission = active.approval.as_ref().unwrap();
            assert_eq!(permission.can_allow, scenario != "outside");
            let permission = permission.id;
            let decide = |choice| {
                json!({"decide_permission":{
                    "conversation_id":identity(1), "click_id":identity(2), "permission_id":permission,
                    "choice_id":choice,
                }})
            };
            if scenario == "outside" {
                assert_eq!(
                    request(&mut host, 10, decide("allow")).unwrap()["code"],
                    "workbench_permission_choice_refused"
                );
            }
            assert!(
                request(
                    &mut host,
                    11,
                    decide(if scenario == "approve" {
                        "allow"
                    } else {
                        "deny"
                    })
                )
                .is_none()
            );
            assert_eq!(
                request(&mut host, 12, decide("deny")).unwrap()["code"],
                "workbench_permission_stale"
            );
        }
        wait_settled(&mut host);
        let active = turn(&host, 2);
        assert!(
            matches!(active.snapshot.terminal_kind, Some(Terminal::Completed)),
            "scenario {scenario}"
        );
        assert!(active.snapshot.stop_status == StopStatus::Stopped);
        assert_eq!(
            active.snapshot.vendor_session_id.as_deref(),
            Some("fixture-codex-thread")
        );
        assert_eq!(
            active.snapshot.vendor_turn_id.as_deref(),
            Some("fixture-codex-turn")
        );
        let outputs: Vec<_> = active
            .events
            .iter()
            .filter(|(_, event)| event["kind"] == "output")
            .map(|(_, event)| event["text"].as_str().unwrap())
            .collect();
        assert_eq!(
            outputs,
            [std::str::from_utf8(expected.attachment_bytes()).unwrap()]
        );
    }
}

#[test]
fn workbench_codex_relays_one_approval_only_while_every_file_is_verified() {
    for scenario in [
        "multi-approve",
        "multi-outside",
        "multi-missing",
        "multi-disappeared",
        "multi-create",
        "multi-create-outside",
        "multi-created-before-answer",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("edit");
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        let first = "scripts/docs_linkcheck.py";
        let second = "scripts/test_docs_linkcheck.py";
        std::fs::write(root.join(first), "before").unwrap();
        match scenario {
            "multi-outside" => {
                std::fs::write(temp.path().join("test_docs_linkcheck.py"), "outside").unwrap()
            }
            "multi-create-outside" => std::fs::create_dir(temp.path().join("outside")).unwrap(),
            "multi-missing" | "multi-create" | "multi-created-before-answer" => {}
            _ => std::fs::write(root.join(second), "before").unwrap(),
        }
        let admission = |_: TurnKey| Ok(prepare_codex(&root, scenario));
        let mut host = Host::new(OwnerKind::VscodePanel, &admission).unwrap();
        hello(&mut host, "vscode_panel");
        assert_eq!(
            request(&mut host, 9, start("ask_before_editing")).unwrap()["status"],
            "turn"
        );
        wait_for_event(&mut host, |host| turn(host, 2).approval.is_some());
        let active = turn(&host, 2);
        let permission = active.approval.as_ref().unwrap().id;
        let event = &active
            .events
            .iter()
            .find(|(_, event)| event["kind"] == "permission_request")
            .unwrap()
            .1;
        let (path, refusal) = match scenario {
            "multi-outside" => (
                "../test_docs_linkcheck.py",
                json!("../test_docs_linkcheck.py is outside the working folder."),
            ),
            "multi-missing" => (second, json!("scripts/test_docs_linkcheck.py is missing.")),
            "multi-create-outside" => (
                "../outside/new/test_docs_linkcheck.py",
                json!("../outside/new/test_docs_linkcheck.py is outside the working folder."),
            ),
            "multi-create" | "multi-created-before-answer" => {
                ("scripts/new/test_docs_linkcheck.py", Value::Null)
            }
            _ => (second, Value::Null),
        };
        assert_eq!(event["review"]["files"]["paths"], json!([first, path]));
        assert_eq!(event["review"]["files"]["refusal"], refusal, "{scenario}");
        assert_eq!(
            event["options"].as_array().unwrap().len(),
            if refusal.is_null() { 2 } else { 1 }
        );
        assert_eq!(event["options"][0]["choice_id"], "deny");
        if scenario == "multi-disappeared" {
            std::fs::remove_file(root.join(second)).unwrap();
        }
        if scenario == "multi-created-before-answer" {
            std::fs::create_dir(root.join("scripts/new")).unwrap();
            std::fs::write(root.join(path), "appeared while waiting").unwrap();
        }
        let decide = |choice| {
            json!({"decide_permission":{
                "conversation_id":identity(1), "click_id":identity(2), "permission_id":permission,
                "choice_id":choice,
            }})
        };
        let allowed = matches!(scenario, "multi-approve" | "multi-create");
        if !allowed {
            assert_eq!(
                request(&mut host, 10, decide("allow")).unwrap()["code"],
                "workbench_permission_choice_refused",
                "{scenario}",
            );
        }
        assert!(
            request(
                &mut host,
                11,
                decide(if allowed { "allow" } else { "deny" })
            )
            .is_none()
        );
        wait_settled(&mut host);
        assert!(
            matches!(
                turn(&host, 2).snapshot.terminal_kind,
                Some(Terminal::Completed)
            ),
            "{scenario}"
        );
    }
}

#[test]
fn workbench_codex_vendor_clear_records_expiry_without_a_human_answer() {
    let root = tempfile::tempdir().unwrap();
    let admission = |_: TurnKey| Ok(prepare_codex(root.path(), "vendor-clear"));
    let mut host = Host::new(OwnerKind::VscodePanel, &admission).unwrap();
    hello(&mut host, "vscode_panel");
    assert_eq!(
        request(&mut host, 9, start("ask_before_editing")).unwrap()["status"],
        "turn"
    );
    wait_settled(&mut host);
    let active = turn(&host, 2);
    let prompt = active
        .events
        .iter()
        .find(|(_, event)| event["kind"] == "permission_request")
        .unwrap();
    let resolution = active
        .events
        .iter()
        .find(|(_, event)| event["kind"] == "permission_resolved")
        .unwrap();
    assert_eq!(prompt.1["permission_id"], resolution.1["permission_id"]);
    assert!(resolution.1.get("choice_id").is_none());
    let row = recording::permission_decision(&resolution.1).unwrap();
    assert_eq!(
        serde_json::to_value(row.decision).unwrap(),
        json!({
            "stage":"resolved","answer":null,"outcome":"expired",
        })
    );
    let mut invalid = resolution.1.clone();
    invalid["resolution"] = json!("answered");
    assert!(recording::permission_decision(&invalid).is_none());
    invalid["resolution"] = json!("expired");
    invalid["choice_id"] = json!("allow");
    assert!(recording::permission_decision(&invalid).is_none());
}

#[test]
fn workbench_codex_interrupts_before_draining_its_exact_job() {
    let root = tempfile::tempdir().unwrap();
    let admission = |_: TurnKey| Ok(prepare_codex(root.path(), "stop"));
    let mut host = Host::new(OwnerKind::VscodePanel, &admission).unwrap();
    hello(&mut host, "vscode_panel");
    assert_eq!(
        request(&mut host, 9, start("automatic")).unwrap()["status"],
        "turn"
    );
    let announced = |host: &Host<'_>| {
        turn(host, 2).events.iter().find_map(|(_, event)| {
            event["text"]
                .as_str()?
                .strip_prefix("fixture pids ")
                .map(|pids| serde_json::from_str::<[u32; 3]>(pids).unwrap())
        })
    };
    wait_for_event(&mut host, |host| announced(host).is_some());
    let announced: BTreeSet<_> = announced(&host).unwrap().into_iter().collect();
    assert_eq!(announced.len(), 3);
    let members = native_members(&host, 2);
    assert!(
        announced.is_subset(&members),
        "announced={announced:?} members={members:?}"
    );
    let job = turn(&host, 2)
        .link
        .as_ref()
        .unwrap()
        .job_observer()
        .upgrade()
        .unwrap();
    assert_eq!(
        request(&mut host, 10, stop_body(2)).unwrap()["turn"]["stop_status"],
        "stopping"
    );
    wait_settled(&mut host);
    let active = turn(&host, 2);
    assert!(matches!(
        active.snapshot.terminal_kind,
        Some(Terminal::Cancelled)
    ));
    assert!(active.snapshot.stop_status == StopStatus::Stopped);
    assert!(job.member_pids().unwrap().is_empty());
}

#[test]
fn workbench_codex_startup_refuses_stuck_import_and_missing_login_before_the_fence() {
    for (scenario, code) in [
        ("import-timeout", crate::workbench::codex::IMPORT_TIMEOUT),
        ("import-retained", crate::workbench::codex::IMPORT_TIMEOUT),
        ("signed-out", crate::workbench::auth::NOT_SIGNED_IN),
        ("wrong-sandbox", "workbench_codex_startup_unavailable"),
    ] {
        let root = tempfile::tempdir().unwrap();
        let admission = |_: TurnKey| Ok(prepare_codex(root.path(), scenario));
        let mut host = Host::new(OwnerKind::VscodePanel, &admission).unwrap();
        hello(&mut host, "vscode_panel");
        assert_eq!(
            request(&mut host, 9, start("ask_before_editing")).unwrap()["status"],
            "turn"
        );
        let cursor = turn(&host, 2).cursor();
        if scenario == "import-retained" {
            wait_for_event(&mut host, |host| {
                turn(host, 2).link.as_ref().is_some_and(Link::import_wait)
            });
            host.turns
                .get_mut(&(identity(1), identity(2)))
                .unwrap()
                .ack_deadline = Instant::now();
        }
        wait_settled(&mut host);
        let active = turn(&host, 2);
        assert!(!active.fenced);
        assert!(active.snapshot.vendor_turn_id.is_none());
        if scenario == "wrong-sandbox" {
            assert!(matches!(
                active.snapshot.terminal_kind,
                Some(Terminal::Failed)
            ));
            continue;
        }
        assert_eq!(active.startup_refusal, Some(code));
        assert!(matches!(
            active.snapshot.terminal_kind,
            Some(Terminal::Refused)
        ));
        assert_eq!(
            request(
                &mut host,
                10,
                json!({"read":{
                    "conversation_id":identity(1),"click_id":identity(2),"cursor":null
                }})
            )
            .unwrap()["turn"]["agent_failure"]["code"],
            code
        );
        let replay = turn(&host, 2).read(Some(cursor)).unwrap();
        assert!(replay["events"].as_array().unwrap().iter().any(|event| {
            event["kind"] == "output"
                && event["text"]
                    .as_str()
                    .unwrap()
                    .starts_with(crate::workbench::owner_refusal_message(code))
        }));
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Fake-vendor journeys through a real nested job and per-turn stdio MCP peer.
use super::*;
use std::{io::Write, os::windows::process::CommandExt};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

const PREFIX: &str = "workbench::host::tests::children_route";
const MODE: &str = "AIRK_CHILD_FIXTURE_MODE";
const CHILD_PROMPT: &str = "child fixture prompt";

fn fixture_args(name: &str) -> Vec<String> {
    vec![
        "--ignored".into(),
        "--exact".into(),
        format!("{PREFIX}::{name}"),
        "--nocapture".into(),
    ]
}

fn child_launch(binding: &WorkbenchAdmissionBinding) -> Result<Launch, Refusal> {
    let mut launch = prepare(Path::new(&binding.working_directory), "unused").launch;
    launch.fixture_args = Some(fixture_args("child_vendor"));
    if binding.adapter_id == "copilot" {
        launch.acp = Some(acp::Client::Copilot);
        launch.environment.insert(MODE.into(), "copilot".into());
    }
    Ok(launch)
}

fn admit_fixture(host: &mut Host<'_>, root: &Path, mode: &str) {
    let mut parent = prepare(root, "unused");
    parent.launch.fixture_args = Some(fixture_args("coordinator_vendor"));
    parent.launch.environment.insert(MODE.into(), mode.into());
    parent.launch.content = claude::turn_content(&parent.confirmed);
    let supervisor =
        children::Supervisor::bind(&parent, child_launch, host.permission_context()).unwrap();
    let mut wire = start_body(2);
    wire["send"]["allow_subagents"] = json!(true);
    if mode == "copilot" {
        wire["send"]["adapter_id"] = json!("copilot");
        parent.launch.acp = Some(acp::Client::Copilot);
    }
    let Request::Send(input) = serde_json::from_value(wire).unwrap() else {
        panic!("expected Send")
    };
    let mut state = Turn::admit(host.owner_id, *input, parent, Instant::now()).unwrap();
    state.snapshot.receipt.child_limit = 1;
    state.children = Some(Box::new(supervisor));
    state.changed();
    host.turns.insert((identity(1), identity(2)), state);
}

fn begin(output: &mut impl Write, input: &mut impl BufRead) {
    let init = fixture_frame(input).unwrap();
    assert_eq!(init["request"]["subtype"], "initialize");
    line(
        output,
        json!({"type":"control_response","response":{
            "subtype":"success","request_id":init["request_id"],
            "response":{"current_permission_mode":"default"}
        }}),
    );
}

fn line(output: &mut impl Write, value: Value) {
    writeln!(output, "{value}").unwrap();
    output.flush().unwrap();
}

fn begin_copilot(output: &mut impl Write, input: &mut impl BufRead, session: &str) -> Value {
    let init = fixture_frame(input).unwrap();
    assert_eq!(init["method"], "initialize");
    line(
        output,
        json!({"jsonrpc":"2.0","id":init["id"],"result":{"protocolVersion":1}}),
    );
    let new = fixture_frame(input).unwrap();
    assert_eq!(new["method"], "session/new");
    line(
        output,
        json!({"jsonrpc":"2.0","id":new["id"],"result":{
            "sessionId":session,
            "modes":{"currentModeId":"https://agentclientprotocol.com/protocol/session-modes#agent"},
            "models":{"currentModelId":"mai-code-2"},
            "configOptions":[{"id":"allow_all","currentValue":"off"}]
        }}),
    );
    let prompt = fixture_frame(input).unwrap();
    assert_eq!(prompt["method"], "session/prompt");
    prompt
}

fn copilot_answer(output: &mut impl Write, prompt: &Value, session: &str, text: &str) {
    line(
        output,
        json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":session,
            "update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}
        }}),
    );
    line(
        output,
        json!({"jsonrpc":"2.0","id":prompt["id"],"result":{"stopReason":"end_turn"}}),
    );
}

fn ack(output: &mut impl Write, prompt: &Value, session: &str) {
    line(
        output,
        json!({"type":"user","isReplay":true,"uuid":prompt["uuid"],"session_id":session}),
    );
}

fn output_text(output: &mut impl Write, text: &str, session: &str) {
    line(
        output,
        json!({"type":"stream_event","session_id":session,
            "event":{"type":"content_block_delta","delta":{"type":"text_delta","text":text}}
        }),
    );
}

fn complete(output: &mut impl Write, session: &str) {
    line(
        output,
        json!({"type":"result","is_error":false,"session_id":session}),
    );
}

#[test]
#[ignore = "spawned in the child leaf by the Workbench fixture"]
fn child_vendor() {
    assert!(std::env::var_os(crate::workbench::children::pipe::LOCATOR).is_none());
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stderr().lock();
    let session = "child-session";
    if std::env::var(MODE).as_deref() == Ok("copilot") {
        let prompt = begin_copilot(&mut output, &mut input, session);
        assert_eq!(prompt["params"]["prompt"][0]["text"], CHILD_PROMPT);
        copilot_answer(
            &mut output,
            &prompt,
            session,
            "child completed its Copilot fixture",
        );
        let _ = fixture_frame(&mut input);
        return;
    }
    begin(&mut output, &mut input);
    let prompt = fixture_frame(&mut input).unwrap();
    assert_eq!(prompt["message"]["content"][0]["text"], CHILD_PROMPT);
    ack(&mut output, &prompt, session);
    line(
        &mut output,
        json!({
            "type":"control_request","request_id":"child-permission","session_id":session,
            "request":{"subtype":"can_use_tool","tool_name":"Write",
                "input":{"file_path":std::env::current_dir().unwrap().join("child-fixture.txt"),"content":"private"}}
        }),
    );
    let answer = fixture_frame(&mut input).unwrap();
    assert_eq!(answer["response"]["request_id"], "child-permission");
    assert_eq!(answer["response"]["response"]["behavior"], "deny");
    output_text(&mut output, "child denial observed", session);
    complete(&mut output, session);
    line(
        &mut output,
        json!({
            "type":"control_request","request_id":"stale-permission","session_id":session,
            "request":{"subtype":"can_use_tool","tool_name":"Write","input":{}}
        }),
    );
    if let Some(next) = fixture_frame(&mut input) {
        assert_eq!(next["message"]["content"][0]["text"], "follow up");
        ack(&mut output, &next, session);
        output_text(&mut output, "child followup observed", session);
        complete(&mut output, session);
        assert!(fixture_frame(&mut input).is_none());
    }
}

struct Mcp {
    _process: FixtureDescendant,
    stdin: std::process::ChildStdin,
    replies: BufReader<std::process::ChildStderr>,
    next: u32,
}

impl Mcp {
    fn start() -> Self {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .creation_flags(CREATE_NO_WINDOW)
            .args(fixture_args("mcp_sidecar"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let replies = BufReader::new(child.stderr.take().unwrap());
        let mut mcp = Self {
            _process: FixtureDescendant(child),
            stdin,
            replies,
            next: 1,
        };
        let init = mcp.rpc("initialize", json!({"protocolVersion":"2025-06-18"}));
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        mcp
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        line(
            &mut self.stdin,
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
        );
        let reply = fixture_frame(&mut self.replies).expect("MCP response");
        assert_eq!(reply["id"], id);
        reply
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.rpc("tools/call", json!({"name":name,"arguments":arguments}));
        serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

fn cli(input: &mut dyn Read, output: &mut dyn Write, args: &[&str]) -> u8 {
    let mut errors = std::io::sink();
    let mut io = crate::cli::Io {
        read_attempt: None,
        stdin: input,
        stdout: output,
        stderr: &mut errors,
        full_responses: false,
        window: None,
    };
    let argv = ["airk", "workbench"]
        .into_iter()
        .chain(args.iter().copied())
        .map(std::ffi::OsString::from)
        .collect();
    crate::install::with_fixture_discovery(
        || crate::install::Discovery::NotFound,
        || crate::cli::run(argv, &mut io),
    )
}

#[test]
#[ignore = "launched by the fake coordinator inside its exclusive leaf"]
fn mcp_sidecar() {
    let code = thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(|| {
            cli(
                &mut std::io::stdin(),
                &mut std::io::stderr(),
                &["child-mcp"],
            )
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(code, 0);
}

#[test]
#[ignore = "spawned as a fake vendor in the exclusive coordinator leaf"]
fn coordinator_vendor() {
    let mode = std::env::var(MODE).unwrap();
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stderr().lock();
    let session = "coordinator-session";
    if mode == "copilot" {
        let prompt = begin_copilot(&mut output, &mut input, session);
        let mut mcp = Mcp::start();
        let child = mcp.tool(
            "start",
            json!({
                "adapter_id":"copilot", "child_request_id":identity(28), "prompt":CHILD_PROMPT
            }),
        );
        assert_eq!(child["status"], "child");
        let id = &child["child"]["child_id"];
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            let observation = mcp.tool(
                "wait",
                json!({"child_id":id,"cursor":null,"deadline_ms":200}),
            );
            if observation["child"]["phase"] == "terminal" {
                assert_eq!(observation["child"]["terminal_kind"], "completed");
                break;
            }
            assert!(
                Instant::now() < until,
                "Copilot fixture child did not complete"
            );
        }
        copilot_answer(
            &mut output,
            &prompt,
            session,
            "Copilot child start verified",
        );
        let _ = fixture_frame(&mut input);
        return;
    }
    begin(&mut output, &mut input);
    let prompt = fixture_frame(&mut input).unwrap();
    if mode != "finish-first" {
        ack(&mut output, &prompt, session);
        output_text(&mut output, "coordinator opened", session);
    }
    let mut mcp = Mcp::start();
    let tool_list = mcp.rpc("tools/list", json!({}));
    let names = tool_list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(names, ["start", "send", "read", "wait", "stop", "list"]);
    assert_eq!(mcp.tool("list", json!({}))["children"], json!([]));
    let direct = thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(|| {
            let mut response = Vec::new();
            let status = cli(&mut std::io::empty(), &mut response, &["agent", "list"]);
            assert_eq!(status, 0);
            serde_json::from_slice::<Value>(&response).unwrap()
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        direct["outcome"],
        json!({"status":"children","children":[]})
    );
    let start =
        json!({"adapter_id":"claude","child_request_id":identity(21),"prompt":CHILD_PROMPT});
    assert_eq!(mcp.tool("start", json!({
        "adapter_id":"copilot","child_request_id":identity(20),"prompt":"unconfirmed destination"
    }))["code"], "workbench_route_unavailable");
    let child = mcp.tool("start", start.clone());
    assert_eq!(child["status"], "child");
    let id = child["child"]["child_id"].clone();
    assert_eq!(mcp.tool("start", start.clone())["child"]["child_id"], id);
    let mut changed = start;
    changed["prompt"] = json!("replacement");
    assert_eq!(
        mcp.tool("start", changed)["code"],
        "workbench_child_request_conflict"
    );
    assert_eq!(
        mcp.tool(
            "start",
            json!({
                "adapter_id":"claude","child_request_id":identity(22),"prompt":"extra"
            })
        )["code"],
        "workbench_child_limit_reached"
    );
    assert_eq!(
        mcp.rpc(
            "tools/call",
            json!({"name":"decide_permission","arguments":{}})
        )["error"]["code"],
        -32602
    );
    if mode == "finish-first" {
        complete(&mut output, session);
        let _ = fixture_frame(&mut input);
        return;
    }
    let wait = |mcp: &mut Mcp, phase: &str| {
        let until = Instant::now() + Duration::from_secs(8);
        let mut cursor = Value::Null;
        loop {
            let response = mcp.tool(
                "wait",
                json!({"child_id":id,"cursor":cursor,"deadline_ms":100}),
            );
            assert_eq!(response["status"], "child_read");
            assert!(
                response["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|e| matches!(e["kind"].as_str(), Some("child" | "output")))
            );
            if response["child"]["phase"] == phase {
                break;
            }
            if !response["next_cursor"].is_null() {
                cursor = response["next_cursor"].clone();
            }
            assert!(Instant::now() < until, "child phase {phase} never arrived");
        }
    };
    wait(&mut mcp, "waiting_for_approval");
    output_text(&mut output, "child permission stayed private", session);
    if mode == "leave-active" {
        let _ = fixture_frame(&mut input);
        return;
    }
    wait(&mut mcp, "terminal");
    let alias = json!({"child_id":id,"message_id":id,"message":"cannot alias the initial prompt"});
    assert_eq!(
        mcp.tool("send", alias)["code"],
        "workbench_child_message_conflict"
    );
    let msg = json!({"child_id":id,"message_id":identity(23),"message":"follow up"});
    assert_eq!(mcp.tool("send", msg.clone())["status"], "child");
    assert_eq!(mcp.tool("send", msg)["status"], "child");
    let conflict = json!({"child_id":id,"message_id":identity(23),"message":"do not send twice"});
    assert_eq!(
        mcp.tool("send", conflict)["code"],
        "workbench_child_message_conflict"
    );
    wait(&mut mcp, "terminal");
    let read = mcp.tool("read", json!({"child_id":id}));
    assert_eq!(
        read["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| event["text"] == "child followup observed")
            .count(),
        1
    );
    assert_eq!(mcp.tool("stop", json!({"child_id":id}))["status"], "child");
    assert_eq!(
        mcp.tool("list", json!({}))["children"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    output_text(&mut output, "six child tools complete", session);
    complete(&mut output, session);
    let _ = fixture_frame(&mut input);
}

fn child_permission(host: &Host<'_>) -> Option<Value> {
    turn(host, 2)
        .events
        .iter()
        .find(|(_, event)| event["kind"] == "permission_request" && !event["child_id"].is_null())
        .map(|(_, event)| event.clone())
}

fn deny(host: &mut Host<'_>) {
    let permission = child_permission(host).unwrap();
    assert_eq!(
        permission["target_root"],
        turn(host, 2)
            .snapshot
            .receipt
            .intended_write_folder
            .clone()
            .unwrap()
    );
    assert!(
        request(
            host,
            10,
            json!({"decide_permission":{
                "conversation_id":identity(1),"click_id":identity(2),
                "permission_id":permission["permission_id"],"choice_id":"deny",
            }})
        )
        .is_none()
    );
}

#[test]
fn one_valid_copilot_mcp_call_starts_and_drains_an_acp_stand_in_child() {
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| panic!("fixture provides its own admitted turn");
    let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
    hello(&mut host, "vscode_panel");
    admit_fixture(&mut host, temp.path(), "copilot");
    wait_for_event(&mut host, |host| host.settled());
    assert!(text_seen(&host, 2, "Copilot child start verified"));
    assert!(matches!(
        turn(&host, 2).snapshot.terminal_kind,
        Some(Terminal::Completed)
    ));
}

#[test]
fn child_mcp_relays_six_tools_and_defers_coordinator_completion() {
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| panic!("fixture provides its own admitted turn");
    for mode in ["regular", "finish-first"] {
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        admit_fixture(&mut host, temp.path(), mode);
        wait_for_event(&mut host, |host| {
            child_permission(host).is_some()
                && if mode == "regular" {
                    text_seen(host, 2, "child permission stayed private")
                } else {
                    turn(host, 2)
                        .children
                        .as_ref()
                        .is_some_and(|supervisor| supervisor.completing())
                }
        });
        assert!(turn(&host, 2).link.is_some());
        deny(&mut host);
        wait_for_event(&mut host, |host| host.settled());
        assert!(matches!(
            turn(&host, 2).snapshot.terminal_kind,
            Some(Terminal::Completed)
        ));
        if mode == "regular" {
            assert!(text_seen(&host, 2, "six child tools complete"));
        }
        let offers = turn(&host, 2)
            .events
            .iter()
            .filter(|(_, event)| event["kind"] == "permission_request")
            .count();
        assert_eq!(offers, 1, "an idle child cannot open another permission");
    }
}

#[test]
fn child_mcp_stop_and_owner_loss_drain_twenty_active_trees() {
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| panic!("fixture provides its own admitted turn");
    for trial in 0..20 {
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        admit_fixture(&mut host, temp.path(), "leave-active");
        wait_for_event(&mut host, |host| {
            text_seen(host, 2, "child permission stayed private")
        });
        let permission = child_permission(&host).unwrap();
        if trial % 2 == 0 {
            request(&mut host, 9, stop_body(2)).unwrap();
        } else {
            host.close(Instant::now(), true);
        }
        assert_eq!(
            request(
                &mut host,
                11,
                json!({"decide_permission":{
                    "conversation_id":identity(1),"click_id":identity(2),
                    "permission_id":permission["permission_id"],"choice_id":"allow",
                }})
            )
            .unwrap()["code"],
            "workbench_permission_stale"
        );
        wait_for_event(&mut host, |host| host.settled());
        assert_eq!(
            turn(&host, 2).snapshot.stop_status,
            StopStatus::Stopped,
            "trial {trial}"
        );
    }
}

#[test]
fn child_mcp_shutdown_terminates_coordinator_before_child_drain_is_confirmed() {
    let temp = tempfile::tempdir().unwrap();
    let policy = |_: TurnKey| panic!("fixture provides its own admitted turn");
    for owner_lost in [false, true] {
        let mut host = Host::new(OwnerKind::VscodePanel, &policy).unwrap();
        hello(&mut host, "vscode_panel");
        admit_fixture(&mut host, temp.path(), "leave-active");
        wait_for_event(&mut host, |host| {
            text_seen(host, 2, "child permission stayed private")
        });
        let started = Instant::now();
        if owner_lost {
            host.close(started, true);
        } else {
            request_at(&mut host, 9, stop_body(2), started).unwrap();
        }

        let parent = host.turns.get_mut(&(identity(1), identity(2))).unwrap();
        assert!(!parent.link.as_ref().unwrap().members().is_empty());
        assert!(!parent.children.as_ref().unwrap().drained());
        let deadline = parent.drain_deadline.unwrap();
        // The fixture child is blocked on its permission. Withhold its local
        // drain poll beyond the step deadline, but exercise the real jobs.
        let mut coordinator_polled = false;
        parent.poll_drain(started, |link| {
            coordinator_polled = true;
            link.drain()
        });
        assert!(coordinator_polled, "shutdown skipped coordinator leaf");
        assert_eq!(parent.snapshot.stop_status, StopStatus::Stopping);

        let kernel_deadline = Instant::now() + Duration::from_secs(2);
        loop {
            parent.poll_drain(deadline, Link::drain);
            let children = parent.children.as_ref().unwrap();
            assert!(!children.drained(), "test must hold child confirmation");
            if children.outer_members().is_empty()
                && parent.link.as_ref().unwrap().members().is_empty()
            {
                break;
            }
            assert!(
                Instant::now() < kernel_deadline,
                "coordinator survived termination"
            );
            thread::yield_now();
        }
        assert_eq!(parent.snapshot.stop_status, StopStatus::StopUnconfirmed);
        wait_for_event(&mut host, |host| host.settled());
        assert_eq!(turn(&host, 2).snapshot.stop_status, StopStatus::Stopped);
    }
}

#[test]
fn next_child_rechecks_saved_level_and_full_access_acknowledgement_before_launch() {
    use airk_core::agent_assist::settings::{Store, workbench_permissions::PermissionChange};
    for (mode, change, reason) in [
        (
            EditMode::Automatic,
            PermissionChange::Save {
                level: PermissionLevel::AskBeforeEditing,
            },
            "workbench_edit_mode_unavailable",
        ),
        (
            EditMode::FullAccess,
            PermissionChange::RevokeFullAccess,
            super::super::super::permissions::ACK_REQUIRED,
        ),
        (
            EditMode::FullAccess,
            PermissionChange::Save {
                level: PermissionLevel::AskBeforeEditing,
            },
            "workbench_edit_mode_unavailable",
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        let store = Store::new(root.path().join("fixture.settings"));
        let write = |change| {
            store
                .apply_permission(&PermissionUpdate {
                    agent: AgentCli::Claude,
                    expected_revision: store.document("").revision,
                    change,
                    action_token: None,
                })
                .unwrap()
        };
        write(PermissionChange::AcknowledgeFullAccess);
        let mut host = Host::new(OwnerKind::VscodePanel, &pending_packet_owner).unwrap();
        host.help_root = Some(root.path().into());
        host.permission_reader = isolated_permission;
        let prepared = prepare(root.path(), "unused");
        let mut children = children::Supervisor::bind(
            &prepared,
            |_| panic!("unapproved child reached native launch"),
            host.permission_context(),
        )
        .unwrap();
        let mut wire = start_body(2);
        wire["send"]["allow_subagents"] = json!(true);
        wire["send"]["edit_mode"] = json!(mode);
        let Request::Send(input) = serde_json::from_value(wire).unwrap() else {
            panic!("expected Send")
        };
        let mut parent = Turn::admit(host.owner_id, *input, prepared, Instant::now()).unwrap();
        parent.snapshot.receipt.child_limit = 1;
        write(change);
        let failure = children.start(
            &parent,
            "claude",
            identity(7),
            "fixture child",
            Instant::now(),
        );
        assert!(
            matches!(failure, Err(code) if code == reason),
            "expected {reason}"
        );
        assert!(!children.busy());
    }
}

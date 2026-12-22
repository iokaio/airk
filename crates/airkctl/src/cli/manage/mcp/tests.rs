// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use crate::contract::ExitClass;
use clap::Parser;

#[test]
fn access_lists_every_folder() {
    let native = Library::new();
    let listed = access(&native).unwrap();
    assert_eq!(listed.text, "Payments: off\nDocs: on\n");
    assert_eq!(
        data(Ok(listed)),
        json!({"catalog_revision": 9, "folders": [
            {"index_id": PAYMENTS, "name": "Payments", "availability": null},
            {"index_id": DOCS, "name": "Docs", "availability": {"index_id": DOCS,
                "enabled": true, "revision": 8, "roots": [], "exclusions": []}},
        ]})
    );
    native.indexes.borrow_mut().clear();
    assert_eq!(access(&native).unwrap().text, "No folders.");
}

#[test]
fn a_connection_names_a_client_and_a_scope() {
    let line = |arguments: &[&str]| {
        super::super::super::Cli::try_parse_from(["airk", "mcp"].iter().chain(arguments)).is_ok()
    };
    assert!(line(&["connect", "codex", "--in", "group:Everything"]));
    assert!(line(&[
        "connect",
        "codex",
        "--in",
        "Docs",
        "--project-folder",
        "."
    ]));
    assert!(line(&["config", "codex"]));
    assert!(line(&["disconnect", "codex"]));
    assert!(line(&["access", "list"]));
    assert!(!line(&["connect", "codex"]), "the scope is required");
    assert!(
        !line(&["connect", "--in", "Docs"]),
        "the client is required"
    );
    assert!(!line(&["connect", "nothing", "--in", "Docs"]));
    for client in [
        "codex",
        "claude",
        "vscode",
        "copilot",
        "grok",
        "antigravity",
    ] {
        assert!(line(&["connect", client, "--in", "Docs", "--preview"]));
        assert!(line(&["config", client]));
        assert!(line(&["disconnect", client, "--apply", "mcp_1"]));
    }
    assert!(!line(&[
        "disconnect",
        "codex",
        "--preview",
        "--apply",
        "mcp_1"
    ]));
}

/// The endpoint and the defaults come from the service. Without it, the
/// client files are still reported. Every agent home is a private folder.
#[test]
fn status_without_a_service_still_reports_the_clients() {
    let root = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let (control, project) = (root.path().join("control"), root.path().join("project"));
    std::fs::create_dir_all(&control).unwrap();
    std::fs::create_dir_all(&project).unwrap();
    let shown = manage::list(&manage::Inputs {
        control: &control,
        version: VERSION,
        projects: vec![project],
        user: false,
    })
    .unwrap();
    assert!(
        shown["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["status"].is_null())
    );
    assert!(crate::agents::endpoint(&control, VERSION).is_err());
}

/// The catalog is compiled into the command, so an agent's tools can be read
/// where no service runs.
#[test]
fn the_tools_print_their_reviewed_definitions_without_a_service() {
    let reviewed: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/split/agents/agent_tools.json"
    ))
    .unwrap();
    let listed = data(tools());
    assert_eq!(listed, json!({"tools": reviewed["tools"]}));
    for tool in reviewed["tools"].as_array().unwrap() {
        let shown = data(describe(tool["name"].as_str().unwrap()));
        assert_eq!(&shown, tool);
    }
    let failure = describe("find_code").err().unwrap();
    assert_eq!(failure.error.code, "unknown_tool");
    assert_eq!(
        failure.error.message,
        "AIRK has these tools: project_overview, search, read_source, map_change, related_code, airk_help."
    );
}

#[test]
fn a_call_names_its_tool_and_its_input() {
    let line = |arguments: &[&str]| {
        super::super::super::Cli::try_parse_from(["airk", "mcp"].iter().chain(arguments)).is_ok()
    };
    assert!(line(&["tools", "--json"]));
    assert!(line(&["describe", "search"]));
    assert!(line(&["call", "search", "--input", "-"]));
    assert!(line(&[
        "call",
        "search",
        "--in",
        "group:Payouts",
        "--input",
        "a.json"
    ]));
    assert!(!line(&["call", "search"]), "the input is required");
    assert!(!line(&["call", "--input", "-"]), "the tool is required");
}

/// Read `given` as `--input -`.
fn piped(given: &[u8]) -> Result<Map<String, Value>, CliFailure> {
    let (mut stdout, mut stderr, mut stdin) = (Vec::new(), Vec::new(), given);
    let mut io = super::super::super::Io {
        read_attempt: None,
        stdin: &mut stdin,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window_scope: false,
    };
    let mut cx = Context {
        output: super::super::super::Output::Text,
        native_owner: true,
        io: &mut io,
    };
    arguments(&mut cx, Path::new("-"))
}

#[test]
fn the_input_is_one_bounded_json_object() {
    assert_eq!(
        Value::Object(piped(br#"{"query":"payout","limit":2}"#).unwrap()),
        json!({"query": "payout", "limit": 2})
    );
    for (given, code) in [
        (&b""[..], "tool_input_invalid"),
        (b"[1]", "tool_input_invalid"),
        (b"{} {}", "tool_input_invalid"),
        (&[b' '; 128 * 1024], "tool_input_invalid"),
        (&[b' '; 128 * 1024 + 1], "tool_input_too_large"),
    ] {
        let failure = piped(given).unwrap_err();
        assert_eq!(failure.class, ExitClass::Usage, "{code}");
        assert_eq!(failure.error.code, code);
    }
}

/// The command prints the tool's own reply, and a refusal as the command
/// line's error with the same code, text and details.
#[test]
fn an_answer_is_printed_as_the_agent_gets_it() {
    let result = |body: Value, failed: bool| ControlResponse::ToolResult {
        result: json!({"content": [], "structuredContent": body, "isError": failed}),
    };
    let reply = json!({"status": {}, "result": {"op": "search"}, "continuation": "p_1"});
    assert_eq!(data(answered(&result(reply.clone(), false))), reply);

    let refusal = json!({"error": {"code": "component_ambiguous", "message": "Name one.",
        "retryable": false, "details": {"candidates": ["a", "b"]}}});
    let failure = answered(&result(refusal, true)).err().unwrap();
    assert_eq!(failure.class, ExitClass::Refused);
    assert_eq!(failure.error.code, "component_ambiguous");
    assert_eq!(failure.error.message, "Name one.");
    assert_eq!(
        failure.data.unwrap().into_value(),
        json!({"details": {"candidates": ["a", "b"]}})
    );

    let busy = json!({"error": {"code": "query_busy", "message": "Try again.",
        "retryable": true, "retry_after_ms": 250}});
    let failure = answered(&result(busy, true)).err().unwrap();
    assert!(failure.error.retryable && failure.data.is_none());
    assert_eq!(failure.error.retry_after_ms, Some(250));

    let help = json!({"schema": 1, "error": {"code": "skill_name_unknown"},
        "guidance": "Call airk_help."});
    let failure = answered(&result(help, true)).err().unwrap();
    assert_eq!(failure.error.code, "skill_name_unknown");
    assert_eq!(failure.error.message, "Call airk_help.");
}

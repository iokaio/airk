// SPDX-License-Identifier: Apache-2.0
use super::{
    super::{Io, run_command_line},
    vector_status_heading,
};
use serde_json::Value;
use std::ffi::OsString;

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
#[test]
fn web_helper_retains_transport_failure_without_confusing_it_with_identity() {
    let stopped = anyhow::Error::from(std::io::Error::from(std::io::ErrorKind::ConnectionRefused))
        .context("workbench_helper_health_unavailable");
    assert_eq!(super::web_error_code(&stopped), "service_unavailable");
    let wrong_reply = anyhow::anyhow!("workbench_helper_health_unavailable");
    assert_eq!(
        super::web_error_code(&wrong_reply),
        "workbench_helper_health_unavailable"
    );
}

#[test]
fn vector_index_status_distinguishes_live_build_phases() -> anyhow::Result<()> {
    let binding = "11".repeat(32);
    let job = serde_json::json!({
        "id": "44".repeat(32),
        "project": binding,
        "kind": "vectors",
        "state": "running",
        "fencing_generation": 1,
        "attempts": 1,
        "outcome": null
    });
    let mut response = serde_json::json!({
        "status": "progress",
        "project": binding,
        "observation": {
            "worker": {
                "service": "22".repeat(16),
                "worker": "33".repeat(16),
                "project": binding,
                "fencing_generation": 1
            },
            "current_fencing_generation": 1,
            "job": job,
            "observed_unix_ms": 3723000,
            "progress": {
                "job": "44".repeat(32),
                "grant": "55".repeat(16),
                "sequence": 2,
                "phase": "embedding",
                "paused": false,
                "stalled": false,
                "elapsed_ms": 3000,
                "phase_elapsed_ms": 2000,
                "phase_totals_ms": {},
                "last_advance_age_ms": 1000,
                "unpaused_idle_ms": 1000,
                "captured_files": 0,
                "extracted_files": 0,
                "prepared_changes": 0,
                "committed_changes": 0,
                "publications": 0,
                "verified_objects": 0,
                "indexed_files": null,
                "total_files": null,
                "completed_semantic_units": null,
                "publication": null
            }
        }
    });
    let first = serde_json::from_value(response.clone())?;
    assert_eq!(
        vector_status_heading(&first).as_deref(),
        Some("Building vectors · started 01:02:00 UTC · last activity 01:02:02 UTC")
    );
    response["vector_counts"] = serde_json::json!({
        "vector_selected_files": 32,
        "vector_completed_files": 9
    });
    let during = serde_json::from_value(response.clone())?;
    assert_eq!(
        vector_status_heading(&during).as_deref(),
        Some("Vectors: 9 of 32 files")
    );
    response["vector_counts"] = serde_json::json!({
        "vector_selected_files": 0,
        "vector_completed_files": 0
    });
    let empty = serde_json::from_value(response.clone())?;
    assert_eq!(
        vector_status_heading(&empty).as_deref(),
        Some("Building vectors · started 01:02:00 UTC · last activity 01:02:02 UTC")
    );
    response["observation"]["job"]["state"] = serde_json::json!("succeeded");
    let settled = serde_json::from_value(response)?;
    assert_eq!(vector_status_heading(&settled), None);
    Ok(())
}

#[test]
fn settled_status_summarizes_combined_members_and_retains_progress_failure_fallback() {
    let mut status = serde_json::json!({
        "schema": "airk.combined-read/1",
        "partial": false,
        "truncated": false,
        "ranking": [],
        "members": [
            {"index_id":"idx_11111111111111111111111111111111","outcome":"complete","is_error":false,
             "result":{"semantic_readiness":{"state":"ready"}}},
            {"index_id":"idx_22222222222222222222222222222222","outcome":"complete","is_error":false,
             "result":{"semantic_readiness":{"state":"ready"}}},
        ],
    });
    let summary = |body: &Value, progress_unavailable| {
        super::settled_vector_summary(&serde_json::to_vec(body).unwrap(), progress_unavailable)
    };
    assert_eq!(
        summary(&status, false).as_deref(),
        Some("All 2 selected vector indexes are ready.")
    );
    assert_eq!(summary(&status, true), None, "keep the native status body");

    status["members"][1]["result"]["semantic_readiness"]["state"] = "failed".into();
    assert_eq!(
        summary(&status, false).as_deref(),
        Some("1 of 2 selected vector indexes are ready.")
    );
    status["members"][1]["outcome"] = "failed".into();
    status["members"][1]["is_error"] = true.into();
    assert_eq!(
        summary(&status, false).as_deref(),
        Some("Vector status is incomplete for the selected indexes.")
    );
}

fn invoke(args: &[&str], input: &[u8], native_owner: bool) -> (u8, Vec<u8>, Vec<u8>) {
    let argv = std::iter::once("airk")
        .chain(args.iter().copied())
        .map(OsString::from)
        .collect();
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut input = input;
    let mut streams = Io {
        read_attempt: None,
        stdin: &mut input,
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let code = crate::install::with_fixture_discovery(
        || crate::install::Discovery::NotFound,
        || run_command_line(argv, &mut streams, native_owner),
    );
    (code, stdout, stderr)
}

#[test]
fn workbench_preview_uses_core_bytes_with_no_owner_or_send() {
    let argv = [
        "workbench",
        "preview",
        "--scope-id",
        "1111111111111111111111111111111111111111111111111111111111111111",
        "--destination",
        "fixture-route",
        "--output",
        "json",
    ];
    let (exit, stdout, stderr) = invoke(&argv, "two lines\r\nΩ".as_bytes(), true);
    assert_eq!(exit, 0, "{}", String::from_utf8_lossy(&stderr));
    let preview: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(preview["schema"], "airk.workbench.turn-result/1");
    assert_eq!(preview["outcome"]["request"]["prompt"], "two lines\r\nΩ");
    assert_eq!(preview["outcome"]["receipt"]["attachment_bytes"], 0);
    assert_eq!(
        preview["outcome"]["receipt"]["destination"],
        "fixture-route"
    );
    assert_eq!(
        preview["outcome"]["receipt"]["packet_sha256"],
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert!(preview["outcome"].get("claim").is_none());

    let (exit, stdout, stderr) = invoke(&argv, &vec![b'a'; 8193], true);
    assert_eq!(exit, 1);
    let preview: Value = serde_json::from_slice(&stdout).unwrap();
    assert_eq!(preview["outcome"]["status"], "blocked");
    let refusal: Value = serde_json::from_slice(&stderr).unwrap();
    assert_eq!(refusal["code"], preview["outcome"]["reason"]);
}

#[test]
fn workbench_full_draft_preview_preserves_the_canonical_packet() {
    use airk_core::workbench_packet::{TurnDraft, freeze_turn};
    use serde_json::json;

    let fixture: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../airk-core/tests/fixtures/workbench_packet/cases-v1.json"
    )))
    .unwrap();
    let input = json!({
        "revision":"51".repeat(16), "read_scope_id":"ab".repeat(32),
        "destination":"Fixture route", "prompt":"Keep the prompt",
        "history":[{"entry":{"role":"user","text":"kept history"},"choice":"keep"},
                   {"entry":{"role":"assistant","text":"excluded history"},"choice":"exclude"}],
        "skill":{"name":"Review","text":"Check the revision."},
        "context_enabled":true, "attachment_budget_bytes":4096,
        "evidence":[{"id":"55".repeat(16),"origin":fixture["origin"],"lines":null,
            "original_text":"Retained bytes","edit":{"replace":"Edited excerpt"},"removed":false,"pinned":true}]
    });
    let bytes = serde_json::to_vec(&input).unwrap();
    let typed: TurnDraft = serde_json::from_value(input).unwrap();
    for format in ["text", "json"] {
        let (code, stdout, stderr) = invoke(
            &["workbench", "preview", "--draft", "--output", format],
            &bytes,
            false,
        );
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&stderr));
        let observation: Value = serde_json::from_slice(&stdout).unwrap();
        let packet = observation["outcome"]["request"]["packet_id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let expected = serde_json::to_value(freeze_turn(&typed, typed.revision, packet)).unwrap();
        assert_eq!(observation, expected);
        assert_eq!(
            observation["outcome"]["request"]["history"][0]["text"],
            "kept history"
        );
        let attachment = observation["outcome"]["request"]["attachment_utf8"]
            .as_str()
            .unwrap();
        assert!(attachment.contains("Edited excerpt"));
        assert!(!attachment.contains("Retained bytes"));
    }
    let (exit, stdout, stderr) = invoke(
        &["workbench", "preview", "--draft", "--output", "json"],
        b"{}",
        false,
    );
    assert_ne!(exit, 0);
    assert!(stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&stderr).unwrap()["code"],
        "invalid_draft"
    );
}

#[test]
fn workbench_project_requires_the_direct_owner_for_bearer_reads() {
    let (code, stdout, stderr) = invoke(
        &[
            "project",
            "prj_11111111111111111111111111111111",
            "--output",
            "json",
        ],
        &[],
        false,
    );
    assert_ne!(code, 0);
    assert!(stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&stderr).unwrap()["code"],
        "workbench_owner_unverified"
    );
}

#[test]
fn only_project_record_browsing_uses_the_multi_index_read_scope() {
    for (tool, view, single_index) in [
        ("read_work", None, true),
        ("read_work", Some("detail"), true),
        ("read_work", Some("trace"), true),
        ("read_work", Some("list"), true),
        ("read_work", Some("project_list"), false),
        ("trail_query", None, false),
    ] {
        let arguments = serde_json::json!({ "view": view });
        assert_eq!(
            super::record_read_requires_single_index(tool, arguments.as_object().unwrap()),
            single_index,
            "{tool} {view:?}"
        );
    }
}

#[test]
fn workbench_public_reads_and_private_commands_have_distinct_i2_admission() {
    let (exit, _, stderr) = invoke(
        &["search", "query", "--index", "fixture", "--output", "json"],
        &[],
        false,
    );
    assert_eq!(exit, 3);
    let refusal: Value = serde_json::from_slice(&stderr).unwrap();
    assert_eq!(refusal["class"], "service_missing");

    let (exit, stdout, stderr) = invoke(&["workbench", "--output", "json"], &[], false);
    assert_eq!(exit, 1);
    assert!(stdout.is_empty());
    let refusal: Value = serde_json::from_slice(&stderr).unwrap();
    assert_eq!(refusal["code"], "workbench_owner_unverified");
}

#[test]
fn workbench_preview_file_cannot_supply_send_authority() {
    let (exit, help, stderr) = invoke(&["workbench", "--help"], &[], true);
    assert_eq!(exit, 0);
    assert!(stderr.is_empty());
    let help = std::str::from_utf8(&help).unwrap();
    assert!(
        help.lines()
            .any(|line| line.trim_start().starts_with("preview "))
    );
    assert!(
        !help
            .lines()
            .any(|line| line.trim_start().starts_with("send "))
    );

    let (exit, stdout, stderr) = invoke(
        &[
            "workbench",
            "--output",
            "json",
            "send",
            "--preview-file",
            "not-read.json",
        ],
        &[],
        true,
    );
    assert_eq!(exit, 5);
    assert!(stdout.is_empty());
    let refusal: Value = serde_json::from_slice(&stderr).unwrap();
    assert_eq!(refusal["code"], "workbench_terminal_owner_unavailable");
    assert_eq!(refusal["retryable"], false);
}

#[test]
fn json_output_preserves_typed_parse_refusals() {
    let (exit, stdout, stderr) = invoke(
        &["search", "query", "--args", "{}", "--output", "json"],
        &[],
        true,
    );
    assert_eq!(exit, 2);
    assert!(stdout.is_empty());
    let refusal: Value = serde_json::from_slice(&stderr).unwrap();
    assert_eq!(refusal["code"], "usage");
}

#[test]
fn workbench_read_json_keeps_retry_and_truncation_on_one_line() {
    use super::super::{Context, Output};
    use airk_core::service::ControlResponse;
    use serde_json::json;

    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/wire/read_retry_decisions.json"
    ))
    .unwrap();
    let case = fixture["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "structured_selection_busy")
        .unwrap();
    let retry = &case["expected"];
    let failure = json!({"isError":true,"structuredContent":case["input"]});
    let help = json!({"isError":false,"structuredContent":{
        "content":"chapter 1\nchapter 2","truncated":true,"next_line":3
    }});
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut streams = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let mut context = Context {
        output: Output::Json,
        io: &mut streams,
    };
    for (result, code) in [(&failure, 1), (&help, 0)] {
        assert_eq!(
            super::read_response(
                &mut context,
                ControlResponse::ToolResult {
                    result: result.clone()
                }
            ),
            code
        );
    }
    let frames = String::from_utf8(stdout).unwrap();
    let frames: Vec<Value> = frames
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(frames, [failure, help]);
    let refusal: Value = serde_json::from_slice(&stderr).unwrap();
    assert_eq!(refusal["code"], retry["code"]);
    assert_eq!(refusal["retryable"], true);
    assert_eq!(refusal["retry_after_ms"], retry["retry_after_ms"]);
    let result_pointer = retry["result_pointer"].as_str().unwrap();
    assert_eq!(
        &refusal["native"],
        case["input"].pointer(result_pointer).unwrap()
    );
}

#[test]
fn workbench_search_scoring_guidance_keeps_stdout_json() {
    use super::super::{Context, Output};
    use airk_core::{service::ControlResponse, workbench_scoring::SEARCH_SCORING_META};
    use serde_json::json;

    let body = json!({"hits": [{"text": "Saved passage"}]});
    let envelope = json!({
        "isError": false,
        "structuredContent": body,
        "_meta": {(SEARCH_SCORING_META): {
            "state": "ordinary",
            "reason": "timed_out",
            "scope": {"owner": "window", "scope_identity": "ab".repeat(32), "catalog_revision": 1}
        }}
    });
    for (output, expected, guidance) in [
        (
            Output::Text,
            &body,
            "Showing ordinary order because local scoring missed its deadline (timed_out).
",
        ),
        (Output::Json, &envelope, ""),
    ] {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut streams = Io {
            read_attempt: None,
            stdin: &mut std::io::empty(),
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output,
            io: &mut streams,
        };
        let result = ControlResponse::ToolResult {
            result: envelope.clone(),
        };
        assert_eq!(super::read_response(&mut cx, result), 0);
        assert_eq!(&serde_json::from_slice::<Value>(&stdout).unwrap(), expected);
        assert_eq!(stderr, guidance.as_bytes());
    }
}

// A native titles-only Activity page does not grant access to its saved body.
#[test]
fn workbench_lists_titles_only_activity_and_replays_native_json() {
    use super::super::{Context, Output};
    use airk_core::service::ControlResponse;
    use serde_json::json;

    let body = json!({
        "schema": "airk.workbench.read-work-list/1",
        "result": {
            "project_id": "prj_00000000000000000000000000000002",
            "index_id": "idx_0000000000000000000000000000000a",
            "disclosure": "titles_only",
            "records": [{
                "ref": {"class": "activity", "id": "00000000000000000000000000000014"},
                "status": "found",
                "owner": null,
                "record": {
                    "title": "Activity",
                    "decision_owner": null,
                    "citations": [],
                    "locator": null,
                    "full_text": null
                }
            }],
            "next_cursor": "opaque-fixture-cursor"
        }
    });
    let envelope = json!({
        "isError": false,
        "content": [{"type": "text", "text": body.to_string()}],
        "structuredContent": body
    });

    for output in [Output::Text, Output::Json] {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut streams = Io {
            read_attempt: None,
            stdin: &mut std::io::empty(),
            stdout: &mut stdout,
            stderr: &mut stderr,
            full_responses: false,
            window: None,
        };
        let mut cx = Context {
            output,
            io: &mut streams,
        };
        let result = ControlResponse::ToolResult {
            result: envelope.clone(),
        };
        assert_eq!(super::read_response(&mut cx, result), 0);
        assert!(stderr.is_empty());
        match output {
            Output::Text => assert_eq!(
                String::from_utf8(stdout).unwrap(),
                concat!(
                    "Saved records for Project prj_00000000000000000000000000000002\n",
                    "Index: idx_0000000000000000000000000000000a\n",
                    "Disclosure: Titles and metadata\n\n",
                    "Activity\nRecord: activity 00000000000000000000000000000014\n",
                    "Status: Found\nContinue with --cursor opaque-fixture-cursor\n",
                )
            ),
            Output::Json => assert_eq!(serde_json::from_slice::<Value>(&stdout).unwrap(), envelope),
        }
    }
}

#[test]
fn workbench_exports_retain_catalog_and_management_subset_fields() {
    use serde_json::json;
    let cursor = json!({"namespace":"namespace-A","revision":7,"after":"visible"});
    let mut pages = Vec::new();
    let first = json!({"kind":"index","value":{"id":"visible","name":"Renderer","preserve":"````"},"future":14});
    let other = json!({"kind":"index","value":{"id":"other","name":"Build tools"}});
    let a = json!({"catalog_page":{"request":{"kind":"indexes","index_id":null,"project_id":null,
        "after":null,"expected_catalog_revision":null}}});
    let b = json!({"catalog_page":{"request":{"kind":"indexes","index_id":null,"project_id":null,
        "after":cursor,"expected_catalog_revision":7}}});
    let next = json!({"namespace":"namespace-A","revision":7,"after":"other"});
    pages.push(json!({"input":a,"continuation":cursor,"output":{"kind":"ok","status":200,
        "envelope":{"schema":"airk-admin/1","operation":"catalog.page","ok":true,
        "result":{"page":{"namespace":"namespace-A","revision":7,"items":[first],"continuation":cursor}}}}}));
    pages.push(json!({"input":b,"continuation":next,"output":{"kind":"ok","status":200,
        "envelope":{"schema":"airk-admin/1","operation":"catalog.page","ok":true,
        "result":{"page":{"namespace":"namespace-A","revision":7,"items":[other],"continuation":next}}}}}));
    let base = json!({"selection":"loaded_pages","complete":false,"continuation":next,
        "catalog":{"namespace":"namespace-A","revision":7},"pages":pages});
    let mut finished = base.clone();
    finished["continuation"] = Value::Null;
    finished["complete"] = json!(true);
    finished["pages"][1]["continuation"] = Value::Null;
    finished["pages"][1]["output"]["envelope"]["result"]["page"]["continuation"] = Value::Null;
    for format in ["json", "markdown"] {
        let (code, stdout, stderr) = invoke(
            &[
                "result", "export", "catalog", "--filter", " RENder ", "--format", format,
            ],
            finished.to_string().as_bytes(),
            true,
        );
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&stderr));
        let rendered = std::str::from_utf8(&stdout).unwrap();
        let body = if format == "markdown" {
            let (heading, body) = rendered.split_once("\n\n`````json\n").unwrap();
            assert!(heading.starts_with("# AIRK Workbench catalog\n"));
            body.strip_suffix("\n`````\n").unwrap()
        } else {
            rendered
        };
        let actual: Value = serde_json::from_str(body).unwrap();
        assert_eq!(actual["complete"], true);
        assert!(actual["continuation"].is_null());
        assert_eq!(actual["selection"]["filter"], " RENder ");
        assert_eq!(actual["omitted_rows"], 1);
        assert_eq!(actual["pages"][0]["request"], a);
        assert_eq!(actual["pages"][1]["request"], b);
        assert_eq!(actual["pages"][0]["rows"][0]["value"], first);
        assert_eq!(actual["pages"][1]["rows"], json!([]));
    }
    let continuation_only = json!({
        "schema":"airk.workbench.export-request/1","kind":"catalog","format":"json",
        "selection":{"mode":"complete"},"pages":[{
            "request":b,"response":finished["pages"][1]["output"]
        }]
    });
    let (code, stdout, stderr) = invoke(
        &["result", "export", "retained", "--output", "json"],
        continuation_only.to_string().as_bytes(),
        true,
    );
    assert_ne!(code, 0);
    assert!(stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&stderr).unwrap()["code"],
        "workbench_export_observation_refused"
    );

    let failed = json!({"id":"b","operation":"jobs.list","continuation":[next],
        "outcome":{"kind":"failed","native":{"code":"catalog_stale","retryable":true}}});
    let complete = json!({"schema":"airk.management.export/1","screen":"jobs","readiness":true,
        "selection":"complete","complete":true,"omitted_observations":0,
        "observations":[{"id":"a","result":{"private":"unselected"}},failed]});
    let (code, stdout, stderr) = invoke(
        &["result", "export", "management", "--select", "b"],
        complete.to_string().as_bytes(),
        true,
    );
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&stderr));
    assert_eq!(
        serde_json::from_slice::<Value>(&stdout).unwrap(),
        json!({
            "schema":"airk.management.export/1","screen":"jobs","readiness":true,"selection":["b"],
            "complete":false,"omitted_observations":1,"observations":[failed]
        })
    );
    let mut crossed = base;
    crossed["pages"][1]["output"]["envelope"]["result"]["page"]["namespace"] = json!("namespace-B");
    let (code, stdout, stderr) = invoke(
        &[
            "result", "export", "catalog", "--filter", "render", "--output", "json",
        ],
        crossed.to_string().as_bytes(),
        true,
    );
    assert_ne!(code, 0);
    assert!(stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&stderr).unwrap()["code"],
        "workbench_export_observation_refused"
    );
}

#[test]
fn workbench_console_routes_keep_one_shots_and_remove_chat() {
    use crate::cli::{Cli, Command};
    use clap::Parser;

    let parse =
        |args: &[&str]| Cli::try_parse_from(std::iter::once("airk").chain(args.iter().copied()));
    for argv in [&["workbench"][..], &["workbench", "--console"][..]] {
        let Command::Workbench {
            launch,
            action: None,
            ..
        } = parse(argv).unwrap().command
        else {
            panic!("console entry parsed as a one-shot");
        };
        assert!(!launch.web);
    }

    let Command::Workbench {
        launch,
        action: None,
        ..
    } = parse(&[
        "workbench",
        "--web",
        "--project",
        "prj_11111111111111111111111111111111",
    ])
    .unwrap()
    .command
    else {
        panic!("browser entry parsed as a one-shot");
    };
    assert!(launch.web);
    assert!(launch.project.is_none());
    assert!(parse(&["workbench", "--console", "--web"]).is_err());
    assert!(parse(&["workbench", "--web", "--adapter", "claude"]).is_err());
    assert!(parse(&["workbench", "chat"]).is_err());

    assert!(parse(&["workbench", "open"]).is_err());
    assert!(parse(&["workbench", "owner-stdio"]).is_ok());
    assert!(parse(&["workbench", "child-mcp"]).is_ok());
    assert!(parse(&["records", "show", "decision", "invalid-id"]).is_err());
    assert!(parse(&["settings", "project", "roots"]).is_ok());
    assert!(parse(&["index", "pause", "--index", "docs"]).is_ok());
    assert!(parse(&["search", "--args", "{}"]).is_ok());
    assert!(parse(&["find", "name"]).is_ok());
    assert!(parse(&["related", "path"]).is_ok());

    let (exit, stdout, stderr) = invoke(
        &["workbench", "--console", "search", "q", "--output", "json"],
        &[],
        true,
    );
    assert_eq!(exit, 5);
    assert!(stdout.is_empty());
    let outcome: Value = serde_json::from_slice(&stderr).unwrap();
    assert_eq!(outcome["code"], "not_yet_served");
}

#[test]
fn workbench_console_non_terminal_input_refuses_with_one_shot_guidance() {
    if std::io::IsTerminal::is_terminal(&std::io::stdin())
        && std::io::IsTerminal::is_terminal(&std::io::stderr())
    {
        return;
    }
    for argv in [
        &["workbench", "--output", "json"][..],
        &["workbench", "--console", "--output", "json"][..],
    ] {
        let (exit, stdout, stderr) = invoke(argv, b"untrusted piped input\n", true);
        assert_eq!(exit, 2);
        assert!(stdout.is_empty());
        let outcome: Value = serde_json::from_slice(&stderr).unwrap();
        assert_eq!(outcome["code"], "usage");
        assert!(outcome["message"].as_str().unwrap().contains("one-shot"));
    }
}

#[test]
fn scoring_status_text_reports_model_integrity_availability_and_effective_settings() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/split/i3/cpu-scoring.json"
    ))
    .unwrap();
    let scoring = serde_json::from_value(fixture["status"].clone()).unwrap();
    let mut status =
        super::scoring_status(airk_core::service::ControlResponse::WorkbenchScoring { scoring })
            .unwrap();
    assert_eq!(serde_json::to_value(&status).unwrap(), fixture["status"]);
    let text = super::scoring_status_text(&status);
    for line in [
        "Built-in model: Alibaba-NLP/gte-reranker-modernbert-base",
        "Revision: f7481e6055501a30fb19d090657df9ec1f79ab2c",
        "Verification: Verified: matches this build's fingerprints",
        "CPU scorer: Ready",
        "Search reranking off (default on)",
        "Screen context selection on (default on)",
    ] {
        assert!(text.lines().any(|actual| actual == line), "{line}");
    }
    use airk_core::workbench_scoring::ScoringUse;
    for (setting, key) in [
        (ScoringUse::Search, "workbench.scoring.search"),
        (ScoringUse::ScreenContext, "workbench.scoring.screenContext"),
    ] {
        for enabled in [true, false] {
            let airk_core::service::ControlMethod::AgentSettingsApplyOwner { request } =
                super::scoring_setting(&status, setting, enabled)
            else {
                panic!("expected the owner's settings request")
            };
            assert_eq!(request.expected_revision, "absent");
            assert_eq!(request.changes.len(), 1);
            assert_eq!(request.changes[0].key, key);
            assert_eq!(request.changes[0].value, Some(Value::Bool(enabled)));
        }
    }
    assert!(!text.contains("CPU fallback"));
    status.availability = None;
    status.verification = airk_core::workbench_scoring::Verification::IntegrityFailed;
    let text = super::scoring_status_text(&status);
    assert!(text.contains("CPU scorer: Idle"));
    assert!(text.contains("files differ from this build"));
    assert!(!text.contains("Verified:"));
}

#[test]
fn a_listed_record_prints_its_save_time_once() {
    use super::super::{Context, Output};

    let page = serde_json::from_value(serde_json::json!({
        "schema":"airk.workbench.read-work-list/2","result":{
            "project_id":"prj_11111111111111111111111111111111","disclosure":"full_text",
            "records":[{"status":"found","index_id":"idx_22222222222222222222222222222222",
                "ref":{"class":"review_note","id":"ab".repeat(16)},"owner":"Maya","saved_at_ms":1_797_325_920_000_u64,
                "record":{"title":"Review note","decision_owner":null,"citations":[],"locator":null,
                    "full_text":{"saved_at_ms":1_797_325_920_000_u64,"retention":{"mode":"until_removed","expires_at_ms":null},
                        "body":{"class":"review_note","text":"Keep the payout date.","author":"Maya","disposition":null}}}}],
            "next_cursor":null
        }
    }))
    .unwrap();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let mut streams = Io {
        read_attempt: None,
        stdin: &mut std::io::empty(),
        stdout: &mut stdout,
        stderr: &mut stderr,
        full_responses: false,
        window: None,
    };
    let mut cx = Context {
        output: Output::Text,
        io: &mut streams,
    };
    assert_eq!(super::record_text::render_project(&mut cx, &page), 0);
    let printed = String::from_utf8(stdout).unwrap();
    assert_eq!(printed.matches("1797325920000").count(), 1, "{printed}");
    assert!(
        printed.contains("Saved at (Unix ms): 1797325920000"),
        "{printed}"
    );
}

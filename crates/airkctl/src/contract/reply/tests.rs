// SPDX-License-Identifier: Apache-2.0
//! `airk.cli/1` envelope cases. Every expected document is written by hand
//! from read contract section 7 and row 20, not produced by this code.
use super::*;
use serde_json::json;

/// A one-folder status with complete coverage, in compact wire form.
const STATUS: &str = r#"{"scope":"folder:Payments","members":[{"index_id":"idx_01010101010101010101010101010101","name":"Payments","revision":"airk-r1:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a:3:2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b"}],"selection":{"include":[{"mode":"subtree","at":{"index_id":"idx_01010101010101010101010101010101","source_root_id":"src_05050505050505050505050505050505","path":""}}]},"coverage":"complete"}"#;
/// The same status with partial coverage and its gap.
const PARTIAL_STATUS: &str = r#"{"scope":"folder:Payments","members":[{"index_id":"idx_01010101010101010101010101010101","name":"Payments","revision":"airk-r1:1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a:3:2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b2b"}],"selection":{"include":[{"mode":"subtree","at":{"index_id":"idx_01010101010101010101010101010101","source_root_id":"src_05050505050505050505050505050505","path":""}}]},"coverage":"partial","coverage_gaps":[{"reason":"restricted"}]}"#;

fn status(wire: &str) -> ReadStatus {
    serde_json::from_str(wire).unwrap()
}

/// The members of a hand-written status object, for composing `data`.
fn members(wire: &str) -> &str {
    &wire[1..wire.len() - 1]
}

/// Compare a written line with its hand-written wire form. Map equality
/// ignores key order, so the check holds with or without serde_json's
/// preserve_order feature; the line must still be one compact line.
fn assert_wire(line: &str, expected: &str) {
    assert!(!line.contains('\n') && !line.contains(": ") && !line.contains(", "));
    let observed: Value = serde_json::from_str(line).unwrap();
    let expected: Value = serde_json::from_str(expected).unwrap();
    assert_eq!(observed, expected, "{line}");
}

#[test]
fn a_success_is_one_compact_line_with_the_native_reply_flat_under_data() {
    let data = NativeData::project(
        &status(STATUS),
        json!({"results": [], "total": {"exact": 0}}),
        Some("p_next"),
    )
    .unwrap();
    let reply = CliReply::success("search", data);
    assert_wire(
        &reply.to_line(),
        &format!(
            r#"{{"schema":"airk.cli/1","ok":true,"command":"search","data":{{{},"results":[],"total":{{"exact":0}},"continuation":"p_next"}}}}"#,
            members(STATUS)
        ),
    );
    let mut out = Vec::new();
    reply.write(&mut out).unwrap();
    assert_eq!(out.iter().filter(|byte| **byte == b'\n').count(), 1);
    assert!(out.ends_with(b"}\n"));
    assert_eq!(CliReply::decode(&reply.to_line()).unwrap(), reply);
    // Without a continuation the member is absent, not null.
    let last_page = NativeData::project(&status(STATUS), json!({"results": []}), None).unwrap();
    assert_wire(
        &CliReply::success("search", last_page).to_line(),
        &format!(
            r#"{{"schema":"airk.cli/1","ok":true,"command":"search","data":{{{},"results":[]}}}}"#,
            members(STATUS)
        ),
    );
}

#[test]
fn a_failure_keeps_authorized_partial_data_and_every_optional_error_member() {
    let mut error = CliError::new("refresh_failed", true, "The refresh job failed.")
        .with_hint("airk job show job_27");
    error.retry_after_ms = Some(2000);
    error.job_id = Some("job_27".into());
    error.request_id = Some("req_83".into());
    let data = NativeData::project(&status(PARTIAL_STATUS), json!({"results": []}), None).unwrap();
    let reply = CliReply::failure("search", error, Some(data));
    assert_wire(
        &reply.to_line(),
        &format!(
            r#"{{"schema":"airk.cli/1","ok":false,"command":"search","data":{{{},"results":[]}},"error":{{"code":"refresh_failed","retryable":true,"message":"The refresh job failed.","hint":"airk job show job_27","retry_after_ms":2000,"job_id":"job_27","request_id":"req_83"}}}}"#,
            members(PARTIAL_STATUS)
        ),
    );
    assert_eq!(CliReply::decode(&reply.to_line()).unwrap(), reply);
    // Without data the member is absent.
    let bare = CliReply::failure("search", CliError::new("usage", false, "x"), None);
    assert_eq!(
        bare.to_line(),
        r#"{"schema":"airk.cli/1","ok":false,"command":"search","error":{"code":"usage","retryable":false,"message":"x"}}"#
    );
}

#[test]
fn an_output_cannot_reuse_a_status_field_or_the_continuation() {
    // Every ReadStatus name is refused, including coverage_gaps, which a
    // complete status leaves out of its serialization, and the two names T07
    // adds.
    for key in [
        "scope",
        "members",
        "selection",
        "coverage",
        "coverage_gaps",
        "index_freshness",
        "folders",
        "continuation",
    ] {
        let mut output = json!({"results": []});
        output[key] = json!([]);
        let failure = NativeData::project(&status(STATUS), output, Some("p_next")).unwrap_err();
        assert_eq!(failure.class, ExitClass::Internal, "{key}");
        assert_eq!(failure.error.code, "invalid_native_reply", "{key}");
        assert!(
            failure.error.message.contains(key),
            "{}",
            failure.error.message
        );
        assert_eq!(failure.data, None, "{key}: nothing is merged");
    }
    let failure = NativeData::project(&status(STATUS), json!(["results"]), None).unwrap_err();
    assert_eq!(failure.error.code, "invalid_native_reply");
    // A name that only resembles a status field is the operation's own.
    NativeData::project(
        &status(STATUS),
        json!({"coverage_note": "x", "scope_hint": 1}),
        None,
    )
    .unwrap();
}

#[test]
fn the_design_examples_decode() {
    let stale = r#"{"schema":"airk.cli/1","ok":false,"command":"search","error":{"code":"stale_continuation","retryable":false,"message":"The index changed. Start a new search."}}"#;
    let reply = CliReply::decode(stale).unwrap();
    assert!(!reply.ok);
    assert_eq!(reply.error.unwrap().code, "stale_continuation");
    let line = r#"{"schema":"airk.cli/1","ok":true,"command":"map","id":"writer","data":{}}"#;
    assert_eq!(
        CliReply::decode(line).unwrap().id.as_deref(),
        Some("writer")
    );
}

#[test]
fn a_closing_line_names_its_reason_in_a_member_and_in_the_message() {
    let cases = [
        (
            BatchStopReason::ReadContextChanged,
            "read_context_changed",
            false,
        ),
        (
            BatchStopReason::ScopedReadUnavailable,
            "scoped_read_unavailable",
            false,
        ),
        (BatchStopReason::OutputLimit, "output_limit", true),
        (BatchStopReason::Deadline, "deadline", true),
    ];
    assert_eq!(BatchStopReason::ALL.len(), cases.len());
    for (reason, name, retryable) in cases {
        assert_eq!(serde_json::to_value(reason).unwrap(), json!(name));
        assert_eq!(reason.as_str(), name);
        let line = CliReply::failure("read", CliError::batch_stopped(reason), None).with_id("rule");
        let value: Value = serde_json::from_str(&line.to_line()).unwrap();
        assert_eq!(value["error"]["code"], "batch_stopped");
        assert_eq!(value["error"]["reason"], name);
        assert_eq!(value["error"]["retryable"], retryable);
        assert!(
            value["error"]["message"]
                .as_str()
                .unwrap()
                .contains(&format!("({name})"))
        );
        assert_eq!(value.get("data"), None);
        CliReply::decode(&line.to_line()).unwrap();
    }
    assert_eq!(
        CliReply::failure(
            "read",
            CliError::batch_stopped(BatchStopReason::Deadline),
            None
        )
        .with_id("rule")
        .to_line(),
        r#"{"schema":"airk.cli/1","ok":false,"command":"read","id":"rule","error":{"code":"batch_stopped","retryable":true,"message":"No reply was delivered because the batch reached its deadline (deadline). Send this request in a new batch.","reason":"deadline"}}"#
    );
    assert_eq!(
        CliReply::failure(
            "search",
            CliError::batch_stopped(BatchStopReason::OutputLimit),
            None
        )
        .with_id("q2")
        .to_line(),
        r#"{"schema":"airk.cli/1","ok":false,"command":"search","id":"q2","error":{"code":"batch_stopped","retryable":true,"message":"No reply was delivered because the batch reached its output limit (output_limit). Send this request in a new batch.","reason":"output_limit"}}"#
    );
    assert_eq!(
        CliReply::failure(
            "map",
            CliError::batch_stopped(BatchStopReason::ReadContextChanged),
            None
        )
        .with_id("writer")
        .to_line(),
        r#"{"schema":"airk.cli/1","ok":false,"command":"map","id":"writer","error":{"code":"batch_stopped","retryable":false,"message":"Not run: the batch stopped because the indexed evidence changed (read_context_changed). Start a new batch.","reason":"read_context_changed"}}"#
    );
}

#[test]
fn documents_that_break_the_contract_are_refused() {
    let base = json!({"schema": "airk.cli/1", "ok": true, "command": "search", "data": {}});
    let error = json!({"code": "usage", "retryable": false, "message": "x"});
    let mut cases: Vec<(&str, Value)> = Vec::new();
    let mut with = |name, edit: &dyn Fn(&mut Value)| {
        let mut value = base.clone();
        edit(&mut value);
        cases.push((name, value));
    };
    with("another schema", &|value| {
        value["schema"] = json!("airk.cli/2")
    });
    with("ok without data", &|value| {
        value.as_object_mut().unwrap().remove("data");
    });
    with("ok with an error", &|value| value["error"] = error.clone());
    with("failure without an error", &|value| {
        value["ok"] = json!(false)
    });
    with("an exit class", &|value| {
        value["ok"] = json!(false);
        value["error"] = error.clone();
        value["error"]["class"] = json!("usage");
    });
    with("an unknown top-level member", &|value| {
        value["extra"] = json!(1)
    });
    with("an upper-case code", &|value| {
        value["ok"] = json!(false);
        value["error"] = json!({"code": "Usage", "retryable": false, "message": "x"});
    });
    with("a reason without batch_stopped", &|value| {
        value["ok"] = json!(false);
        value["error"] =
            json!({"code": "usage", "retryable": false, "message": "x", "reason": "deadline"});
    });
    with("batch_stopped without a reason", &|value| {
        value["ok"] = json!(false);
        value["id"] = json!("a");
        value.as_object_mut().unwrap().remove("data");
        value["error"] = json!({"code": "batch_stopped", "retryable": true, "message": "x"});
    });
    with("a closing line with data", &|value| {
        value["ok"] = json!(false);
        value["id"] = json!("a");
        value["error"] = json!({"code": "batch_stopped", "retryable": true, "message": "x (deadline)", "reason": "deadline"});
    });
    with("a closing line without an id", &|value| {
        value["ok"] = json!(false);
        value.as_object_mut().unwrap().remove("data");
        value["error"] = json!({"code": "batch_stopped", "retryable": true, "message": "x (deadline)", "reason": "deadline"});
    });
    with("a closing message that omits its reason", &|value| {
        value["ok"] = json!(false);
        value["id"] = json!("a");
        value.as_object_mut().unwrap().remove("data");
        value["error"] = json!({"code": "batch_stopped", "retryable": true, "message": "No reply was delivered. Send this request in a new batch.", "reason": "deadline"});
    });
    with("a closing message that names another reason", &|value| {
        value["ok"] = json!(false);
        value["id"] = json!("a");
        value.as_object_mut().unwrap().remove("data");
        value["error"] = json!({"code": "batch_stopped", "retryable": true, "message": "No reply was delivered because the batch reached its output limit (output_limit).", "reason": "deadline"});
    });
    with("an unknown reason", &|value| {
        value["ok"] = json!(false);
        value["id"] = json!("a");
        value.as_object_mut().unwrap().remove("data");
        value["error"] = json!({"code": "batch_stopped", "retryable": true, "message": "x", "reason": "cancelled"});
    });
    with("an empty id", &|value| value["id"] = json!(""));
    with("a 65-byte id", &|value| value["id"] = json!("i".repeat(65)));
    with("an empty job id", &|value| {
        value["ok"] = json!(false);
        value["error"] =
            json!({"code": "refresh_failed", "retryable": false, "message": "x", "job_id": ""});
    });
    with("an upper-case command", &|value| {
        value["command"] = json!("Search")
    });
    with("a doubled space in the command", &|value| {
        value["command"] = json!("folder  add")
    });
    for (name, value) in cases {
        assert!(
            CliReply::decode(&value.to_string()).is_err(),
            "{name}: {value}"
        );
    }
    let mut ok = base.clone();
    ok["id"] = json!("i".repeat(64));
    ok["command"] = json!("folder add");
    CliReply::decode(&ok.to_string()).unwrap();
    let closing = r#"{"schema":"airk.cli/1","ok":false,"command":"read","id":"a","error":{"code":"batch_stopped","retryable":true,"message":"No reply was delivered because the batch reached its deadline (deadline). Send this request in a new batch.","reason":"deadline"}}"#;
    CliReply::decode(closing).unwrap();
}

#[test]
fn messages_and_hints_are_bounded_by_characters() {
    let long = "é".repeat(MAX_ERROR_MESSAGE_CHARS + 10);
    let error = CliError::new("usage", false, &long).with_hint(&long);
    assert_eq!(error.message.chars().count(), MAX_ERROR_MESSAGE_CHARS);
    assert_eq!(
        error.hint.as_ref().unwrap().chars().count(),
        MAX_ERROR_MESSAGE_CHARS
    );
    error.validate().unwrap();
}

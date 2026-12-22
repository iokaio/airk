// SPDX-License-Identifier: Apache-2.0
//! `batch` against scripted native replies: order, context, stops and a
//! failed write. The runner's own limits have their cases beside it.
use super::super::{Attempts, Target, answer_lines};
use super::map::{answered, settled};
use super::native::{
    Scripted, code_read, context, delivered, found, one_folder, overview, refused, scripted,
};
use super::*;
use crate::contract::{
    batch::{CheckedBatch, parse},
    reads::ScopeRequest,
};
use std::{
    io::Write,
    time::{Duration, Instant},
};

fn answer(mut service: &mut Scripted, lines: &str, out: &mut dyn Write) -> u8 {
    let batch = CheckedBatch {
        requests: parse(lines.as_bytes()).unwrap(),
        scope: ScopeRequest::default(),
        expires: Instant::now() + Duration::from_secs(60),
    };
    let target = Target {
        base: serde_json::from_value(json!({"kind": "named", "name": "group:Payments"})).unwrap(),
        locations: Default::default(),
    };
    answer_lines(out, &batch, target, Attempts::new(None), &mut service)
}

fn replies(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(envelope)
        .collect()
}

const FOUR_LINES: &str = r#"{"id":"a","command":"search","args":{"query":"x"}}
{"id":"b","command":"map","args":{"target":"x"}}
{"id":"c","command":"read","args":{"path":"src/csv.rs","lines":"9:40"}}
{"id":"d","command":"search","args":{"query":"y"}}
"#;

#[test]
fn a_mixed_batch_answers_in_order_and_sends_its_context() {
    let mut service = scripted([
        found(one_folder("current"), Vec::new(), None),
        answered("map", settled()),
        delivered(code_read("matched")),
        refused(json!({"code": "location_not_found", "message": "x", "retryable": false})),
    ]);
    let mut out = Vec::new();
    assert_eq!(
        answer(&mut service, FOUR_LINES, &mut out),
        1,
        "one line failed"
    );
    let replies = replies(&out);
    let summary: Vec<_> = replies
        .iter()
        .map(|reply| {
            (
                reply["id"].as_str().unwrap(),
                reply["command"].as_str().unwrap(),
                reply["error"]["code"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("a", "search", None),
            ("b", "map", None),
            ("c", "read", None),
            ("d", "search", Some("location_not_found")),
        ]
    );
    // The line gets what `airk map` prints: the output beside the status.
    let mut map = replies[1]["data"].clone();
    for (field, value) in one_folder("current").as_object().unwrap() {
        assert_eq!(
            map.as_object_mut().unwrap().remove(field).as_ref(),
            Some(value)
        );
    }
    assert_eq!(map, settled());
    assert_eq!(replies[2]["data"]["text"], "fn a() {\n}\n");
    let contexts: Vec<Value> = service
        .sent
        .iter()
        .map(|request| serde_json::to_value(&request.context).unwrap())
        .collect();
    assert_eq!(contexts, [Value::Null, context(), context(), context()]);
    // The deadline bounds only the attempt: a page token binds the limits.
    for sent in &service.sent {
        assert_eq!(sent.limits.time_ms, None);
        assert!(sent.read_attempt.remaining_ns <= 60_000_000_000);
    }
}

/// An overview line has the options of the command under their field names and
/// gets the same `data`, with the batch's context.
#[test]
fn an_overview_line_is_one_native_read() {
    let mut service = scripted([
        found(one_folder("current"), Vec::new(), None),
        overview(&[("a.toml", "matched"), ("b.toml", "matched")]),
    ]);
    let mut out = Vec::new();
    let lines = concat!(
        r#"{"id":"a","command":"search","args":{"query":"x"}}"#,
        "\n",
        r#"{"id":"b","command":"overview","args":{"at":"Payments:src/csv.rs","focus":"components","brief":true,"strict":true}}"#,
        "\n",
    );
    assert_eq!(answer(&mut service, lines, &mut out), 0);
    let replies = replies(&out);
    assert_eq!(replies[1]["command"], "overview");
    assert_eq!(replies[1]["data"]["claims"][1]["subject"]["name"], "b.toml");
    assert_eq!(
        serde_json::to_value(&service.sent[1].operation).unwrap(),
        json!({"op": "overview", "input": {
            "active_path": {"folder": "Payments", "path": "src/csv.rs"},
            "focus": "components", "brief": true, "limit": 8,
        }})
    );
    assert_eq!(
        serde_json::to_value(&service.sent[1].context).unwrap(),
        context()
    );
}

#[test]
fn a_batch_stops_when_its_context_changed_or_its_access_is_gone() {
    let changed = json!({"code": "read_context_changed", "message": "a publication changed",
        "retryable": false, "context": context(),
        "details": {"kind": "changed", "what": "publication"}});
    let lost = json!({"code": "scoped_read_unavailable", "message": "read is outside",
        "retryable": false});
    for error in [changed, lost] {
        let code = error["code"].clone();
        let mut service = scripted([
            found(one_folder("current"), Vec::new(), None),
            refused(error),
        ]);
        let mut out = Vec::new();
        assert_eq!(answer(&mut service, FOUR_LINES, &mut out), 1);
        assert_eq!(service.sent.len(), 2, "nothing runs after the stop");
        let replies = replies(&out);
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[1]["error"]["code"], code);
        assert_eq!(
            replies[1].get("data"),
            None,
            "no evidence and no context remain"
        );
        for unfinished in &replies[2..] {
            assert_eq!(
                unfinished["error"]["code"], "batch_stopped",
                "every unfinished request is closed"
            );
            assert_eq!(unfinished["error"]["reason"], code);
        }
        assert_eq!(replies[3]["id"], "d");
    }
}

/// `reply` with a context that names these folders, each with a revision.
fn naming(mut reply: Value, folders: &[(&str, u8)]) -> Value {
    reply["reply"]["context"] = bound(folders);
    reply
}

fn bound(folders: &[(&str, u8)]) -> Value {
    let publications: Vec<_> = folders
        .iter()
        .map(|(index, revision)| {
            json!({"index_id": index,
                "revision": format!("airk-r1:{}:{revision}:{}", "1a".repeat(16), "2b".repeat(32))})
        })
        .collect();
    json!({"scope": "0d".repeat(32), "publications": publications})
}

const A: &str = "idx_01010101010101010101010101010101";
const B: &str = "idx_02020202020202020202020202020202";
const BOTH_FOLDERS: &str = r#"{"id":"b","command":"read","args":{"path":"B:src/csv.rs"}}
{"id":"a","command":"read","args":{"path":"A:src/csv.rs"}}
{"id":"both","command":"search","args":{"query":"y"}}
{"id":"last","command":"search","args":{"query":"z"}}
"#;

/// A read names only its own folder. The context grows with every folder that
/// a reply names first, and keeps the revision of that first reply.
#[test]
fn a_batch_binds_each_folder_from_its_first_use_on() {
    let read = || delivered(code_read("matched"));
    let search =
        |folders: &[(&str, u8)]| naming(found(one_folder("current"), Vec::new(), None), folders);
    let mut service = scripted([
        naming(read(), &[(B, 5)]),
        naming(read(), &[(A, 3)]),
        // The service refuses such a reply. An entry is not replaced by one.
        search(&[(A, 9), (B, 5)]),
        search(&[(A, 3), (B, 5)]),
    ]);
    assert_eq!(answer(&mut service, BOTH_FOLDERS, &mut Vec::new()), 0);
    let sent: Vec<Value> = service
        .sent
        .iter()
        .map(|request| serde_json::to_value(&request.context).unwrap())
        .collect();
    let both = bound(&[(A, 3), (B, 5)]);
    assert_eq!(sent, [Value::Null, bound(&[(B, 5)]), both.clone(), both]);
}

/// Folder A is first named by the second line. It is indexed again before the
/// third line, and the service finds that in the context it gets.
#[test]
fn a_folder_named_later_is_bound_as_well() {
    let read = || delivered(code_read("matched"));
    let mut service = scripted([
        naming(read(), &[(B, 5)]),
        naming(read(), &[(A, 3)]),
        refused(
            json!({"code": "read_context_changed", "message": "a publication changed",
            "retryable": false, "context": bound(&[(A, 4), (B, 5)]),
            "details": {"kind": "changed", "what": "publication"}}),
        ),
    ]);
    let mut out = Vec::new();
    assert_eq!(answer(&mut service, BOTH_FOLDERS, &mut out), 1);
    assert_eq!(
        serde_json::to_value(&service.sent[2].context).unwrap(),
        bound(&[(A, 3), (B, 5)])
    );
    assert_eq!(service.sent.len(), 3, "nothing runs after the stop");
    let replies = replies(&out);
    assert_eq!(replies[2]["error"]["code"], "read_context_changed");
    assert_eq!(replies[3]["error"]["code"], "batch_stopped");
}

/// A batch only reads. One line that changes something, in any spelling,
/// refuses the whole input before the first read.
#[test]
fn a_line_that_changes_something_runs_nothing() {
    let read = r#"{"id":"r","command":"search","args":{"query":"x"}}"#;
    for line in [
        r#"{"id":"w","command":"folder remove","args":{"folder":"Docs","apply":"req_1"}}"#,
        r#"{"id":"w","command":"apply"}"#,
        r#"{"id":"w","command":"skills install","args":{"client":"codex","all":true,"apply":"req_1"}}"#,
        r#"{"id":"w","command":"skills.apply","args":{"client":"codex","shared":false,"action":"install","selection":{"kind":"all"},"request_id":"req_1","confirm":null}}"#,
        r#"{"id":"w","command":"skills.list","args":{"client":"codex","shared":false}}"#,
        r#"{"id":"w","command":"skills.preview","args":{"client":"codex","shared":false,"action":"install","selection":{"kind":"all"}}}"#,
        r#"{"id":"w","command":"skills.compare","args":{"client":"codex","shared":false,"name":"airk-review"}}"#,
        // The counts of agent calls are for the signed-in owner.
        r#"{"id":"w","command":"usage.read","args":{}}"#,
        r#"{"id":"w","command":"usage"}"#,
        r#"{"id":"w","command":"search","args":{"query":"x","apply":"req_1"}}"#,
        r#"{"id":"w","command":"read","args":{"path":"a.rs","confirm":"Docs"}}"#,
        r#"{"id":"w","command":"search","apply":"req_1","args":{"query":"x"}}"#,
    ] {
        let failure = parse(format!("{read}\n{line}\n").as_bytes()).err().unwrap();
        assert_eq!(failure.class, crate::contract::ExitClass::Usage, "{line}");
        assert_eq!(failure.error.code, "batch_invalid");
        assert!(!failure.error.message.contains("req_1"));
        // The command itself refuses before it looks for a service.
        let (code, stdout, stderr) = run_as(
            "airk",
            &["batch", "--in", "Docs", "--input", "-"],
            format!("{read}\n{line}\n").as_bytes(),
        );
        assert_eq!((code, stderr.as_str()), (2, ""), "{line}");
        assert_eq!(envelope(&stdout)["error"]["code"], "batch_invalid");
    }
}

/// An output whose reader closed its end.
struct Closed;

impl Write for Closed {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_reply_that_cannot_be_written_exits_8() {
    let mut service = scripted([found(one_folder("current"), Vec::new(), None)]);
    assert_eq!(answer(&mut service, FOUR_LINES, &mut Closed), 8);
    assert_eq!(service.sent.len(), 1, "the batch ends at the failed write");
}

/// The batch has the scope of every line, so the hint names the batch.
#[test]
fn a_line_without_a_scope_names_the_batch() {
    let mut service = scripted([refused(
        json!({"code": "scope_required", "message": "x", "retryable": false}),
    )]);
    let mut out = Vec::new();
    let line = r#"{"id":"a","command":"search","args":{"query":"x"}}"#;
    assert_eq!(answer(&mut service, line, &mut out), 1);
    let hint = replies(&out)[0]["error"]["hint"].clone();
    assert!(
        hint.as_str()
            .unwrap()
            .starts_with("airk batch --input <file> --in <folder-or-group>, or save "),
        "{hint}"
    );
}

#[test]
fn a_batch_cannot_decode_an_owner_startup_setting() {
    let line =
        br#"{"id":"startup","command":"startup_settings","args":{"setting":"login","to":false}}"#;
    let failure = parse(line).unwrap_err();
    assert_eq!(failure.class, crate::contract::ExitClass::Usage);
    assert!(failure.error.message.contains("startup"));
}

// SPDX-License-Identifier: Apache-2.0
//! Durable native page and continuation checks under production admission.

use super::*;
use crate::workbench_records::{ClassPolicy, RecordScope, WriteResult};
use airk_core::workbench_records::{RecordClass, RetentionMode, TrailEvent};
use serde_json::json;

const ROWS: &str =
    include_str!("../../../../airk-core/tests/fixtures/workbench_records/trail-event-v1.jsonl");

fn admitted_scope() -> Scope {
    Scope {
        instance: Incarnation::from_bytes([1; 16]),
        identity: Sha256Digest::from_bytes([2; 32]),
        index: "idx_0000000000000000000000000000000a".parse().unwrap(),
        roots: ["src_0000000000000000000000000000000c".parse().unwrap()].into(),
        current: None,
    }
}

#[test]
fn workbench_trail_pages_keep_the_first_fence_and_fail_changed_scope() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let owner = Owner::new()?;
    let mut scope = admitted_scope();
    let repo = bind(&control)?;
    let record_scope = RecordScope::new(scope.index, scope.roots.iter().copied());
    let rows = ROWS
        .lines()
        .map(|line| TrailEvent::decode(line.as_bytes()))
        .collect::<Result<Vec<_>, _>>()?;
    for row in &rows[..3] {
        assert!(matches!(
            repo.append(&record_scope, row.draft())?,
            WriteResult::Accepted(_)
        ));
    }
    let session = rows[0].session_id;
    let context =
        ReadAttemptContext::for_standalone_tools_call(TRAIL_QUERY_TOOL, Default::default());
    let read = |scope: &Scope, args: Value| {
        owner.read(
            &control,
            scope,
            Caller::Owner,
            TRAIL_QUERY_TOOL,
            args.as_object().unwrap().clone(),
            &context,
        )
    };
    let first = read(&scope, json!({"session":session,"limit":1}))?;
    assert_eq!(first["result"]["events"][0]["row"]["sequence"], 1);
    assert_eq!(
        first["result"]["comparisons"][0]["executions"][0]["termination"],
        Value::Null
    );
    assert_eq!(
        first["result"]["comparisons"][0]["executions"][0]["output_check_event_ids"],
        json!([])
    );
    let cursor = first["result"]["next_cursor"].clone();
    assert!(cursor.is_string());
    assert!(matches!(
        repo.append(&record_scope, rows[3].draft())?,
        WriteResult::Accepted(_)
    ));

    let second = read(&scope, json!({"session":session,"limit":1,"cursor":cursor}))?;
    assert_eq!(second["result"]["events"][0]["row"]["sequence"], 2);
    assert_eq!(
        second["result"]["comparisons"][0]["executions"][0]["termination"],
        json!({"kind":"exit","code":0})
    );
    assert_eq!(
        second["result"]["comparisons"][0]["executions"][0]["output_check_event_ids"],
        json!([])
    );
    let third = read(
        &scope,
        json!({"session":session,"limit":1,"cursor":second["result"]["next_cursor"]}),
    )?;
    assert_eq!(third["result"]["events"][0]["row"]["sequence"], 3);
    assert!(third["result"]["next_cursor"].is_null(), "{third}");

    let changed = read(&scope, json!({"session":session,"limit":2,"cursor":cursor}))?;
    assert_eq!(changed["result"], json!({"reason":"cursor_expired"}));
    scope.roots.clear();
    let changed = read(&scope, json!({"session":session,"limit":1,"cursor":cursor}))?;
    assert_eq!(changed["result"], json!({"reason":"cursor_expired"}));
    let omitted = read(&scope, json!({"session":session,"since_seq":3}))?;
    assert_eq!(omitted["result"]["status"], "empty");
    assert_eq!(
        omitted["result"]["gaps"],
        json!([{"kind":"source_scope_omitted","count":1}])
    );
    assert!(!omitted.to_string().contains("report.docx"));
    Ok(())
}

#[test]
fn workbench_trail_distinguishes_empty_current_off_and_unsupported() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let owner = Owner::new()?;
    let mut scope = admitted_scope();
    let context =
        ReadAttemptContext::for_standalone_tools_call(TRAIL_QUERY_TOOL, Default::default());
    let read = |scope: &Scope| {
        owner.read(
            &control,
            scope,
            Caller::Owner,
            TRAIL_QUERY_TOOL,
            Map::new(),
            &context,
        )
    };
    assert_eq!(read(&scope)?["result"]["status"], "no_session");
    let id = "71717171717171717171717171717171".parse().unwrap();
    scope.current = Some(LiveSession {
        id,
        client: ClientCoverage::Unsupported,
    });
    assert_eq!(read(&scope)?["result"]["status"], "unsupported_client");
    scope.current = Some(LiveSession {
        id,
        client: ClientCoverage::Supported,
    });
    assert_eq!(read(&scope)?["result"]["status"], "empty");
    bind(&control)?.set_policy(
        RecordClass::Activity,
        ClassPolicy {
            enabled: false,
            retention: RetentionMode::Days90,
            capture: Some(airk_core::workbench_records::Capture::Outline),
        },
    )?;
    assert_eq!(read(&scope)?["result"]["status"], "recording_off");
    Ok(())
}

#[test]
fn workbench_unindexed_trail_honors_bounds_and_refuses_cursors() -> Result<()> {
    let args = |value: Value| value.as_object().unwrap().clone();
    let page = not_indexed(args(json!({"max_bytes":4096})))?;
    assert_eq!(page["schema"], "airk.workbench.trail-query/1");
    assert_eq!(page["result"]["status"], "not_indexed");
    assert!(serde_json::to_vec(&page)?.len() <= 4096);
    assert!(not_indexed(args(json!({"max_bytes":4095}))).is_err());

    let resumed = not_indexed(args(json!({"max_bytes":4096,"cursor":"obsolete"})))?;
    assert_eq!(resumed["result"], json!({"reason":"cursor_expired"}));
    Ok(())
}

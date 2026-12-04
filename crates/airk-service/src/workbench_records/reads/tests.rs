// SPDX-License-Identifier: Apache-2.0
//! Durable native page and continuation checks under production admission.

use super::*;
use crate::workbench_records::{ClassPolicy, RecordScope, WriteResult};
use airk_core::workbench_records::{RecordClass, RetentionMode, TrailEvent};
use anyhow::Context;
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
        list_project: None,
        trail_members: Default::default(),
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
fn workbench_trail_roster_matches_owner_and_browser_scope() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let owner = Owner::new()?;
    let mut scope = admitted_scope();
    let record_scope = RecordScope::new(scope.index, scope.roots.iter().copied());
    let repo = bind(&control)?;
    let mut rows = ROWS.lines();
    let visible = TrailEvent::decode(rows.next().context("launch fixture")?.as_bytes())?.draft();
    let mut scoped =
        TrailEvent::decode(rows.nth(2).context("located fixture")?.as_bytes())?.draft();
    assert!(scoped.event.locator().is_some());
    scoped.session_id = Incarnation::from_bytes([9; 16]).try_into()?;
    repo.append(&record_scope, visible.clone())?;
    repo.append(&record_scope, scoped.clone())?;

    let context =
        ReadAttemptContext::for_standalone_tools_call(TRAIL_SESSIONS_TOOL, Default::default());
    let browser = |scope: &Scope, caller| {
        owner.read(
            &control,
            scope,
            caller,
            TRAIL_SESSIONS_TOOL,
            Map::new(),
            &context,
        )
    };
    let full = browser(&scope, Caller::Browser)?;
    let native =
        owner.trail_sessions(&control, &scope, TrailSessionsQuery::default(), &|| Ok(()))?;
    assert_eq!(full, serde_json::to_value(native)?);
    let mut expected = [visible.session_id, scoped.session_id];
    expected.sort_unstable();
    assert_eq!(full["sessions"], json!(expected));
    assert_eq!(full["next_after"], Value::Null);
    assert_eq!(full["scan_limited"], false);

    scope.roots.clear();
    let narrowed = browser(&scope, Caller::Browser)?;
    assert_eq!(narrowed["sessions"], json!([visible.session_id]));
    assert!(browser(&scope, Caller::Loopback).is_err());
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

#[test]
fn workbench_project_list_titles_filters_and_cursor_fence() -> Result<()> {
    use airk_core::{
        index_catalog::{CatalogRevision, PathScope, ScopeAtom},
        workbench_records::{Authority, RecordBody, RecordDraft},
    };
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../../airk-core/tests/fixtures/workbench_reads/list-v1.json"
    ))?;
    let mut request: WorkList = serde_json::from_value(fixture["request"].clone())?;
    let temp = tempfile::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let owner = Owner::new()?;
    let repo = bind(&control)?;
    let mut scope = admitted_scope();
    scope.list_project = Some(WorkListProject {
        project_id: request.project_id,
        catalog_revision: CatalogRevision::INITIAL,
        atoms: scope
            .roots
            .iter()
            .map(|root| ScopeAtom {
                source_root_id: *root,
                kind: PathScope::Subtree,
                path: String::new(),
            })
            .collect(),
        whole_index: true,
    });
    let record_scope = RecordScope::new(scope.index, scope.roots.iter().copied());
    let draft = |suffix: u8| -> Result<RecordDraft> {
        Ok(RecordDraft {
            id: format!("000000000000000000000000000000{suffix:02x}").parse()?,
            index_id: scope.index,
            body: RecordBody::Decision {
                text: format!("Private decision {suffix}"),
                decided_by: "Release owner".into(),
                authority: Authority::Unverified,
                scope: "Fixture scope".into(),
                corrects: None,
                references: Vec::new(),
            },
        })
    };
    let WriteResult::Accepted(short) = repo.save_record(&record_scope, draft(0x15)?)? else {
        anyhow::bail!("expected short-lived record");
    };
    repo.set_policy(
        RecordClass::Decision,
        ClassPolicy {
            retention: RetentionMode::UntilRemoved,
            ..ClassPolicy::default_for(RecordClass::Decision)
        },
    )?;
    let WriteResult::Accepted(keep) = repo.save_record(&record_scope, draft(0x14)?)? else {
        anyhow::bail!("expected retained record");
    };
    let first_clock = u64::max(short.saved_at_ms, keep.saved_at_ms) + 1;
    let query = |scope: &Scope, request: &WorkList, access, now| {
        repo.read_snapshot(|mut snapshot| {
            snapshot.now_ms = now;
            serde_json::to_value(list::query(
                &owner.cursors,
                &snapshot,
                scope,
                access,
                request,
                &|| Ok(()),
            )?)
            .map_err(Into::into)
        })
    };
    let browser = WorkAccess::BrowserTitles;
    let preview = query(&scope, &request, browser, first_clock)?;
    assert_eq!(preview, fixture["browser_page"]);
    assert!(!preview.to_string().contains("Private decision"));
    let private = query(&scope, &request, WorkAccess::OwnerPrivate, first_clock)?;
    assert_eq!(
        private["result"]["records"][0]["record"]["full_text"]["body"]["text"],
        "Private decision 20"
    );

    request.retention = None;
    request.limit = Some(1);
    let page = query(&scope, &request, browser, first_clock)?;
    request.cursor = page["result"]["next_cursor"].as_str().map(str::to_owned);
    assert!(request.cursor.is_some());
    let later = short.retention.expires_at_ms.context("short lifetime")?;
    let next = query(&scope, &request, browser, later)?;
    assert_eq!(next["result"]["records"], json!([]));
    assert_eq!(next["result"]["next_cursor"], Value::Null);
    let expired = query(&scope, &request, WorkAccess::OwnerPrivate, later)?;
    assert_eq!(expired["result"], json!({"reason":"cursor_expired"}));
    let mut partial = scope;
    let project = partial.list_project.as_mut().unwrap();
    project.whole_index = false;
    project.atoms[0].path = "api".into();
    assert_eq!(
        query(&partial, &request, browser, later)?["result"],
        json!({"reason":"cursor_expired"})
    );
    request.cursor = None;
    assert_eq!(
        query(&partial, &request, browser, later)?["result"]["records"],
        json!([])
    );
    Ok(())
}

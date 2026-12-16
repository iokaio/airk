// SPDX-License-Identifier: Apache-2.0
//! Durable native page and continuation checks under production admission.

use super::*;
use crate::workbench_records::{ClassPolicy, RecordScope, WriteResult};
use airk_core::workbench_records::{RecordClass, RetentionMode, TrailEvent};
use anyhow::Context;
use serde_json::json;
use std::collections::BTreeMap;

#[test]
fn project_list_cursor_conceals_omitted_keys_and_rechecks_current_revision() -> Result<()> {
    use airk_core::{
        index_catalog::{CatalogRevision, PathScope, ScopeAtom},
        workbench_records::{Authority, RecordBody, RecordDraft},
    };

    let temp = airk_host::test_support::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let owner = Owner::new()?;
    let repo = bind(&control)?;
    let mut scope = admitted_scope();
    let root = *scope.roots.first().context("first fixture root")?;
    let second: IndexId = "idx_0000000000000000000000000000000b".parse()?;
    let project_id = "prj_0000000000000000000000000000000d".parse()?;
    let first_member = WorkListProject {
        project_id,
        catalog_revision: CatalogRevision::INITIAL,
        atoms: vec![ScopeAtom {
            source_root_id: root,
            kind: PathScope::Subtree,
            path: "api".into(),
        }],
        whole_index: false,
    };
    let second_member = WorkListProject {
        atoms: vec![ScopeAtom {
            source_root_id: root,
            kind: PathScope::Subtree,
            path: String::new(),
        }],
        whole_index: true,
        ..first_member.clone()
    };
    scope.list_project = Some(BTreeMap::from([
        (scope.index, first_member),
        (second, second_member),
    ]));
    let omitted: WorkbenchId = "ab1234567890abcdefabcdefabcdefab".parse()?;
    let through: WorkbenchId = "cd1234567890abcdefabcdefabcdefcd".parse()?;
    let mut now = 0;
    let mut saved_at_ms = 0;
    for (index, id) in [(scope.index, omitted), (second, through)] {
        let WriteResult::Accepted(receipt) = repo.save_record(
            &RecordScope::new(index, [root]),
            RecordDraft {
                id,
                index_id: index,
                body: RecordBody::Decision {
                    text: "Fixture secret".into(),
                    decided_by: "Fixture owner".into(),
                    authority: Authority::Unverified,
                    scope: "Fixture scope".into(),
                    corrects: None,
                    references: vec![],
                },
            },
        )?
        else {
            anyhow::bail!("failed to save fixture")
        };
        saved_at_ms = receipt.saved_at_ms;
        now = now.max(saved_at_ms + 1);
    }

    let mut request: WorkList = serde_json::from_value::<ProjectWorkList>(json!({
        "view":"project_list","project_id":project_id,"limit":1
    }))?
    .into();
    let query = |scope: &Scope, request: &WorkList| {
        repo.read_snapshot(|mut snapshot| {
            snapshot.now_ms = now;
            list::query(
                &owner.cursors,
                &snapshot,
                scope,
                WorkAccess::BrowserTitles,
                request,
                list::View::Project { grant_nonce: None },
                &|| Ok(()),
            )
        })
    };
    let first = query(&scope, &request)?;
    assert_eq!(
        first["result"]["records"],
        json!([{"status":"omitted","reason":"scope_unverifiable"}])
    );
    let cursor = first["result"]["next_cursor"]
        .as_str()
        .context("sealed cursor")?
        .to_owned();
    let (_, ciphertext) = cursor.split_once('.').context("encrypted cursor")?;
    let bytes = (0..ciphertext.len())
        .step_by(2)
        .map(|offset| u8::from_str_radix(&ciphertext[offset..offset + 2], 16))
        .collect::<Result<Vec<_>, _>>()?;
    for key in [
        omitted.to_string(),
        through.to_string(),
        scope.index.to_string(),
        second.to_string(),
    ] {
        assert!(
            !bytes
                .windows(key.len())
                .any(|window| window == key.as_bytes())
        );
    }
    request.cursor = Some(cursor.clone());
    let next = query(&scope, &request)?;
    // A titles-only row says when its record was saved and gives none of its text.
    assert_eq!(
        next["result"]["records"],
        json!([{
            "status":"found","index_id":second,"ref":{"class":"decision","id":through},
            "owner":"Fixture owner","saved_at_ms":saved_at_ms,
            "record":{"title":"Decision","decision_owner":"Fixture owner","citations":[],
                "locator":null,"full_text":null}
        }])
    );
    assert_eq!(next["result"]["next_cursor"], Value::Null);
    let members = scope.list_project.as_mut().context("project members")?;
    for member in members.values_mut() {
        member.catalog_revision = CatalogRevision::INITIAL.next()?;
    }
    assert_eq!(
        query(&scope, &request)?["result"],
        json!({"reason":"cursor_expired"})
    );
    for member in scope
        .list_project
        .as_mut()
        .context("project members")?
        .values_mut()
    {
        member.catalog_revision = CatalogRevision::INITIAL;
    }
    let (nonce, ciphertext) = cursor.split_once('.').context("encrypted cursor")?;
    let replacement = if ciphertext.starts_with('0') {
        '1'
    } else {
        '0'
    };
    request.cursor = Some(format!("{nonce}.{replacement}{}", &ciphertext[1..]));
    assert_eq!(
        query(&scope, &request)?["result"],
        json!({"reason":"cursor_expired"})
    );
    Ok(())
}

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
        exact_mcp_session: false,
    }
}

#[test]
fn workbench_partial_trail_reopens_only_its_exact_mcp_witness() -> Result<()> {
    use airk_core::{
        catalog_management::CatalogSource,
        evidence::RevisionEnvelope,
        identity::RevisionToken,
        index_catalog::{PathScope, ScopeAtom},
        service::ProjectRegistration,
        workbench_records::{MCP_TRAIL_SCHEMA, Observation},
    };

    let temp = airk_host::test_support::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let repo = bind(&control)?;
    let owner = Owner::new()?;
    let mut scope = admitted_scope();
    let source_root = *scope.roots.first().context("fixture root")?;
    scope.roots.clear();
    scope.exact_mcp_session = true;
    // The retained witness is unlocated. The path gate, which is exercised
    // separately by the evidence tests, must not substitute another scope.
    scope.trail_members.insert(
        scope.index,
        TrailMember {
            backing: ProjectRegistration::new("fixture".into(), "data".into(), "main".into())?,
            roots: vec![CatalogSource {
                id: source_root,
                index_id: scope.index,
                canonical_path: "fixture".into(),
                owner: true,
                enabled: true,
                aliases: Vec::new(),
            }],
            whole_roots: Default::default(),
            paths: Some(vec![ScopeAtom {
                source_root_id: source_root,
                kind: PathScope::Exact,
                path: "NOTICE".into(),
            }]),
        },
    );
    let record_scope = RecordScope::new(scope.index, []);
    let mut wire: Value = serde_json::from_str(ROWS.lines().next().context("launch fixture")?)?;
    let launch = TrailEvent::decode(&serde_json::to_vec(&wire)?)?;
    assert!(matches!(
        repo.append(&record_scope, launch.draft())?,
        WriteResult::Accepted(_)
    ));

    let context =
        ReadAttemptContext::for_standalone_tools_call(TRAIL_QUERY_TOOL, Default::default());
    let read = |scope: &Scope| -> Result<TrailPage> {
        let value = owner.read(
            &control,
            scope,
            Caller::Owner,
            TRAIL_QUERY_TOOL,
            Map::from_iter([("session".into(), json!(launch.session_id))]),
            &context,
        )?;
        let outcome: TrailQueryResult = serde_json::from_value(value)?;
        let TrailQueryOutcome::Page(page) = outcome.result else {
            anyhow::bail!("expected the exact retained trail page");
        };
        Ok(*page)
    };
    assert_eq!(read(&scope)?.session_id, None);

    let revision = RevisionToken {
        incarnation: Incarnation::from_bytes([4; 16]),
        generation: 6,
        revision: Sha256Digest::from_bytes([9; 32]),
    };
    wire["id"] = json!("00000000000000000000000000000100");
    wire["schema"] = json!(MCP_TRAIL_SCHEMA);
    wire["witness"]["kind"] = json!("workbench_host");
    wire["witness"]["client"] = json!("codex");
    wire["witness"]["observation_id"] = json!("000000000000000000000000000000ff");
    wire["publication"] = json!(revision);
    wire["event"] = json!({
        "kind":"mcp_read", "tool":"airk_help",
        "arguments_sha256":"12".repeat(32), "scope_identity":scope.identity,
        "catalog_revision":17,
        "publications":{"authority":"45".repeat(32),"observed_from_unix_ms":7,
            "observed_to_unix_ms":8,"members":[{"index_id":scope.index,"state":"published",
                "publication":RevisionEnvelope::new("fixture".into(),revision)}]},
        "result_sha256":"56".repeat(32),"citations":[]
    });
    wire["event"]["scope_identity"] = json!(Sha256Digest::from_bytes([5; 32]));
    let other_scope = TrailEvent::decode(&serde_json::to_vec(&wire)?)?;
    assert!(matches!(
        repo.append(&record_scope, other_scope.draft())?,
        WriteResult::Accepted(_)
    ));
    assert_eq!(read(&scope)?.session_id, None);

    wire["id"] = json!("00000000000000000000000000000101");
    wire["witness"]["observation_id"] = json!("000000000000000000000000000000fe");
    wire["event"]["scope_identity"] = json!(scope.identity);
    let witness = TrailEvent::decode(&serde_json::to_vec(&wire)?)?;
    assert!(matches!(
        repo.append(&record_scope, witness.draft())?,
        WriteResult::Accepted(_)
    ));
    let restored = read(&scope)?;
    assert_eq!(restored.session_id, Some(launch.session_id));
    assert_eq!(restored.events.len(), 1);
    assert!(
        matches!(&restored.events[0].row.event, Observation::McpRead(read)
        if read.tool == "airk_help")
    );
    scope.identity = Sha256Digest::from_bytes([3; 32]);
    assert_eq!(read(&scope)?.session_id, None);
    let member = &scope.trail_members[&scope.index];
    assert!(member.allows_path(source_root, "NOTICE", true));
    assert!(!member.allows_path(source_root, "OTHER", true));
    assert!(!member.allows_path(source_root, "NOTICE", false));
    Ok(())
}

#[test]
fn workbench_trail_pages_keep_the_first_fence_and_fail_changed_scope() -> Result<()> {
    let temp = airk_host::test_support::tempdir()?;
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
    let temp = airk_host::test_support::tempdir()?;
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
    let temp = airk_host::test_support::tempdir()?;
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
    let temp = airk_host::test_support::tempdir()?;
    let control = temp.path().join("control");
    airk_ipc::endpoint::prepare_root(&control)?;
    let owner = Owner::new()?;
    let repo = bind(&control)?;
    let mut scope = admitted_scope();
    scope.list_project = Some(BTreeMap::from([(
        scope.index,
        WorkListProject {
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
        },
    )]));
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
                list::View::Index,
                &|| Ok(()),
            )?)
            .map_err(Into::into)
        })
    };
    let browser = WorkAccess::BrowserTitles;
    let preview = query(&scope, &request, browser, first_clock)?;
    assert_eq!(preview, fixture["browser_page"]);
    assert!(!preview.to_string().contains("Private decision"));
    assert!(!preview.to_string().contains("saved_at_ms"));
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
    let project = partial
        .list_project
        .as_mut()
        .unwrap()
        .get_mut(&partial.index)
        .unwrap();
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

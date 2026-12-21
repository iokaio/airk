// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use crate::contract::{ExitClass, reads::read_base};
use airk_core::{
    read_attempt::ReadClock,
    service::{JobState, ProjectRegistration, RegisteredProject},
    service_maintenance::{ItemPhase, PlanCounts},
    service_progress::ProgressSchema,
};
use clap::Parser;
use std::num::NonZeroU64;

fn attempt() -> ReadAttemptBudget {
    ReadAttemptBudget {
        schema: 1,
        request_id: Incarnation::from_bytes([1; 16]),
        clock: ReadClock::UnixMonotonic,
        expires_monotonic_ns: 6_000_000_000,
        remaining_ns: 5_000_000_000,
        native_retry_expires_monotonic_ns: None,
    }
}

/// What the service reports for one folder, cut to the fields the text uses.
fn index_document(files: u64) -> Value {
    json!({"schema": "airk.index.status/3", "files": files,
        "freshness": {"index_id": DOCS, "describes": "folder", "state": "changes_detected",
            "reason": "unwatched", "checked_unix_ms": 5, "changes": files},
        "discovery_readiness": {"state": "ready"}})
}

fn tool(document: Value) -> Reply {
    Ok(ControlResponse::ToolResult {
        result: json!({"content": [], "structuredContent": document}),
    })
}

fn progress(index: &str, paused: bool, queued: usize) -> Reply {
    Ok(ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(index),
        observation: None,
        pending_job: None,
        queued_jobs: vec![job(7, index, JobState::Pending); queued],
        queue_truncated: Some(false),
        project_paused: Some(paused),
        pending_paused: None,
        observed_unix_ms: Some(5),
    })
}

fn watching(index: &str, enabled: bool) -> Reply {
    Ok(ControlResponse::Watch {
        project: binding(index),
        observation: watch(enabled),
    })
}

#[test]
fn status_keeps_the_native_documents_of_each_folder() {
    let native = Library::new()
        .script(
            "tools_call",
            [tool(index_document(12)), tool(index_document(3))],
        )
        .script(
            "progress",
            [progress(PAYMENTS, false, 1), progress(DOCS, true, 0)],
        )
        .script("watch", [watching(PAYMENTS, true), watching(DOCS, false)]);
    let folders = folders_of(&native, "Everything");
    let shown = status(&native, &folders, &attempt()).unwrap();
    assert_eq!(
        shown.text,
        "Payments\n  Files: 12\n  Freshness: changes detected, 12 changed files\n  Index: ready\n  Watching: on\n  Waiting jobs: 1\n\
         Docs\n  Files: 3\n  Freshness: changes detected, 3 changed files\n  Index: ready\n  Watching: off\n  Indexing: paused\n"
    );
    let shown = data(Ok(shown));
    let row = &shown["folders"][1];
    assert_eq!(
        (&row["index_id"], &row["name"]),
        (&json!(DOCS), &json!("Docs"))
    );
    assert_eq!(row["index_status"], index_document(3));
    assert_eq!(row["progress"]["project_paused"], true);
    assert_eq!(row["watch"]["enabled"], false);
    assert_eq!(row["watch"]["configured_roots"], 1);
    // Exactly one folder is asked per call, as its owner. An open selection
    // would be an agent's read, which a folder without MCP access refuses.
    let asked = native.changes.borrow()[0]["tools_call"].clone();
    assert_eq!(asked["tool"], "airk_status");
    assert_eq!(
        asked["selection"],
        json!({"project": {"binding": binding(PAYMENTS)}})
    );
    assert_eq!(asked["usage_client"], "cli");
}

/// One folder that cannot be read fails the command, which keeps the others.
#[test]
fn a_status_failure_keeps_the_rows_before_it() {
    let refused = Ok(ControlResponse::ToolResult {
        result: json!({"isError": true, "content": [],
            "structuredContent": {"error": {"code": "INDEX_UNAVAILABLE"}}}),
    });
    let native = Library::new()
        .script("tools_call", [tool(index_document(12)), refused])
        .script("progress", [progress(PAYMENTS, false, 0)])
        .script("watch", [watching(PAYMENTS, true)]);
    let folders = folders_of(&native, "Everything");
    let failure = status(&native, &folders, &attempt()).err().unwrap();
    assert_eq!(failure.class, ExitClass::Refused);
    assert_eq!(failure.error.code, "index_unavailable");
    assert!(failure.error.message.contains("Docs"));
    let kept = failure.data.unwrap().into_value();
    assert_eq!(kept["folders"].as_array().unwrap().len(), 1);
    assert_eq!(kept["folders"][0]["name"], "Payments");
}

#[test]
fn a_worker_that_did_not_start_tells_the_owner_to_restore_storage_access() {
    let expected = json!({
        "code": "worker_start_exhausted",
        "retryable": false,
        "message": "The index status of Docs is not available. Restore access to the folder and its index storage, then use Restart project to retry. If the worker still fails to start, review its startup log."
    });
    for refusal in [
        ControlResponse::Failure {
            code: "worker_start_exhausted".into(),
        },
        ControlResponse::ToolResult {
            result: json!({"isError": true, "structuredContent": {"error": {
                "code": "worker_start_exhausted", "retryable": false
            }}}),
        },
    ] {
        let native = Library::new().script("tools_call", [Ok(refusal)]);
        let folders = folders_of(&native, "Docs");
        let failure = status(&native, &folders, &attempt()).err().unwrap();
        assert_eq!(failure.class, ExitClass::Refused);
        assert_eq!(serde_json::to_value(&failure.error).unwrap(), expected);
    }
}

/// A busy index answers with its own retry hint, which the command keeps.
#[test]
fn a_busy_index_status_can_be_tried_again() {
    let hint = json!({"status": "retry", "retryable": true, "code": "selection_busy",
        "retry_after_ms": 25, "action": "repeat_same_request"});
    // The worker's own envelope, and the same body with a structured copy.
    for result in [
        json!({"isError": true, "content": [{"type": "text", "text": hint.to_string()}]}),
        json!({"isError": true, "content": [], "structuredContent": hint}),
    ] {
        let native =
            Library::new().script("tools_call", [Ok(ControlResponse::ToolResult { result })]);
        let folders = folders_of(&native, "Docs");
        let failure = status(&native, &folders, &attempt()).err().unwrap();
        assert_eq!(failure.class, ExitClass::Refused);
        assert_eq!(
            serde_json::to_value(&failure.error).unwrap(),
            json!({"code": "selection_busy", "retryable": true, "retry_after_ms": 25,
                "message": "The index of Docs is busy. Try again."})
        );
    }
}

fn prepared(byte: u8, index: &str) -> Reply {
    Ok(ControlResponse::ClientRequestPrepared {
        nonce: Incarnation::from_bytes([byte; 16]),
        project: binding(index),
        kind: JobKind::Index,
        duplicate: false,
    })
}

fn queued(byte: u8, index: &str, state: JobState) -> Reply {
    Ok(ControlResponse::Job {
        job: job(byte, index, state),
    })
}

fn forgotten() -> Reply {
    Ok(ControlResponse::Stopping)
}

/// Every request is saved before the first is submitted.
#[test]
fn refresh_saves_every_request_before_it_submits_one() {
    let native = Library::new()
        .script(
            "client_request_prepare",
            [prepared(1, PAYMENTS), prepared(2, DOCS)],
        )
        .script(
            "client_request_submit",
            [
                queued(1, PAYMENTS, JobState::Pending),
                queued(2, DOCS, JobState::Running),
            ],
        )
        .script("client_request_forget", [forgotten(), forgotten()]);
    let folders = folders_of(&native, "Everything");
    native.methods.borrow_mut().clear();
    let answer = refresh(&native, &folders, None, &mut |_| panic!("no waiting")).unwrap();
    assert_eq!(
        answer.text,
        format!(
            "Payments: {} waiting\nDocs: {} running\n",
            "01".repeat(32),
            "02".repeat(32)
        )
    );
    assert_eq!(
        data(Ok(answer)),
        json!({"folders": [
            {"index_id": PAYMENTS, "name": "Payments",
                "job": job_row(1, PAYMENTS, "pending"), "request_nonce": "01".repeat(16)},
            {"index_id": DOCS, "name": "Docs",
                "job": job_row(2, DOCS, "running"), "request_nonce": "02".repeat(16)},
        ]})
    );
    assert_eq!(
        *native.methods.borrow(),
        [
            "request_epoch",
            "client_request_prepare",
            "request_epoch",
            "client_request_prepare",
            "client_request_submit",
            "client_request_forget",
            "client_request_submit",
            "client_request_forget",
        ]
    );
    let saved = &native.changes.borrow()[0]["client_request_prepare"];
    assert_eq!(saved["request"]["enqueue"]["kind"], "index");
    assert_eq!(saved["request"]["enqueue"]["project"], "a1".repeat(32));
}

#[test]
fn a_refused_folder_starts_no_job_at_all() {
    let native = Library::new()
        .script(
            "client_request_prepare",
            [prepared(1, PAYMENTS), failure("client_journal_full")],
        )
        .script("client_request_forget", [forgotten()]);
    let folders = folders_of(&native, "Everything");
    assert_eq!(
        refusal_of(refresh(&native, &folders, None, &mut |_| {})),
        (ExitClass::Refused, "client_journal_full".into())
    );
    assert_eq!(native.count("client_request_submit"), 0);
    assert_eq!(
        native.changes.borrow().last().unwrap(),
        &json!({"client_request_forget": {"nonce": "01".repeat(16)}})
    );
}

/// A key of another catalog never carries this folder's binding.
#[test]
fn a_replaced_library_starts_no_index_work() {
    let other = || {
        Library::new().script(
            "request_epoch",
            [Ok(ControlResponse::RequestEpoch {
                namespace: Incarnation::from_bytes([3; 16]),
                epoch: 1,
            })],
        )
    };
    let unavailable = (ExitClass::Refused, "scoped_read_unavailable".into());
    let native = other();
    let docs = folders_of(&native, "Docs");
    assert_eq!(
        refusal_of(refresh(&native, &docs, None, &mut |_| {})),
        unavailable
    );
    let native = other();
    assert_eq!(
        refusal_of(rebuild(&native, &docs[0], None, &mut |_| {})),
        unavailable
    );
    assert!(native.changes.borrow().is_empty());
}

/// A lost answer to a submit says how to look, and keeps the request saved.
#[test]
fn a_lost_submit_keeps_what_was_queued() {
    let native = Library::new()
        .script(
            "client_request_prepare",
            [prepared(1, PAYMENTS), prepared(2, DOCS)],
        )
        .script(
            "client_request_submit",
            [queued(1, PAYMENTS, JobState::Pending), lost()],
        )
        .script("client_request_forget", [forgotten()]);
    let folders = folders_of(&native, "Everything");
    let failure = refresh(&native, &folders, None, &mut |_| {}).err().unwrap();
    assert_eq!(failure.class, ExitClass::OutcomeUnknown);
    assert_eq!(
        failure.error.hint,
        Some(format!("airk job list --in {DOCS}"))
    );
    let kept = failure.data.unwrap().into_value();
    assert_eq!(kept["folders"].as_array().unwrap().len(), 1);
    assert_eq!(native.count("client_request_forget"), 1);
}

#[test]
fn refresh_can_wait_for_every_job() {
    let native = Library::new()
        .script(
            "client_request_prepare",
            [prepared(1, PAYMENTS), prepared(2, DOCS)],
        )
        .script(
            "client_request_submit",
            [
                queued(1, PAYMENTS, JobState::Pending),
                queued(2, DOCS, JobState::Pending),
            ],
        )
        .script("client_request_forget", [forgotten(), forgotten()])
        .script(
            "job",
            [
                queued(1, PAYMENTS, JobState::Succeeded),
                queued(2, DOCS, JobState::Canceled),
            ],
        );
    let folders = folders_of(&native, "Everything");
    let failure = refresh(&native, &folders, Some(None), &mut |_| {})
        .err()
        .unwrap();
    assert_eq!(failure.error.code, "job_canceled");
    let kept = failure.data.unwrap().into_value();
    assert_eq!(kept["folders"][0]["job"]["state"], "succeeded");
    assert_eq!(kept["folders"][1]["name"], "Docs");
    assert_eq!(kept["folders"][1]["job"]["state"], "canceled");
}

fn plan(phase: PlanPhase, outcome: Option<PlanOutcome>) -> MaintenancePlan {
    MaintenancePlan {
        engine: Sha256Digest::from_bytes([8; 32]),
        id: Sha256Digest::from_bytes([9; 32]),
        operation: RepairOperation::Rebuild,
        all_registered: false,
        phase,
        paused: false,
        counts: PlanCounts::default(),
        preview_digest: Some(Sha256Digest::from_bytes([7; 32])),
        outcome,
        created_unix_ms: 1,
        updated_unix_ms: 2,
    }
}

fn planned(phase: PlanPhase, outcome: Option<PlanOutcome>) -> Reply {
    Ok(ControlResponse::Plan {
        plan: plan(phase, outcome),
    })
}

fn items(phase: PlanPhase, outcome: Option<PlanOutcome>, code: Option<&str>) -> Reply {
    Ok(ControlResponse::PlanItems {
        page: PlanPage {
            plan: plan(phase, outcome),
            items: vec![PlanItem {
                project: binding(DOCS),
                phase: if code.is_some() {
                    ItemPhase::Failed
                } else {
                    ItemPhase::Running
                },
                inspection_job: None,
                inspection: None,
                action: Some(RepairOperation::Rebuild),
                availability: None,
                explicit_fallback_required: false,
                action_job: None,
                outcome: None,
                code: code.map(str::to_owned),
                cleanup_pending: false,
                result_revision: None,
                progress: None,
            }],
            after: None,
        },
    })
}

#[test]
fn rebuild_reviews_a_plan_of_one_folder_and_starts_it() {
    let native = Library::new()
        .script("plan_create", [planned(PlanPhase::Planning, None)])
        .script(
            "plan",
            [
                Ok(ControlResponse::Retry(ManagementRetry {
                    code: "registry_busy".into(),
                    retry_after_ms: NonZeroU64::new(30).unwrap(),
                })),
                planned(PlanPhase::Ready, None),
            ],
        )
        .script("plan_execute", [planned(PlanPhase::Running, None)])
        .script("plan_items", [items(PlanPhase::Running, None, None)]);
    let docs = folders_of(&native, "Docs").remove(0);
    let mut pauses = Vec::new();
    let answer = rebuild(&native, &docs, None, &mut |time| {
        pauses.push(time.as_millis())
    })
    .unwrap();
    assert_eq!(
        answer.text,
        format!("Rebuilding Docs. Check it with: airk index status --in {DOCS}")
    );
    let document = data(Ok(answer));
    assert_eq!(document["plan"]["phase"], "running");
    assert_eq!(document["items"][0]["project"], "a2".repeat(32));
    assert_eq!(pauses, [500, 30, 500]);
    let changes = native.changes.borrow();
    let asked = |name: &str| changes.iter().find_map(|change| change.get(name)).unwrap();
    assert_eq!(
        asked("plan_create")["request"],
        json!({"selection": {"selected": ["a2".repeat(32)]}, "operation": "rebuild"})
    );
    assert_eq!(
        *asked("plan_execute"),
        json!({"id": "09".repeat(32), "preview": "07".repeat(32), "allow_fallback": false})
    );
}

#[test]
fn a_rebuild_that_did_not_succeed_is_a_failure() {
    let run = |outcome, code: Option<&str>| {
        let native = Library::new()
            .script("plan_create", [planned(PlanPhase::Ready, None)])
            .script(
                "plan_execute",
                [planned(PlanPhase::Finished, Some(outcome))],
            )
            .script(
                "plan_items",
                [items(PlanPhase::Finished, Some(outcome), code)],
            );
        let docs = folders_of(&native, "Docs").remove(0);
        rebuild(&native, &docs, Some(None), &mut |_| {})
    };
    let failed = run(PlanOutcome::PartialFailure, Some("no_space"))
        .err()
        .unwrap();
    assert_eq!(failed.class, ExitClass::Refused);
    assert_eq!(failed.error.code, "job_failed");
    assert_eq!(failed.error.message, "The rebuild failed: no_space.");
    assert_eq!(
        failed.data.unwrap().into_value()["plan"]["outcome"],
        "partial_failure"
    );
    assert_eq!(
        refusal_of(run(PlanOutcome::Canceled, None)).1,
        "job_canceled"
    );
    assert_eq!(
        run(PlanOutcome::Succeeded, None).unwrap().text,
        "Rebuilt Docs."
    );
}

fn inspected() -> Value {
    json!({
        "worker": {"service": "0a".repeat(16), "worker": "0d".repeat(16),
            "project": "a2".repeat(32), "fencing_generation": 3},
        "current_fencing_generation": 3, "job": "0b".repeat(32), "observed_unix_ms": 5,
        "snapshot": {
            "schema": "airk.index.inspection/2", "project": "a2".repeat(32),
            "incarnation": "0c".repeat(16), "publication": null, "settings_digest": null,
            "index_state": "ready", "source_state": "available",
            "recovery_required": false, "indexed_files": 1200, "discovery": null,
            "failure": null, "storage": {
                "collection_used_bytes": 1, "collection_reserved_bytes": 2,
                "collection_limit_bytes": 3, "root_available_bytes": 4,
                "physical_available_growth_bytes": 42_949_672_960_u64,
                "replacement_estimate_bytes": 1_288_490_189_u64,
            },
        },
    })
}

/// The preview answers with the plan, its disk cost and its items, executes
/// nothing and leaves no plan behind: the service keeps only four.
#[test]
fn a_rebuild_preview_shows_the_cost_and_starts_nothing() {
    let Ok(ControlResponse::PlanItems { mut page }) = items(PlanPhase::Ready, None, None) else {
        unreachable!()
    };
    page.items[0].inspection = Some(serde_json::from_value(inspected()).unwrap());
    let native = Library::new()
        .script(
            "plan_create",
            [
                // The service made room for the plan, which ends the epoch.
                failure("maintenance_key_expired"),
                planned(PlanPhase::Planning, None),
            ],
        )
        .script("plan", [planned(PlanPhase::Ready, None)])
        .script("plan_items", [Ok(ControlResponse::PlanItems { page })])
        .script("plan_cancel", [planned(PlanPhase::Canceling, None)]);
    let docs = folders_of(&native, "Docs").remove(0);
    let answer = preview_rebuild(&native, &docs, &mut |_| {}).unwrap();
    assert_eq!(
        answer.text,
        format!(
            "Rebuild of Docs. This is a preview: nothing was changed.\n\
             \x20 Files in the index now: 1200\n\
             \x20 Disk space for the new index: about 1.2 GiB\n\
             \x20 Free for it: 40.0 GiB\n\
             The old index answers until the new one is ready.\n\
             Start it with: airk index rebuild --in {DOCS}\n"
        )
    );
    let document = data(Ok(answer));
    assert_eq!(document["plan"]["phase"], "ready");
    assert_eq!(
        document["items"][0]["inspection"]["snapshot"]["storage"]["replacement_estimate_bytes"],
        1_288_490_189_u64
    );
    assert_eq!(native.count("plan_execute"), 0);
    assert_eq!(native.count("plan_cancel"), 1);
    assert_eq!(native.count("plan_create"), 2);
}

/// A plan that no command will start is canceled, and the message says that
/// nothing was rebuilt.
#[test]
fn a_plan_that_is_not_started_is_not_left_behind() {
    let native = Library::new()
        .script("plan_create", [planned(PlanPhase::Planning, None)])
        .script("plan", [lost()])
        .script("plan_cancel", [planned(PlanPhase::Canceling, None)]);
    let docs = folders_of(&native, "Docs").remove(0);
    assert!(rebuild(&native, &docs, None, &mut |_| {}).is_err());
    assert_eq!(
        (native.count("plan_execute"), native.count("plan_cancel")),
        (0, 1)
    );

    let native = Library::new()
        .script("plan_create", [planned(PlanPhase::Ready, None)])
        .script("plan_execute", [failure("plan_stale")])
        .script("plan_cancel", [planned(PlanPhase::Canceling, None)]);
    assert_eq!(
        refusal_of(rebuild(&native, &docs, None, &mut |_| {})).1,
        "plan_stale"
    );
    assert_eq!(native.count("plan_cancel"), 1);

    // An unknown outcome is not canceled: the rebuild may be running.
    let native = Library::new()
        .script("plan_create", [planned(PlanPhase::Ready, None)])
        .script("plan_execute", [lost()]);
    let failure = rebuild(&native, &docs, None, &mut |_| {}).err().unwrap();
    assert_eq!(failure.class, ExitClass::OutcomeUnknown);
    assert_eq!(native.count("plan_cancel"), 0);
}

#[test]
fn a_preview_takes_no_wait() {
    let line = |rest: &[&str]| {
        super::super::super::Cli::try_parse_from(
            ["airk", "index", "rebuild", "--in", "Docs"]
                .iter()
                .chain(rest),
        )
        .is_ok()
    };
    assert!(line(&["--preview", "--json"]));
    assert!(!line(&["--preview", "--wait"]));
    assert!(!line(&["--preview", "--wait", "--timeout", "1m"]));
}

#[test]
fn sizes_read_as_binary_units() {
    for (bytes, words) in [
        (0, "0 bytes"),
        (1023, "1023 bytes"),
        (1024, "1.0 KiB"),
        (1536, "1.5 KiB"),
        (1_048_576, "1.0 MiB"),
        (5_497_558_138_880, "5.0 TiB"),
        (u64::MAX, "16777216.0 TiB"),
    ] {
        assert_eq!(size(bytes), words);
    }
}

/// The rebuild goes on when the wait ends.
#[test]
fn a_rebuild_wait_that_ends_first_is_retryable() {
    let native = Library::new()
        .script("plan_create", [planned(PlanPhase::Ready, None)])
        .script("plan_execute", [planned(PlanPhase::Running, None)]);
    let docs = folders_of(&native, "Docs").remove(0);
    let failure = rebuild(&native, &docs, Some(Some(Instant::now())), &mut |_| {})
        .err()
        .unwrap();
    assert_eq!(failure.error.code, "job_wait_timeout");
    assert!(failure.error.retryable);
}

/// Rebuild and watch act on one folder; a group is refused before any change.
#[test]
fn a_group_is_not_one_folder() {
    let native = Library::new();
    let library = Catalog::read(&native).unwrap();
    let failure = one(&library, &read_base("Everything").unwrap())
        .err()
        .unwrap();
    assert_eq!(failure.class, ExitClass::Usage);
    assert_eq!(failure.error.code, "folder_required");
    assert_eq!(
        failure.error.hint,
        Some(format!("airk group show {EVERYTHING}"))
    );
    assert_eq!(
        one(&library, &read_base("Docs").unwrap()).unwrap().name,
        "Docs"
    );
}

fn registered(index: &str, paused: bool) -> Reply {
    Ok(ControlResponse::Registered {
        project: RegisteredProject {
            registration: ProjectRegistration {
                binding: binding(index),
                root: "/work/x".into(),
                data_root: "/airk/x".into(),
                collection: "default".into(),
            },
            paused,
            fencing_generation: 1,
        },
    })
}

#[test]
fn pause_and_resume_answer_for_each_folder() {
    let native = Library::new().script(
        "pause",
        [
            registered(PAYMENTS, true),
            registered(DOCS, true),
            registered(PAYMENTS, false),
            lost(),
        ],
    );
    let base = read_base("Everything").unwrap();
    let paused = set_paused(&native, &base, true).unwrap();
    assert_eq!(
        paused.text,
        "Payments: indexing paused\nDocs: indexing paused\n"
    );
    let paused = data(Ok(paused));
    assert_eq!(paused["folders"][1]["index_id"], DOCS);
    assert_eq!(paused["folders"][0]["reply"]["project"]["paused"], true);
    let failure = set_paused(&native, &base, false).err().unwrap();
    assert_eq!(failure.class, ExitClass::OutcomeUnknown);
    let kept = failure.data.unwrap().into_value();
    assert_eq!(kept["folders"].as_array().unwrap().len(), 1);
    assert_eq!(
        native.changes.borrow()[3],
        json!({"pause": {"project": "a2".repeat(32), "paused": false}})
    );
}

/// Index work never starts for a part of a folder.
#[test]
fn a_partial_group_pauses_nothing() {
    let native = Library::new();
    assert_eq!(
        refusal_of(set_paused(&native, &read_base("Specs").unwrap(), true)).1,
        "partial_group"
    );
    assert!(native.changes.borrow().is_empty());
}

#[test]
fn watch_changes_one_folder() {
    let native = Library::new().script(
        "configure_watch",
        [watching(DOCS, false), failure("unknown_project")],
    );
    let docs = folders_of(&native, "Docs").remove(0);
    let off = set_watch(&native, &docs, false).unwrap();
    assert_eq!(off.text, "Docs: watching off");
    let off = data(Ok(off));
    assert_eq!(off["index_id"], DOCS);
    assert_eq!(off["reply"]["observation"]["enabled"], false);
    assert_eq!(
        refusal_of(set_watch(&native, &docs, true)),
        (ExitClass::Refused, "unknown_project".into())
    );
    assert_eq!(
        native.changes.borrow()[0],
        json!({"configure_watch": {"project": "a2".repeat(32), "enabled": false}})
    );
}

/// A status without a count says so in words.
#[test]
fn a_status_without_a_file_count_names_it_unknown() {
    let mut document = index_document(1);
    document["files"] = Value::Null;
    let native = Library::new()
        .script("tools_call", [tool(document)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, false)]);
    let shown = status(&native, &folders_of(&native, "Docs"), &attempt()).unwrap();
    assert!(shown.text.starts_with("Docs\n  Files: unknown\n"));
}

fn purged(native: &Library, folder: &str, step: Step, input: &str) -> (Outcome, String) {
    let mut shown = Vec::new();
    let mut terminal = Terminal {
        input: &mut input.as_bytes(),
        output: &mut shown,
    };
    let outcome = purge_index(native, step, &mut terminal, folder);
    (outcome, String::from_utf8(shown).unwrap())
}

/// A library whose folder Docs was removed and left its index.
fn removed_docs() -> Library {
    let native = Library::new();
    let mut indexes = native.indexes.borrow_mut();
    indexes[1].tombstone = true;
    indexes[1].index_data = Some(RemovedIndexData::Retained);
    drop(indexes);
    native
}

/// The purge names every storage folder with its size, and wants the name of
/// the folder before it sends anything.
#[test]
fn a_purge_shows_what_it_deletes_and_asks_for_the_name() {
    let native = removed_docs();
    let proposal = "Delete the index and the usage counts of the removed folder Docs\n  Stored in: /airk/Docs (512 bytes in 1 file)\n  Stored in: /old/Docs (at least 5.5 MiB in 1200 files)\n  Your files stay. To search the folder again, add it, and AIRK builds a new index.\n";
    let (declined, shown) = purged(&native, "Docs", Step::Ask, "yes\n");
    assert!(shown.starts_with(proposal), "{shown}");
    assert!(shown.ends_with("Type \"Docs\" to apply this change: "));
    assert_eq!(refusal_of(declined).1, "review_declined");

    let previewed = data(purged(&native, DOCS, Step::Preview, "").0);
    assert_eq!(previewed["confirm"], "Docs");
    assert_eq!(
        previewed["preview"]["retained_index"][1]["complete"], false,
        "a script sees that the second size is a lower bound"
    );
    let apply = |confirm: Option<&str>| Step::Apply {
        id: Box::new(previewed["request_id"].as_str().unwrap().parse().unwrap()),
        confirm: confirm.map(str::to_owned),
    };
    for wrong in [None, Some("docs"), Some(DOCS)] {
        assert_eq!(
            refusal_of(purged(&native, DOCS, apply(wrong), "").0),
            (ExitClass::Refused, "confirmation_mismatch".into())
        );
    }
    assert!(native.changes.borrow().is_empty());

    let done = purged(&native, DOCS, apply(Some("Docs")), "").0.unwrap();
    assert_eq!(
        done.text,
        "Applied.\nAIRK deletes the index and this folder's usage counts in the background."
    );
    {
        let sent = native.changes.borrow();
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0]["catalog_apply"]["request"]["operation"],
            json!({"operation": "purge_index", "id": DOCS, "expected_definition_revision": 3})
        );
    }
    // The same command again finds its receipt and deletes nothing twice.
    let again = purged(&native, DOCS, apply(Some("Docs")), "").0.unwrap();
    assert!(again.text.starts_with("Already applied."));
    assert_eq!(native.count("catalog_apply"), 1);
}

/// A name must mean exactly one removed folder. A folder in the library keeps
/// its index.
#[test]
fn a_purge_takes_only_a_removed_folder() {
    let native = removed_docs();
    for (folder, code) in [
        ("Payments", "index_not_removed"),
        (PAYMENTS, "index_not_removed"),
        ("Letters", "scope_name_unknown"),
        ("Everything", "scope_name_unknown"),
    ] {
        let refusal = refusal_of(purged(&native, folder, Step::Preview, "").0);
        assert_eq!(refusal, (ExitClass::Refused, code.into()), "{folder}");
    }
    let mut indexes = native.indexes.borrow_mut();
    indexes[0].tombstone = true;
    indexes[0].name = "Docs".into();
    drop(indexes);
    let failure = purged(&native, "Docs", Step::Preview, "").0.err().unwrap();
    assert_eq!(failure.error.code, "scope_name_ambiguous");
    assert!(failure.error.message.contains(DOCS) && failure.error.message.contains(PAYMENTS));
    assert!(purged(&native, DOCS, Step::Preview, "").0.is_ok());
    assert!(native.changes.borrow().is_empty());
}

/// Why an index gave no evidence, as `airk mcp test` says it.
#[test]
fn the_cause_of_missing_evidence_is_a_waiting_job_or_no_index() {
    let never = || {
        let mut document = index_document(0);
        document["freshness"] = json!({"describes": "folder", "state": "unknown",
            "reason": "never_indexed", "checked_unix_ms": 5});
        tool(document)
    };
    for (queued, status, expected) in [
        (1, None, Some(IndexCause::Pending)),
        (0, Some(never()), Some(IndexCause::Missing)),
        (0, Some(tool(index_document(12))), None),
    ] {
        let native = Library::new()
            .script("progress", [progress(PAYMENTS, false, queued)])
            .script("tools_call", status);
        let library = Catalog::read(&native).unwrap();
        let folder = library.entry(library.by_id(PAYMENTS.parse().unwrap()).unwrap());
        assert_eq!(cause(&native, &folder, &attempt()), expected);
    }
}

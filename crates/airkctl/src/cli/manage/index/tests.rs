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

/// The text of `airk index status` for one folder in each combined state. The
/// status, the work and the watch state are three reads.
#[test]
fn the_watch_note_fits_the_state_of_the_folder() {
    const LIMIT: &str = "AIRK cannot watch all of this folder because it is over a watch limit.";
    const NOW: &str = "AIRK cannot watch all of this folder right now.";
    const NATIVE: &str = "AIRK updates this folder when files change, but it cannot confirm that it saw every change.";
    let checks = |fact: &str| Some(format!("{fact} AIRK checks it from time to time."));
    let refresh = || Some(format!("{NATIVE} Refresh this folder to be sure."));
    let limit = (
        WatchBackend::Native,
        Some(WatchFailure::ProjectDirectoryLimit),
    );
    let fallback = (
        WatchBackend::PeriodicFallback,
        Some(WatchFailure::BackendUnavailable),
    );
    let native = (WatchBackend::Native, None);
    let polled = json!({"state": "unknown", "reason": "polled", "last_reconciled_unix_ms": 5});
    let damaged = json!({"state": "unknown", "reason": "polled", "failure": "index_damaged"});
    let failed = json!({"state": "unknown", "reason": "reconciliation_failed"});
    let current = json!({"state": "current", "reason": "polled"});
    let unwatched =
        json!({"state": "unknown", "reason": "unwatched", "last_reconciled_unix_ms": 5});
    let known = json!({"state": "current"});
    // The words, the freshness, paused, waiting jobs, the watcher, the note.
    for (name, freshness, paused, jobs, (enabled, (backend, failure)), note) in [
        ("watched", &polled, false, 0, (true, native), refresh()),
        (
            "over a limit",
            &polled,
            false,
            0,
            (true, limit),
            checks(LIMIT),
        ),
        ("fallback", &polled, false, 0, (true, fallback), checks(NOW)),
        ("paused", &polled, true, 0, (true, native), None),
        (
            "paused limit",
            &polled,
            true,
            0,
            (true, limit),
            Some(LIMIT.into()),
        ),
        (
            "paused fallback",
            &polled,
            true,
            0,
            (true, fallback),
            Some(NOW.into()),
        ),
        ("damaged", &damaged, false, 0, (true, native), None),
        (
            "damaged limit",
            &damaged,
            false,
            0,
            (true, limit),
            Some(LIMIT.into()),
        ),
        (
            "last check failed",
            &failed,
            false,
            0,
            (true, limit),
            Some(LIMIT.into()),
        ),
        ("just refreshed", &current, false, 0, (true, native), None),
        (
            "just refreshed limit",
            &current,
            false,
            0,
            (true, limit),
            checks(LIMIT),
        ),
        (
            "work waits",
            &polled,
            false,
            1,
            (true, native),
            Some(NATIVE.into()),
        ),
        (
            "off since the status",
            &polled,
            false,
            0,
            (false, native),
            None,
        ),
        (
            "on since the status",
            &unwatched,
            false,
            0,
            (true, native),
            None,
        ),
        ("off", &unwatched, false, 0, (false, native), None),
        (
            "every change was seen",
            &known,
            false,
            0,
            (true, native),
            None,
        ),
    ] {
        let mut document = index_document(3);
        document["freshness"] =
            json!({"index_id": DOCS, "describes": "folder", "checked_unix_ms": 120_005});
        for (key, value) in freshness.as_object().unwrap() {
            document["freshness"][key] = value.clone();
        }
        let mut observation = watch(enabled);
        (observation.backend, observation.failure) = (backend, failure);
        let native = Library::new()
            .script("index_status", [tool(document.clone())])
            .script("progress", [progress(DOCS, paused, jobs)])
            .script(
                "watch",
                [Ok(ControlResponse::Watch {
                    project: binding(DOCS),
                    observation,
                })],
            );
        let library = Catalog::read(&native).unwrap();
        let docs = library.entry(library.by_id(DOCS.parse().unwrap()).unwrap());
        let (row, text) = status_row(&native, &docs, &attempt()).unwrap();
        let said = (text.lines())
            .map(str::trim)
            .filter(|line| line.starts_with("AIRK "))
            .collect::<Vec<_>>();
        assert_eq!(said, note.iter().collect::<Vec<_>>(), "{name}: {text}");
        assert_eq!(text.contains("Indexing: paused"), paused, "{name}: {text}");
        // Only the text says that watching is on now. The document is what the service sent.
        assert_eq!(row["index_status"], document, "{name}");
        let dated = match name {
            "off" => "  Freshness: last checked 2 min ago, watching off\n",
            "on since the status" => {
                "  Freshness: last checked 2 min ago, later changes may be missing\n"
            }
            _ => "  Freshness: ",
        };
        assert!(text.contains(dated), "{name}: {text}");
    }
}

/// The status document names at most 16 folders. The text says all of them, and
/// how the user can choose others.
#[test]
fn status_names_what_airk_left_out_for_size() {
    let runs: Vec<_> = (0..17).map(|run| format!("runs/{run}/logs")).collect();
    let folders: Vec<_> = (runs.iter())
        .map(|path| (DOCS_ROOT, path.as_str(), 1))
        .chain([(SHARED_ROOT, "media", 1)])
        .collect();
    let row = |path: String| {
        json!({"path": path, "limit": "source_bytes", "allowed": 4_294_967_296_u64,
            "measured": 9_663_676_416_u64, "source_bytes": 1_073_741_824, "files": 1000})
    };
    let shown = |native: Library, left_out: Value| {
        let mut document = index_document(3);
        document["left_out_for_size"] = left_out;
        let native = native
            .script("index_status", [tool(document)])
            .script("progress", [progress(DOCS, false, 0)])
            .script("watch", [watching(DOCS, true)]);
        let library = Catalog::read(&native).unwrap();
        let docs = library.entry(library.by_id(DOCS.parse().unwrap()).unwrap());
        status_row(&native, &docs, &attempt()).unwrap()
    };
    let heading = "  Left out because the folder is over the limit of 4.0 GiB:\n";
    let next = format!(
        "    To leave out something else: airk folder edit {DOCS} --replace-size-exclusion <directory> --exclude <path> --preview\n"
    );
    let cut = json!({"total": 18, "truncated": true,
        "folders": runs[..16].iter().cloned().map(row).collect::<Vec<_>>()});
    let (document, text) = shown(Library::new().left_out_for_size(&folders), cut.clone());
    assert!(
        text.contains(&format!(
            "{heading}    logs/ in 17 subfolders of runs/ (17.0 GiB, 17000 files)\n    \
             @shared/media/ (1.0 GiB, 1000 files)\n{next}"
        )),
        "{text}"
    );
    assert_eq!(document["index_status"]["left_out_for_size"], cut);
    // Without the exclusions the text says how many it does not name.
    let (_, text) = shown(Library::new(), cut);
    assert!(
        text.contains(&format!(
            "{heading}    logs/ in 16 subfolders of runs/ (16.0 GiB, 16000 files)\n    and 2 more\n{next}"
        )),
        "{text}"
    );
    let mut files = row("media".into());
    files["limit"] = json!("files");
    files["allowed"] = json!(100_000);
    let mut extracted = row("text".into());
    extracted["limit"] = json!("extracted_bytes");
    extracted["extracted_bytes"] = json!(7);
    let (_, text) = shown(
        Library::new(),
        json!({"total": 2, "truncated": false, "folders": [files, extracted]}),
    );
    assert!(
        text.contains(&format!(
            "  Left out because the folder is over the limit of 4.0 GiB of extracted text:\n    \
             text/ (1.0 GiB, 1000 files)\n  \
             Left out because the folder is over the limit of 100000 files:\n    \
             media/ (1.0 GiB, 1000 files)\n{next}"
        )),
        "{text}"
    );
    let (_, text) = shown(Library::new(), Value::Null);
    assert!(!text.contains("Left out"), "{text}");
}

/// A folder that no choice of subfolders brings within the limits is the
/// user's to change. While work runs, the last failure is not the answer.
#[test]
fn status_says_what_to_do_about_a_folder_that_stays_too_large() {
    let mut document = index_document(3);
    document["freshness"] = json!({"describes": "folder", "state": "changes_detected",
        "failure": "source_limit_exceeded", "checked_unix_ms": 5});
    let native = Library::new()
        .script("index_status", [tool(document.clone())])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let library = Catalog::read(&native).unwrap();
    let docs = library.entry(library.by_id(DOCS.parse().unwrap()).unwrap());
    let (_, text) = status_row(&native, &docs, &attempt()).unwrap();
    assert!(
        text.contains(&format!(
            "  Size: the last indexing stopped because this folder is over a size limit. If AIRK \
             cannot leave out enough subfolders by itself, leave out files or folders: \
             airk folder edit {DOCS} --exclude <path> --preview\n"
        )),
        "{text}"
    );
}

#[test]
fn status_keeps_the_native_documents_of_each_folder() {
    let native = Library::new()
        .script(
            "index_status",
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
    let asked = native.changes.borrow()[0]["index_status"].clone();
    assert_eq!(asked["project"], json!(binding(PAYMENTS)));
    assert_eq!(asked["read_attempt"]["schema"], 1);
    assert_eq!(asked.as_object().unwrap().len(), 2);
}

/// One folder that cannot be read fails the command, which keeps the others.
#[test]
fn a_status_failure_keeps_the_rows_before_it() {
    let refused = Ok(ControlResponse::ToolResult {
        result: json!({"isError": true, "content": [],
            "structuredContent": {"error": {"code": "INDEX_UNAVAILABLE"}}}),
    });
    let native = Library::new()
        .script("index_status", [tool(index_document(12)), refused])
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
        let native = Library::new().script("index_status", [Ok(refusal)]);
        let folders = folders_of(&native, "Docs");
        let failure = status(&native, &folders, &attempt()).err().unwrap();
        assert_eq!(failure.class, ExitClass::Refused);
        assert_eq!(serde_json::to_value(&failure.error).unwrap(), expected);
    }
}

/// A folder that did not start has the approved sentence in every form that the
/// service can send, with that form's own retry fields.
#[test]
fn a_folder_that_did_not_start_has_one_sentence_in_every_reply() {
    const TEXT: &str = "AIRK could not start reading this folder. On a Mac, check whether macOS is asking for access, then try again.";
    let code = "project_restart_backoff";
    let last = json!({"code": code, "retryable": false, "message": TEXT});
    let passing = json!({"code": code, "retryable": true, "retry_after_ms": 100, "message": TEXT});
    let failed = || ControlResponse::Failure { code: code.into() };
    let retry = || {
        ControlResponse::Retry(airk_core::service::ManagementRetry {
            code: code.into(),
            retry_after_ms: std::num::NonZeroU64::new(100).unwrap(),
        })
    };
    let body = |error: Value| ControlResponse::ToolResult {
        result: json!({"isError": true, "structuredContent": {"error": error}}),
    };
    for (reply, expected) in [
        (failed(), &last),
        (body(json!({"code": code, "retryable": false})), &last),
        (retry(), &passing),
        (
            body(json!({"code": code, "retryable": true, "retry_after_ms": 100})),
            &passing,
        ),
    ] {
        let native = Library::new().script("index_status", [Ok(reply)]);
        let folders = folders_of(&native, "Docs");
        let failure = status(&native, &folders, &attempt()).err().unwrap();
        assert_eq!(failure.class, ExitClass::Refused);
        let mut line = serde_json::to_value(&failure.error).unwrap();
        line.as_object_mut().unwrap().remove("native");
        assert_eq!(&line, expected);
    }
    // The folder tree prints the service's refusal as it is.
    for (reply, expected) in [(failed(), &last), (retry(), &passing)] {
        let mut line = serde_json::to_value(crate::service::refusal(&reply)).unwrap();
        for envelope in ["airkctl_error", "class", "native"] {
            assert!(line.as_object_mut().unwrap().remove(envelope).is_some());
        }
        assert_eq!(&line, expected);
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
            Library::new().script("index_status", [Ok(ControlResponse::ToolResult { result })]);
        let folders = folders_of(&native, "Docs");
        let failure = status(&native, &folders, &attempt()).err().unwrap();
        assert_eq!(failure.class, ExitClass::Refused);
        assert_eq!(
            serde_json::to_value(&failure.error).unwrap(),
            json!({"code": "selection_busy", "retryable": true, "retry_after_ms": 25,
                "message": "The index of Docs is busy. Try again soon."})
        );
    }
}

/// A retry control response from the service (such as shared-lease contention)
/// names the busy folder in plain words while keeping exact retry fields in JSON.
#[test]
fn a_retry_control_response_names_the_busy_folder_and_keeps_retry_fields() {
    let retry = || {
        ControlResponse::Retry(airk_core::service::ManagementRetry {
            code: "selection_busy".into(),
            retry_after_ms: std::num::NonZeroU64::new(25).unwrap(),
        })
    };
    let native = Library::new().script("index_status", [Ok(retry())]);
    let folders = folders_of(&native, "Docs");
    let failure = status(&native, &folders, &attempt()).err().unwrap();
    assert_eq!(failure.class, ExitClass::Refused);
    assert_eq!(
        serde_json::to_value(&failure.error).unwrap(),
        json!({"code": "selection_busy", "retryable": true, "retry_after_ms": 25,
            "message": "The index of Docs is busy. Try again soon."})
    );
    // Generic control-plane refusal also prints plain words instead of bare code.
    let generic = crate::service::refusal(&retry());
    assert_eq!(generic.code, "selection_busy");
    assert!(generic.retryable);
    assert_eq!(generic.retry_after_ms, Some(25));
    assert_eq!(generic.message, "The service is busy. Try again soon.");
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

#[test]
fn a_published_rebuild_reports_pending_cleanup_without_losing_result_data() {
    let outcome = Some(PlanOutcome::PartialFailure);
    let Ok(ControlResponse::PlanItems { mut page }) = items(PlanPhase::Finished, outcome, None)
    else {
        unreachable!();
    };
    let revision = format!("airk-r1:{}:4:{}", "13".repeat(16), "35".repeat(32));
    page.plan.counts.succeeded = 1;
    page.plan.counts.cleanup_pending = 1;
    page.items[0].phase = ItemPhase::Succeeded;
    page.items[0].cleanup_pending = true;
    page.items[0].result_revision = Some(revision.parse().unwrap());

    let native = Library::new()
        .script("plan_create", [planned(PlanPhase::Ready, None)])
        .script("plan_execute", [planned(PlanPhase::Finished, outcome)])
        .script("plan_items", [Ok(ControlResponse::PlanItems { page })]);
    let folder = folders_of(&native, "Docs").remove(0);
    let answer = rebuild(&native, &folder, Some(None), &mut |_| {}).unwrap();
    assert_eq!(answer.text, "Rebuilt Docs. Cleanup is still pending.");
    let document = data(Ok(answer));
    assert_eq!(document["plan"]["outcome"], "partial_failure");
    assert_eq!(document["plan"]["counts"]["cleanup_pending"], 1);
    assert_eq!(document["items"][0]["result_revision"], revision);
}

#[test]
fn a_partial_rebuild_requires_a_succeeded_item_and_a_published_revision() {
    let outcome = Some(PlanOutcome::PartialFailure);
    for (phase, published) in [(ItemPhase::Failed, true), (ItemPhase::Succeeded, false)] {
        let Ok(ControlResponse::PlanItems { mut page }) = items(PlanPhase::Finished, outcome, None)
        else {
            unreachable!();
        };
        page.items[0].phase = phase;
        page.items[0].cleanup_pending = true;
        page.items[0].result_revision = published.then(|| {
            format!("airk-r1:{}:4:{}", "13".repeat(16), "35".repeat(32))
                .parse()
                .unwrap()
        });
        let native = Library::new()
            .script("plan_create", [planned(PlanPhase::Ready, None)])
            .script("plan_execute", [planned(PlanPhase::Finished, outcome)])
            .script("plan_items", [Ok(ControlResponse::PlanItems { page })]);
        let folder = folders_of(&native, "Docs").remove(0);
        let failed = rebuild(&native, &folder, Some(None), &mut |_| {})
            .err()
            .unwrap();
        assert_eq!(failed.error.code, "job_failed");
    }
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
        .script("index_status", [tool(document)])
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
            .script("index_status", status);
        let library = Catalog::read(&native).unwrap();
        let folder = library.entry(library.by_id(PAYMENTS.parse().unwrap()).unwrap());
        assert_eq!(cause(&native, &folder, &attempt()), expected);
    }
}

#[test]
fn source_change_busy_refusal_names_jobs_hint_and_carries_structured_data() {
    use airk_core::catalog_source_change::{BlockingJob, SourceChangeBusy};
    let index_id = DOCS.parse().unwrap();
    let job_id = Sha256Digest::from_bytes([0x4a; 32]);
    let busy = SourceChangeBusy {
        index_id,
        pending_jobs: 0,
        running_jobs: 1,
        jobs: vec![BlockingJob {
            id: job_id,
            kind: JobKind::Verify,
            state: JobState::Running,
            automatic: false,
            work: None,
            can_stop: None,
        }],
        jobs_truncated: false,
        automatic_check_stop_timed_out: false,
    };
    let failure = refusal(&ControlResponse::SourceChangeBusy {
        code: "source_change_jobs_pending".into(),
        busy: busy.clone(),
    });
    assert_eq!(failure.class, ExitClass::Refused);
    assert_eq!(failure.error.code, "source_change_jobs_pending");
    assert!(failure.error.retryable);
    assert!(
        failure
            .error
            .message
            .contains("integrity check you started (running,")
    );
    let hint = failure.error.hint.as_deref().expect("action guidance hint");
    assert!(hint.contains(&format!("airk job wait {job_id}")));
    assert!(hint.contains(&format!("airk job cancel {job_id}")));
    assert_eq!(
        failure.error.job_id.as_deref(),
        Some(job_id.to_string().as_str())
    );
    let data = failure.data.expect("structured busy data").into_value();
    assert_eq!(data["busy"], serde_json::to_value(&busy).unwrap());

    let timed_out = refusal(&ControlResponse::SourceChangeBusy {
        code: "source_change_jobs_pending".into(),
        busy: SourceChangeBusy {
            index_id,
            pending_jobs: 0,
            running_jobs: 1,
            jobs: vec![BlockingJob {
                id: job_id,
                kind: JobKind::Verify,
                state: JobState::Running,
                automatic: true,
                work: None,
                can_stop: None,
            }],
            jobs_truncated: false,
            automatic_check_stop_timed_out: true,
        },
    });
    assert!(timed_out.error.message.contains("did not finish in time"));
    assert!(
        timed_out
            .error
            .hint
            .as_deref()
            .unwrap()
            .contains(&format!("airk job cancel {job_id}"))
    );
}

#[test]
fn index_status_marks_available_never_indexed_folder_as_partial_index() {
    let mut failed_partial = index_document(32);
    failed_partial["index_state"] = json!("available");
    failed_partial["freshness"] = json!({
        "describes": "folder",
        "state": "unknown",
        "reason": "never_indexed",
        "failure": "storage_full",
        "checked_unix_ms": 5
    });
    let native = Library::new()
        .script("index_status", [tool(failed_partial)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let library = Catalog::read(&native).unwrap();
    let docs = library.entry(library.by_id(DOCS.parse().unwrap()).unwrap());
    let (_, text) = status_row(&native, &docs, &attempt()).unwrap();
    assert!(
        text.contains("Index: partial index (first full pass failed: storage full)"),
        "unexpected status text:\n{text}"
    );

    let mut incomplete_partial = index_document(16);
    incomplete_partial["index_state"] = json!("available");
    incomplete_partial["freshness"] = json!({
        "describes": "folder",
        "state": "unknown",
        "reason": "never_indexed",
        "checked_unix_ms": 5
    });
    let native2 = Library::new()
        .script("index_status", [tool(incomplete_partial)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (_, text2) = status_row(&native2, &docs, &attempt()).unwrap();
    assert!(
        text2.contains("Index: partial index (first full pass did not finish)"),
        "unexpected status text:\n{text2}"
    );
}

#[test]
fn index_status_shows_running_step_counts_elapsed_no_progress_and_never_failed_while_running() {
    use airk_core::service_progress::{
        ProgressObservation, ProgressSchema, WorkActivity, WorkPhase, WorkProgress,
    };

    let make_progress = |kind: JobKind, progress: WorkProgress| {
        let job_record = JobRecord {
            id: progress.job,
            project: binding(DOCS),
            kind,
            state: JobState::Running,
            attempts: 1,
            fencing_generation: 1,
            outcome: None,
            work: None,
            can_stop: None,
            retry: None,
        };
        Ok(ControlResponse::Progress {
            schema: ProgressSchema::V2,
            project: binding(DOCS),
            observation: Some(Box::new(ProgressObservation {
                worker: airk_core::service::WorkerIdentity {
                    service: Incarnation::from_bytes([1; 16]),
                    worker: Incarnation::from_bytes([2; 16]),
                    project: binding(DOCS),
                    fencing_generation: 1,
                },
                current_fencing_generation: 1,
                progress,
                observed_unix_ms: 100,
                job: job_record,
            })),
            pending_job: None,
            queued_jobs: vec![],
            queue_truncated: None,
            project_paused: Some(false),
            pending_paused: None,
            observed_unix_ms: Some(100),
        })
    };

    let base_work = |phase: WorkPhase, elapsed_ms: u64| WorkProgress {
        job: Sha256Digest::from_bytes([7; 32]),
        grant: Incarnation::from_bytes([8; 16]),
        sequence: 1,
        phase,
        activity: None,
        work: None,
        unit: None,
        can_stop: None,
        retry: None,
        paused: false,
        stalled: false,
        elapsed_ms,
        phase_elapsed_ms: elapsed_ms,
        phase_totals_ms: Default::default(),
        last_advance_age_ms: Some(0),
        unpaused_idle_ms: 0,
        discovered_files: None,
        captured_files: 0,
        extracted_files: 0,
        prepared_changes: 0,
        committed_changes: 0,
        publications: 0,
        verified_objects: 0,
        indexed_files: None,
        total_files: None,
        completed_semantic_units: None,
        publication: None,
    };

    let library_native = Library::new();
    let library = Catalog::read(&library_native).unwrap();
    let docs = library.entry(library.by_id(DOCS.parse().unwrap()).unwrap());

    // 1. Applying an exclusion on a partial index whose prior pass failed:
    //    never says "Index: failed" or "0 files read", shows true pre-commit processed count + elapsed.
    let mut partial_failed = index_document(26_117);
    partial_failed["index_state"] = json!("available");
    partial_failed["discovery_readiness"]["state"] = json!("failed");
    partial_failed["freshness"] = json!({
        "describes": "folder",
        "state": "unknown",
        "reason": "never_indexed",
        "failure": "source_limit_exceeded",
        "checked_unix_ms": 5
    });
    let mut exclusion_work = base_work(WorkPhase::Preparing, 135_000);
    exclusion_work.activity = Some(WorkActivity::ApplyingExclusion);
    exclusion_work.prepared_changes = 480;
    exclusion_work.total_files = Some(1_200);
    let native = Library::new()
        .script("index_status", [tool(partial_failed.clone())])
        .script(
            "progress",
            [make_progress(JobKind::Configure, exclusion_work)],
        )
        .script("watch", [watching(DOCS, true)]);
    let (row, text) = status_row(&native, &docs, &attempt()).unwrap();
    assert!(
        text.contains("Index: partial index (applying an exclusion)"),
        "{text}"
    );
    assert!(!text.contains("Index: failed"), "{text}");
    assert!(!text.contains("0 files read"), "{text}");
    assert!(!text.contains("over a size limit"), "{text}");
    assert!(
        text.contains(
            "applying an exclusion: 480 of 1200 excluded files processed; running for 2m 15s"
        ),
        "{text}"
    );
    assert_eq!(
        row["progress"]["observation"]["progress"]["activity"],
        "applying_exclusion"
    );

    // 2. Discovering files with no progress for 45 s on a folder with no index yet.
    let mut none_yet = index_document(0);
    none_yet["index_state"] = json!("unavailable");
    none_yet["discovery_readiness"]["state"] = json!("failed");
    let mut discover_work = base_work(WorkPhase::Discovering, 70_000);
    discover_work.discovered_files = Some(320);
    discover_work.unpaused_idle_ms = 45_000;
    let native2 = Library::new()
        .script("index_status", [tool(none_yet)])
        .script("progress", [make_progress(JobKind::Index, discover_work)])
        .script("watch", [watching(DOCS, true)]);
    let (_, text2) = status_row(&native2, &docs, &attempt()).unwrap();
    assert!(
        text2.contains("Index: none yet (indexing in progress)"),
        "{text2}"
    );
    assert!(!text2.contains("0 files read"), "{text2}");
    assert!(
        text2.contains(
            "looking for files: 320 files found; running for 1m 10s; no progress for 45s"
        ),
        "{text2}"
    );

    // 3. Reading files, saving the index, checking the index, and cleaning up on an existing index.
    let mut existing = index_document(500);
    existing["index_state"] = json!("available");
    existing["discovery_readiness"]["state"] = json!("ready");
    existing["source_policy"] = json!({
        "application": {
            "physical_cleanup_pending": true,
            "cleanup_error": "current_object_cleanup_failed"
        }
    });
    for (kind, mut work, expected) in [
        (
            JobKind::Reconcile,
            {
                let mut w = base_work(WorkPhase::Extracting, 20_000);
                w.captured_files = 140;
                w.total_files = Some(500);
                w
            },
            "reading files: 140 of 500 files read; running for 20s",
        ),
        (
            JobKind::Reconcile,
            {
                let mut w = base_work(WorkPhase::Publishing, 31_000);
                w.prepared_changes = 12;
                w.committed_changes = 12;
                w
            },
            "saving the index: 12 of 12 changes saved; running for 31s",
        ),
        (
            JobKind::Verify,
            {
                let mut w = base_work(WorkPhase::Verifying, 9_000);
                w.verified_objects = 88;
                w
            },
            "checking the index: 88 files checked; running for 9s",
        ),
        (
            JobKind::Maintain,
            {
                let mut w = base_work(WorkPhase::Retiring, 6_000);
                w.verified_objects = 15;
                w
            },
            "cleaning up: 15 files cleaned up; running for 6s",
        ),
    ] {
        work.phase_elapsed_ms = work.elapsed_ms;
        let native_step = Library::new()
            .script("index_status", [tool(existing.clone())])
            .script("progress", [make_progress(kind, work)])
            .script("watch", [watching(DOCS, true)]);
        let (_, step_text) = status_row(&native_step, &docs, &attempt()).unwrap();
        assert!(
            step_text.contains(expected),
            "expected `{expected}` in:\n{step_text}"
        );
        assert!(
            step_text.contains("Cleanup: pending (cleanup of excluded data did not finish yet)"),
            "{step_text}"
        );
    }
}

#[test]
fn first_pass_in_progress_never_says_did_not_finish_and_failed_exclusion_names_removal() {
    let library_native = Library::new();
    let library = Catalog::read(&library_native).unwrap();
    let docs = library.entry(library.by_id(DOCS.parse().unwrap()).unwrap());
    let no_obs_progress = || {
        Ok(ControlResponse::Progress {
            schema: airk_core::service_progress::ProgressSchema::V2,
            project: binding(DOCS),
            observation: None,
            pending_job: None,
            queued_jobs: Vec::new(),
            queue_truncated: None,
            project_paused: Some(false),
            pending_paused: None,
            observed_unix_ms: Some(1_700_000_000_000),
        })
    };
    let partial_refreshing = json!({
        "index_state": "available",
        "files": 120,
        "discovery_readiness": { "state": "ready" },
        "freshness": {
            "describes": "folder",
            "state": "refreshing",
            "reason": "never_indexed",
            "last_reconciled_unix_ms": null,
            "checked_unix_ms": 1_700_000_000_000u64,
        },
    });
    let native_refreshing = Library::new()
        .script("index_status", [tool(partial_refreshing)])
        .script("progress", [no_obs_progress()])
        .script("watch", [watching(DOCS, true)]);
    let (_, text_refreshing) = status_row(&native_refreshing, &docs, &attempt()).unwrap();
    assert!(
        text_refreshing.contains("Index: partial index (first full pass in progress)"),
        "R9: refreshing first pass must say in progress, got:\n{text_refreshing}"
    );
    assert!(
        !text_refreshing.contains("did not finish"),
        "R9: active first pass must not say did not finish:\n{text_refreshing}"
    );

    // Queued job alone (pending, not running, and freshness not refreshing) does NOT prove activity.
    let partial_idle = json!({
        "index_state": "available",
        "files": 120,
        "discovery_readiness": { "state": "ready" },
        "freshness": {
            "describes": "folder",
            "state": "unknown",
            "reason": "never_indexed",
            "last_reconciled_unix_ms": null,
            "checked_unix_ms": 1_700_000_000_000u64,
        },
    });
    let job_digest = Sha256Digest::from_bytes([9; 32]);
    let pending_obs = Ok(ControlResponse::Progress {
        schema: airk_core::service_progress::ProgressSchema::V2,
        project: binding(DOCS),
        observation: Some(Box::new(airk_core::service_progress::ProgressObservation {
            worker: airk_core::service::WorkerIdentity {
                service: Incarnation::from_bytes([1; 16]),
                worker: Incarnation::from_bytes([2; 16]),
                project: binding(DOCS),
                fencing_generation: 1,
            },
            current_fencing_generation: 1,
            observed_unix_ms: 1_700_000_000_000,
            job: airk_core::service::JobRecord {
                id: job_digest,
                project: binding(DOCS),
                kind: JobKind::Index,
                state: JobState::Pending,
                attempts: 0,
                fencing_generation: 1,
                outcome: None,
                work: None,
                can_stop: None,
                retry: None,
            },
            progress: airk_core::service_progress::WorkProgress {
                job: job_digest,
                grant: Incarnation::from_bytes([3; 16]),
                sequence: 1,
                phase: airk_core::service_progress::WorkPhase::Starting,
                activity: None,
                work: None,
                unit: None,
                can_stop: None,
                retry: None,
                paused: false,
                stalled: false,
                elapsed_ms: 0,
                phase_elapsed_ms: 0,
                phase_totals_ms: std::collections::BTreeMap::new(),
                last_advance_age_ms: Some(0),
                unpaused_idle_ms: 0,
                discovered_files: None,
                captured_files: 0,
                extracted_files: 0,
                prepared_changes: 0,
                committed_changes: 0,
                publications: 0,
                verified_objects: 0,
                indexed_files: None,
                total_files: None,
                completed_semantic_units: None,
                publication: None,
            },
        })),
        pending_job: None,
        queued_jobs: Vec::new(),
        queue_truncated: None,
        project_paused: Some(false),
        pending_paused: None,
        observed_unix_ms: Some(1_700_000_000_000),
    });
    let native_queued = Library::new()
        .script("index_status", [tool(partial_idle)])
        .script("progress", [pending_obs])
        .script("watch", [watching(DOCS, true)]);
    let (_, text_queued) = status_row(&native_queued, &docs, &attempt()).unwrap();
    assert!(
        text_queued.contains("Index: partial index (first full pass did not finish)"),
        "R9: queued-only job must not claim active work:\n{text_queued}"
    );

    // Decision 197: exclusion_job_not_cancelable CLI refusal guidance.
    let cancel_err = crate::cli::manage::refusal(&ControlResponse::Failure {
        code: "exclusion_job_not_cancelable".into(),
    });
    assert_eq!(cancel_err.error.code, "exclusion_job_not_cancelable");
    assert_eq!(
        cancel_err.error.message,
        "AIRK is applying an exclusion. Stopping it would leave the folder unsearchable, so wait for it to finish."
    );

    // Decision 197: after the last failed exclusion retry with an exclusion still listed,
    // status says Refresh to try again and mentions removing the exclusion.
    let failed_policy_status = json!({
        "index_state": "unavailable",
        "files": null,
        "index_error": { "code": "source_policy_unavailable" },
        "source_policy": { "removal_pending": true, "control_dependencies": ["source_policy"] },
        "freshness": {
            "describes": "folder",
            "state": "unknown",
            "reason": "evidence_unavailable",
            "checked_unix_ms": 1_700_000_000_000u64,
        },
    });
    let docs_id: airk_core::index_catalog::IndexId = DOCS.parse().unwrap();
    let failed_policy_snap = |with_deny: bool| airk_core::catalog_policy::PolicySnapshot {
        schema: 1,
        operation_id: Incarnation::from_bytes([60; 16]),
        policy: airk_core::source_policy::SourcePolicy {
            schema: airk_core::source_policy::POLICY_SCHEMA.into(),
            index_id: docs_id,
            owner_binding: binding(DOCS),
            namespace: "collections-1.4".into(),
            collection: "docs".into(),
            epoch: airk_core::index_catalog::CatalogRevision::INITIAL,
            roots: vec![airk_core::source_policy::SourceRoot {
                id: airk_core::index_catalog::SourceRootId::from_identity(Incarnation::from_bytes(
                    [61; 16],
                )),
                canonical_path: "D:\\docs".into(),
                aliases: Vec::new(),
                owner: true,
            }],
            positive_includes: None,
            denies: if with_deny {
                vec![airk_core::source_policy::DenyRule {
                    rule_id: airk_core::index_catalog::DenyId::from_identity(
                        Incarnation::from_bytes([62; 16]),
                    ),
                    source_root_id: airk_core::index_catalog::SourceRootId::from_identity(
                        Incarnation::from_bytes([61; 16]),
                    ),
                    kind: airk_core::index_catalog::PathScope::Subtree,
                    path: "secret".into(),
                    reason: airk_core::source_policy::DenyReason::Trim,
                    created_epoch: airk_core::index_catalog::CatalogRevision::INITIAL,
                    size: None,
                }]
            } else {
                Vec::new()
            },
            generated_files: None,
        },
        job: Sha256Digest::from_bytes([63; 32]),
        application: None,
        application_job: None,
        last_error: None,
        size_adjustment_open: false,
        remembered: Vec::new(),
    };
    let failed_policy_job = JobRecord {
        id: Sha256Digest::from_bytes([63; 32]),
        project: binding(DOCS),
        kind: JobKind::Configure,
        state: JobState::Failed,
        attempts: 3,
        fencing_generation: 1,
        outcome: Some(airk_core::service::JobOutcome::Failed {
            code: "configuration_outcome_unknown_reinspect".into(),
        }),
        work: Some(airk_core::service_progress::JobWork::ApplyingExclusion),
        can_stop: Some(false),
        retry: Some(airk_core::service_progress::JobRetry::None),
    };
    let native_failed_policy = Library::new()
        .script("index_status", [tool(failed_policy_status)])
        .script("progress", [no_obs_progress()])
        .script("watch", [watching(DOCS, true)])
        .script(
            "catalog_policy_status",
            [Ok(ControlResponse::CatalogPolicyStatus {
                index_id: docs_id,
                snapshot: Some(failed_policy_snap(true)),
                job: Some(failed_policy_job),
            })],
        );
    let (_, text_failed_policy) = status_row(&native_failed_policy, &docs, &attempt()).unwrap();
    assert!(
        text_failed_policy.contains("remove the exclusion"),
        "Decision 197: failed exclusion status must tell user to remove the exclusion:\n{text_failed_policy}"
    );
}

#[test]
fn cli_status_ruling1_s6_waiting_s7_wording_s10_retry_and_paused_exclusion() {
    use airk_core::service_progress::{
        JobRetry, JobWork, ProgressObservation, ProgressSchema, ProgressUnit, WorkActivity,
        WorkPhase, WorkProgress,
    };

    let library_native = Library::new();
    let library = Catalog::read(&library_native).unwrap();
    let docs = library.entry(library.by_id(DOCS.parse().unwrap()).unwrap());

    // S6: A waiting exclusion job in queued_jobs with removal_pending=true must say waiting, NEVER failed!
    let waiting_excl = ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(DOCS),
        observation: None,
        pending_job: Some(JobRecord {
            id: Sha256Digest::from_bytes([50; 32]),
            project: binding(DOCS),
            kind: JobKind::Configure,
            state: JobState::Pending,
            attempts: 0,
            fencing_generation: 1,
            outcome: None,
            work: Some(JobWork::ApplyingExclusion),
            can_stop: Some(false),
            retry: Some(JobRetry::Automatic),
        }),
        queued_jobs: vec![JobRecord {
            id: Sha256Digest::from_bytes([50; 32]),
            project: binding(DOCS),
            kind: JobKind::Configure,
            state: JobState::Pending,
            attempts: 0,
            fencing_generation: 1,
            outcome: None,
            work: Some(JobWork::ApplyingExclusion),
            can_stop: Some(false),
            retry: Some(JobRetry::Automatic),
        }],
        queue_truncated: Some(false),
        project_paused: Some(false),
        pending_paused: Some(false),
        observed_unix_ms: Some(1_700_000_000_000),
    };
    let unavail_policy = json!({
        "index_state": "unavailable",
        "files": null,
        "index_error": { "code": "source_policy_unavailable" },
        "source_policy": { "removal_pending": true },
        "freshness": {
            "describes": "folder",
            "state": "unknown",
            "reason": "evidence_unavailable",
            "checked_unix_ms": 1_700_000_000_000u64,
        },
    });
    let docs_id: airk_core::index_catalog::IndexId = DOCS.parse().unwrap();
    let policy_status_with_job = |job_rec: JobRecord, with_deny: bool| {
        Ok(ControlResponse::CatalogPolicyStatus {
            index_id: docs_id,
            snapshot: Some(airk_core::catalog_policy::PolicySnapshot {
                schema: 1,
                operation_id: Incarnation::from_bytes([65; 16]),
                policy: airk_core::source_policy::SourcePolicy {
                    schema: airk_core::source_policy::POLICY_SCHEMA.into(),
                    index_id: docs_id,
                    owner_binding: binding(DOCS),
                    namespace: "collections-1.4".into(),
                    collection: "docs".into(),
                    epoch: airk_core::index_catalog::CatalogRevision::INITIAL,
                    roots: vec![airk_core::source_policy::SourceRoot {
                        id: airk_core::index_catalog::SourceRootId::from_identity(
                            Incarnation::from_bytes([66; 16]),
                        ),
                        canonical_path: "D:\\docs".into(),
                        aliases: Vec::new(),
                        owner: true,
                    }],
                    positive_includes: None,
                    denies: if with_deny {
                        vec![airk_core::source_policy::DenyRule {
                            rule_id: airk_core::index_catalog::DenyId::from_identity(
                                Incarnation::from_bytes([67; 16]),
                            ),
                            source_root_id: airk_core::index_catalog::SourceRootId::from_identity(
                                Incarnation::from_bytes([66; 16]),
                            ),
                            kind: airk_core::index_catalog::PathScope::Subtree,
                            path: "secret".into(),
                            reason: airk_core::source_policy::DenyReason::Trim,
                            created_epoch: airk_core::index_catalog::CatalogRevision::INITIAL,
                            size: None,
                        }]
                    } else {
                        Vec::new()
                    },
                    generated_files: None,
                },
                job: job_rec.id,
                application: None,
                application_job: None,
                last_error: None,
                size_adjustment_open: false,
                remembered: Vec::new(),
            }),
            job: Some(job_rec),
        })
    };
    let native_waiting = Library::new()
        .script("index_status", [tool(unavail_policy.clone())])
        .script("progress", [Ok(waiting_excl)])
        .script("watch", [watching(DOCS, true)])
        .script(
            "catalog_policy_status",
            [policy_status_with_job(
                JobRecord {
                    id: Sha256Digest::from_bytes([50; 32]),
                    project: binding(DOCS),
                    kind: JobKind::Configure,
                    state: JobState::Pending,
                    attempts: 0,
                    fencing_generation: 1,
                    outcome: None,
                    work: Some(JobWork::ApplyingExclusion),
                    can_stop: Some(false),
                    retry: Some(JobRetry::Automatic),
                },
                true,
            )],
        );
    let (_, text_waiting) = status_row(&native_waiting, &docs, &attempt()).unwrap();
    assert!(
        text_waiting.contains("waiting to apply an exclusion"),
        "S6: waiting exclusion must say waiting:\n{text_waiting}"
    );
    assert!(
        !text_waiting.contains("did not finish") && !text_waiting.contains("could not finish"),
        "S6: waiting exclusion must never say failed:\n{text_waiting}"
    );

    // S7: Failed exclusion with NO rules left says Refresh to try again, without telling user to remove an exclusion.
    let ended_excl = || ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(DOCS),
        observation: Some(Box::new(ProgressObservation {
            worker: airk_core::service::WorkerIdentity {
                service: Incarnation::from_bytes([1; 16]),
                worker: Incarnation::from_bytes([2; 16]),
                project: binding(DOCS),
                fencing_generation: 1,
            },
            current_fencing_generation: 1,
            observed_unix_ms: 1_700_000_000_000,
            job: JobRecord {
                id: Sha256Digest::from_bytes([51; 32]),
                project: binding(DOCS),
                kind: JobKind::Configure,
                state: JobState::Failed,
                attempts: 3,
                fencing_generation: 1,
                outcome: Some(airk_core::service::JobOutcome::Failed {
                    code: "configuration_outcome_unknown_reinspect".into(),
                }),
                work: Some(JobWork::ApplyingExclusion),
                can_stop: Some(false),
                retry: Some(JobRetry::None),
            },
            progress: WorkProgress {
                job: Sha256Digest::from_bytes([51; 32]),
                grant: Incarnation::from_bytes([3; 16]),
                sequence: 1,
                phase: WorkPhase::Preparing,
                activity: Some(WorkActivity::ApplyingExclusion),
                work: Some(JobWork::ApplyingExclusion),
                unit: Some(ProgressUnit::ExcludedFilesRemoved),
                can_stop: Some(false),
                retry: Some(JobRetry::None),
                paused: false,
                stalled: false,
                elapsed_ms: 10_000,
                phase_elapsed_ms: 10_000,
                phase_totals_ms: Default::default(),
                last_advance_age_ms: Some(0),
                unpaused_idle_ms: 0,
                discovered_files: None,
                captured_files: 0,
                extracted_files: 0,
                prepared_changes: 0,
                committed_changes: 0,
                publications: 0,
                verified_objects: 0,
                indexed_files: None,
                total_files: None,
                completed_semantic_units: None,
                publication: None,
            },
        })),
        pending_job: None,
        queued_jobs: Vec::new(),
        queue_truncated: Some(false),
        project_paused: Some(false),
        pending_paused: Some(false),
        observed_unix_ms: Some(1_700_000_000_000),
    };
    let policy_status_reply = |with_deny: bool| {
        policy_status_with_job(
            JobRecord {
                id: Sha256Digest::from_bytes([51; 32]),
                project: binding(DOCS),
                kind: JobKind::Configure,
                state: JobState::Failed,
                attempts: 3,
                fencing_generation: 1,
                outcome: Some(airk_core::service::JobOutcome::Failed {
                    code: "configuration_outcome_unknown_reinspect".into(),
                }),
                work: Some(JobWork::ApplyingExclusion),
                can_stop: Some(false),
                retry: Some(JobRetry::None),
            },
            with_deny,
        )
    };
    let native_failed_no_rules = Library::new()
        .script("index_status", [tool(unavail_policy.clone())])
        .script("progress", [Ok(ended_excl())])
        .script("watch", [watching(DOCS, true)])
        .script("catalog_policy_status", [policy_status_reply(false)]);
    let (_, text_no_rules) = status_row(&native_failed_no_rules, &docs, &attempt()).unwrap();
    assert!(
        text_no_rules.contains("AIRK could not finish applying the exclusions of this folder. Refresh the folder to try again."),
        "S7: failed exclusion without remaining rules must say Refresh:\n{text_no_rules}"
    );
    assert!(
        !text_no_rules.contains("remove the exclusion"),
        "S7: failed exclusion with zero rules must NOT tell user to remove an exclusion:\n{text_no_rules}"
    );

    // S7: Failed exclusion WITH an exclusion still listed adds that it can be removed instead.
    let mut unavail_with_rules = unavail_policy.clone();
    unavail_with_rules["source_policy"]["control_dependencies"] = json!(["source_policy"]);
    let native_failed_with_rules = Library::new()
        .script("index_status", [tool(unavail_with_rules)])
        .script("progress", [Ok(ended_excl())])
        .script("watch", [watching(DOCS, true)])
        .script("catalog_policy_status", [policy_status_reply(true)]);
    let (_, text_with_rules) = status_row(&native_failed_with_rules, &docs, &attempt()).unwrap();
    assert!(
        text_with_rules.contains("AIRK could not finish applying the exclusions of this folder. Refresh the folder to try again"),
        "S7: failed exclusion with rules must say Refresh:\n{text_with_rules}"
    );
    assert!(
        text_with_rules.contains("remove the exclusion"),
        "S7: failed exclusion with rules must also mention removing the exclusion:\n{text_with_rules}"
    );

    // S10: Cleanup error with retry=None must NOT promise automatic retry.
    let cleanup_status = json!({
        "index_state": "available",
        "files": 100,
        "discovery_readiness": { "state": "ready" },
        "freshness": { "describes": "folder", "state": "current", "checked_unix_ms": 10 },
        "source_policy": {
            "application": {
                "physical_cleanup_pending": true,
                "cleanup_error": "current_object_cleanup_failed"
            }
        }
    });
    let native_no_retry = Library::new()
        .script("index_status", [tool(cleanup_status)])
        .script("progress", [Ok(ended_excl())])
        .script("watch", [watching(DOCS, true)]);
    let (_, text_no_retry) = status_row(&native_no_retry, &docs, &attempt()).unwrap();
    assert!(
        !text_no_retry.contains("retry automatically"),
        "S10: must not promise automatic retry when retry is none:\n{text_no_retry}"
    );
    assert!(
        text_no_retry.contains("Cleanup: pending"),
        "{text_no_retry}"
    );

    // S3: Running exclusion while project_paused=true still prints the Job line!
    let paused_running = ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(DOCS),
        observation: Some(Box::new(ProgressObservation {
            worker: airk_core::service::WorkerIdentity {
                service: Incarnation::from_bytes([1; 16]),
                worker: Incarnation::from_bytes([2; 16]),
                project: binding(DOCS),
                fencing_generation: 1,
            },
            current_fencing_generation: 1,
            observed_unix_ms: 1_700_000_000_000,
            job: JobRecord {
                id: Sha256Digest::from_bytes([52; 32]),
                project: binding(DOCS),
                kind: JobKind::Configure,
                state: JobState::Running,
                attempts: 1,
                fencing_generation: 1,
                outcome: None,
                work: Some(JobWork::ApplyingExclusion),
                can_stop: Some(false),
                retry: Some(JobRetry::Automatic),
            },
            progress: WorkProgress {
                job: Sha256Digest::from_bytes([52; 32]),
                grant: Incarnation::from_bytes([3; 16]),
                sequence: 2,
                phase: WorkPhase::Preparing,
                activity: Some(WorkActivity::ApplyingExclusion),
                work: Some(JobWork::ApplyingExclusion),
                unit: Some(ProgressUnit::ExcludedFilesRemoved),
                can_stop: Some(false),
                retry: Some(JobRetry::Automatic),
                paused: false,
                stalled: false,
                elapsed_ms: 12_000,
                phase_elapsed_ms: 12_000,
                phase_totals_ms: Default::default(),
                last_advance_age_ms: Some(0),
                unpaused_idle_ms: 0,
                discovered_files: None,
                captured_files: 0,
                extracted_files: 0,
                prepared_changes: 40,
                committed_changes: 0,
                publications: 0,
                verified_objects: 0,
                indexed_files: None,
                total_files: Some(100),
                completed_semantic_units: None,
                publication: None,
            },
        })),
        pending_job: None,
        queued_jobs: Vec::new(),
        queue_truncated: Some(false),
        project_paused: Some(true),
        pending_paused: Some(false),
        observed_unix_ms: Some(1_700_000_000_000),
    };
    let native_paused_excl = Library::new()
        .script("index_status", [tool(unavail_policy)])
        .script("progress", [Ok(paused_running)])
        .script("watch", [watching(DOCS, true)])
        .script(
            "catalog_policy_status",
            [policy_status_with_job(
                JobRecord {
                    id: Sha256Digest::from_bytes([52; 32]),
                    project: binding(DOCS),
                    kind: JobKind::Configure,
                    state: JobState::Running,
                    attempts: 1,
                    fencing_generation: 1,
                    outcome: None,
                    work: Some(JobWork::ApplyingExclusion),
                    can_stop: Some(false),
                    retry: Some(JobRetry::Automatic),
                },
                true,
            )],
        );
    let (_, text_paused_excl) = status_row(&native_paused_excl, &docs, &attempt()).unwrap();
    assert!(
        text_paused_excl.contains("Job:")
            && text_paused_excl.contains("40 of 100 excluded files processed"),
        "S3: running exclusion while paused must still print Job line:\n{text_paused_excl}"
    );
}

#[test]
fn refresh_shows_usable_receipt_words_for_resumed_exclusion() {
    let resumed = Ok(ControlResponse::Job {
        job: JobRecord {
            id: Sha256Digest::from_bytes([77; 32]),
            project: binding(DOCS),
            kind: JobKind::Configure,
            state: JobState::Pending,
            attempts: 0,
            fencing_generation: 0,
            outcome: None,
            work: Some(airk_core::service_progress::JobWork::ApplyingExclusion),
            can_stop: Some(false),
            retry: Some(airk_core::service_progress::JobRetry::Automatic),
        },
    });
    let native = Library::new()
        .script("client_request_prepare", [prepared(7, DOCS)])
        .script("client_request_submit", [resumed])
        .script("client_request_forget", [forgotten()]);
    let docs = folders_of(&native, "Docs");
    let answer = refresh(&native, &docs, None, &mut |_| panic!("no waiting")).unwrap();
    assert_eq!(
        answer.text,
        format!("Docs: {} waiting\n", "4d".repeat(32)),
        "refresh must display the resumed exclusion job receipt cleanly"
    );
    let payload = data(Ok(answer));
    assert_eq!(payload["folders"][0]["job"]["kind"], "configure");
    assert_eq!(payload["folders"][0]["job"]["work"], "applying_exclusion");
    assert_eq!(payload["folders"][0]["job"]["can_stop"], false);
    assert_eq!(native.count("client_request_forget"), 1);
}

#[test]
fn b3_policy_status_claim_gap_denies_stale_worker_and_cleanup_retry() {
    use airk_core::{
        catalog_policy::PolicySnapshot,
        index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
        service_progress::{JobRetry, JobWork, ProgressSchema, ProgressUnit},
        source_policy::{DenyReason, DenyRule, SourcePolicy, SourceRoot},
    };
    let docs_id: IndexId = DOCS.parse().unwrap();
    let policy_snap = |with_deny: bool| PolicySnapshot {
        schema: 1,
        operation_id: Incarnation::from_bytes([80; 16]),
        policy: SourcePolicy {
            schema: airk_core::source_policy::POLICY_SCHEMA.into(),
            index_id: docs_id,
            owner_binding: binding(DOCS),
            namespace: "collections-1.4".into(),
            collection: "docs".into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id: SourceRootId::from_identity(Incarnation::from_bytes([81; 16])),
                canonical_path: "D:\\docs".into(),
                aliases: Vec::new(),
                owner: true,
            }],
            positive_includes: None,
            denies: if with_deny {
                vec![DenyRule {
                    rule_id: DenyId::from_identity(Incarnation::from_bytes([82; 16])),
                    source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([81; 16])),
                    kind: PathScope::Subtree,
                    path: "secret".into(),
                    reason: DenyReason::Trim,
                    created_epoch: CatalogRevision::INITIAL,
                    size: None,
                }]
            } else {
                Vec::new()
            },
            generated_files: None,
        },
        job: Sha256Digest::from_bytes([83; 32]),
        application: None,
        application_job: None,
        last_error: None,
        size_adjustment_open: false,
        remembered: Vec::new(),
    };
    let policy_job = |state: JobState| JobRecord {
        id: Sha256Digest::from_bytes([83; 32]),
        project: binding(DOCS),
        kind: JobKind::Configure,
        state,
        attempts: 1,
        fencing_generation: 1,
        outcome: None,
        work: Some(JobWork::ApplyingExclusion),
        can_stop: Some(false),
        retry: Some(JobRetry::None),
    };
    let blocked = json!({
        "index_state": "unavailable",
        "index_error": {"code": "source_policy_unavailable"},
        "freshness": {"state": "unknown", "reason": "evidence_unavailable"},
        "source_policy": {"removal_pending": true, "control_dependencies": ["source_policy"]},
        "discovery_readiness": {"state": "unavailable"}
    });
    let empty_prog = || ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(DOCS),
        observation: None,
        pending_job: None,
        queued_jobs: Vec::new(),
        queue_truncated: Some(false),
        project_paused: Some(false),
        pending_paused: Some(false),
        observed_unix_ms: Some(1_700_000_000_000),
    };

    // 1. Healthy folder must NOT call catalog_policy_status.
    let healthy_lib = Library::new()
        .script(
            "index_status",
            [tool(json!({
                "index_state": "available",
                "files": 5,
                "freshness": {"state": "current"},
                "discovery_readiness": {"state": "ready"}
            }))],
        )
        .script("progress", [Ok(empty_prog())])
        .script("watch", [watching(DOCS, true)]);
    let docs = folders_of(&healthy_lib, "Docs").pop().unwrap();
    healthy_lib.methods.borrow_mut().clear();
    let _ = status_row(&healthy_lib, &docs, &attempt()).unwrap();
    assert_eq!(
        healthy_lib.count("catalog_policy_status"),
        0,
        "B3: healthy folder must not make extra catalog_policy_status call"
    );

    // 2. Claim gap (empty progress, policyStatus job Running) -> applying an exclusion, NOT failed!
    let gap_lib = Library::new()
        .script("index_status", [tool(blocked.clone())])
        .script("progress", [Ok(empty_prog())])
        .script("watch", [watching(DOCS, true)])
        .script(
            "catalog_policy_status",
            [Ok(ControlResponse::CatalogPolicyStatus {
                index_id: docs_id,
                snapshot: Some(policy_snap(true)),
                job: Some(policy_job(JobState::Running)),
            })],
        );
    let (_, gap_text) = status_row(&gap_lib, &docs, &attempt()).unwrap();
    assert!(
        gap_text.contains("Index: unavailable (applying an exclusion)"),
        "B3: claim gap with running policy job must say applying an exclusion, got:\n{gap_text}"
    );
    assert!(
        !gap_text.contains("could not finish"),
        "B3: claim gap must not say failed:\n{gap_text}"
    );

    // 3. Policy status read failed -> unknown, NOT failed!
    let err_lib = Library::new()
        .script("index_status", [tool(blocked.clone())])
        .script("progress", [Ok(empty_prog())])
        .script("watch", [watching(DOCS, true)])
        .script("catalog_policy_status", [failure("service_busy")]);
    let (_, err_text) = status_row(&err_lib, &docs, &attempt()).unwrap();
    assert!(
        err_text.contains("unknown") && !err_text.contains("could not finish"),
        "B3: failed policy status read must say unknown, got:\n{err_text}"
    );

    // 4. Failed policy job with empty denies (even if control_dependencies is set) -> NO remove hint!
    let no_deny_lib = Library::new()
        .script("index_status", [tool(blocked.clone())])
        .script("progress", [Ok(empty_prog())])
        .script("watch", [watching(DOCS, true)])
        .script(
            "catalog_policy_status",
            [Ok(ControlResponse::CatalogPolicyStatus {
                index_id: docs_id,
                snapshot: Some(policy_snap(false)),
                job: Some(policy_job(JobState::Failed)),
            })],
        );
    let (_, no_deny_text) = status_row(&no_deny_lib, &docs, &attempt()).unwrap();
    assert!(
        no_deny_text.contains("Refresh the folder to try again.")
            && !no_deny_text.contains("remove the exclusion"),
        "B3: empty denies list must not suggest removing an exclusion:\n{no_deny_text}"
    );

    // 5. Failed policy job with deny rule in list -> includes remove hint.
    let with_deny_lib = Library::new()
        .script("index_status", [tool(blocked.clone())])
        .script("progress", [Ok(empty_prog())])
        .script("watch", [watching(DOCS, true)])
        .script(
            "catalog_policy_status",
            [Ok(ControlResponse::CatalogPolicyStatus {
                index_id: docs_id,
                snapshot: Some(policy_snap(true)),
                job: Some(policy_job(JobState::Failed)),
            })],
        );
    let (_, with_deny_text) = status_row(&with_deny_lib, &docs, &attempt()).unwrap();
    assert!(
        with_deny_text.contains("remove the exclusion"),
        "B3: listed deny rule must keep remove hint:\n{with_deny_text}"
    );

    // 6. Stale worker generation sample must NOT lend its counts to the current job.
    let stale_prog = ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(DOCS),
        observation: Some(Box::new(ProgressObservation {
            worker: airk_core::service::WorkerIdentity {
                service: Incarnation::from_bytes([1; 16]),
                worker: Incarnation::from_bytes([2; 16]),
                project: binding(DOCS),
                fencing_generation: 1,
            },
            current_fencing_generation: 2,
            observed_unix_ms: 1_700_000_000_000,
            job: JobRecord {
                id: Sha256Digest::from_bytes([84; 32]),
                project: binding(DOCS),
                kind: JobKind::Configure,
                state: JobState::Running,
                attempts: 2,
                fencing_generation: 2,
                outcome: None,
                work: Some(JobWork::ApplyingExclusion),
                can_stop: Some(false),
                retry: Some(JobRetry::Automatic),
            },
            progress: WorkProgress {
                job: Sha256Digest::from_bytes([84; 32]),
                grant: Incarnation::from_bytes([3; 16]),
                sequence: 5,
                phase: WorkPhase::Preparing,
                activity: Some(WorkActivity::ApplyingExclusion),
                work: Some(JobWork::ApplyingExclusion),
                unit: Some(ProgressUnit::ExcludedFilesRemoved),
                can_stop: Some(false),
                retry: Some(JobRetry::Automatic),
                paused: false,
                stalled: false,
                elapsed_ms: 50_000,
                phase_elapsed_ms: 50_000,
                phase_totals_ms: Default::default(),
                last_advance_age_ms: Some(0),
                unpaused_idle_ms: 0,
                discovered_files: None,
                captured_files: 0,
                extracted_files: 0,
                prepared_changes: 40,
                committed_changes: 0,
                publications: 0,
                verified_objects: 0,
                indexed_files: None,
                total_files: Some(100),
                completed_semantic_units: None,
                publication: None,
            },
        })),
        pending_job: None,
        queued_jobs: Vec::new(),
        queue_truncated: Some(false),
        project_paused: Some(false),
        pending_paused: Some(false),
        observed_unix_ms: Some(1_700_000_000_000),
    };
    let stale_lib = Library::new()
        .script("index_status", [tool(blocked)])
        .script("progress", [Ok(stale_prog)])
        .script("watch", [watching(DOCS, true)])
        .script(
            "catalog_policy_status",
            [Ok(ControlResponse::CatalogPolicyStatus {
                index_id: docs_id,
                snapshot: Some(policy_snap(true)),
                job: Some(policy_job(JobState::Running)),
            })],
        );
    let (_, stale_text) = status_row(&stale_lib, &docs, &attempt()).unwrap();
    assert!(
        !stale_text.contains("40 of 100"),
        "B3: stale worker sample must not show old counts:\n{stale_text}"
    );

    // 7. Exhausted cleanup alongside an automatic Index job must NOT promise automatic cleanup retry!
    let cleanup_status = json!({
        "index_state": "available",
        "files": 10,
        "freshness": {"state": "current"},
        "discovery_readiness": {"state": "ready"},
        "source_policy": {
            "application": {
                "physical_cleanup_pending": true,
                "cleanup_error": "current_object_cleanup_failed"
            }
        }
    });
    let idx_prog = ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(DOCS),
        observation: None,
        pending_job: Some(JobRecord {
            id: Sha256Digest::from_bytes([85; 32]),
            project: binding(DOCS),
            kind: JobKind::Index,
            state: JobState::Pending,
            attempts: 0,
            fencing_generation: 0,
            outcome: None,
            work: Some(JobWork::Indexing),
            can_stop: Some(true),
            retry: Some(JobRetry::Automatic),
        }),
        queued_jobs: Vec::new(),
        queue_truncated: Some(false),
        project_paused: Some(false),
        pending_paused: Some(false),
        observed_unix_ms: Some(1_700_000_000_000),
    };
    let cleanup_lib = Library::new()
        .script("index_status", [tool(cleanup_status)])
        .script("progress", [Ok(idx_prog)])
        .script("watch", [watching(DOCS, true)]);
    let (_, cleanup_text) = status_row(&cleanup_lib, &docs, &attempt()).unwrap();
    assert!(
        !cleanup_text.contains("retry automatically"),
        "B3: automatic Index job must not lend retry promise to exhausted cleanup:\n{cleanup_text}"
    );
}

#[test]
fn b4_and_b6_cli_dispatches_on_work_first_uses_native_read_count_and_says_objects_checked() {
    use airk_core::service_progress::{
        JobRetry, JobWork, ProgressObservation, ProgressSchema, ProgressUnit, WorkActivity,
        WorkPhase, WorkProgress,
    };

    // B4: Repair job classified as work=Indexing with 1 fresh + 9 reused files must say
    // "reading files: 10 of 20 files read", NOT "repairing the index"!
    let repair_indexing = ProgressObservation {
        worker: airk_core::service::WorkerIdentity {
            service: Incarnation::from_bytes([1; 16]),
            worker: Incarnation::from_bytes([2; 16]),
            project: binding(DOCS),
            fencing_generation: 1,
        },
        current_fencing_generation: 1,
        observed_unix_ms: 1_700_000_004_000,
        job: JobRecord {
            id: Sha256Digest::from_bytes([90; 32]),
            project: binding(DOCS),
            kind: JobKind::Repair,
            state: JobState::Running,
            attempts: 1,
            fencing_generation: 1,
            outcome: None,
            work: Some(JobWork::Indexing),
            can_stop: Some(true),
            retry: Some(JobRetry::None),
        },
        progress: WorkProgress {
            job: Sha256Digest::from_bytes([90; 32]),
            grant: Incarnation::from_bytes([3; 16]),
            sequence: 2,
            phase: WorkPhase::Extracting,
            activity: None,
            work: Some(JobWork::Indexing),
            unit: Some(ProgressUnit::FilesRead),
            can_stop: Some(true),
            retry: Some(JobRetry::None),
            paused: false,
            stalled: false,
            elapsed_ms: 4_000,
            phase_elapsed_ms: 4_000,
            phase_totals_ms: Default::default(),
            last_advance_age_ms: Some(0),
            unpaused_idle_ms: 0,
            discovered_files: None,
            captured_files: 10,
            extracted_files: 1,
            prepared_changes: 0,
            committed_changes: 0,
            publications: 0,
            verified_objects: 0,
            indexed_files: Some(10),
            total_files: Some(20),
            completed_semantic_units: None,
            publication: None,
        },
    };
    let detail = cli_progress_detail(&repair_indexing, false);
    assert!(
        detail.starts_with("reading files: 10 of 20 files read;"),
        "B4: Repair with work=Indexing must render reading files 10 of 20, got: {detail}"
    );
    assert!(!detail.contains("repairing the index"), "{detail}");

    // B6: Exclusion cleanup (Retiring + ObjectsChecked) says "objects checked" and NEVER "reclaimed".
    let excl_retiring = ProgressObservation {
        worker: repair_indexing.worker,
        current_fencing_generation: 1,
        observed_unix_ms: 1_700_000_008_000,
        job: JobRecord {
            id: Sha256Digest::from_bytes([91; 32]),
            project: binding(DOCS),
            kind: JobKind::Configure,
            state: JobState::Running,
            attempts: 1,
            fencing_generation: 1,
            outcome: None,
            work: Some(JobWork::ApplyingExclusion),
            can_stop: Some(false),
            retry: Some(JobRetry::Automatic),
        },
        progress: WorkProgress {
            job: Sha256Digest::from_bytes([91; 32]),
            grant: Incarnation::from_bytes([4; 16]),
            sequence: 3,
            phase: WorkPhase::Retiring,
            activity: Some(WorkActivity::ApplyingExclusion),
            work: Some(JobWork::ApplyingExclusion),
            unit: Some(ProgressUnit::ObjectsChecked),
            can_stop: Some(false),
            retry: Some(JobRetry::Automatic),
            paused: false,
            stalled: false,
            elapsed_ms: 8_000,
            phase_elapsed_ms: 3_000,
            phase_totals_ms: Default::default(),
            last_advance_age_ms: Some(0),
            unpaused_idle_ms: 0,
            discovered_files: None,
            captured_files: 0,
            extracted_files: 0,
            prepared_changes: 40,
            committed_changes: 0,
            publications: 0,
            verified_objects: 32,
            indexed_files: None,
            total_files: Some(40),
            completed_semantic_units: None,
            publication: None,
        },
    };
    let retiring_detail = cli_progress_detail(&excl_retiring, true);
    assert!(
        retiring_detail.starts_with("cleaning up: 32 objects checked;"),
        "B6: exclusion retiring must say 32 objects checked, got: {retiring_detail}"
    );
    assert!(
        !retiring_detail.contains("reclaimed"),
        "B6: exclusion retiring must never say reclaimed: {retiring_detail}"
    );
    let _ = ProgressSchema::V2;
}

#[test]
fn c3_cli_policy_order_waiting_with_failed_policy_read_and_running_over_existing_index() {
    use airk_core::{
        catalog_policy::PolicySnapshot,
        index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, SourceRootId},
        service_progress::{
            JobRetry, JobWork, ProgressObservation, ProgressSchema, ProgressUnit, WorkActivity,
            WorkPhase, WorkProgress,
        },
        source_policy::{DenyReason, DenyRule, SourcePolicy, SourceRoot},
    };
    let docs_id: IndexId = DOCS.parse().unwrap();
    let library_native = Library::new();
    let docs = folders_of(&library_native, "Docs").pop().unwrap();

    let blocked_existing = json!({
        "index_state": "unavailable",
        "files": 42,
        "publication": {"token": "airk-r1:01010101010101010101010101010101:2:02020202020202020202020202020202"},
        "index_error": {"code": "source_policy_unavailable"},
        "freshness": {"state": "unknown", "reason": "evidence_unavailable"},
        "source_policy": {"removal_pending": true, "control_dependencies": ["source_policy"]},
        "discovery_readiness": {"state": "unavailable"}
    });

    // 1. Waiting exclusion in progress, but catalog_policy_status fails -> must report unknown!
    let waiting_prog = ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(DOCS),
        observation: None,
        pending_job: Some(JobRecord {
            id: Sha256Digest::from_bytes([93; 32]),
            project: binding(DOCS),
            kind: JobKind::Configure,
            state: JobState::Pending,
            attempts: 0,
            fencing_generation: 0,
            outcome: None,
            work: Some(JobWork::ApplyingExclusion),
            can_stop: Some(false),
            retry: Some(JobRetry::Automatic),
        }),
        queued_jobs: Vec::new(),
        queue_truncated: Some(false),
        project_paused: Some(false),
        pending_paused: Some(false),
        observed_unix_ms: Some(1_700_000_000_000),
    };
    let wait_fail_lib = Library::new()
        .script("index_status", [tool(blocked_existing.clone())])
        .script("progress", [Ok(waiting_prog)])
        .script("watch", [watching(DOCS, true)])
        .script("catalog_policy_status", [failure("service_busy")]);
    let (_, wait_fail_text) = status_row(&wait_fail_lib, &docs, &attempt()).unwrap();
    assert!(
        wait_fail_text.contains("Index: unavailable (exclusion status unknown)"),
        "C3: failed policy read must not be masked by pending queue:\n{wait_fail_text}"
    );

    // 2. Running exclusion over an existing index -> must NOT say "none yet"!
    let running_id = Sha256Digest::from_bytes([94; 32]);
    let running_job = JobRecord {
        id: running_id,
        project: binding(DOCS),
        kind: JobKind::Configure,
        state: JobState::Running,
        attempts: 1,
        fencing_generation: 1,
        outcome: None,
        work: Some(JobWork::ApplyingExclusion),
        can_stop: Some(false),
        retry: Some(JobRetry::Automatic),
    };
    let running_prog = ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project: binding(DOCS),
        observation: Some(Box::new(ProgressObservation {
            worker: airk_core::service::WorkerIdentity {
                service: Incarnation::from_bytes([1; 16]),
                worker: Incarnation::from_bytes([2; 16]),
                project: binding(DOCS),
                fencing_generation: 1,
            },
            current_fencing_generation: 1,
            observed_unix_ms: 1_700_000_000_000,
            job: running_job.clone(),
            progress: WorkProgress {
                job: running_id,
                grant: Incarnation::from_bytes([3; 16]),
                sequence: 2,
                phase: WorkPhase::Preparing,
                activity: Some(WorkActivity::ApplyingExclusion),
                work: Some(JobWork::ApplyingExclusion),
                unit: Some(ProgressUnit::ExcludedFilesRemoved),
                can_stop: Some(false),
                retry: Some(JobRetry::Automatic),
                paused: false,
                stalled: false,
                elapsed_ms: 10_000,
                phase_elapsed_ms: 10_000,
                phase_totals_ms: Default::default(),
                last_advance_age_ms: Some(0),
                unpaused_idle_ms: 0,
                discovered_files: None,
                captured_files: 0,
                extracted_files: 0,
                prepared_changes: 15,
                committed_changes: 0,
                publications: 0,
                verified_objects: 0,
                indexed_files: None,
                total_files: Some(30),
                completed_semantic_units: None,
                publication: None,
            },
        })),
        pending_job: None,
        queued_jobs: Vec::new(),
        queue_truncated: Some(false),
        project_paused: Some(false),
        pending_paused: Some(false),
        observed_unix_ms: Some(1_700_000_000_000),
    };
    let snap = PolicySnapshot {
        schema: 1,
        operation_id: Incarnation::from_bytes([95; 16]),
        policy: SourcePolicy {
            schema: airk_core::source_policy::POLICY_SCHEMA.into(),
            index_id: docs_id,
            owner_binding: binding(DOCS),
            namespace: "collections-1.4".into(),
            collection: "docs".into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id: SourceRootId::from_identity(Incarnation::from_bytes([96; 16])),
                canonical_path: "D:\\docs".into(),
                aliases: Vec::new(),
                owner: true,
            }],
            positive_includes: None,
            denies: vec![DenyRule {
                rule_id: DenyId::from_identity(Incarnation::from_bytes([97; 16])),
                source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([96; 16])),
                kind: PathScope::Subtree,
                path: "secret".into(),
                reason: DenyReason::Trim,
                created_epoch: CatalogRevision::INITIAL,
                size: None,
            }],
            generated_files: None,
        },
        job: running_id,
        application: None,
        application_job: None,
        last_error: None,
        size_adjustment_open: false,
        remembered: Vec::new(),
    };
    let running_lib = Library::new()
        .script("index_status", [tool(blocked_existing)])
        .script("progress", [Ok(running_prog)])
        .script("watch", [watching(DOCS, true)])
        .script(
            "catalog_policy_status",
            [Ok(ControlResponse::CatalogPolicyStatus {
                index_id: docs_id,
                snapshot: Some(snap),
                job: Some(running_job),
            })],
        );
    let (_, running_text) = status_row(&running_lib, &docs, &attempt()).unwrap();
    assert!(
        !running_text.contains("none yet"),
        "C3: running exclusion over an existing index must never say 'none yet':\n{running_text}"
    );
    assert!(
        running_text.contains("Index: unavailable (applying an exclusion)"),
        "C3: expected unavailable (applying an exclusion):\n{running_text}"
    );
    assert!(
        running_text.contains("15 of 30 excluded files processed"),
        "C3: matching progress counts must be shown:\n{running_text}"
    );
}

#[test]
fn index_status_text_names_omitted_files_and_advises_utf8_only_for_text_formats() {
    let base_folder = folders_of(&Library::new(), "Docs").pop().unwrap();
    let text_status = json!({
        "schema": "airk.index.status/3",
        "index_state": "available",
        "files": 1,
        "freshness": {
            "describes": "folder",
            "state": "current",
            "checked_unix_ms": 1_700_000_000_000u64,
            "last_reconciled_unix_ms": 1_700_000_000_000u64,
        },
        "discovery_readiness": {"state": "ready"},
        "omissions": {
            "files": 3,
            "formats": [
                {
                    "extension": "txt",
                    "files": 3,
                    "paths": ["ansi.txt", "utf16.txt", "esc\x1b[31m.txt"],
                }
            ],
            "truncated": true,
        },
    });
    let text_lib = Library::new()
        .script("index_status", [tool(text_status)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (row, text) = status_row(&text_lib, &base_folder, &attempt()).unwrap();
    assert_eq!(row["index_status"]["omissions"]["files"], 3);
    assert!(
        text.contains("Left out: 3 files could not be read as UTF-8 text."),
        "CLI status must summarize omitted text files without claiming .txt is unsupported:\n{text}"
    );
    assert!(
        !text.contains("cannot read as text"),
        "CLI status must not read as if AIRK does not support .txt:\n{text}"
    );
    assert!(
        text.contains("ansi.txt") && text.contains("utf16.txt"),
        "CLI status must name omitted files:\n{text}"
    );
    assert!(
        text.contains(r#""esc\u{1b}[31m.txt""#) && !text.contains('\x1b'),
        "CLI status must neutralize escape sequences in omitted file names:\n{text}"
    );
    assert!(
        text.contains("save them as UTF-8"),
        "CLI status must give UTF-8 advice when text extensions are omitted:\n{text}"
    );
    assert!(
        text.contains("More is left out than this list shows."),
        "CLI status must disclose a truncated omissions list:\n{text}"
    );

    let extensionless_status = json!({
        "schema": "airk.index.status/3",
        "index_state": "available",
        "files": 1,
        "freshness": {
            "describes": "folder",
            "state": "current",
            "checked_unix_ms": 1_700_000_000_000u64,
            "last_reconciled_unix_ms": 1_700_000_000_000u64,
        },
        "discovery_readiness": {"state": "ready"},
        "omissions": {
            "files": 1,
            "formats": [
                {"extension": "", "files": 1, "paths": ["README"]}
            ],
        },
    });
    let ext_lib = Library::new()
        .script("index_status", [tool(extensionless_status)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (_, ext_text) = status_row(&ext_lib, &base_folder, &attempt()).unwrap();
    assert!(
        ext_text.contains("If this is a text file, save it as UTF-8"),
        "CLI status must start extensionless UTF-8 advice with 'If this is a text file':\n{ext_text}"
    );

    let binary_status = json!({
        "schema": "airk.index.status/3",
        "index_state": "available",
        "files": 2,
        "freshness": {
            "describes": "folder",
            "state": "current",
            "checked_unix_ms": 1_700_000_000_000u64,
            "last_reconciled_unix_ms": 1_700_000_000_000u64,
        },
        "discovery_readiness": {"state": "ready"},
        "omissions": {
            "files": 5,
            "formats": [
                {"extension": "pdf", "files": 4, "paths": ["manual.pdf", "spec.pdf"]},
                {"extension": "png", "files": 1, "paths": ["logo.png"]},
            ],
            "withheld_folders": ["vendor/sub"],
            "unexamined_roots": 1,
        },
    });
    let binary_lib = Library::new()
        .script("index_status", [tool(binary_status)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (_, binary_text) = status_row(&binary_lib, &base_folder, &attempt()).unwrap();
    assert!(
        binary_text.contains("Left out: 5 files have formats that AIRK cannot read as text."),
        "CLI status must summarize binary omissions:\n{binary_text}"
    );
    assert!(
        binary_text.contains(".pdf: 4 files, such as manual.pdf, spec.pdf"),
        "CLI status must mark partial samples with 'such as':\n{binary_text}"
    );
    assert!(
        binary_text.contains(".png: 1 file, logo.png"),
        "CLI status must list exact samples without 'such as':\n{binary_text}"
    );
    assert!(
        !binary_text.contains("UTF-8"),
        "CLI status must NOT advise saving PDF/PNG files as UTF-8:\n{binary_text}"
    );
    assert!(
        binary_text.contains("vendor/sub"),
        "CLI status must list withheld folders:\n{binary_text}"
    );
    assert!(
        binary_text.contains("AIRK has not finished checking one of its folders."),
        "CLI status must disclose unexamined roots:\n{binary_text}"
    );

    let csv_status = json!({
        "schema": "airk.index.status/3",
        "index_state": "available",
        "files": 1,
        "freshness": {
            "describes": "folder",
            "state": "current",
            "checked_unix_ms": 1_700_000_000_000u64,
            "last_reconciled_unix_ms": 1_700_000_000_000u64,
        },
        "discovery_readiness": {"state": "ready"},
        "omissions": {
            "files": 1,
            "formats": [
                {"extension": "csv", "files": 1, "paths": ["sales.csv"]}
            ],
        },
    });
    let csv_lib = Library::new()
        .script("index_status", [tool(csv_status)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (_, csv_text) = status_row(&csv_lib, &base_folder, &attempt()).unwrap();
    assert!(
        csv_text.contains("Left out: 1 file could not be read as UTF-8 text."),
        "CLI status must treat omitted .csv as non-UTF-8 text, not an unsupported format:\n{csv_text}"
    );
    assert!(
        csv_text.contains(".csv: 1 file, sales.csv"),
        "CLI status must name omitted .csv file:\n{csv_text}"
    );
    assert!(
        csv_text
            .contains("If this is a text file, save it as UTF-8 and refresh so AIRK can index it."),
        "CLI status must give UTF-8 advice for omitted .csv:\n{csv_text}"
    );

    let mixed_unknown_status = json!({
        "schema": "airk.index.status/3",
        "index_state": "available",
        "files": 1,
        "freshness": {
            "describes": "folder",
            "state": "current",
            "checked_unix_ms": 1_700_000_000_000u64,
            "last_reconciled_unix_ms": 1_700_000_000_000u64,
        },
        "discovery_readiness": {"state": "ready"},
        "omissions": {
            "files": 2,
            "formats": [
                {"extension": "pdf", "files": 1, "paths": ["manual.pdf"]},
                {"extension": "reg", "files": 1, "paths": ["settings.reg"]},
            ],
        },
    });
    let mixed_lib = Library::new()
        .script("index_status", [tool(mixed_unknown_status)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (_, mixed_text) = status_row(&mixed_lib, &base_folder, &attempt()).unwrap();
    assert!(
        mixed_text.contains("Left out: 2 files could not be read as UTF-8 text or have formats that AIRK cannot read as text."),
        "CLI status must use the mixed summary for unknown + binary omissions:\n{mixed_text}"
    );
    assert!(
        mixed_text.contains(
            "If these are text files, save them as UTF-8 and refresh so AIRK can index them."
        ),
        "CLI status must give plural UTF-8 advice starting with 'If' under 2 omitted files:\n{mixed_text}"
    );
}

/// A failure for size does not hide what the last complete scan left out, and
/// each kind of content that is missing has its own lines.
#[test]
fn status_names_a_size_failure_beside_files_in_use_and_skipped_links() {
    let mut document = index_document(3);
    document["freshness"]["reason"] = json!("reconciliation_failed");
    document["freshness"]["failure"] = json!("source_limit_exceeded");
    document["left_out_for_size"] = json!({"total": 1, "truncated": false, "folders": [
        {"path": "runs", "limit": "files", "allowed": 100_000, "measured": 120_000,
            "source_bytes": 5, "files": 30_000}]});
    document["omissions"] = json!({"files": 0, "formats": [],
        "in_use_files": {"total": 1, "stale": 1, "missing": 0,
            "files": [{"path": "budget.xlsx", "stale": true}]},
        "skipped_links": {"total": 2, "directories": 1, "files": 1, "other": 0,
            "paths": ["shared", "today.txt"]}});
    let folder = folders_of(&Library::new(), "Docs").pop().unwrap();
    let native = Library::new()
        .script("index_status", [tool(document)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (_, text) = status_row(&native, &folder, &attempt()).unwrap();
    for named in [
        "Left out because the folder is over the limit of 100000 files:\n    runs/",
        "Size: the last indexing stopped because this folder is over a size limit.",
        "In use by another program: 1 file",
        "budget.xlsx",
        "today.txt",
    ] {
        assert_eq!(text.matches(named).count(), 1, "{named} in {text}");
    }
    assert!(!text.contains("Another program is using a file"), "{text}");
}

#[test]
fn cli_status_and_refresh_wait_report_in_use_files_in_text_and_json() {
    let held_status = json!({
        "schema": "airk.index.status/3",
        "index_state": "available",
        "files": 12,
        "freshness": {
            "describes": "folder",
            "state": "unknown",
            "reason": "files_in_use",
            "checked_unix_ms": 1_700_000_000_000u64,
            "last_reconciled_unix_ms": 1_700_000_000_000u64,
        },
        "discovery_readiness": {"state": "ready"},
        "omissions": {
            "files": 0,
            "formats": [],
            "in_use_files": {
                "total": 2,
                "stale": 1,
                "missing": 1,
                "files": [
                    {"path": "budget.xlsx", "stale": true},
                    {"path": "draft.docx", "stale": false}
                ]
            }
        },
    });
    let base_folder = folders_of(&Library::new(), "Docs").pop().unwrap();
    let lib = Library::new()
        .script("index_status", [tool(held_status.clone())])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (row, text) = status_row(&lib, &base_folder, &attempt()).unwrap();
    assert_eq!(row["index_status"]["omissions"]["in_use_files"]["total"], 2);
    assert!(
        text.contains("files in use by another program"),
        "CLI status freshness must name files in use:\n{text}"
    );
    assert!(
        text.contains(
            "In use by another program: 2 files (1 with kept earlier content that may be out of date, 1 not indexed yet). AIRK will retry automatically."
        ),
        "CLI status must report stale and missing held counts:\n{text}"
    );
    assert!(
        text.contains("Files: budget.xlsx, draft.docx"),
        "CLI status must list held paths:\n{text}"
    );

    // Watch OFF and paused must NOT promise automatic retry (F7-B2-5 / A5).
    let unwatched_lib = Library::new()
        .script("index_status", [tool(held_status.clone())])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, false)]);
    let (_, unwatched_text) = status_row(&unwatched_lib, &base_folder, &attempt()).unwrap();
    assert!(
        !unwatched_text.contains("AIRK will retry automatically"),
        "watching off must not promise automatic retry:\n{unwatched_text}"
    );
    assert!(
        unwatched_text.contains("Refresh the folder after you close the program."),
        "watching off must tell user to refresh:\n{unwatched_text}"
    );

    let paused_lib = Library::new()
        .script("index_status", [tool(held_status.clone())])
        .script("progress", [progress(DOCS, true, 0)])
        .script("watch", [watching(DOCS, true)]);
    let (_, paused_text) = status_row(&paused_lib, &base_folder, &attempt()).unwrap();
    assert!(
        !paused_text.contains("AIRK will retry automatically"),
        "paused folder must not promise automatic retry:\n{paused_text}"
    );
    assert!(
        paused_text.contains("Refresh the folder after you close the program."),
        "paused folder must tell user to refresh:\n{paused_text}"
    );

    // F7-B2-15: canceled automatic retry (even with watch enabled and not paused)
    // must NOT promise automatic retry.
    let mut canceled_obs = watch(true);
    canceled_obs.automatic_retry_canceled = true;
    let canceled_lib = Library::new()
        .script("index_status", [tool(held_status.clone())])
        .script("progress", [progress(DOCS, false, 0)])
        .script(
            "watch",
            [Ok(ControlResponse::Watch {
                project: binding(DOCS),
                observation: canceled_obs,
            })],
        );
    let (_, canceled_text) = status_row(&canceled_lib, &base_folder, &attempt()).unwrap();
    assert!(
        !canceled_text.contains("AIRK will retry automatically"),
        "F7-B2-15: canceled retry must not promise automatic retry:\n{canceled_text}"
    );
    assert!(
        canceled_text.contains("Refresh the folder after you close the program."),
        "F7-B2-15: canceled retry must tell user to refresh:\n{canceled_text}"
    );

    // F7-B2-2 & F7-B2-16: `source_file_in_use` prints unified guidance (no rebuild advice).
    let failed_rebuild_status = json!({
        "schema": "airk.index.status/3",
        "index_state": "available",
        "files": 12,
        "freshness": {
            "describes": "folder",
            "state": "unknown",
            "reason": "reconciliation_failed",
            "failure": "source_file_in_use",
            "checked_unix_ms": 1_700_000_000_000u64,
            "last_reconciled_unix_ms": 1_700_000_000_000u64,
        },
        "discovery_readiness": {"state": "ready"},
    });
    let failed_lib = Library::new()
        .script("index_status", [tool(failed_rebuild_status)])
        .script("progress", [progress(DOCS, false, 0)])
        .script("watch", [watching(DOCS, false)]);
    let (_, failed_text) = status_row(&failed_lib, &base_folder, &attempt()).unwrap();
    assert!(
        failed_text.contains(
            "Another program is using a file that AIRK needs. Close the program, then try again."
        ),
        "status must explain source_file_in_use failure:\n{failed_text}"
    );
    assert!(
        !failed_text.contains("rebuild"),
        "F7-B2-16: source_file_in_use status must not advise rebuild:\n{failed_text}"
    );

    // F7-B2-1: `airk index refresh --wait` creates its read attempt AFTER the wait
    // (never before) and does not falsely promise automatic retry when watch state is unknown.
    let wait_lib = Library::new()
        .script("client_request_prepare", [prepared(1, DOCS)])
        .script(
            "client_request_submit",
            [queued(1, DOCS, JobState::Pending)],
        )
        .script("client_request_forget", [forgotten()])
        .script(
            "job",
            [
                queued(1, DOCS, JobState::Running),
                queued(1, DOCS, JobState::Succeeded),
            ],
        )
        .script("index_status", [tool(held_status)]);
    let waited = std::cell::Cell::new(false);
    let attempt_after_wait = std::cell::Cell::new(false);
    let mut make_attempt = || {
        assert!(
            waited.get(),
            "F7-B2-1: read attempt must be created AFTER waiting for jobs to finish"
        );
        attempt_after_wait.set(true);
        Ok(attempt())
    };
    let answer = refresh_with_status(
        &wait_lib,
        std::slice::from_ref(&base_folder),
        Some(None),
        Some(&mut make_attempt),
        &mut |_| waited.set(true),
    )
    .expect("refresh --wait with held files must succeed");
    assert!(
        attempt_after_wait.get(),
        "attempt factory must be called after wait"
    );
    let data = answer.data.into_value();
    assert_eq!(data["folders"][0]["job"]["state"], "succeeded");
    assert_eq!(data["folders"][0]["in_use_files"]["total"], 2);
    assert_eq!(
        data["folders"][0]["in_use_files"]["files"],
        json!([
            {"path": "budget.xlsx", "stale": true},
            {"path": "draft.docx", "stale": false}
        ])
    );
    assert!(
        answer.text.contains("budget.xlsx, draft.docx"),
        "refresh --wait text must name held files:\n{}",
        answer.text
    );
    // Issue 29: a refresh that was waited for is told in words, without the
    // job ID. This job reports no publication, so no number is attributed.
    assert!(
        answer.text.starts_with("Docs: refresh finished.\n"),
        "{}",
        answer.text
    );
    assert!(!answer.text.contains(&"01".repeat(32)), "{}", answer.text);
    assert_eq!(data["folders"][0]["job"]["id"], "01".repeat(32));
    assert!(
        !answer.text.contains("AIRK will retry automatically."),
        "refresh --wait must not unconditionally promise automatic retry:\n{}",
        answer.text
    );

    // F7-B2-1: if status cannot be read after the wait, report explicitly instead of silence.
    let refused_status_lib = Library::new()
        .script("client_request_prepare", [prepared(2, DOCS)])
        .script(
            "client_request_submit",
            [queued(2, DOCS, JobState::Pending)],
        )
        .script("client_request_forget", [forgotten()])
        .script("job", [queued(2, DOCS, JobState::Succeeded)])
        .script(
            "index_status",
            [Err(CliFailure::new(
                ExitClass::Refused,
                crate::contract::reply::CliError::new("read_attempt_expired", true, "expired"),
            ))],
        );
    let mut make_attempt_2 = || Ok(attempt());
    let refused_answer = refresh_with_status(
        &refused_status_lib,
        &[base_folder],
        Some(None),
        Some(&mut make_attempt_2),
        &mut |_| {},
    )
    .expect("refresh --wait still succeeds when post-wait status fails");
    let refused_data = refused_answer.data.into_value();
    assert_eq!(refused_data["folders"][0]["in_use_check_failed"], true);
    assert!(
        refused_answer
            .text
            .contains("Could not check for files in use. Run airk index status --in Docs"),
        "refused post-wait status must print fallback line:\n{}",
        refused_answer.text
    );
    assert!(
        refused_answer.text.starts_with("Docs: refresh finished.\n"),
        "{}",
        refused_answer.text
    );
}

/// A waited refresh attributes a count only to the publication it reported.
#[test]
fn a_finished_refresh_gives_the_number_of_files_it_can_attribute() {
    use airk_core::service::JobOutcome;

    const TOKEN: &str = "airk-r1:408859a68825d59698923d663c50f0ba:4:0000000000000000000000000000000000000000000000000000000000001e87";
    let format = |revision: Option<&str>, status| {
        let mut finished = job(1, DOCS, JobState::Succeeded);
        finished.outcome = Some(JobOutcome::Succeeded {
            revision: revision.map(|token| token.parse().unwrap()),
        });
        let native = Library::new()
            .script("client_request_prepare", [prepared(1, DOCS)])
            .script(
                "client_request_submit",
                [queued(1, DOCS, JobState::Pending)],
            )
            .script("client_request_forget", [forgotten()])
            .script("job", [Ok(ControlResponse::Job { job: finished })])
            .script("index_status", [tool(status)]);
        let mut make_attempt = || Ok(attempt());
        refresh_with_status(
            &native,
            &folders_of(&native, "Docs"),
            Some(None),
            Some(&mut make_attempt),
            &mut |_| {},
        )
        .unwrap()
        .text
    };
    let status = |cached, token, files| json!({"cached": cached, "publication": {"token": token}, "files": files});
    assert_eq!(
        format(Some(TOKEN), status(false, TOKEN, json!(4))),
        "Docs: refresh finished. 4 files in the index.\n"
    );
    assert_eq!(
        format(Some(TOKEN), status(false, TOKEN, json!(1))),
        "Docs: refresh finished. 1 file in the index.\n"
    );
    for (revision, reply) in [
        (Some(TOKEN), status(true, TOKEN, json!(4))),
        (Some(TOKEN), status(false, "another-publication", json!(4))),
        (Some(TOKEN), status(false, TOKEN, Value::Null)),
        (
            Some(TOKEN),
            json!({"files": 4, "publication": {"token": TOKEN}}),
        ),
        (None, status(false, TOKEN, json!(4))),
    ] {
        assert_eq!(format(revision, reply), "Docs: refresh finished.\n");
    }
}

/// Issue 29, preserved: a refresh that was not waited for keeps its job ID in
/// the text, whatever its state, because `airk job wait` takes it.
#[test]
fn a_refresh_that_was_not_waited_for_keeps_its_job_id() {
    let native = Library::new()
        .script("client_request_prepare", [prepared(1, DOCS)])
        .script(
            "client_request_submit",
            [queued(1, DOCS, JobState::Succeeded)],
        )
        .script("client_request_forget", [forgotten()]);
    let answer = refresh_with_status(
        &native,
        &folders_of(&native, "Docs"),
        None,
        None,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(
        answer.text,
        format!("Docs: {} succeeded\n", "01".repeat(32))
    );
}

#[test]
fn cli_status_renders_skipped_links_sanitized_with_json_parity() {
    let status_with_links = json!({
        "schema": "airk.index.status/3",
        "index_state": "available",
        "files": 12,
        "omissions": {
            "files": 0,
            "formats": [],
            "skipped_links": {
                "total": 10,
                "directories": 7,
                "files": 3,
                "paths": ["vendor/link_a", "bad\x1b[31m_link"],
                "truncated": true
            }
        }
    });
    let mut out = String::new();
    append_omissions(&mut out, status_with_links.get("omissions"), Some(true));
    assert!(
        out.contains(
            "Skipped links: AIRK does not follow links. 10 links were skipped: 7 to folders, 3 to files."
        ),
        "missing skipped links summary:\n{out}"
    );
    assert!(
        out.contains("Links, such as: vendor/link_a"),
        "missing skipped links examples:\n{out}"
    );
    assert!(
        !out.contains('\x1b'),
        "control characters in link names must be sanitized:\n{out}"
    );
    assert!(
        out.contains("More links were skipped than this list shows."),
        "missing truncation note:\n{out}"
    );
    assert!(
        out.contains("Links to files that are indexed here anyway do not affect searches."),
        "missing same-folder links note:\n{out}"
    );
}

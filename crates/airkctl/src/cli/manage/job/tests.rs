// SPDX-License-Identifier: Apache-2.0
use super::super::tests::*;
use super::*;
use airk_core::{service::ProjectBinding, service_progress::ProgressSchema};
use serde_json::Value;
use std::num::NonZeroU64;

fn id(byte: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([byte; 32])
}

fn progress(project: ProjectBinding, pending: Option<JobRecord>, queued: Vec<JobRecord>) -> Reply {
    Ok(ControlResponse::Progress {
        schema: ProgressSchema::V2,
        project,
        observation: None,
        pending_job: pending,
        queue_truncated: Some(!queued.is_empty()),
        queued_jobs: queued,
        project_paused: Some(false),
        pending_paused: None,
        observed_unix_ms: Some(5),
    })
}

fn replied(job: JobRecord) -> Reply {
    Ok(ControlResponse::Job { job })
}

#[test]
fn list_keeps_each_folders_jobs() {
    let native = Library::new().script(
        "progress",
        [
            progress(
                binding(PAYMENTS),
                Some(job(1, PAYMENTS, JobState::Pending)),
                vec![job(2, PAYMENTS, JobState::Pending)],
            ),
            progress(binding(DOCS), None, Vec::new()),
        ],
    );
    let listed = list(&native, None).unwrap();
    assert_eq!(
        listed.text,
        format!(
            "Payments: {}  index  waiting\nPayments: {}  index  waiting\n",
            "01".repeat(32),
            "02".repeat(32)
        )
    );
    assert_eq!(
        data(Ok(listed)),
        json!({"folders": [
            {"index_id": PAYMENTS, "name": "Payments", "active": null,
                "pending_job": job_row(1, PAYMENTS, "pending"),
                "queued_jobs": [job_row(2, PAYMENTS, "pending")], "queue_truncated": true},
            {"index_id": DOCS, "name": "Docs", "active": null, "pending_job": null,
                "queued_jobs": [], "queue_truncated": false},
        ]})
    );
    // One folder is asked when one is named, and no jobs are a success.
    let native = Library::new().script("progress", [progress(binding(DOCS), None, Vec::new())]);
    let one = list(&native, Some(&read_base("Docs").unwrap())).unwrap();
    assert_eq!(one.text, "No jobs are running or waiting.");
    assert_eq!(native.count("progress"), 1);
}

#[test]
fn show_gives_the_native_record() {
    let mut failed = job(3, DOCS, JobState::Failed);
    failed.outcome = Some(JobOutcome::Failed {
        code: "source_busy".into(),
    });
    let native = Library::new().script("job", [replied(failed), failure("unknown_job")]);
    let shown = read(&native, id(3), None)
        .and_then(|job| answer(&job))
        .unwrap();
    assert_eq!(
        shown.text,
        format!("{}  index  failed (source_busy)", "03".repeat(32))
    );
    let mut expected = job_row(3, DOCS, "failed");
    expected["outcome"] = json!({"state": "failed", "code": "source_busy"});
    assert_eq!(data(Ok(shown)), json!({"job": expected}));
    assert_eq!(
        refusal_of(read(&native, id(3), None)),
        (ExitClass::Refused, "unknown_job".into())
    );
}

fn waited(
    replies: Vec<Reply>,
    until: Option<Instant>,
) -> (Result<JobRecord, CliFailure>, Vec<u64>) {
    let native = Library::new().script("job", replies);
    let mut pauses = Vec::new();
    let result = wait(&native, id(1), until, &mut |time| {
        pauses.push(u64::try_from(time.as_millis()).unwrap());
    });
    (result, pauses)
}

#[test]
fn wait_ends_with_the_job_and_obeys_a_busy_service() {
    let (result, pauses) = waited(
        vec![
            replied(job(1, DOCS, JobState::Pending)),
            Ok(ControlResponse::Retry(ManagementRetry {
                code: "registry_busy".into(),
                retry_after_ms: NonZeroU64::new(70).unwrap(),
            })),
            replied(job(1, DOCS, JobState::Running)),
            replied(job(1, DOCS, JobState::Succeeded)),
        ],
        None,
    );
    assert!(result.is_ok_and(|job| job.state == JobState::Succeeded));
    assert_eq!(pauses, [500, 70, 500]);
}

/// A script sees a job that did not succeed as a failure, with the record.
#[test]
fn a_job_that_did_not_succeed_fails_the_wait() {
    let mut broken = job(1, DOCS, JobState::Failed);
    broken.outcome = Some(JobOutcome::Failed {
        code: "no_space".into(),
    });
    for (record, code, message) in [
        (broken, "job_failed", "The job failed: no_space."),
        (
            job(1, DOCS, JobState::Canceled),
            "job_canceled",
            "The job was canceled.",
        ),
    ] {
        let state = if code == "job_failed" {
            "failed"
        } else {
            "canceled"
        };
        let failure = waited(vec![replied(record)], None).0.unwrap_err();
        assert_eq!(failure.class, ExitClass::Refused);
        assert_eq!(failure.error.code, code);
        assert_eq!(failure.error.message, message);
        assert!(!failure.error.retryable);
        assert_eq!(failure.error.job_id, Some("01".repeat(32)));
        let kept: Value = failure.data.unwrap().into_value();
        assert_eq!(kept["job"]["state"], state);
    }
}

#[test]
fn a_wait_that_ends_first_leaves_the_job_running() {
    let (result, pauses) = waited(
        vec![replied(job(1, DOCS, JobState::Running))],
        Some(Instant::now()),
    );
    let failure = result.unwrap_err();
    assert_eq!(failure.class, ExitClass::Refused);
    assert_eq!(failure.error.code, "job_wait_timeout");
    assert!(failure.error.retryable);
    assert_eq!(
        failure.error.hint,
        Some(format!("airk job wait {}", "01".repeat(32)))
    );
    assert_eq!(
        failure.data.unwrap().into_value(),
        json!({"job": job_row(1, DOCS, "running")})
    );
    assert_eq!(pauses, [0; 0]);
}

#[test]
fn cancel_gives_the_record_or_an_unknown_outcome() {
    let native = Library::new().script(
        "cancel",
        [
            replied(job(1, DOCS, JobState::Canceled)),
            failure("job_already_finished"),
            lost(),
        ],
    );
    assert_eq!(
        data(cancel(&native, id(1))),
        json!({"job": job_row(1, DOCS, "canceled")})
    );
    assert_eq!(
        refusal_of(cancel(&native, id(1))),
        (ExitClass::Refused, "job_already_finished".into())
    );
    let unknown = cancel(&native, id(1)).err().unwrap();
    assert_eq!(unknown.class, ExitClass::OutcomeUnknown);
    assert_eq!(
        unknown.error.hint,
        Some(format!("airk job show {}", "01".repeat(32)))
    );
    assert_eq!(
        native.changes.borrow()[0],
        json!({"cancel": {"id": "01".repeat(32)}})
    );
}

#[test]
fn a_job_id_and_a_timeout_are_checked_first() {
    assert!(job_id(&"0a".repeat(32)).is_ok());
    for bad in ["", "0a", &"0A".repeat(32), &"0g".repeat(32)] {
        assert!(job_id(bad).is_err(), "{bad}");
    }
    assert!(until(None).unwrap().is_none());
    assert!(until(Some("10m")).unwrap().is_some());
    assert_eq!(
        refusal_of(until(Some("soon"))),
        (ExitClass::Usage, "invalid_argument".into())
    );
}

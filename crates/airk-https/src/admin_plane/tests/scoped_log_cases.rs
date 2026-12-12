// SPDX-License-Identifier: Apache-2.0
//! Retained wire cases emitted by the Rust parser, ring reader and I3 projection.
use super::*;
use airk_core::service_logs::{LogKind, LogRecord, ScopedLogRequest};
use airk_host::service_logs::{self, Log};
use anyhow::Context as _;
use std::{io::Write as _, path::Path};

const OPERATION: &str = "logs.project_recent";

async fn project_case(name: &str, request: Value, response: HttpResponse) -> Value {
    let status = response.status().as_u16();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let envelope: Value = serde_json::from_slice(&bytes).unwrap();
    json!({"name":name,"body":request,"status":status,"envelope":envelope})
}

fn packet(request: Value) -> Value {
    json!({"scoped_logs":{"request":request}})
}

#[tokio::test]
async fn scoped_log_and_management_retry_semantic_cases() -> anyhow::Result<()> {
    let private = airk_host::test_support::tempdir()?;
    let control = private.path().join("control");
    airk_host::local_ipc::prepare_root(&control)?;
    let instance = Incarnation::from_bytes([0x3e; 16]);
    let project = Sha256Digest::from_bytes([0x15; 32]);
    let other = Sha256Digest::from_bytes([0x17; 32]);
    let (log, writer) = Log::start(control.clone(), instance);
    drop(writer);
    let folder = log
        .log_folder()?
        .join(airk_core::service_logs::LOG_DIRECTORY);
    let log_path = folder.join(airk_core::service_logs::LOG_FILES[0]);
    let mut log_file =
        std::fs::File::create_new(&log_path).context("create synthetic current log")?;
    let record = |observed_unix_ms, project, job, code| LogRecord {
        schema: 1,
        instance,
        observed_unix_ms,
        kind: LogKind::WorkerFailed,
        project,
        job,
        count: 1,
        code,
        process: None,
        message: None,
        previous_exit: None,
    };
    let first = record(1, Some(project), None, None);
    let job = Sha256Digest::from_bytes([0x42; 32]);
    let last = record(4, Some(project), Some(job), Some("fixture_failure".into()));
    for record in [
        &first,
        &record(2, Some(other), None, None),
        &record(3, None, None, Some("unbound_fixture".into())),
        &last,
        &record(5, Some(other), None, Some("other_fixture".into())),
    ] {
        writeln!(log_file, "{}", serde_json::to_string(record)?)?;
    }
    drop(log_file);

    let request = ScopedLogRequest { project, limit: 2 };
    let body = packet(serde_json::to_value(request)?);
    let page = service_logs::scoped_recent(&control, request)?;
    let success = project_case(
        "project_records",
        body.clone(),
        native(OPERATION, ControlResponse::ScopedLogs { page }),
    )
    .await;
    assert_eq!(success["status"], 200);
    assert_eq!(
        success["envelope"],
        json!({
            "schema":"airk-admin/1","ok":true,"operation":OPERATION,"result":{"status":"scoped_logs","page":{
                "schema":1,"project":project,"tail_truncated":true,"records":[
                    {"schema":1,"instance":instance,"observed_unix_ms":1,"kind":"worker_failed","project":project,"job":null,"count":1},
                    {"schema":1,"instance":instance,"observed_unix_ms":4,"kind":"worker_failed","project":project,"job":job,
                        "count":1,"code":"fixture_failure"}
                ]
            }}
        })
    );
    let outside = project_case(
        "outside_scope",
        packet(json!({"project":other,"limit":2})),
        native(
            OPERATION,
            ControlResponse::Failure {
                code: "scoped_read_unavailable".into(),
            },
        ),
    )
    .await;
    assert_eq!(outside["status"], 409);
    assert_eq!(
        outside["envelope"],
        json!({
            "schema":"airk-admin/1","ok":false,"error":{"code":"scoped_read_unavailable","class":"refused",
                "retryable":false,"native":{"status":"failure","code":"scoped_read_unavailable"}}
        })
    );

    let mut cases = vec![success, outside];
    for (name, limit) in [("zero_limit", 0), ("above_maximum", 33)] {
        let invalid = ScopedLogRequest { project, limit };
        assert!(invalid.validate().is_err());
        assert!(service_logs::scoped_recent(&control, invalid).is_err());
        let code = "diagnostic_log_limit_invalid";
        let case = project_case(
            name,
            packet(serde_json::to_value(invalid)?),
            native(OPERATION, ControlResponse::Failure { code: code.into() }),
        )
        .await;
        assert_eq!(case["status"], 409);
        assert_eq!(
            case["envelope"],
            json!({
                "schema":"airk-admin/1","ok":false,"error":{"code":code,"class":"refused",
                    "retryable":false,"native":{"status":"failure","code":code}}
            })
        );
        cases.push(case);
    }
    for (name, project_id) in [
        ("short_project_id", "15".repeat(31)),
        ("non_hex_project_id", "zz".repeat(32)),
    ] {
        let invalid = json!({"project":project_id,"limit":2});
        assert!(serde_json::from_value::<ScopedLogRequest>(invalid.clone()).is_err());
        let case = project_case(
            name,
            packet(invalid),
            refusal(AdminCode::AdminMalformedRequest),
        )
        .await;
        assert_eq!(case["status"], 400);
        assert_eq!(
            case["envelope"],
            json!({
                "schema":"airk-admin/1","ok":false,"error":{"code":"admin_malformed_request","class":"malformed","retryable":false}
            })
        );
        cases.push(case);
    }

    let retry = project_case(
        "registry_busy",
        body,
        native(OPERATION, ControlResponse::registry_busy()),
    )
    .await;
    assert_eq!(retry["status"], 409);
    assert_eq!(
        retry["envelope"],
        json!({
            "schema":"airk-admin/1","ok":false,"error":{"code":"registry_busy","class":"refused",
                "retryable":true,"retry_after_ms":100,"native":{"status":"retry","code":"registry_busy","retry_after_ms":100}}
        })
    );
    cases.push(retry);
    let invalid_retry = json!({"status":"retry","code":"registry_busy","retry_after_ms":0});
    assert!(serde_json::from_value::<ControlResponse>(invalid_retry.clone()).is_err());
    let fixture = json!({
        "schema":"airk.split.admin.scoped-logs/1",
        "cases":cases,
        "rejected_native_retry":invalid_retry
    });
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/split/i3/scoped_logs.json");
    if std::env::var_os("AIRK_WRITE_I3_SCOPED_LOG_CASES").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        std::fs::write(&path, serde_json::to_string_pretty(&fixture)? + "\n")?;
    }
    assert_eq!(
        serde_json::from_slice::<Value>(&std::fs::read(path)?)?,
        fixture
    );
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! `indexes.watch_state` in Admin (contracts §4.3d). These cases go through the
//! listener's own admission, and every expected value is written by hand.
use super::*;

const OPERATION: &str = "indexes.watch_state";
const TARGET: &str = "/admin/api/v1/call/indexes.watch_state";

fn project() -> String {
    "ab".repeat(32)
}

fn watch_body() -> Value {
    json!({"watch": {"project": project()}})
}

/// The service's whole reply for a folder that AIRK watches.
fn watching() -> Value {
    json!({
        "status": "watch",
        "project": project(),
        "observation": {
            "enabled": true,
            "requested_revision": 7,
            "completed_revision": 6,
            "automatic_retries_exhausted": false,
            "automatic_retry_canceled": false,
            "configuration_observed": true,
            "configured_roots": 2,
            "native_roots": 2,
            "backend": "native",
            "failure": null,
            "observed_unix_ms": 1_700_000_000_123_u64,
            "last_reconciled_unix_ms": 1_700_000_000_000_u64,
        },
    })
}

fn scripted(reply: Value) -> ControlResponse {
    serde_json::from_value(reply).unwrap()
}

fn call(headers: &[(&str, &str)], body: &str) -> Request<Full<Bytes>> {
    request("POST", TARGET, headers, body)
}

#[test]
fn the_row_is_a_read_with_the_same_admission_as_indexing_progress() {
    let table = operations::table().unwrap();
    let row = |operation: &str| {
        serde_json::to_value(
            table
                .operations
                .iter()
                .find(|row| row.operation == operation)
                .unwrap(),
        )
        .unwrap()
    };
    for (operation, method) in [(OPERATION, "Watch"), ("indexes.progress", "Progress")] {
        let row = row(operation);
        assert_eq!(row["method"], method);
        assert_eq!(row["plane"], "management", "{operation}");
        assert_eq!(
            row["surfaces"],
            json!(["pipe", "airkctl", "session", "admin"]),
            "{operation}"
        );
        assert_eq!(
            row["authorization"],
            json!(["owner_pipe", "admin_local"]),
            "{operation}"
        );
        assert_eq!(row["effect"], "read", "{operation}");
        assert_eq!(row["idempotency"], "read", "{operation}");
        assert!(row.get("request_key").is_none_or(Value::is_null));
        assert!(row.get("confirmation").is_none_or(Value::is_null));
    }
    let outside: Vec<&str> = table
        .operations
        .iter()
        .filter(|row| !row.surfaces.contains(&contract::Surface::Admin))
        .map(|row| row.operation.as_str())
        .collect();
    assert_eq!(outside.len(), 26, "{outside:?}");
    assert!(!outside.contains(&"search.call"), "{outside:?}");
    for operation in [
        "indexes.resolve",
        "evidence.native_read_scoped",
        "requests.prepare",
    ] {
        assert!(outside.contains(&operation), "{outside:?}");
    }
}

#[tokio::test]
async fn an_admitted_local_request_reads_the_complete_watch_state() {
    let (plane, sent, _) = scripted_plane(vec![Some(scripted(watching()))]);
    let (status, _, body) = answer(
        &plane,
        call(&[HOST, ORIGIN, JSON], &watch_body().to_string()),
        PeerProof::SameUser,
    )
    .await;
    let reply: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(status, 200, "{reply}");
    assert_eq!(
        reply,
        json!({
            "schema": "airk-admin/1",
            "ok": true,
            "operation": "indexes.watch_state",
            "result": watching(),
        })
    );
    assert_eq!(*sent.lock().unwrap(), [watch_body()]);
}

#[tokio::test]
async fn a_request_without_local_authority_never_reaches_the_service() {
    const WRONG_ORIGIN: (&str, &str) = ("origin", "http://127.0.0.1:41235");
    const NO_BEARER: (&str, &str) = ("authorization", "Bearer ");
    let body = watch_body().to_string();
    let (plane, sent, _) = scripted_plane(vec![]);
    for (name, headers, proof, expected) in [
        (
            "another user",
            vec![HOST, ORIGIN, JSON],
            PeerProof::OtherUser,
            403,
        ),
        (
            "an unproven peer",
            vec![HOST, ORIGIN, JSON],
            PeerProof::Unavailable,
            403,
        ),
        (
            "another origin",
            vec![HOST, WRONG_ORIGIN, JSON],
            PeerProof::SameUser,
            403,
        ),
        (
            "no credential",
            vec![HOST, ORIGIN, JSON, NO_BEARER],
            PeerProof::SameUser,
            401,
        ),
    ] {
        let (status, _, _) = answer(&plane, call(&headers, &body), proof).await;
        assert_eq!(status, expected, "{name}");
    }
    let (cookie, csrf) = private_slot(&plane);
    for (name, cookie, csrf) in [
        (
            "an unknown session",
            secrets::secret_text(&[0x77; 32]),
            csrf,
        ),
        (
            "another session's proof",
            cookie,
            secrets::secret_text(&[0x78; 32]),
        ),
    ] {
        let (_, _, body) = answer(
            &plane,
            api_call(&cookie, &csrf, OPERATION, &body),
            PeerProof::SameUser,
        )
        .await;
        assert_eq!(code_of(&body), "admin_session_invalid", "{name}");
    }
    assert!(sent.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_unknown_index_keeps_the_services_refusal() {
    let (plane, sent, _) = scripted_plane(vec![Some(ControlResponse::Failure {
        code: "invalid_registry_request".into(),
    })]);
    let (status, _, body) = answer(
        &plane,
        call(&[HOST, ORIGIN, JSON], &watch_body().to_string()),
        PeerProof::SameUser,
    )
    .await;
    assert_eq!(
        (status, code_of(&body).as_str()),
        (409, "invalid_registry_request")
    );
    assert_eq!(*sent.lock().unwrap(), [watch_body()]);
}

#[tokio::test]
async fn a_malformed_or_extended_body_is_refused_before_dispatch() {
    let (plane, sent, _) = scripted_plane(vec![]);
    for body in [
        "{".to_owned(),
        "{}".to_owned(),
        json!({"watch": {}}).to_string(),
        json!({"watch": {"project": "ab"}}).to_string(),
        json!({"watch": {"project": project(), "enabled": true}}).to_string(),
        json!({"watch": {"project": project()}, "caller": "c1".repeat(16)}).to_string(),
        // Another operation's method under this route, including the write.
        json!({"progress": {"project": project()}}).to_string(),
        json!({"configure_watch": {"project": project(), "enabled": false}}).to_string(),
    ] {
        let (status, _, reply) = answer(
            &plane,
            call(&[HOST, ORIGIN, JSON], &body),
            PeerProof::SameUser,
        )
        .await;
        assert_eq!(
            (status, code_of(&reply).as_str()),
            (400, "admin_malformed_request"),
            "{body}"
        );
    }
    assert!(sent.lock().unwrap().is_empty());
}

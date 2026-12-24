// SPDX-License-Identifier: Apache-2.0
//! Who may read the counts of agent calls through the plane, and what they get.
use super::super::evidence::tests::{answer, cookie, parent, post, refuses_every_stranger};
use super::*;
use airk_core::native_admin::MAX_DEADLINE_NS;
use serde_json::json;
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering},
};

const PATH: &str = "/admin/api/v1/call/usage.read";

fn counts() -> Value {
    json!({
        "first_day": "2026-12-20", "last_day": "2026-12-21", "incomplete": null,
        "tools": ["search"],
        "periods": [{
            "days": 7, "folders_left_out": 0,
            "rows": [{"agent": "codex", "tool": "search", "of": {"kind": "agent"}, "calls": 2, "failed": 1}]
        }]
    })
}

fn reads(outcome: Result<(), &'static str>, asked: Arc<AtomicUsize>) -> AgentUsageReader {
    Arc::new(move || {
        asked.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move { outcome.map(|()| serde_json::from_value(counts()).unwrap()) })
    })
}

fn bare() -> AdminPlane {
    AdminPlane::new(
        Arc::new(|_| Box::pin(async { panic!("the usage read reached a control operation") })),
        Incarnation::from_bytes([9; 16]),
    )
    .with_read_parent(parent())
}

#[tokio::test]
async fn a_signed_in_page_reads_the_counts() {
    let asked = Arc::<AtomicUsize>::default();
    let plane = bare().with_agent_usage(reads(Ok(()), asked.clone()));
    let (status, reply) = answer(&plane, post(PATH, cookie(), "{}".into())).await;
    assert_eq!((status, &reply["result"]), (200, &counts()), "{reply}");
    // The read has no choice in it.
    for body in ["", "[]", "null", r#"{"days":7}"#] {
        let (status, reply) = answer(&plane, post(PATH, cookie(), body.into())).await;
        assert_eq!(status, 400, "{body}: {reply}");
    }
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn nothing_but_an_admitted_session_reaches_the_counts() {
    let plane = bare().with_agent_usage(Arc::new(|| panic!("a stranger reached the counts")));
    refuses_every_stranger(&plane, PATH, "{}").await;
}

#[tokio::test]
async fn a_read_that_cannot_answer_now_says_so_and_can_be_repeated() {
    for code in ["usage_counts_unavailable", "registry_busy"] {
        let plane = bare().with_agent_usage(reads(Err(code), Arc::default()));
        let (status, reply) = answer(&plane, post(PATH, cookie(), "{}".into())).await;
        assert_ne!(status, 200);
        let error = &reply["error"];
        assert_eq!(
            (&error["code"], &error["retryable"]),
            (&json!(code), &json!(true)),
            "{reply}"
        );
    }
    let (_, reply) = answer(&bare(), post(PATH, cookie(), "{}".into())).await;
    assert_eq!(reply["error"]["code"], "not_yet_served");
}

#[tokio::test]
async fn a_read_that_outlives_its_session_says_nothing() {
    let slot: Arc<OnceLock<AdminPlane>> = Arc::default();
    let own = slot.clone();
    let plane = bare().with_agent_usage(Arc::new(move || {
        let plane = own.get().unwrap().clone();
        Box::pin(async move {
            plane.sign_out_for_test().await;
            Ok(serde_json::from_value(counts()).unwrap())
        })
    }));
    assert!(slot.set(plane.clone()).is_ok());
    let (status, reply) = answer(&plane, post(PATH, cookie(), "{}".into())).await;
    assert_eq!(status, 401, "{reply}");
    assert!(!reply.to_string().contains("codex"), "{reply}");
}

/// The editor's page asks over the owner's pipe, in its own Admin session.
#[tokio::test]
async fn the_native_admin_session_reads_the_same_counts() {
    let asked = Arc::<AtomicUsize>::default();
    let plane = bare().with_agent_usage(reads(Ok(()), asked.clone()));
    let deadline = airk_process::monotonic::now_ns().unwrap() + MAX_DEADLINE_NS / 2;
    let ControlResponse::AdminNativeOpened { session, .. } = plane.native_open(deadline) else {
        panic!("no native session");
    };
    let call = async |id: u8| {
        plane
            .native_call(
                session.clone(),
                Incarnation::from_bytes([id; 16]),
                "usage.read".into(),
                serde_json::value::RawValue::from_string("{}".into()).unwrap(),
                deadline,
                Arc::new(|_, _| Box::pin(async { panic!("a control operation was called") })),
                Arc::new(|| true),
            )
            .await
    };
    let ControlResponse::AdminNativeChunk { chunk } = call(1).await else {
        panic!("no reply");
    };
    let reply: Value = serde_json::from_slice(&chunk.data).unwrap();
    assert_eq!((chunk.http_status, &reply["result"]), (200, &counts()));
    plane.native_close(session.clone());
    let ControlResponse::AdminNativeChunk { chunk } = call(2).await else {
        panic!("no refusal");
    };
    assert_eq!(chunk.http_status, 401);
    assert_eq!(asked.load(Ordering::SeqCst), 1);
}

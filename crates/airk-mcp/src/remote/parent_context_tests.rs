// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::read_attempt::ReadAttemptContext;
use std::{sync::Mutex, time::Instant};

struct Observation {
    tool: String,
    arguments: serde_json::Map<String, serde_json::Value>,
    deadline: Instant,
}
#[derive(Default)]
struct Observed(Mutex<Vec<Observation>>);
impl RemoteTools for Observed {
    fn call(
        &self,
        _tool: String,
        _arguments: serde_json::Map<String, serde_json::Value>,
    ) -> RemoteFuture<'_> {
        panic!("contextless backend path must not be used")
    }
    fn call_with_read_context(
        &self,
        tool: String,
        arguments: serde_json::Map<String, serde_json::Value>,
        _limit: usize,
        context: ReadAttemptContext,
    ) -> RemoteFuture<'_> {
        self.0.lock().unwrap().push(Observation {
            tool,
            arguments,
            deadline: context.deadline(),
        });
        Box::pin(async {
            Ok(
                serde_json::json!({"content":[{"type":"text","text":"{\"provenance\":\"original\",\"continuation\":null}"}],"structuredContent":{"provenance":"original","continuation":null},"isError":false}),
            )
        })
    }
}
#[tokio::test]
async fn canonical_transport_keeps_short_and_long_original_context_and_full_result()
-> anyhow::Result<()> {
    let backend = Observed::default();
    let arguments =
        serde_json::json!({"query":"original input","response_mode":"full","include_status":true})
            .as_object()
            .unwrap()
            .clone();
    let mut replies = Vec::new();
    for seconds in [2, 90] {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        let context = ReadAttemptContext::new(deadline, Default::default());
        replies.push(
            call_observed_with_context(&backend, "airk_search".into(), arguments.clone(), context)
                .await?,
        );
        let observations = backend.0.lock().unwrap();
        let observed = observations.last().unwrap();
        assert_eq!(observed.tool, "airk_search");
        assert_eq!(observed.arguments, arguments);
        assert_eq!(observed.deadline, deadline);
    }
    assert_eq!(replies[0], replies[1]);
    assert_eq!(replies[0]["structuredContent"]["provenance"], "original");
    assert_eq!(
        replies[0]["structuredContent"]["continuation"],
        serde_json::Value::Null
    );
    let expired = ReadAttemptContext::new(Instant::now(), Default::default());
    assert!(
        call_observed_with_context(&backend, "airk_search".into(), arguments.clone(), expired)
            .await
            .is_err()
    );
    let cancelled =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(2), Default::default());
    cancelled.cancellation().cancel();
    assert!(
        call_observed_with_context(&backend, "airk_search".into(), arguments, cancelled)
            .await
            .is_err()
    );
    assert_eq!(
        backend.0.lock().unwrap().len(),
        2,
        "expired/cancelled parent must not execute backend work"
    );
    Ok(())
}

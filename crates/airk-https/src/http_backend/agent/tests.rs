// SPDX-License-Identifier: Apache-2.0
//! The HTTP backend adds nothing to a call and changes nothing of its answer.
use super::*;
use airk_core::identity::Incarnation;
use airk_mcp::read_attempt::AgentSelection;
use serde_json::json;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

fn arguments(value: Value) -> Map<String, Value> {
    value.as_object().expect("arguments").clone()
}

#[tokio::test]
async fn a_call_reaches_the_service_as_the_transport_received_it() -> anyhow::Result<()> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let answer = json!({"content":[],"structuredContent":{"ok":true},"isError":false});
    let backend = agent_factory(Arc::new({
        let (seen, answer) = (seen.clone(), answer.clone());
        move |read: AgentRead| {
            seen.lock().unwrap().push((
                read.tool,
                Value::Object(read.arguments),
                read.context.agent_selection().clone(),
                read.client,
            ));
            let answer = answer.clone();
            Box::pin(async move { Ok(answer) })
        }
    }))()?;
    backend.client(ClientFamily::ClaudeCode);
    // A tool that does not exist and a selector in the arguments are for the
    // service to refuse.
    for (tool, given) in [
        ("search", json!({"query":"q","index_ids":["docs"]})),
        ("airk_help", json!({"topic":"skills"})),
        ("find_code", json!({})),
    ] {
        let selection = AgentSelection {
            scope: Some("Payouts".into()),
            workspaces: vec!["/work".into()],
        };
        let context = ReadAttemptContext::for_tool(tool, Default::default())
            .with_agent_selection(selection.clone());
        let result = backend
            .call_with_read_context(tool.into(), arguments(given.clone()), 1, context)
            .await?;
        assert_eq!(result, answer);
        let received = seen.lock().unwrap().pop().expect("a call");
        assert_eq!(
            received,
            (tool.to_owned(), given, selection, ClientFamily::ClaudeCode)
        );
    }
    let names: Vec<_> = backend
        .catalog()
        .iter()
        .map(|tool| tool.name.to_string())
        .collect();
    assert_eq!(
        names,
        [
            "project_overview",
            "search",
            "read_source",
            "map_change",
            "related_code",
            "airk_help"
        ]
    );
    assert_eq!(backend.guidance(), airk_mcp::agent::INSTRUCTIONS);
    assert!(!backend.local_help() && !backend.uses_response_mode("search"));
    Ok(())
}

#[tokio::test]
async fn a_call_keeps_the_deadline_and_the_cancellation_of_its_request() -> anyhow::Result<()> {
    let cancellation = CancellationToken::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    let request_id = Incarnation::from_bytes([0x68; 16]);
    let context =
        ReadAttemptContext::new(deadline, cancellation.clone()).with_request_id(request_id)?;
    let (admitted, started) = tokio::sync::oneshot::channel();
    let admitted = Arc::new(Mutex::new(Some(admitted)));
    let backend = agent_factory(Arc::new(move |read: AgentRead| {
        let admitted = admitted.lock().unwrap().take().expect("one call");
        Box::pin(async move {
            assert_eq!(read.context.deadline(), deadline);
            assert_eq!(read.context.request_id(), Some(request_id));
            admitted.send(()).expect("a waiting test");
            read.context.cancellation().cancelled().await;
            anyhow::bail!("canceled")
        })
    }))()?;
    let read = tokio::spawn(async move {
        backend
            .call_with_read_context("search".into(), Map::new(), 1, context)
            .await
    });
    started.await?;
    cancellation.cancel();
    let ended = tokio::time::timeout(Duration::from_secs(10), read).await??;
    assert_eq!(ended.unwrap_err().to_string(), "canceled");
    Ok(())
}

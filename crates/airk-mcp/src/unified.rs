// SPDX-License-Identifier: Apache-2.0
//! The private status read through a scoped worker or a saved registration.
use crate::remote::RemoteTools;
pub use crate::response::{failure, success};
use anyhow::Result;
use serde_json::{Map, Value, json};
use std::sync::Arc;

mod context;
#[cfg(test)]
mod scoped_tests;
pub mod service_starting;

fn body(value: &Value) -> Option<Value> {
    value
        .get("structuredContent")
        .cloned()
        .or_else(|| serde_json::from_str(value["content"][0]["text"].as_str()?).ok())
}

fn status_not_observed(project: &str, stage: &str, expired: bool) -> Value {
    success(
        json!({"version":env!("CARGO_PKG_VERSION"),"health":"unknown","project":project,
        "index_state":"unknown","publication":null,"files":null,"chunks":null,
        "index_error":{"code":if expired{"status_timeout"}else{"status_unavailable"},
        "stage":stage,"retryable":true,"message":"Status could not be confirmed within this stage. Retry or call diagnostics."}}),
    )
}
/// Observe one index without routing through a tool catalog. Only the private
/// worker status implementation accepts the fixed internal status input.
pub async fn observe_index_status(
    backend: Arc<dyn RemoteTools>,
    binding: airk_core::service::ProjectBinding,
    context: crate::read_attempt::ReadAttemptContext,
) -> Result<Value> {
    context.require_live()?;
    let limit = backend.query_concurrency();
    let bound = context::bind_backend(backend, limit, context.clone());
    let args = Map::from_iter([("response_mode".into(), json!("full"))]);
    let observed = match bound.scoped_scope() {
        Some(selection) => selected_index_status(&bound, selection, args).await,
        None => registered_index_status(&bound, &binding.to_string(), args).await,
    };
    let result = crate::remote::finish_direct_observation(observed, "airk_status", limit);
    context.require_live()?;
    Ok(serde_json::to_value(result)?)
}

async fn selected_index_status(
    backend: &dyn RemoteTools,
    selection: crate::remote::ScopedScope,
    args: Map<String, Value>,
) -> Result<Value> {
    match tokio::time::timeout(std::time::Duration::from_secs(10), backend.prepare()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            if let Some(reply) = crate::response::typed_error_result(&error) {
                return Ok(serde_json::to_value(reply)?);
            }
            // Setup never reached a connection of this
            // request's own: its refusal stands, unprobed.
            return Ok(crate::remote::scoped_scope_setup_failure(
                &selection,
                if error.is::<crate::remote::PreparationExpired>() {
                    "scoped_status_prepare_timeout"
                } else {
                    "scoped_status_prepare_unavailable"
                },
                true,
                None,
            ));
        }
        Err(_) => {
            return Ok(crate::remote::scoped_scope_setup_failure(
                &selection,
                "scoped_status_prepare_timeout",
                true,
                None,
            ));
        }
    }
    // This request's own dispatch record; never shared.
    let dispatch = crate::remote::StatusDispatch::default();
    Ok(
        match tokio::time::timeout(
            std::time::Duration::from_secs(3),
            dispatch.scope(backend.call("airk_status".into(), args)),
        )
        .await
        {
            Ok(Ok(result)) => result,
            Ok(Err(error)) => crate::response::typed_error_result(&error)
                .map(|reply| serde_json::to_value(reply).expect("typed read receipt"))
                .unwrap_or_else(|| {
                    crate::remote::scoped_scope_observation_failure(
                        &selection,
                        "scoped_status_unavailable",
                        true,
                    )
                }),
            Err(_) => {
                let refusal = crate::remote::scoped_scope_observation_failure(
                    &selection,
                    "scoped_status_timeout",
                    true,
                );
                service_starting::or_refusal(backend, &selection, dispatch.instance(), refusal)
                    .await
            }
        },
    )
}

async fn registered_index_status(
    backend: &dyn RemoteTools,
    binding: &str,
    args: Map<String, Value>,
) -> Result<Value> {
    match tokio::time::timeout(std::time::Duration::from_secs(10), backend.prepare()).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) if error.is::<crate::remote::PreparationExpired>() => {
            return Ok(status_not_observed(binding, "setup", true));
        }
        Ok(Err(error)) => return Err(error),
        Err(_) => {
            return Ok(status_not_observed(binding, "setup", true));
        }
    }
    let index = match tokio::time::timeout(
        std::time::Duration::from_secs(2),
        backend.call("airk_status".into(), args),
    )
    .await
    {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => {
            if let Some(reply) = crate::response::typed_error_result(&error) {
                return Ok(serde_json::to_value(reply)?);
            }
            return Ok(success(
                json!({"version":env!("CARGO_PKG_VERSION"),"health":"unknown","project":binding,"index_state":"unknown","files":null,"chunks":null,"publication":null,"index_error":{"code":"status_unavailable","stage":"observation","message":"Basic status could not be observed. Call diagnostics for troubleshooting."}}),
            ));
        }
        Err(_) => {
            return Ok(success(
                json!({"version":env!("CARGO_PKG_VERSION"),"health":"unknown","project":binding,"index_state":"unknown","publication":null,"files":null,"chunks":null,"index_error":{"code":"status_timeout","stage":"observation","retryable":true,"message":"The quick status deadline expired; index readiness is unconfirmed. Retry or call diagnostics for diagnosis."}}),
            ));
        }
    };
    if index["isError"] == true {
        return Ok(index);
    }
    let mut value = body(&index).unwrap_or_else(|| json!({"index_state":"unavailable"}));
    if let Some(fields) = value.as_object_mut() {
        fields.insert("project".into(), json!(binding));
    }
    Ok(success(value))
}

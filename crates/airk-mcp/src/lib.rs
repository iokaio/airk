// SPDX-License-Identifier: Apache-2.0
//! The six agent tools and the private worker's canonical reads.
use airk_core::usage::UsageOperation;
use airk_kernel::Kernel;
use rmcp::model::{CallToolResult, ContentBlock};
use serde::{Deserialize, Serialize};

pub mod agent;
mod execution;
pub mod help;
pub mod local;
pub mod query_capacity;
pub mod read_attempt;
mod readiness;
pub mod remote;
pub mod response;
pub mod unified;

#[cfg(test)]
mod scoped_observation_tests;
#[cfg(test)]
mod ui_pilot_cases;

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusArgs {
    #[serde(flatten)]
    pub response: response::ResponseArgs,
}

fn assist_scope(kernel: &airk_kernel::Kernel) -> airk_core::agent_assist::settings::Resolved {
    airk_core::agent_assist::settings::resolve(None, Some(&kernel.root().to_string_lossy()))
}

#[derive(Clone)]
struct IndexStatusReader {
    kernel: Kernel,
    admission: execution::Admission,
    responses: std::sync::Arc<response::Session>,
    response_mode: response::ResponseMode,
    read_attempt: Option<read_attempt::ReadAttemptContext>,
}

impl IndexStatusReader {
    fn new(kernel: Kernel) -> Self {
        let admission = execution::Admission::for_kernel(&kernel);
        let responses = std::sync::Arc::new(response::Session::for_scope(
            kernel.scoped_read_fingerprint().ok().flatten(),
        ));
        Self {
            kernel,
            admission,
            responses,
            response_mode: response::ResponseMode::from_environment(),
            read_attempt: None,
        }
    }

    async fn status(&self, args: StatusArgs) -> CallToolResult {
        let observer = self
            .read_attempt
            .as_ref()
            .and_then(|context| context.status_observer());
        if let Some(observe) = &observer {
            observe("status_tool_entered");
        }
        self.execute_response(UsageOperation::Status,args.response,move|kernel|{
            let mark = |phase| {
                if let Some(observe) = &observer {
                    observe(phase);
                }
            };
            mark("status_summary_started");
            let summary = kernel.status_summary_with_phases(mark);
            mark("status_summary_finished");
            let mut status = summary.or_else(|error| {
                if error.downcast_ref::<airk_core::scoped_reads::ScopeReadRefused>().is_some()
                    || error.is::<airk_kernel::SourcePolicyReadUnavailable>() {
                    return Err(error);
                }
                if airk_kernel::retrieval_retry::read_retry_hint(&error).is_some() {
                    return Err(error);
                }
                kernel.attach_rebuild_observation(serde_json::json!({"schema":airk_kernel::INDEX_STATUS_SCHEMA,"version":env!("CARGO_PKG_VERSION"),"health":"unknown","index_state":"unavailable","publication":null,"files":null,"chunks":null,"freshness":kernel.index_freshness(),"index_error":{"code":"index_status_unavailable","message":"Published index metadata could not be read. Use diagnostics for details."}}))
            })?;
            status["observed_unix_ms"] = serde_json::json!(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64);
            status["cache_age_ms"] = 0.into();
            status["cached"] = false.into();
            Ok(status)
        }).await
    }
}

fn render<T: Serialize>(
    kernel: &Kernel,
    result: anyhow::Result<T>,
    responses: &response::Session,
    projection: (
        response::ResponseMode,
        Option<airk_core::reply::ReplyDetail>,
        Option<airk_core::verification::VerificationBudget>,
        Option<std::time::Instant>,
    ),
    include_status: bool,
    operation: UsageOperation,
) -> CallToolResult {
    if let Err(error) = kernel.scoped_read_fingerprint() {
        return response::scoped_error_result(kernel, &error);
    }
    let (mode, reply_detail, verification, read_deadline) = projection;
    let mut logical = result
        .as_ref()
        .ok()
        .and_then(|value| serde_json::to_value(value).ok());
    // A readiness observation still contended after its bounded repeats
    // fails the read with its typed retry hint (change-log entry 54).
    let mut readiness_error = None;
    if let Some(object) = logical.as_mut().and_then(serde_json::Value::as_object_mut) {
        let publication = [
            object.get("publication"),
            object
                .get("read")
                .and_then(|r| r.get("current_publication")),
            object.get("read").and_then(|r| r.get("publication")),
        ]
        .into_iter()
        .flatten()
        .find_map(|value| {
            serde_json::from_value::<airk_core::evidence::RevisionEnvelope>(value.clone()).ok()
        });
        if let Some(publication) = publication {
            object.entry("freshness").or_insert_with(|| {
                serde_json::to_value(kernel.publication_freshness(publication.token))
                    .unwrap_or(serde_json::Value::Null)
            });
            if !object.contains_key("discovery_readiness") {
                match readiness::observe_with_retry(
                    || kernel.readiness_observation(publication.token),
                    readiness::READINESS_RETRY_BUDGET,
                    &std::time::Instant::now,
                    &std::thread::sleep,
                ) {
                    Ok(Some(discovery)) => {
                        object.entry("discovery_readiness").or_insert_with(|| {
                            serde_json::to_value(discovery).unwrap_or(serde_json::Value::Null)
                        });
                    }
                    Err(error)
                        if airk_kernel::retrieval_retry::read_retry_hint(&error).is_some() =>
                    {
                        readiness_error = Some(error);
                    }
                    _ => {
                        object.insert(
                            "discovery_observation".into(),
                            "unavailable_after_read".into(),
                        );
                    }
                }
            }
        }
    }
    // Parse follows its plan's validated output allowance; other tools keep theirs.
    let reply_limit = response::reply_limit_for(operation, logical.as_ref());
    let scope_error = readiness_error.or_else(|| {
        logical.as_mut().and_then(|logical| {
            kernel
                .annotate_scoped_read_within(logical, reply_limit)
                .err()
        })
    });
    let mut display = if scope_error.is_none() {
        logical.clone()
    } else {
        None
    };
    let mut verification_failed = false;
    let mut verification_error = scope_error;
    if let Some(display) = display.as_mut() {
        airk_core::reply::ReplyDetail::annotate(display, reply_detail);
        response::fact_items(display, operation);
        if let Some(budget) = verification {
            // The receipt shares the tool's own reply ceiling (Answer /3:
            // 131,072), the frame its Union packed the reply into.
            match kernel.verify_returned_sources_within(display, budget, read_deadline, reply_limit)
            {
                Ok(receipt) => match airk_core::verification::attach_response(display, receipt) {
                    Ok(failed) => verification_failed = failed,
                    Err(error) => verification_error = Some(error),
                },
                Err(error) => verification_error = Some(error),
            }
        }
        // A plan brings the receipts of its steps.
        airk_core::verification::withdraw_contradicted_freshness(display);
        verification_failed |= airk_core::verification::mark_required_failure(display);
        // A verification fence may refuse this otherwise materialized read.
        // Do not acknowledge observations that the client never receives.
        if verification_error.is_none() {
            match kernel.scoped_read_fingerprint() {
                Ok(_) => responses.display(display, mode, include_status),
                Err(error) => verification_error = Some(error),
            }
        }
    }
    let mut rendered = match verification_error.map_or(result, Err) {
        Ok(value) => match display
            .as_ref()
            .map_or_else(|| serde_json::to_string(&value), serde_json::to_string)
        {
            Ok(text) => {
                if verification_failed {
                    CallToolResult::error(vec![ContentBlock::text(text)])
                } else {
                    CallToolResult::success(vec![ContentBlock::text(text)])
                }
            }
            Err(error) => CallToolResult::error(vec![ContentBlock::text(error.to_string())]),
        },
        Err(error) => response::scoped_error_result(kernel, &error),
    };
    let bytes = serde_json::to_vec(&rendered).map_or(0, |v| v.len());
    if kernel.scope_observation().is_some() && bytes.saturating_add(2048) > reply_limit {
        rendered = response::scoped_error_result(
            kernel,
            &airk_core::scoped_reads::ScopeReplyBudget {
                required_bytes: bytes.saturating_add(2048),
                maximum_bytes: reply_limit,
            }
            .into(),
        );
    }
    match kernel.scoped_read_fingerprint() {
        Ok(_) => rendered,
        Err(error) => response::scoped_error_result(kernel, &error),
    }
}

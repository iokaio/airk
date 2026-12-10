// SPDX-License-Identifier: Apache-2.0
//! Validate and dispatch a combined invocation under the original read attempt.
use super::*;

impl<S: Session> Backend<S> {
    pub(super) fn dispatch(
        &self,
        tool: String,
        mut args: Map<String, Value>,
        internal_allowed: bool,
        capacity: usize,
        context: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> RemoteFuture<'_> {
        Box::pin(async move {
            let dispatch_started = Instant::now();
            if self.closed.load(std::sync::atomic::Ordering::Acquire) {
                return Ok(failure(
                    "combined_admission_closed",
                    Some(false),
                    &self.selection.requested(),
                ));
            }
            let internal_verification = tool == "__airk_verify_projection";
            if internal_verification && !internal_allowed {
                return Ok(failure(
                    "unknown_combined_tool",
                    Some(false),
                    &self.selection.requested(),
                ));
            }
            if args.contains_key("__airk_plan_remaining_ms") && !internal_allowed {
                return Ok(failure(
                    "invalid_combined_argument",
                    Some(false),
                    &self.selection.requested(),
                ));
            }
            let remaining_deadline_ms = args
                .remove("__airk_plan_remaining_ms")
                .map(serde_json::from_value::<u64>)
                .transpose()?;
            if remaining_deadline_ms == Some(0) {
                return Ok(failure(
                    "combined_plan_deadline_exhausted",
                    Some(false),
                    &self.selection.requested(),
                ));
            }
            let native = if tool.starts_with("airk_") || internal_verification {
                tool
            } else {
                format!("airk_{tool}")
            };
            if native == "airk_query_scope"
                && !internal_allowed
                && [
                    "project_ids",
                    "index_ids",
                    "member_availability",
                    "origin_publication",
                ]
                .iter()
                .any(|key| args.contains_key(*key))
            {
                return Ok(failure(
                    "invalid_query_scope_arguments",
                    Some(false),
                    &self.selection.requested(),
                ));
            }
            let selected = match self.request_selection(&mut args) {
                Ok(selected) => selected,
                Err(_) => {
                    return Ok(failure(
                        "invalid_combined_selection",
                        Some(false),
                        &self.selection.requested(),
                    ));
                }
            };
            let require_whole_corpus =
                matches!(native.as_str(), "airk_status" | "airk_diagnostics");
            crate::combined_status_timing::mark("selection_snapshot_started", None);
            let snapshot = self
                .selection
                .snapshot_with_corpus_requirement(&self.control, &selected, require_whole_corpus)
                .await;
            crate::combined_status_timing::mark("selection_snapshot_finished", None);
            let before = match snapshot {
                Ok(before) => before,
                Err(error)
                    if error
                        .is::<airk_catalog_control::catalog_authority::PartialCorpusScope>() =>
                {
                    return Ok(failure(
                        airk_core::agent_scope::SCOPE_UNAVAILABLE,
                        Some(false),
                        &self.selection.requested(),
                    ));
                }
                Err(error) => {
                    return Ok(failure(
                        self.selection.snapshot_failure_code(&error),
                        Some(false),
                        &self.selection.requested(),
                    ));
                }
            };
            if internal_verification
                && let Some(remaining) = args.get("remaining_deadline_ms").and_then(Value::as_u64)
            {
                args.insert(
                    "remaining_deadline_ms".into(),
                    json!(
                        remaining.saturating_sub(
                            dispatch_started
                                .elapsed()
                                .as_millis()
                                .min(u128::from(u64::MAX)) as u64
                        )
                    ),
                );
            }
            let agent_operation =
                airk_core::combined_reads::agent_evidence::AgentCodeOperation::from_tool(&native);
            let observation_budget = if native == "airk_status" {
                2000
            } else if let Some(operation) = agent_operation {
                operation.deadline_ms(
                    args.get("deadline_ms")
                        .and_then(Value::as_u64)
                        .filter(|ms| *ms > 0),
                )
            } else {
                120000
            };
            let deadline = context.deadline().min(
                dispatch_started
                    + Duration::from_millis(
                        remaining_deadline_ms
                            .unwrap_or(observation_budget)
                            .min(observation_budget),
                    ),
            );
            #[cfg(all(debug_assertions, feature = "test-support"))]
            let (deadline, agent_fixture_time) = if let Some(now) =
                agent_operation.and_then(|_| airk_kernel::agent_code_fixture_clock::frozen_now())
            {
                let allowance = deadline.saturating_duration_since(dispatch_started);
                // The canonical operation budget runs on fixture time. Keep
                // the caller's real transport deadline as the watchdog.
                (context.deadline(), Some((now, now + allowance)))
            } else {
                (deadline, None)
            };
            let remaining_deadline_ms = Some(
                deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .min(u128::from(u64::MAX)) as u64,
            );
            if remaining_deadline_ms == Some(0) {
                return Ok(failure(
                    "combined_plan_deadline_exhausted",
                    Some(false),
                    &self.selection.requested(),
                ));
            }
            if native == "airk_help" {
                return Ok(serde_json::to_value(airk_mcp::help::call_with_catalog(
                    Value::Object(args),
                    airk_mcp::combined::catalog(),
                ))?);
            }
            let result = self
                .invoke(
                    &native,
                    args,
                    &selected,
                    before,
                    ReadAdmission {
                        remaining_deadline_ms,
                        capacity,
                        context: context.narrowed(deadline),
                        #[cfg(all(debug_assertions, feature = "test-support"))]
                        agent_fixture_time,
                    },
                )
                .await;
            match result {
                Ok(result) => Ok(result),
                Err(error) if error.is::<airk_kernel::combined_reads::CombinedReplyBudget>() => Ok(
                    native_envelope(airk_kernel::combined_reads::CombinedReplyBudget.receipt()),
                ),
                Err(error) if error.is::<tokio::time::error::Elapsed>() => Ok(failure(
                    "combined_plan_deadline_exhausted",
                    None,
                    &self.selection.requested(),
                )),
                Err(error) if error.is::<ScopeReadRefused>() => Ok(failure(
                    "combined_scope_expired",
                    None,
                    &self.selection.requested(),
                )),
                Err(error) => {
                    // The reply keeps only the stable code; the full chain
                    // goes to the owner-private raw log (best effort).
                    let _ = airk_host::service_logs::record_service_error(
                        &self.control,
                        "combined_read",
                        "combined_read_unavailable",
                        &error,
                    );
                    Ok(failure(
                        "combined_read_unavailable",
                        None,
                        &self.selection.requested(),
                    ))
                }
            }
        })
    }

    /// Invoke the selected operation against the snapshot observed by dispatch.
    async fn invoke(
        &self,
        native: &str,
        args: Map<String, Value>,
        selected: &QuerySelection,
        before: Snapshot<S::Authority, S::Child>,
        admission: ReadAdmission,
    ) -> Result<Value> {
        let deadline = admission.context.deadline();
        match native {
            "airk_query_scope" => self.discover(args, before, deadline, now_ms).await,
            "airk_parse" => {
                self.parse(
                    args,
                    selected,
                    before,
                    deadline,
                    admission.capacity,
                    admission.context,
                )
                .await
            }
            "__airk_verify_projection" => {
                self.verify_projection(args, selected, before, admission.context)
                    .await
            }
            _ => self.execute_read(native, args, before, admission).await,
        }
    }
}

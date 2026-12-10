// SPDX-License-Identifier: Apache-2.0
//! Combined agent-code admission and native work through the frozen selection.
use super::*;
use airk_core::{
    combined_reads::{
        MemberAllocation,
        agent_evidence::{
            AgentCodeMemberRead, AgentCodeMemberRequest, AgentCodeOperation, AgentCodeRequest,
            agent_member_error,
        },
        per_index_cap,
    },
    identity::RevisionToken,
    native_reads::NativeRead,
    service_resources::WORKER_START_EXHAUSTED,
    verification::{DEFAULT_BYTES, DEFAULT_DEADLINE_MS, DEFAULT_SOURCES},
};
use airk_kernel::combined_reads::{AgentMemberInput, CompositionRequest, compose_agent};
use tokio::time::Instant as TimerInstant;

struct AgentPlan<'a> {
    query: &'a AgentCodeRequest,
    origin: Option<RevisionToken>,
    allow_path_target: bool,
    reply_detail: Option<airk_core::reply::ReplyDetail>,
    context: &'a airk_mcp::read_attempt::ReadAttemptContext,
    #[cfg(all(debug_assertions, feature = "test-support"))]
    fixture_time: Option<(Instant, Instant)>,
}

impl<S: Session> Backend<S> {
    pub(super) async fn execute_agent_code(
        &self,
        tool: &str,
        mut args: Map<String, Value>,
        before: Snapshot<S::Authority, S::Child>,
        admission: ReadAdmission,
    ) -> Result<Value> {
        let invalid = || {
            failure(
                airk_mcp::combined::InvalidAgentCodeArguments::CODE,
                Some(false),
                &self.selection.requested(),
            )
        };
        let parsed = (|| -> Result<_> {
            let operation =
                AgentCodeOperation::from_tool(tool).context("agent operation absent")?;
            let origin = optional_arg::<RevisionToken>(&mut args, "origin_publication")?;
            let limit = optional_arg::<usize>(&mut args, "limit")?;
            let per_index = optional_arg::<usize>(&mut args, "limit_per_index")?;
            let max_bytes = optional_arg::<usize>(&mut args, "max_bytes")?.unwrap_or(16_384);
            let query = airk_mcp::combined::agent_code_arguments(tool, &args)?;
            let limit = match per_index {
                Some(per_index) => per_index_cap(before.members.len(), limit, per_index)?,
                None => limit.unwrap_or(operation.default_limit()),
            };
            let requested = match &query {
                AgentCodeRequest::FindCode(_) => None,
                AgentCodeRequest::RelatedCode(request) => request.deadline_ms,
            };
            let budgets = SharedBudgets {
                limit,
                max_bytes,
                deadline_ms: operation.deadline_ms(requested),
                verification_max_sources: DEFAULT_SOURCES,
                verification_max_bytes: DEFAULT_BYTES,
                verification_deadline_ms: DEFAULT_DEADLINE_MS,
                limit_per_index: per_index,
            };
            budgets.validate()?;
            let detail = args
                .get("reply_detail")
                .cloned()
                .map(serde_json::from_value::<Option<airk_core::reply::ReplyDetail>>)
                .transpose()?
                .flatten();
            Ok((operation, origin, query, budgets, detail))
        })();
        let (operation, origin, query, budgets, reply_detail) = match parsed {
            Ok(args) => args,
            Err(error) if error.is::<airk_core::combined_reads::LimitPerIndexTooLarge>() => {
                return Ok(failure(
                    airk_core::combined_reads::LIMIT_PER_INDEX_TOO_LARGE,
                    Some(false),
                    &self.selection.requested(),
                ));
            }
            Err(_) => return Ok(invalid()),
        };
        let allow_path_target = before.members.len() == 1;
        let origin_required = || {
            let mut result = failure(
                "originating_index_required",
                Some(false),
                &self.selection.requested(),
            );
            let mut body = canonical_body(&result);
            body["requires_input"] = json!({"field":"index_ids","choices":before.resolved.members.iter().map(|member|member.index_id).collect::<Vec<_>>()});
            result = native_envelope(body);
            result
        };
        if origin.is_some() && !allow_path_target
            || !allow_path_target
                && matches!(&query, AgentCodeRequest::RelatedCode(request)
                if request.target.as_deref().is_some_and(|target| target.contains(['/', '\\']) ||
                    target.rsplit_once(':').is_some_and(|(_, line)| !line.is_empty() && line.bytes().all(|byte| byte.is_ascii_digit()))))
        {
            return Ok(origin_required());
        }

        let started = now_ms();
        let allocations = budgets.allocate(&before.resolved)?;
        let plan = AgentPlan {
            query: &query,
            origin,
            allow_path_target,
            reply_detail,
            context: &admission.context,
            #[cfg(all(debug_assertions, feature = "test-support"))]
            fixture_time: admission.agent_fixture_time,
        };
        let reads: Vec<member_runner::MemberFuture<'_, Result<AgentMemberInput>>> = before
            .members
            .iter()
            .zip(allocations)
            .map(|(member, allocation)| {
                Box::pin(self.read_agent_member(&plan, member, allocation)) as _
            })
            .collect();
        let outcomes = member_runner::run_in_order(
            admission.capacity.clamp(1, before.members.len()),
            reads,
            |outcome| {
                outcome.as_ref().is_ok_and(|input| {
                    input.read.result["error"]["code"] == "originating_index_required"
                })
            },
        )
        .await;
        let inputs = outcomes.into_iter().collect::<Result<Vec<_>>>()?;
        if inputs
            .iter()
            .any(|input| input.read.result["error"]["code"] == "originating_index_required")
        {
            return Ok(origin_required());
        }
        let request = CompositionRequest {
            selection: before.resolved,
            budgets,
            authority: before.delivery.identity,
            observed_from_unix_ms: started,
            observed_to_unix_ms: now_ms().max(started),
            index_names: before
                .members
                .iter()
                .map(|member| (member.index.id, member.index.name.clone()))
                .collect(),
        };
        let result = native_envelope(serde_json::to_value(compose_agent(
            &request, operation, inputs,
        )?)?);
        check_public_reply(&result)?;
        self.finalize(&before.delivery, result, admission.context.deadline())
            .await
    }

    async fn read_agent_member(
        &self,
        plan: &AgentPlan<'_>,
        member: &Member<S::Authority, S::Child>,
        allocation: MemberAllocation,
    ) -> Result<AgentMemberInput> {
        let started = TimerInstant::now();
        let parent = TimerInstant::from_std(plan.context.deadline());
        #[cfg(all(debug_assertions, feature = "test-support"))]
        let (started, parent) = plan
            .fixture_time
            .map_or((started, parent), |(now, until)| (now.into(), until.into()));
        let (run_query, deadline) = member_deadline(started, parent, allocation);
        #[cfg(all(debug_assertions, feature = "test-support"))]
        let (run_query, deadline, allocation) = if plan.fixture_time.is_some() {
            // The worker uses the same frozen origin with the narrowed
            // allowance carried by the existing typed member request.
            let allocation = MemberAllocation {
                deadline_ms: allocation.deadline_ms.min(
                    u64::try_from(deadline.saturating_duration_since(started).as_millis())
                        .unwrap_or(u64::MAX),
                ),
                ..allocation
            };
            (
                run_query && allocation.admits_read(),
                plan.context.deadline().into(),
                allocation,
            )
        } else {
            (run_query, deadline, allocation)
        };
        let native = NativeRead::AgentCode(AgentCodeMemberRequest {
            query: run_query.then(|| plan.query.clone()),
            allocation,
            origin_publication: plan.origin,
            allow_path_target: plan.allow_path_target,
            reply_detail: plan.reply_detail,
        });
        let mut read = receive_member(deadline, run_query, async {
            self.child(member)?
                .call_native_with_context(native, plan.context.narrowed(deadline.into_std()))
                .await
        })
        .await?;
        if let Some(projection) = &read.projection {
            ensure!(
                projection.scope_fingerprint == member.authority.member_fingerprint()?,
                ScopeReadRefused
            );
            projection.validate()?;
        }
        // An observation-only reply can establish the index revision but
        // cannot acquire coverage or carry evidence.
        if !run_query {
            ensure!(
                read.result.is_null() && read.indexed_ranges.is_empty(),
                ScopeReadRefused
            );
        }
        if run_query && !read.result.is_null() && read.result.get("error").is_none() {
            read.result = json!({"structuredContent":read.result});
        }
        Ok(AgentMemberInput {
            index_id: member.index.id,
            read,
            elapsed_ms: run_query.then(|| {
                let now = TimerInstant::now();
                #[cfg(all(debug_assertions, feature = "test-support"))]
                let now = plan.fixture_time.map_or(now, |(frozen, _)| frozen.into());
                u64::try_from(now.duration_since(started).as_millis()).unwrap_or(u64::MAX)
            }),
        })
    }
}

pub(super) fn member_deadline(
    started: TimerInstant,
    parent: TimerInstant,
    allocation: MemberAllocation,
) -> (bool, TimerInstant) {
    let run_query = allocation.admits_read() && started < parent;
    // The exchange includes admission and publication readiness. The kernel
    // starts the member's execution allowance after acquiring its reader.
    (run_query, parent)
}

pub(super) async fn receive_member(
    deadline: TimerInstant,
    run_query: bool,
    result: impl Future<Output = Result<Value>>,
) -> Result<AgentCodeMemberRead> {
    let code = match tokio::time::timeout_at(deadline, result).await {
        Ok(Ok(value)) => {
            let body = canonical_body(&value);
            if body["error"]["code"] == airk_core::readiness::VectorEngineReindexRequired::CODE {
                let refusal: airk_core::readiness::VectorEngineReindexRequired =
                    serde_json::from_value(body["error"].clone())?;
                refusal.validate()?;
                return Ok(AgentCodeMemberRead {
                    result: if run_query {
                        refusal.receipt()
                    } else {
                        Value::Null
                    },
                    projection: None,
                    indexed_ranges: Vec::new(),
                    source_check_limited: false,
                });
            }
            if body["error"]["code"] != WORKER_START_EXHAUSTED {
                return Ok(serde_json::from_value(body)?);
            }
            // The setup refusal arrived before a worker observation could exist.
            WORKER_START_EXHAUSTED
        }
        Ok(Err(error)) if error.is::<ScopeReadRefused>() => return Err(error),
        Ok(Err(_)) => "member_observation_unavailable",
        Err(_) => "member_deadline_exhausted",
    };
    Ok(AgentCodeMemberRead {
        result: if run_query {
            agent_member_error(code)
        } else {
            Value::Null
        },
        projection: None,
        indexed_ranges: Vec::new(),
        source_check_limited: false,
    })
}

fn optional_arg<T: serde::de::DeserializeOwned>(
    args: &mut Map<String, Value>,
    name: &str,
) -> Result<Option<T>> {
    Ok(args.remove(name).map(serde_json::from_value).transpose()?)
}

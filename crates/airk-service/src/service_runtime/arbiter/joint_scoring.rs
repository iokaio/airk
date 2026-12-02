// SPDX-License-Identifier: Apache-2.0
//! One authenticated joint assessment; unknown native work keeps its budget.
use super::*;
use airk_core::{
    arbiter::context_action::ContextActionAdvice, native_context_action::NativeContextActionRequest,
};

#[cfg(any(feature = "local-inference", test))]
fn observe_work(
    advice: &mut ContextActionAdvice,
    digest: airk_core::identity::Sha256Digest,
    tokens: usize,
    queue_us: u64,
    compile_us: u64,
    inference_us: Option<u64>,
) {
    advice.input_digest = digest;
    advice.observed_input_tokens = Some(tokens);
    advice.work.input_tokens = tokens;
    advice.work.queue_us = Some(queue_us);
    advice.work.compile_us = Some(compile_us);
    advice.work.inference_us = inference_us;
}

/// A Context advice reserves the smaller of the remaining request tokens and
/// the selected tier's token ceiling: a tier never consumes more than that.
#[cfg(any(feature = "local-inference", test))]
fn reserved_input_tokens(remaining: usize, tier_ceiling: usize) -> usize {
    remaining.min(tier_ceiling)
}

/// Settles a refusal the native lane observed before any model work. The
/// token reservation is released and the advice records that no inference
/// ran. `compiled_tokens` is the compiled count when the compiler produced an
/// input above the reserved ceiling, and absent when the compiler refused.
#[cfg(feature = "local-inference")]
fn settle_known_refusal(
    advice: &mut ContextActionAdvice,
    ledger: &Mutex<super::joint_ledger::Ledger>,
    ticket: super::joint_ledger::Ticket,
    compiled_tokens: Option<usize>,
    queue_us: u64,
    compile_us: u64,
) {
    let released = ledger
        .lock()
        .map_err(|_| anyhow::anyhow!("joint NN ledger unavailable"))
        .and_then(|mut ledger| ledger.refused(ticket))
        .is_ok();
    let tokens = compiled_tokens.unwrap_or(0);
    advice.observed_input_tokens = Some(tokens);
    advice.work.input_tokens = tokens;
    advice.work.queue_us = Some(queue_us);
    advice.work.compile_us = Some(compile_us);
    advice.work.inference_us = None;
    advice.outcome = Outcome::Unavailable {
        reason: match (released, compiled_tokens) {
            (false, _) => "The native lane refused this input before any model work, but that refusal contradicts the recorded reservation. No native work ran and the original reservation remains held.",
            (true, Some(_)) => "The compiled input is above the token ceiling reserved for this assessment. No native work ran and the token reservation was released.",
            (true, None) => "The native compiler refused this input before any model work, as it does for an input above the profile's token ceiling. No native work ran and the token reservation was released.",
        }
        .into(),
    };
}

#[cfg(any(feature = "local-inference", test))]
fn retain_late_scope_refusal(advice: &mut ContextActionAdvice, checked: Result<()>) -> bool {
    if checked.is_ok() {
        return false;
    }
    // Private native custody retains measurements, never a stale score/action.
    // Canonical source/selection owners still refuse external publication.
    advice.outcome=Outcome::Unavailable {reason:"Original source authority changed after native work; the decision was discarded and actual work is retained as a private failed receipt.".into()};
    true
}
impl StageOwner {
    pub(in crate::service_runtime) async fn context_action(
        &self,
        request: NativeContextActionRequest,
        supervisor: &airk_supervisor::project_supervisor::Supervisor,
    ) -> Result<Option<ContextActionAdvice>> {
        #[cfg(feature = "local-inference")]
        let stage = self.stage;
        let started = Instant::now();
        let clock = if cfg!(windows) {
            airk_core::read_attempt::ReadClock::WindowsPerformanceCounter
        } else {
            airk_core::read_attempt::ReadClock::UnixMonotonic
        };
        let catalog_clock = self
            .gate
            .catalog_clock()
            .context("joint catalog clock unavailable")?;
        ensure!(
            catalog_clock.namespace == self.namespace,
            airk_core::scoped_reads::ScopeReadRefused
        );
        let issue = self
            .gate
            .capture_current_issue(catalog_clock.namespace, catalog_clock.revision)?;
        // The actual native installed lease is checked under this gate before
        // structural request validation; equal untrusted fields grant nothing.
        let remaining =
            self.gate
                .with_scope_issue(issue, request.worker, request.authority, || {
                    request.validate(
                        request.worker,
                        request.authority,
                        clock,
                        airk_process::monotonic::now_ns()?,
                    )
                })??;
        let deadline = started
            .checked_add(remaining)
            .context("joint assessment deadline overflow")?;
        // Count the call before reading availability, so an idle unload that
        // claims the stage afterwards sees it in flight (or this call sees the
        // stage not Ready).
        #[cfg(feature = "local-inference")]
        let _model_use = self.begin_model_use(supervisor).await?;
        let application = self.application(
            request.worker,
            request.authority,
            request.scope.publication.clone(),
        )?;
        ensure!(
            application.scope == request.scope,
            "joint assessment source identity changed"
        );
        let configuration = self.read_configuration()?;
        if configuration.revision() != request.scope.configuration_revision
            || !configuration.eligible(request.scope.index_id, Task::ContextAction)
            || application.availability != Availability::Ready
        {
            return Ok(None);
        }
        #[cfg(not(feature = "local-inference"))]
        {
            let _ = (supervisor, deadline);
            Ok(None)
        }
        #[cfg(feature = "local-inference")]
        {
            use airk_core::{arbiter::context_action::ADVICE_SCHEMA_V2, identity::framed_digest};
            use airk_inference::inference_engine::pool::arbiter::{
                CompiledReceipt, KnownInputRefusal, KnownScoreFailure, ScoreRequest,
            };
            let execution = self.profile_description(
                configuration
                    .selected_profile(stage)
                    .context("joint selected profile missing")?,
            )?;
            let profile = execution;
            // Change set 2: an option-B profile is scored under its own policy.
            let task_policy = airk_retrieval::arbiter::context_wide::policy_for(&profile)?;
            if !profile.tasks.contains(&Task::ContextAction)
                || profile.task_policies.get(&Task::ContextAction) != Some(&task_policy)
            {
                return Ok(None);
            }
            if request.roster.policy != task_policy {
                // Change set 2: a product roster under an option-B profile, or
                // the reverse, is refused before any reservation, compile or
                // scoring dispatch; nothing ran, so nothing is charged.
                let advice = ContextActionAdvice {
                    schema: ADVICE_SCHEMA_V2.into(),
                    task: Task::ContextAction,
                    profile: profile.manifest,
                    runtime: profile.advice_runtime()?,
                    compiler: profile.compiler,
                    calibration: profile.calibration,
                    policy: profile.policy,
                    task_policy,
                    scope: request.scope.clone(),
                    input_digest: framed_digest(
                        b"airk.private.context-roster-policy-mismatch/1",
                        &[
                            request.roster.input_digest.as_bytes(),
                            request.roster.policy.as_bytes(),
                            task_policy.as_bytes(),
                        ],
                    ),
                    evidence: request
                        .roster
                        .basis
                        .source_units_presented
                        .iter()
                        .map(|unit| unit.record)
                        .collect::<std::collections::BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    reserved_input_tokens: reserved_input_tokens(
                        request.remaining_input_tokens,
                        profile.max_tokens,
                    ),
                    observed_input_tokens: Some(0),
                    work: Work::default(),
                    outcome: Outcome::Unsupported {
                        reason: "Context roster task policy differs from the selected profile's (product and option-B rosters are not interchangeable); no Context compile or scoring was dispatched.".into(),
                    },
                };
                advice.validate()?;
                return Ok(Some(advice));
            }
            #[cfg(all(feature = "local-inference", feature = "test-support"))]
            if let Some(observer) = &self.context_observer {
                ensure!(
                    self.evaluation.is_some(),
                    "Context observer requires the private native evaluation catalog"
                );
                // This is still before Context ledger reservation, compiler queueing,
                // model lookup/load or scoring dispatch. Existing Focus work is intact.
                // Only the zero-effect admission check takes the native gate.
                // Compiler census and private recorder I/O must not hold it.
                // A retained observation alone grants no source delivery authority.
                self.gate
                    .check_scope_issue(issue, request.worker, request.authority)?;
                observer(&request, &profile)?;
                self.gate
                    .check_scope_issue(issue, request.worker, request.authority)?;
                self.validate_scope(request.worker, request.authority)?;
                let current = self.read_configuration()?;
                ensure!(
                    current.revision() == request.scope.configuration_revision
                        && current.selected_profile(stage) == Some(profile.manifest)
                        && current.eligible(request.scope.index_id, Task::ContextAction)
                        && Instant::now() < deadline,
                    "Context capture admission changed before known non-dispatch reply"
                );
                return Ok(Some(captured_without_dispatch(
                    &request,
                    &profile,
                    task_policy,
                )?));
            }
            let handle = tokio::time::timeout_at(
                tokio::time::Instant::from_std(deadline),
                supervisor.arbiter_management().existing(),
            )
            .await
            .context("joint native owner deadline")??;
            let calibration = handle.joint_calibration(profile.manifest)?;
            calibration.validate(&profile, task_policy)?;
            let reserved =
                reserved_input_tokens(request.remaining_input_tokens, profile.max_tokens);
            let prompt = airk_retrieval::arbiter::context_wide::prompt_for(&request)?;
            let planned_digest = framed_digest(
                b"airk.arbiter.planned-task-input/1",
                &[&serde_json::to_vec(&prompt)?],
            );
            let mut advice=ContextActionAdvice { schema:ADVICE_SCHEMA_V2.into(),task:Task::ContextAction,
                profile:profile.manifest,runtime:profile.advice_runtime()?,compiler:profile.compiler,
                calibration:profile.calibration,policy:profile.policy,task_policy,scope:request.scope.clone(),
                input_digest:planned_digest,evidence:request.roster.basis.source_units_presented.iter().map(|unit|unit.record).collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
                work:Work::default(),reserved_input_tokens:reserved,observed_input_tokens:None,
                outcome:Outcome::Unavailable {reason:"The joint native outcome is unknown; its original token/ordinal reservation remains held. Canonical gathering remains available.".into()} };
            let mut ledger_attempt = request.read_attempt;
            ledger_attempt.remaining_ns = ledger_attempt.remaining_ns.min(
                deadline
                    .saturating_duration_since(Instant::now())
                    .as_nanos() as u64,
            );
            let ticket = self
                .joint_ledger
                .lock()
                .map_err(|_| anyhow::anyhow!("joint NN ledger unavailable"))?
                .reserve(
                    ledger_attempt,
                    &request.parent_budget,
                    request.ordinal,
                    reserved,
                    request.partition.as_ref(),
                    airk_process::monotonic::now_ns()?,
                )?;
            let sampled = Instant::now();
            let ledger_remaining =
                Duration::from_nanos(ticket.remaining_ns(airk_process::monotonic::now_ns()?));
            ensure!(
                !ledger_remaining.is_zero(),
                "joint shared assessment deadline exhausted"
            );
            let deadline = deadline.min(
                sampled
                    .checked_add(ledger_remaining)
                    .context("joint ledger deadline overflow")?,
            );
            // Work is a known lower bound; observed_input_tokens=None records
            // unknown compile work separately from the held reservation.
            let gate = self.gate.clone();
            let store = self.policy_reader()?;
            let worker = request.worker;
            let authority = request.authority;
            let manifest = profile.manifest;
            let live = Arc::new(move |scope: &ScopeBinding| {
                store().is_ok_and(|current| {
                    current.revision() == scope.configuration_revision
                        && current.installation() == scope.installation
                        && current.catalog() == scope.catalog
                        && current.selected_profile(stage) == Some(manifest)
                        && current.eligible(scope.index_id, Task::ContextAction)
                }) && gate.catalog_clock().is_some_and(|clock| {
                    clock.namespace == scope.catalog
                        && gate
                            .capture_current_issue(clock.namespace, clock.revision)
                            .is_ok_and(|ticket| {
                                gate.check_scope_issue(ticket, worker, authority).is_ok()
                            })
                })
            });
            let pending = async {
                let resident = handle.resident(profile.manifest)?;
                let admission = self.reuse_resident(supervisor, &resident).await?;
                self.score_request(
                    &handle,
                    ScoreRequest {
                        only_if_idle: false,
                        worker: request.worker.worker,
                        scope: request.scope.clone(),
                        task: Task::ContextAction,
                        deadline,
                        authority: live,
                        state: prompt.state,
                        question: prompt.question,
                        candidates: prompt.candidates,
                        resident,
                        admission,
                        max_input_tokens: reserved,
                        lane: Default::default(),
                    },
                )
            };
            let mut pending =
                match tokio::time::timeout_at(tokio::time::Instant::from_std(deadline), pending)
                    .await
                {
                    Ok(Ok(pending)) => pending,
                    _ => return Ok(Some(advice)),
                };
            let compiled: Option<CompiledReceipt> = match tokio::time::timeout_at(
                tokio::time::Instant::from_std(deadline),
                &mut pending.compiled,
            )
            .await
            {
                Ok(Ok(receipt)) => Some(receipt),
                _ => {
                    pending.compiled.close();
                    pending.compiled.try_recv().ok()
                }
            };
            if let Some(receipt) = compiled {
                observe_work(
                    &mut advice,
                    receipt.input_digest,
                    receipt.input_tokens,
                    receipt.queue_us,
                    receipt.compile_us,
                    None,
                );
                if receipt.input_tokens > reserved {
                    // The native lane refuses this input before dispatch. Its
                    // typed refusal, awaited below, releases the reservation.
                    advice.outcome=Outcome::Unavailable {reason:"Known compiled input exceeded its reservation and native execution is refused. The reservation remains held until the native lane's refusal is observed.".into()};
                } else if self
                    .joint_ledger
                    .lock()
                    .map_err(|_| anyhow::anyhow!("joint NN ledger unavailable"))
                    .and_then(|mut ledger| ledger.compiled(ticket, receipt.input_tokens))
                    .is_err()
                {
                    advice.outcome=Outcome::Unavailable {reason:"Known compiled input exceeded or contradicted its reservation; native execution is refused and the original reservation remains held.".into()};
                    advice.validate()?;
                    return Ok(Some(advice));
                }
            }
            let completion = tokio::time::timeout_at(
                tokio::time::Instant::from_std(deadline),
                &mut pending.completed,
            )
            .await;
            if let Ok(Ok(Ok(scored))) = &completion {
                observe_work(
                    &mut advice,
                    scored.input_digest,
                    scored.input_tokens,
                    scored.queue_us,
                    scored.compile_us,
                    Some(scored.inference_us),
                );
                if self
                    .joint_ledger
                    .lock()
                    .map_err(|_| anyhow::anyhow!("joint NN ledger unavailable"))
                    .and_then(|mut ledger| ledger.completed(ticket, scored.input_tokens))
                    .is_err()
                {
                    advice.outcome=Outcome::Unavailable {reason:"Observed native work contradicted its reservation; actual measurements are retained without applying a decision.".into()};
                    advice.validate()?;
                    return Ok(Some(advice));
                }
                let policy_started = Instant::now();
                let option_b = request.roster.policy
                    == airk_retrieval::arbiter::context_wide::policy_digest()?;
                advice.outcome=match airk_retrieval::arbiter::context_wide::selected_action_for(&scored.scores,&request.roster,&calibration) {
                    Ok(Some(card))=>Outcome::Accepted {decision:Decision::ContextAction(card)},
                    Ok(None) if option_b=>Outcome::Abstained {reason:"Option B: no Read card was offered, the best Read tied another Read, or the calibration did not accept it at its margin over the next Read.".into()},
                    Ok(None)=>Outcome::Abstained {reason:"The complete global top card was tied, unsupported, or below its independently fitted raw-score margin.".into()},
                    Err(_)=>Outcome::InvalidInput {reason:"Known native scoring completed, but its score shape, finiteness or whole-card policy was invalid; measured work is retained without a decision.".into()},
                };
                advice.work.policy_us =
                    Some(policy_started.elapsed().as_micros().min(u64::MAX as u128) as u64);
            } else if let Ok(Ok(Err(error))) = &completion
                && let Some(failure) = error.downcast_ref::<KnownScoreFailure>()
            {
                let receipt = &failure.receipt;
                observe_work(
                    &mut advice,
                    receipt.input_digest,
                    receipt.input_tokens,
                    receipt.queue_us,
                    receipt.compile_us,
                    Some(receipt.inference_us),
                );
                let reconciled = self
                    .joint_ledger
                    .lock()
                    .map_err(|_| anyhow::anyhow!("joint NN ledger unavailable"))
                    .and_then(|mut ledger| ledger.completed(ticket, receipt.input_tokens))
                    .is_ok();
                advice.outcome=Outcome::Unavailable {reason:if !reconciled {
                    "Known failed native work contradicted its reservation; measured work is retained and the original hold remains."
                } else if failure.source_delivery_refused {
                    "Native work completed, but original delivery admission changed; measured work is retained without a decision."
                } else {"Native scoring returned a known failure; actual completed work is retained without a decision."}.into()};
            } else if let Ok(Ok(Err(error))) = &completion
                && let Some(refusal) = error.downcast_ref::<KnownInputRefusal>()
            {
                settle_known_refusal(
                    &mut advice,
                    &self.joint_ledger,
                    ticket,
                    refusal.input_tokens,
                    refusal.queue_us,
                    refusal.compile_us,
                );
            }
            if retain_late_scope_refusal(
                &mut advice,
                self.validate_scope(request.worker, request.authority),
            ) {
                advice.validate()?;
                return Ok(Some(advice));
            }
            if !self.read_configuration().is_ok_and(|current| {
                current.revision() == request.scope.configuration_revision
                    && current.selected_profile(stage) == Some(profile.manifest)
                    && current.eligible(request.scope.index_id, Task::ContextAction)
            }) {
                advice.outcome=Outcome::Unavailable {reason:"Joint configuration changed; native work remains charged and the decision was discarded.".into()};
            }
            advice.validate()?;
            Ok(Some(advice))
        }
    }
}

#[cfg(all(feature = "local-inference", feature = "test-support"))]
fn captured_without_dispatch(
    request: &NativeContextActionRequest,
    profile: &Profile,
    task_policy: airk_core::identity::Sha256Digest,
) -> Result<ContextActionAdvice> {
    use airk_core::{arbiter::context_action::ADVICE_SCHEMA_V2, identity::framed_digest};
    let prompt = airk_retrieval::arbiter::context_wide::prompt_for(request)?;
    let input_digest = framed_digest(
        b"airk.arbiter.planned-task-input/1",
        &[&serde_json::to_vec(&prompt)?],
    );
    let value = ContextActionAdvice {
        schema: ADVICE_SCHEMA_V2.into(), task: Task::ContextAction,
        profile: profile.manifest, runtime: profile.advice_runtime()?, compiler: profile.compiler,
        calibration: profile.calibration, policy: profile.policy, task_policy,
        scope: request.scope.clone(), input_digest,
        evidence: request.roster.basis.source_units_presented.iter().map(|unit|unit.record)
            .collect::<std::collections::BTreeSet<_>>().into_iter().collect(),
        reserved_input_tokens: reserved_input_tokens(request.remaining_input_tokens, profile.max_tokens),
        observed_input_tokens: Some(0), work: Work::default(),
        outcome: Outcome::Unavailable { reason: "Private native CAL observation captured before Context compile/dispatch. No Context forward or scoring dispatch occurred; existing Focus work remains charged. Separate data-preparation compiler census remains in its own receipt. This is not a fitted action, abstention score or task qualification.".into() },
    };
    value.validate()?;
    Ok(value)
}

#[cfg(test)]
mod tests;

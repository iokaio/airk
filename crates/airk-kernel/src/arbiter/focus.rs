// SPDX-License-Identifier: Apache-2.0
//! Native admission and private batched ranking for evidence runs.
use super::*;
use airk_core::{SearchResponse, native_focus::FocusSourceWindow};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Attempt {
    deadline: Option<Instant>,
    parent: Option<Budget>,
    local: Option<Budget>,
    token_limit: usize,
    #[cfg(feature = "local-inference")]
    tokens: usize,
    initial_context_ready: Option<bool>,
    retained_bytes: usize,
    mandatory_bytes: usize,
    mandatory_records: usize,
    #[cfg(feature = "local-inference")]
    context_history_bytes: usize,
    nested: bool,
    ordinal: usize,
    blocked: bool,
    /// Change 4 (kernel half): pairs this Answer may still score, all searches.
    pair_cap: Option<usize>,
    /// Answer /3: loop searches skip in-search Focus; spans are scored in
    /// batches (`rank_spans`), so Focus is never charged twice.
    defer_in_search: bool,
    /// Answer /3 batched Focus calls admitted, and their reserved tokens.
    loop_ordinal: usize,
    loop_tokens: usize,
    loop_pairs: usize,
}

fn state(context: &NativeContext) -> Result<std::sync::MutexGuard<'_, Attempt>> {
    context
        .focus
        .lock()
        .map_err(|_| anyhow::anyhow!("optional request accounting unavailable"))
}

/// The ORIGINAL optional deadline the Host supplied, when one is held. Native
/// metadata observations clip their waits to it; absent, they are unchanged.
pub(super) fn original_deadline(context: &NativeContext) -> Option<Instant> {
    context.focus.lock().ok().and_then(|held| held.deadline)
}

/// Focus eligibility observation whose native wait cannot outlive the read.
fn observe_focus_application(
    context: &NativeContext,
    publication: &airk_core::evidence::RevisionEnvelope,
) -> Result<Option<airk_core::arbiter::FocusApplication>> {
    match original_deadline(context) {
        Some(deadline) => context.owner.focus_application_before(
            context.worker,
            context.authority,
            publication,
            deadline,
        ),
        None => context
            .owner
            .focus_application(context.worker, context.authority, publication),
    }
}

impl crate::Kernel {
    /// The Host supplies the actual absolute deadline, never a replacement
    /// duration derived after selection, queueing or model loading.
    pub fn with_optional_read_attempt(
        &self,
        attempt: airk_core::read_attempt::ReadAttemptBudget,
        deadline: Instant,
    ) -> Result<Self> {
        self.with_optional_read_attempt_for("", attempt, deadline)
    }

    /// As `with_optional_read_attempt`, for the actual tool (Answer may hold
    /// the longer Answer read budget).
    pub fn with_optional_read_attempt_for(
        &self,
        tool: &str,
        attempt: airk_core::read_attempt::ReadAttemptBudget,
        deadline: Instant,
    ) -> Result<Self> {
        if self.arbiter_context.is_none() {
            return Ok(self.clone());
        }
        let kernel = self.with_context_attempt_for(tool, attempt)?;
        let context = kernel
            .arbiter_context
            .as_ref()
            .context("native optional owner absent")?;
        state(context)?.deadline = Some(deadline);
        Ok(kernel)
    }

    pub fn with_context_reply_reserve(&self, reserve: usize) -> Result<Self> {
        ensure!(
            reserve <= airk_core::arbiter::answer_loop::MAX_ANSWER_RESPONSE_BYTES,
            "Answer metadata reserve exceeds native frame"
        );
        let Some(context) = &self.arbiter_context else {
            return Ok(self.clone());
        };
        let mut context = context.as_ref().clone();
        context.context_reply_reserve = reserve.max(4096);
        let mut kernel = self.clone();
        kernel.arbiter_context = Some(Arc::new(context));
        Ok(kernel)
    }

    /// Answer /3 binds its loop accounting once per Answer
    /// (`bind_answer_loop`). A kernel that serves several Answers (one MCP
    /// session) gives each its own accounting, keeping only the original
    /// deadline, which can only shorten.
    pub fn with_fresh_answer_accounting(&self) -> Result<Self> {
        let Some(context) = &self.arbiter_context else {
            return Ok(self.clone());
        };
        let deadline = state(context)?.deadline;
        let mut context = context.as_ref().clone();
        context.focus = Arc::new(std::sync::Mutex::new(Attempt {
            deadline,
            ..Attempt::default()
        }));
        let mut kernel = self.clone();
        kernel.arbiter_context = Some(Arc::new(context));
        Ok(kernel)
    }

    pub fn with_optional_deadline(&self, deadline: Instant) -> Result<Self> {
        if let Some(context) = &self.arbiter_context {
            let mut held = state(context)?;
            held.deadline = Some(held.deadline.map_or(deadline, |prior| prior.min(deadline)));
        }
        Ok(self.clone())
    }

    /// Bound only by the native Answer owner before its first canonical read.
    /// Every reader clone and Context assessment shares this private accounting.
    pub(super) fn with_focus_parent_budget(
        &self,
        budget: Budget,
        deadline: Instant,
    ) -> Result<Self> {
        budget.validate()?;
        let Some(context) = &self.arbiter_context else {
            return Ok(self.clone());
        };
        if context.attempt.is_none() {
            return Ok(self.clone());
        }
        ensure!(
            context
                .partition
                .as_ref()
                .is_none_or(|partition| !partition.is_ordinary_focus()),
            "Focus-only Search allowance cannot authorize Answer"
        );
        let mut held = state(context)?;
        ensure!(
            held.parent.is_none() && held.ordinal == 0,
            "optional parent budget already bound"
        );
        let parent = context
            .partition
            .as_ref()
            .map_or_else(|| budget.clone(), |part| part.parent_budget.clone());
        held.token_limit = context
            .partition
            .as_ref()
            .map_or(budget.input_tokens, |part| {
                part.resources.input_tokens.min(budget.input_tokens)
            });
        held.parent = Some(parent);
        held.local = Some(budget);
        held.nested = true;
        held.deadline = Some(held.deadline.map_or(deadline, |prior| prior.min(deadline)));
        Ok(self.clone())
    }

    /// Private evaluation change set 1: bound once per Answer with its layers.
    pub(super) fn bind_focus_shape(&self, layers: software::Layers) -> Result<()> {
        if !layers.focus {
            return Ok(());
        }
        if let Some(context) = &self.arbiter_context {
            let mut held = state(context)?;
            // Each Host-captured request has fresh accounting; a reused
            // in-process session keeps the shape it was first given.
            if held.ordinal == 0 && held.pair_cap.is_none() {
                held.pair_cap = Some(software::FOCUS_PAIRS);
            }
        }
        Ok(())
    }

    pub(super) fn bind_initial_context_readiness(&self, ready: bool) -> Result<()> {
        if let Some(context) = &self.arbiter_context {
            let mut held = state(context)?;
            if held.nested {
                ensure!(
                    held.initial_context_ready.is_none() && held.ordinal == 0,
                    "initial Context readiness already bound"
                );
                held.initial_context_ready = Some(ready);
            }
        }
        Ok(())
    }

    pub(super) fn observe_optional_source_reply(&self, tool: &str, body: &Value) -> Result<()> {
        if let Some(context) = &self.arbiter_context {
            let mut held = state(context)?;
            if held.parent.is_some() {
                held.retained_bytes = held
                    .retained_bytes
                    .checked_add(serde_json::to_vec(body)?.len())
                    .context("optional retained-byte accounting overflow")?;
                if matches!(tool, "search" | "airk_search")
                    && let Ok(search) = serde_json::from_value::<SearchResponse>(body.clone())
                    && search
                        .focus
                        .as_ref()
                        .and_then(FocusObservation::receipt)
                        .is_some_and(|receipt| {
                            receipt.identity.is_some()
                                && (receipt.reserved_input_tokens > 0
                                    || receipt.observed_input_tokens.is_none()
                                    || receipt.work.input_tokens > 0
                                    || !receipt.scores.is_empty())
                        })
                {
                    held.mandatory_bytes = held
                        .mandatory_bytes
                        .checked_add(serde_json::to_vec(body)?.len())
                        .context("mandatory Focus receipt-byte accounting overflow")?;
                    held.mandatory_records += 1;
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "local-inference")]
    pub(super) fn observe_optional_history(
        &self,
        history: &[airk_core::arbiter::context_action::AssessmentEvent],
    ) -> Result<()> {
        if let Some(context) = &self.arbiter_context {
            state(context)?.context_history_bytes = serde_json::to_vec(history)?.len();
        }
        Ok(())
    }

    #[cfg(feature = "local-inference")]
    pub(super) fn observe_context_work(&self, observed: Option<usize>) -> Result<()> {
        if let Some(context) = &self.arbiter_context {
            let mut held = state(context)?;
            match observed {
                Some(tokens) => {
                    held.tokens = held
                        .tokens
                        .checked_add(tokens)
                        .context("optional token accounting overflow")?
                }
                None => held.blocked = true,
            }
        }
        Ok(())
    }

    #[cfg(feature = "local-inference")]
    pub(super) fn optional_work_available(&self) -> Result<bool> {
        let Some(context) = &self.arbiter_context else {
            return Ok(false);
        };
        let held = state(context)?;
        Ok(!held.blocked
            && held
                .local
                .as_ref()
                .is_none_or(|_| held.tokens < held.token_limit))
    }
}

/// One span of a batched Focus call: the sub-need question it is scored
/// against, its hit, and the part and round its tokens are charged to.
pub(super) struct BatchSpan {
    pub(super) question: u8,
    pub(super) hit: Hit,
    pub(super) part: u8,
    pub(super) round: u8,
}

/// One batched Focus call over spans of every ready part (Answer /3).
pub(super) struct SpanBatch {
    pub(super) budget: airk_core::arbiter::answer_loop::BudgetV3,
    /// Tokens each part may still be charged in its round; a batch over
    /// several parts is charged to each part separately.
    pub(super) round_left: BTreeMap<(u8, u8), usize>,
    pub(super) questions: Vec<String>,
    pub(super) spans: Vec<BatchSpan>,
    pub(super) deadline: Instant,
}

/// A batched Focus call's compact receipt, and each span's relevance.
pub(super) struct SpanRanking {
    pub(super) receipt: airk_core::arbiter::answer_loop::FocusBatchReceipt,
    /// Relevance per span, `None` when unscored or not applied.
    pub(super) relevance: Vec<Option<f32>>,
    /// Where the text Focus was given starts in each span's hit text (its
    /// Focus window). An excerpt of a scored span starts there.
    pub(super) starts: Vec<usize>,
    /// Submitted, but its outcome and work are unknown; nothing is replayed.
    pub(super) unknown: bool,
    /// The call's ordinal over the whole Answer, allocated under the lock.
    pub(super) ordinal: u8,
}

/// Release an allocation that was never dispatched. Its ordinal is given
/// back only when nothing was allocated after it; otherwise it stays a used
/// hole, so no two batches ever share an ordinal.
fn rollback(held: &mut Attempt, ordinal: usize, pairs: usize, tokens: usize) {
    held.loop_pairs = held.loop_pairs.saturating_sub(pairs);
    held.loop_tokens = held.loop_tokens.saturating_sub(tokens);
    if held.loop_ordinal == ordinal {
        held.loop_ordinal -= 1;
    }
}

/// Batched Focus work became stale after native scoring: not delivered.
#[derive(Debug)]
pub struct FocusBatchStale {
    _custody: Box<airk_core::arbiter::answer_loop::FocusBatchReceipt>,
}
impl std::fmt::Display for FocusBatchStale {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Focus policy or source changed after batched native work; the Answer cannot be replayed automatically")
    }
}
impl std::error::Error for FocusBatchStale {}

impl crate::Kernel {
    /// Answer /3 binds this once before its first read: loop searches defer
    /// in-search Focus, and the original deadline can only shorten.
    pub(super) fn bind_answer_loop(&self, deadline: Instant) -> Result<()> {
        if let Some(context) = &self.arbiter_context {
            let mut held = state(context)?;
            ensure!(
                !held.defer_in_search && held.ordinal == 0 && held.loop_ordinal == 0,
                "Answer loop accounting already bound"
            );
            held.defer_in_search = true;
            held.deadline = Some(held.deadline.map_or(deadline, |prior| prior.min(deadline)));
        }
        Ok(())
    }

    /// The tokens one Focus pair reserves, when Focus is ready.
    pub(super) fn focus_pair_tokens(&self) -> Result<Option<usize>> {
        let Some(context) = &self.arbiter_context else {
            return Ok(None);
        };
        let publication = self.arbiter_publication()?;
        Ok(match observe_focus_application(context, &publication) {
            Ok(Some(observed)) if observed.application.availability == Availability::Ready => {
                observed.limits.map(|limits| limits.pair_input_tokens)
            }
            Err(error) if error.is::<airk_core::scoped_reads::ScopeReadRefused>() => {
                return Err(error);
            }
            _ => None,
        })
    }

    /// Score spans against their own sub-need questions in one native call.
    /// `None` means Focus is absent or declined and nothing was charged.
    /// The ordinal and token reservation are taken in one critical section,
    /// so concurrent batches can never share or skip an allocation.
    pub(super) fn rank_spans(&self, batch: SpanBatch) -> Result<Option<SpanRanking>> {
        use airk_core::arbiter::answer_loop::{
            FOCUS_BATCH_SCHEMA, FocusBatchReceipt, MAX_FOCUS_BATCH_PAIRS, TokenAttribution,
            questions_digest, scope_digest,
        };
        use airk_core::native_loop::{NativeFocusCandidateV3, NativeFocusRequestV3};
        let Some(context) = &self.arbiter_context else {
            return Ok(None);
        };
        if batch.spans.is_empty() || batch.spans.len() > MAX_FOCUS_BATCH_PAIRS {
            return Ok(None);
        }
        if self.scoped_read_fingerprint()? != Some(context.authority.fingerprint) {
            return Err(airk_core::scoped_reads::ScopeReadRefused.into());
        }
        let publication = self.arbiter_publication()?;
        let observed = match observe_focus_application(context, &publication) {
            Ok(Some(observed)) => observed,
            Err(error) if error.is::<airk_core::scoped_reads::ScopeReadRefused>() => {
                return Err(error);
            }
            _ => return Ok(None),
        };
        let application = &observed.application;
        if observed.validate().is_err()
            || application.availability != Availability::Ready
            || application.scope.publication != publication
            || application.scope.index_id != context.authority.index_id
            || application.scope.authorization != context.authority.fingerprint
        {
            return Ok(None);
        }
        let (Some(limits), Some(identity), Some(attempt)) = (
            observed.limits.as_ref(),
            observed.identity.clone(),
            context.attempt,
        ) else {
            return Ok(None);
        };
        let Ok(Some((clock, now_ns))) = context.owner.focus_clock() else {
            return Ok(None);
        };
        let pair_tokens = limits.pair_input_tokens;
        let mut charges: BTreeMap<(u8, u8), usize> = BTreeMap::new();
        for span in &batch.spans {
            *charges.entry((span.part, span.round)).or_default() += pair_tokens;
        }
        let attribution: Vec<TokenAttribution> = charges
            .into_iter()
            .map(|((part, round), tokens)| TokenAttribution {
                part,
                round,
                tokens,
            })
            .collect();
        let reservation: usize = attribution.iter().map(|charge| charge.tokens).sum();
        for charge in &attribution {
            let left = batch
                .round_left
                .get(&(charge.part, charge.round))
                .copied()
                .unwrap_or(batch.budget.round_input_tokens);
            ensure!(
                charge.tokens <= left,
                "Focus batch exceeds part {} round {} token allowance",
                charge.part,
                charge.round
            );
        }
        let deadline = state(context)?
            .deadline
            .map_or(batch.deadline, |original| original.min(batch.deadline));
        let mut candidates = Vec::with_capacity(batch.spans.len());
        for (position, span) in batch.spans.iter().enumerate() {
            let question = batch
                .questions
                .get(usize::from(span.question))
                .context("Focus span names an unknown question")?;
            let (utf8_start, utf8_end) =
                software::focus_window(&span.hit.text, question, pair_tokens);
            let window = FocusSourceWindow {
                utf8_start,
                utf8_end,
            };
            match NativeFocusCandidateV3::new(
                &application.scope,
                &batch.questions,
                span.question,
                position,
                span.hit.clone(),
                window,
            ) {
                Ok(candidate) => candidates.push(candidate),
                Err(_) => return Ok(None),
            }
        }
        let order_digest = NativeFocusRequestV3::candidate_order_digest(&candidates)?;
        let remaining_ms = deadline
            .saturating_duration_since(Instant::now())
            .as_millis()
            .min(u128::from(batch.budget.deadline_ms)) as u64;
        if remaining_ms == 0 {
            return Ok(None);
        }
        let count = candidates.len();
        let ordinal = {
            let mut held = state(context)?;
            let budget = &batch.budget;
            if held.blocked
                || held.loop_ordinal >= budget.focus_calls
                || held.loop_pairs + count > budget.focus_pairs
                || held.loop_tokens + reservation > budget.input_tokens
            {
                return Ok(None);
            }
            held.loop_ordinal += 1;
            held.loop_pairs += count;
            held.loop_tokens += reservation;
            held.loop_ordinal
        };
        let request = NativeFocusRequestV3 {
            read_attempt: attempt,
            parent_budget: batch.budget.clone(),
            worker: context.worker,
            authority: context.authority,
            scope: application.scope.clone(),
            questions: batch.questions.clone(),
            score_count: candidates.len(),
            candidates,
            order_digest,
            ordinal: u8::try_from(ordinal)?,
            attribution: attribution.clone(),
            partition: context.answer_partition.clone(),
            remaining_ms,
            remaining_input_tokens: reservation,
        };
        if request
            .validate(context.worker, context.authority, clock, now_ns)
            .is_err()
        {
            rollback(&mut *state(context)?, ordinal, count, reservation);
            return Ok(None);
        }
        let returned = context.owner.focus_batch(request.clone(), deadline);
        let (mut receipt, unknown) = match returned {
            Ok(Some(response)) if response.validate(&request).is_ok() => {
                let mut held = state(context)?;
                match response.ranking.observed_input_tokens {
                    Some(tokens) => {
                        held.loop_tokens = held.loop_tokens.saturating_sub(reservation) + tokens;
                        held.blocked |= tokens > reservation;
                    }
                    None => held.blocked = true,
                }
                let unknown = response.ranking.observed_input_tokens.is_none();
                (response.ranking, unknown)
            }
            Ok(None) => {
                rollback(&mut *state(context)?, ordinal, count, reservation);
                return Ok(None);
            }
            Err(error) if error.is::<airk_core::scoped_reads::ScopeReadRefused>() => {
                return Err(error);
            }
            _ => {
                state(context)?.blocked = true;
                let count = request.candidates.len();
                (
                    FocusBatchReceipt {
                        schema: FOCUS_BATCH_SCHEMA.into(),
                        scope_digest: scope_digest(&request.scope)?,
                        identity: Some(identity.clone()),
                        availability: Availability::Failed,
                        reason: "Native Focus outcome and work are unknown; canonical order is retained and nothing is replayed.".into(),
                        applied: false,
                        input_digest: request.input_digest()?,
                        order_digest,
                        questions_digest: questions_digest(&request.questions)?,
                        question_count: u8::try_from(request.questions.len())?,
                        candidate_count: count,
                        ranked: (0..count).map(|index| index as u16).collect(),
                        pairs: vec![],
                        reserved_input_tokens: reservation,
                        observed_input_tokens: None,
                        attribution,
                        work: Work::default(),
                    },
                    true,
                )
            }
        };
        let fresh = observe_focus_application(context, &publication);
        let valid = match fresh {
            Ok(Some(fresh)) => {
                fresh.validate().is_ok()
                    && fresh.application.scope == application.scope
                    && fresh.application.availability == Availability::Ready
                    && fresh.identity.as_ref() == Some(&identity)
            }
            Err(error) if error.is::<airk_core::scoped_reads::ScopeReadRefused>() => {
                return Err(error);
            }
            _ => false,
        };
        if !valid
            || self.scoped_read_fingerprint()? != Some(context.authority.fingerprint)
            || self.arbiter_publication()? != publication
        {
            return Err(FocusBatchStale {
                _custody: Box::new(receipt),
            }
            .into());
        }
        if Instant::now() >= deadline && receipt.applied {
            receipt.applied = false;
            receipt.availability = Availability::Failed;
            receipt.reason =
                "Focus completed after its original deadline; canonical order is unchanged.".into();
            receipt.ranked = (0..receipt.candidate_count)
                .map(|index| index as u16)
                .collect();
        }
        let mut relevance = vec![None; batch.spans.len()];
        if receipt.applied {
            let ids = request.candidate_order();
            for pair in &receipt.pairs {
                let score = receipt.relevance(pair, &ids)?;
                if let Some(slot) = relevance.get_mut(usize::from(pair.candidate)) {
                    *slot = Some(score.relevance);
                }
            }
        }
        Ok(Some(SpanRanking {
            receipt,
            relevance,
            starts: request
                .candidates
                .iter()
                .map(|candidate| candidate.window.utf8_start)
                .collect(),
            unknown,
            ordinal: u8::try_from(ordinal)?,
        }))
    }
}

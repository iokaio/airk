// SPDX-License-Identifier: Apache-2.0
//! Atomic admission for small after-read facts.

#[cfg(test)]
mod tests;

use super::{
    Context, HookReason, HookReply, Hooks, Policy, Sessions, receipts,
    render::{VerifiedFact, VerifiedInvocationFact},
    repro, settings,
};

enum AfterReadFact<'a> {
    Persistent(&'a str),
    Reproduction(&'a str, &'a repro::Delivery),
    Receipt(&'a receipts::DeliveryToken),
}

/// Admit a render-guarded fact that was verified immediately before delivery.
pub(super) fn admit_after_read(
    cx: &Context<'_>,
    fact: &str,
    evidence: VerifiedFact,
    deadline: tokio::time::Instant,
    still_relevant: impl FnOnce(&Sessions) -> bool,
) -> HookReply {
    admit_after_read_fact(
        cx,
        AfterReadFact::Persistent(fact),
        evidence,
        deadline,
        still_relevant,
    )
}

/// Admit a rooted recipe only while its optional receipt still identifies the same invocation.
pub(super) fn admit_repro_after_read(
    cx: &Context<'_>,
    fact: &str,
    evidence: VerifiedFact,
    invocation: &repro::Delivery,
    deadline: tokio::time::Instant,
    still_relevant: impl FnOnce(&Sessions) -> bool,
) -> HookReply {
    admit_after_read_fact(
        cx,
        AfterReadFact::Reproduction(fact, invocation),
        evidence,
        deadline,
        still_relevant,
    )
}

fn admit_after_read_fact(
    cx: &Context<'_>,
    fact: AfterReadFact<'_>,
    evidence: VerifiedFact,
    deadline: tokio::time::Instant,
    still_relevant: impl FnOnce(&Sessions) -> bool,
) -> HookReply {
    apply_after_read(cx, fact, evidence.into_text(), deadline, still_relevant)
}

/// Compatibility for cases still awaiting their A64 migration. The caller allowlist
/// in the tests shrinks as those cases move to verified admission.
pub(super) fn admit_legacy_after_read(
    cx: &Context<'_>,
    fact: &str,
    text: String,
    deadline: tokio::time::Instant,
    still_relevant: impl FnOnce(&Sessions) -> bool,
) -> HookReply {
    apply_after_read(
        cx,
        AfterReadFact::Persistent(fact),
        text,
        deadline,
        still_relevant,
    )
}

/// Receipts require both the guarded, directory-verified fact and its live cache token.
pub(super) fn admit_receipt_after_read(
    cx: &Context<'_>,
    receipt: &receipts::DeliveryToken,
    evidence: VerifiedInvocationFact,
    deadline: tokio::time::Instant,
    still_relevant: impl FnOnce(&Sessions) -> bool,
) -> HookReply {
    apply_after_read(
        cx,
        AfterReadFact::Receipt(receipt),
        evidence.into_text(),
        deadline,
        still_relevant,
    )
}

fn apply_after_read(
    cx: &Context<'_>,
    fact: AfterReadFact<'_>,
    text: String,
    deadline: tokio::time::Instant,
    still_relevant: impl FnOnce(&Sessions) -> bool,
) -> HookReply {
    use airk_core::agent_assist::session::Admission;
    let Some(ticket) = &cx.ticket else {
        return HookReply::nothing(HookReason::NothingToAdd);
    };
    if text.len() > cx.wording.max_bytes {
        return HookReply::nothing(HookReason::NothingToAdd);
    }
    let policy = Policy::from(cx.s);
    let deliver = !cx.s.shadow;
    let Ok(mut hooks) = cx.state.agent_hooks.lock() else {
        return HookReply::nothing(HookReason::NothingToAdd);
    };
    if tokio::time::Instant::now() >= deadline {
        return HookReply::nothing(HookReason::Late);
    }
    if !still_relevant(&hooks.sessions) {
        return HookReply::nothing(HookReason::NothingToAdd);
    }
    let max_prompt_bytes = settings::usize_of(cx.s.addition_max_bytes_per_prompt);
    if let AfterReadFact::Reproduction(_, delivery) = &fact
        && !delivery.current(&hooks.receipts, cx.key, ticket)
    {
        return HookReply::nothing(HookReason::NothingToAdd);
    }
    let admission = match fact {
        AfterReadFact::Persistent(fact) | AfterReadFact::Reproduction(fact, _) => {
            let result = hooks.sessions.admit(
                &policy,
                cx.key,
                ticket,
                fact,
                text.len(),
                max_prompt_bytes,
                cx.now,
                deliver,
            );
            if result == Admission::Admitted && deliver {
                hooks.save(cx.control);
            }
            result
        }
        AfterReadFact::Receipt(token) => {
            let Hooks {
                sessions, receipts, ..
            } = &mut *hooks;
            let Some(delivered) = receipts.pending(token, tokio::time::Instant::now()) else {
                return HookReply::nothing(HookReason::NothingToAdd);
            };
            let result = sessions.admit_transient(
                &policy,
                cx.key,
                ticket,
                text.len(),
                max_prompt_bytes,
                deliver,
            );
            if result == Admission::Admitted && deliver {
                *delivered = true;
            }
            result
        }
    };
    match admission {
        Admission::Admitted => HookReply::added(text),
        Admission::AlreadySupplied => HookReply::nothing(HookReason::AlreadySupplied),
        Admission::BudgetSpent => HookReply::nothing(HookReason::BudgetSpent),
        Admission::Stale => HookReply::nothing(HookReason::NothingToAdd),
    }
}

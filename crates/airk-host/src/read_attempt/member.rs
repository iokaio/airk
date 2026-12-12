// SPDX-License-Identifier: Apache-2.0
//! Match a combined member's local return slot to its admitted native query.
use super::same_attempt;
use airk_core::{
    read_attempt::ReadAttemptBudget,
    service::{ScopedReadRef, WorkerIdentity},
};
use airk_mcp::read_attempt::{MemberReadCapture, ReadAttemptContext};
use anyhow::{Result, ensure};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Instant;
use tokio_util::sync::CancellationToken;

// Each entry belongs to a checked-out scoped native channel. It holds neither
// a connection nor a reader; the exchange owns it until delivery or cancellation.
static OFFERS: Mutex<BTreeMap<RedeemedChannel, Weak<Submission>>> = Mutex::new(BTreeMap::new());

/// Private correlation for an already redeemed connection. Only its one-way
/// digest survives the handshake; the token itself is consumed by the broker.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RedeemedChannel(airk_core::identity::Sha256Digest);

impl RedeemedChannel {
    pub fn from_token(token: airk_core::identity::Sha256Digest) -> Self {
        Self(airk_core::identity::framed_digest(
            b"airk/local-member-channel/1",
            &[token.as_bytes()],
        ))
    }
}

struct Submission {
    channel: RedeemedChannel,
    wire: ReadAttemptBudget,
    worker: WorkerIdentity,
    scope: ScopedReadRef,
    tool: String,
    deadline: Instant,
    cancellation: CancellationToken,
    capture: Arc<MemberReadCapture>,
    destination: Weak<MemberReadCapture>,
    claimed: AtomicBool,
}

impl Submission {
    fn live(&self, now: Instant) -> bool {
        now < self.deadline && !self.cancellation.is_cancelled()
    }
}

pub struct MemberReadOffer(Arc<Submission>);

impl MemberReadOffer {
    pub fn deliver(&self) {
        let submission = &self.0;
        if submission.claimed.load(Ordering::Acquire)
            && submission.live(Instant::now())
            && let Some(destination) = submission.destination.upgrade()
        {
            destination.delivered(&submission.capture);
        }
    }
}

impl Drop for MemberReadOffer {
    fn drop(&mut self) {
        if let Ok(mut offers) = OFFERS.lock()
            && offers
                .get(&self.0.channel)
                .is_some_and(|entry| entry.as_ptr() == Arc::as_ptr(&self.0))
        {
            offers.remove(&self.0.channel);
        }
    }
}

pub fn offer(
    context: &ReadAttemptContext,
    wire: ReadAttemptBudget,
    channel: RedeemedChannel,
    worker: WorkerIdentity,
    scope: ScopedReadRef,
    tool: &str,
) -> Result<Option<MemberReadOffer>> {
    let Some(destination) = context.member_capture() else {
        return Ok(None);
    };
    scope.validate()?;
    ensure!(
        destination.matches(worker, scope)
            && !context.cancellation().is_cancelled()
            && Instant::now() < context.deadline(),
        airk_core::scoped_reads::ScopeReadRefused
    );
    let registration = Arc::new(Submission {
        channel,
        wire,
        worker,
        scope,
        tool: tool.into(),
        deadline: context.deadline(),
        cancellation: context.cancellation().clone(),
        capture: destination.submission(),
        destination: Arc::downgrade(destination),
        claimed: false.into(),
    });
    let mut offers = OFFERS
        .lock()
        .map_err(|_| airk_core::scoped_reads::ScopeReadRefused)?;
    ensure!(
        !offers
            .get(&channel)
            .and_then(Weak::upgrade)
            .is_some_and(|offer| offer.live(Instant::now())),
        airk_core::scoped_reads::ScopeReadRefused
    );
    offers.insert(channel, Arc::downgrade(&registration));
    Ok(Some(MemberReadOffer(registration)))
}

/// Called only by the local execution owner following worker broker admission.
pub fn claim(
    wire: ReadAttemptBudget,
    channel: RedeemedChannel,
    worker: WorkerIdentity,
    scope: ScopedReadRef,
    tool: &str,
) -> Option<Arc<MemberReadCapture>> {
    let now = Instant::now();
    let mut offers = OFFERS.lock().ok()?;
    let offer = offers.get(&channel)?.upgrade()?;
    if !offer.live(now)
        || offer.worker != worker
        || offer.scope != scope
        || offer.tool != tool
        || !same_attempt(offer.wire, wire)
    {
        return None;
    }
    offers.remove(&channel);
    offer.claimed.store(true, Ordering::Release);
    Some(offer.capture.clone())
}

/// Best-effort status observation for one in-process member exchange. The
/// attachment, scope and complete attempt must match. No wire fields or
/// execution authority are carried in this slot.
pub use airk_mcp::read_attempt::StatusPhaseObserver;

struct StatusSubmission {
    channel: RedeemedChannel,
    wire: ReadAttemptBudget,
    worker: WorkerIdentity,
    scope: ScopedReadRef,
    observe: StatusPhaseObserver,
}

static STATUS_OFFERS: Mutex<BTreeMap<RedeemedChannel, Weak<StatusSubmission>>> =
    Mutex::new(BTreeMap::new());

pub struct StatusOffer(Arc<StatusSubmission>);

impl Drop for StatusOffer {
    fn drop(&mut self) {
        if let Ok(mut offers) = STATUS_OFFERS.try_lock()
            && offers
                .get(&self.0.channel)
                .is_some_and(|offer| offer.as_ptr() == Arc::as_ptr(&self.0))
        {
            offers.remove(&self.0.channel);
        }
    }
}

pub fn offer_status(
    wire: ReadAttemptBudget,
    channel: RedeemedChannel,
    worker: WorkerIdentity,
    scope: ScopedReadRef,
    observe: StatusPhaseObserver,
) -> Option<StatusOffer> {
    let mut offers = STATUS_OFFERS.try_lock().ok()?;
    offers.retain(|_, entry| entry.strong_count() > 0);
    if offers.len() >= 256 || offers.contains_key(&channel) {
        return None;
    }
    let submission = Arc::new(StatusSubmission {
        channel,
        wire,
        worker,
        scope,
        observe,
    });
    offers.insert(channel, Arc::downgrade(&submission));
    Some(StatusOffer(submission))
}

pub fn status_observer(
    wire: ReadAttemptBudget,
    channel: RedeemedChannel,
    worker: WorkerIdentity,
    scope: ScopedReadRef,
) -> Option<StatusPhaseObserver> {
    let offer = STATUS_OFFERS.try_lock().ok()?.get(&channel)?.upgrade()?;
    (offer.worker == worker && offer.scope == scope && same_attempt(offer.wire, wire))
        .then(|| offer.observe.clone())
}

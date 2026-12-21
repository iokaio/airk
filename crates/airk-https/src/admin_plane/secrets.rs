// SPDX-License-Identifier: Apache-2.0
//! Private native Admin slots and service-space browser request custody.
//!
//! Pure state: every operation takes the injected clock reading and the
//! random bytes from its caller. Only SHA-256 digests of the secrets are
//! kept; the secret text exists only in the reply that issues it. Nothing
//! here implements `Debug`, so no secret or digest can reach a log.
use airk_core::identity::Incarnation;
use airk_endpoint::admin_contract::{AdminCode, MAX_REVIEWS_PER_SESSION, MAX_SESSIONS};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use subtle::ConstantTimeEq;

/// Internal custody selector for the bookmarkable service space. No native
/// token or HTTP request supplies this key.
pub(super) const SERVICE_SPACE: &str = "service";

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Unpadded base64url of 32 bytes: 43 characters, canonical final character.
pub(super) fn secret_text(bytes: &[u8; 32]) -> String {
    let mut text = String::with_capacity(43);
    for chunk in bytes.chunks(3) {
        let word = chunk.iter().enumerate().fold(0u32, |word, (index, byte)| {
            word | u32::from(*byte) << (16 - 8 * index)
        });
        let symbols = chunk.len() + 1;
        for index in 0..symbols {
            let shift = 18 - 6 * index;
            text.push(char::from(ALPHABET[((word >> shift) & 0x3f) as usize]));
        }
    }
    text
}

/// SHA-256 of the secret's exact ASCII text: a non-canonical spelling of the
/// same bits is a different, unknown secret.
pub(super) fn digest(text: &str) -> [u8; 32] {
    Sha256::digest(text.as_bytes()).into()
}

/// A request identity a generate-mode row issued (contracts §4.3b, U98):
/// held only inside its session under a review token, so the browser never
/// holds a request key. Logout, expiry, eviction and restart drop it.
#[derive(Clone)]
pub(super) struct Review {
    pub(super) token: Incarnation,
    /// The caller beside the key (generated, or the native caller the
    /// result carried); `None` when the row names no caller.
    pub(super) caller: Option<serde_json::Value>,
    pub(super) key: serde_json::Value,
    pub(super) purpose: ReviewPurpose,
}

/// Pending custody and uncertain recovery cannot be evicted by ordinary
/// preview pressure. Nothing here changes the lifetime or the shared budget.
#[derive(Clone, Copy)]
pub(super) enum ReviewPurpose {
    Pending,
    Prepared,
    Acknowledged,
    Ordinary,
}

#[derive(Clone)]
pub(super) enum PreparedState {
    Ready,
    Submitted,
    Known {
        status: u16,
        envelope: serde_json::Value,
    },
    Unknown,
    BodyUnavailable {
        refused: bool,
    },
}

#[derive(Clone)]
pub(super) struct PreparedMutation {
    pub(super) token: Incarnation,
    pub(super) operation: String,
    pub(super) method: airk_core::service::ControlMethod,
    pub(super) key: super::mutations::Key,
    pub(super) state: PreparedState,
}

struct Session {
    life: SessionLife,
    cookie: [u8; 32],
    csrf: [u8; 32],
    created_at_ms: u64,
    last_used_at_ms: u64,
    instance: Incarnation,
    reviews: VecDeque<Review>,
    preparations: Vec<PreparedMutation>,
    acknowledgments: VecDeque<(Incarnation, String)>,
}

struct SessionLife(Arc<AtomicBool>);
impl Drop for SessionLife {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Pure native admission observation: it may be checked under owning service
/// gates without acquiring the session mutex or reversing its lock order.
#[derive(Clone)]
pub(super) struct SessionPermit {
    live: Arc<AtomicBool>,
    expires_at_ms: u64,
}
impl SessionPermit {
    pub(super) fn valid(&self, now_ms: u64) -> bool {
        self.live.load(Ordering::Acquire) && now_ms < self.expires_at_ms
    }
}

pub(super) const SESSION_IDLE_MS: u64 = 30 * 60 * 1_000;
pub(super) const SESSION_ABSOLUTE_MS: u64 = 12 * 60 * 60 * 1_000;

impl Session {
    fn new(instance: Incarnation, cookie: [u8; 32], csrf: [u8; 32], now_ms: u64) -> Self {
        Self {
            life: SessionLife(Arc::new(AtomicBool::new(true))),
            cookie,
            csrf,
            created_at_ms: now_ms,
            last_used_at_ms: now_ms,
            instance,
            reviews: VecDeque::new(),
            preparations: Vec::new(),
            acknowledgments: VecDeque::new(),
        }
    }

    fn expired(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.last_used_at_ms) >= SESSION_IDLE_MS
            || now_ms.saturating_sub(self.created_at_ms) >= SESSION_ABSOLUTE_MS
    }

    /// When the session ends without further use.
    fn expires_at(&self) -> u64 {
        self.last_used_at_ms
            .saturating_add(SESSION_IDLE_MS)
            .min(self.created_at_ms.saturating_add(SESSION_ABSOLUTE_MS))
    }
}

/// A freshly created session's secrets, returned once.
pub(super) struct Minted {
    pub(super) cookie: String,
    pub(super) csrf: String,
}

/// Admin sessions of this service instance (≤ 16, oldest evicted).
pub(super) struct Sessions {
    instance: Incarnation,
    sessions: VecDeque<Session>,
    service_space: Option<Session>,
}

impl Sessions {
    pub(super) fn new(instance: Incarnation) -> Self {
        Self {
            instance,
            sessions: VecDeque::new(),
            service_space: Some(Session::new(instance, [0; 32], [0; 32], 0)),
        }
    }

    pub(super) fn signed_in(&self, now_ms: u64) -> bool {
        self.sessions.iter().any(|session| !session.expired(now_ms))
    }

    /// Service end: every session ends.
    pub(super) fn end(&mut self) {
        self.service_space = None;
        self.sessions.clear();
    }

    /// A fresh cookie and an independent anti-forgery token (M2 rule 2).
    pub(super) fn create(&mut self, cookie: &[u8; 32], csrf: &[u8; 32], now_ms: u64) -> Minted {
        self.purge(now_ms);
        let minted = Minted {
            cookie: secret_text(cookie),
            csrf: secret_text(csrf),
        };
        while self.sessions.len() >= MAX_SESSIONS {
            self.sessions.pop_front();
        }
        self.sessions.push_back(Session::new(
            self.instance,
            digest(&minted.cookie),
            digest(&minted.csrf),
            now_ms,
        ));
        minted
    }

    fn find(&self, cookie: &str) -> Option<&Session> {
        if cookie == SERVICE_SPACE {
            return self.service_space.as_ref();
        }
        let digest = digest(cookie);
        self.sessions
            .iter()
            .find(|session| bool::from(session.cookie[..].ct_eq(&digest[..])))
    }

    fn find_mut(&mut self, cookie: &str) -> Option<&mut Session> {
        if cookie == SERVICE_SPACE {
            return self.service_space.as_mut();
        }
        let digest = digest(cookie);
        let instance = self.instance;
        self.sessions.iter_mut().find(|session| {
            session.instance == instance && bool::from(session.cookie[..].ct_eq(&digest[..]))
        })
    }

    /// Validate the private native slot and its proof before any effect.
    pub(super) fn native_valid(&mut self, slot: &str, proof: &str, now_ms: u64) -> bool {
        self.purge(now_ms);
        slot.len() == 43
            && self.find(slot).is_some_and(|session| {
                session.instance == self.instance && bool::from(session.csrf.ct_eq(&digest(proof)))
            })
    }

    #[cfg(test)]
    pub(super) fn facts(
        &mut self,
        cookies: &[&str],
        csrf: &[&str],
        now_ms: u64,
    ) -> Option<TestSessionFacts> {
        self.purge(now_ms);
        let [cookie] = cookies else { return None };
        let slot = self.find(cookie)?;
        Some(TestSessionFacts {
            last_used_at_ms: slot.last_used_at_ms,
            same_instance: slot.instance == self.instance,
            token_matches: matches!(csrf, [proof] if bool::from(slot.csrf.ct_eq(&digest(proof)))),
        })
    }

    /// Renew the idle timer of an admitted `call` (L4).
    pub(super) fn touch(&mut self, cookie: &str, now_ms: u64) {
        let digest = digest(cookie);
        if let Some(session) = self
            .sessions
            .iter_mut()
            .find(|session| bool::from(session.cookie[..].ct_eq(&digest[..])))
        {
            session.last_used_at_ms = session.last_used_at_ms.max(now_ms);
        }
    }

    /// Validate actual cookie/CSRF facts before any owning gate, then renew
    /// idle lifetime once at native call admission and freeze its deadline.
    pub(super) fn native_permit(
        &mut self,
        cookie: &str,
        csrf: &str,
        now_ms: u64,
    ) -> Option<SessionPermit> {
        if !self.native_valid(cookie, csrf, now_ms) {
            return None;
        }
        self.touch(cookie, now_ms);
        let session = self.find(cookie)?;
        Some(SessionPermit {
            live: session.life.0.clone(),
            expires_at_ms: session.expires_at(),
        })
    }

    /// Reserve custody before dispatch. Make room only by dropping the oldest
    /// ordinary token; pending and prepared identities remain pinned.
    pub(super) fn reserve_review(
        &mut self,
        cookie: &str,
        review: Review,
        now_ms: u64,
    ) -> Result<(), AdminCode> {
        self.purge(now_ms);
        let session = self
            .find_mut(cookie)
            .ok_or(AdminCode::AdminSessionInvalid)?;
        if session
            .reviews
            .iter()
            .any(|stored| stored.token == review.token)
        {
            return Err(AdminCode::AdminInternal);
        }
        while session.reviews.len() >= MAX_REVIEWS_PER_SESSION {
            let oldest = session
                .reviews
                .iter()
                .position(|review| {
                    matches!(
                        review.purpose,
                        ReviewPurpose::Ordinary | ReviewPurpose::Acknowledged
                    )
                })
                .ok_or(AdminCode::AdminReviewCapacity)?;
            if let Some(review) = session.reviews.remove(oldest) {
                session
                    .preparations
                    .retain(|prepared| prepared.token != review.token);
            }
        }
        session.reviews.push_back(review);
        Ok(())
    }

    /// Settle an exact pending reservation without changing its token/key.
    /// A key-only draft obtains its native caller from the response here.
    pub(super) fn finish_review(
        &mut self,
        cookie: &str,
        token: Incarnation,
        caller: Option<serde_json::Value>,
        now_ms: u64,
    ) -> Option<()> {
        self.purge(now_ms);
        let session = self.find_mut(cookie)?;
        let review = session.reviews.iter_mut().find(|review| {
            review.token == token && matches!(review.purpose, ReviewPurpose::Pending)
        })?;
        review.caller = caller;
        review.purpose = ReviewPurpose::Ordinary;
        Some(())
    }

    /// Release only an unused pending slot. A completed ordinary review or a
    /// preparation cannot be removed by a late cleanup guard.
    pub(super) fn release_review(&mut self, cookie: &str, token: Incarnation, now_ms: u64) {
        self.purge(now_ms);
        if let Some(session) = self.find_mut(cookie) {
            session.reviews.retain(|review| {
                review.token != token || !matches!(review.purpose, ReviewPurpose::Pending)
            });
        }
    }

    /// The identity `token` names in the live session `cookie`. Tokens are
    /// not consumed: a repeated apply carries the same key (U98).
    pub(super) fn review(
        &mut self,
        cookie: &str,
        token: &Incarnation,
        now_ms: u64,
    ) -> Option<Review> {
        self.purge(now_ms);
        let session = self.find(cookie)?;
        if session.instance != self.instance {
            return None;
        }
        session
            .reviews
            .iter()
            .find(|review| {
                review.token == *token && matches!(review.purpose, ReviewPurpose::Ordinary)
            })
            .cloned()
    }

    /// Convert an already budgeted pending review slot into acknowledged,
    /// immutable preparation custody. Both records share one pinned slot.
    pub(super) fn store_preparation(
        &mut self,
        cookie: &str,
        prepared: PreparedMutation,
        now_ms: u64,
    ) -> Result<(), AdminCode> {
        self.purge(now_ms);
        let session = self
            .find_mut(cookie)
            .ok_or(AdminCode::AdminSessionInvalid)?;
        let review = session
            .reviews
            .iter_mut()
            .find(|review| {
                review.token == prepared.token && matches!(review.purpose, ReviewPurpose::Pending)
            })
            .ok_or(AdminCode::AdminInternal)?;
        review.purpose = ReviewPurpose::Prepared;
        session.preparations.push(prepared);
        Ok(())
    }

    /// Claim at most once under the same mutex as session lifetime validation.
    /// The returned Ready snapshot is the only permission to dispatch.
    pub(super) fn preparation(
        &mut self,
        cookie: &str,
        token: Incarnation,
        operation: &str,
        submit: bool,
        now_ms: u64,
    ) -> Result<PreparedMutation, AdminCode> {
        self.purge(now_ms);
        let session = self
            .find_mut(cookie)
            .ok_or(AdminCode::AdminSessionInvalid)?;
        let prepared = session
            .preparations
            .iter_mut()
            .find(|prepared| prepared.token == token && prepared.operation == operation)
            .ok_or(AdminCode::AdminReviewUnknown)?;
        let snapshot = prepared.clone();
        if submit && matches!(prepared.state, PreparedState::Ready) {
            prepared.state = PreparedState::Submitted;
        }
        Ok(snapshot)
    }

    pub(super) fn settle_preparation(
        &mut self,
        cookie: &str,
        token: Incarnation,
        state: PreparedState,
        now_ms: u64,
    ) -> Result<(), AdminCode> {
        self.purge(now_ms);
        let session = self
            .find_mut(cookie)
            .ok_or(AdminCode::AdminSessionInvalid)?;
        let prepared = session
            .preparations
            .iter_mut()
            .find(|prepared| prepared.token == token)
            .ok_or(AdminCode::AdminReviewUnknown)?;
        if matches!(prepared.state, PreparedState::Submitted) {
            prepared.state = state;
        }
        Ok(())
    }

    pub(super) fn acknowledge_preparation(
        &mut self,
        cookie: &str,
        token: Incarnation,
        operation: &str,
        now_ms: u64,
    ) -> Result<(), AdminCode> {
        self.purge(now_ms);
        let session = self
            .find_mut(cookie)
            .ok_or(AdminCode::AdminSessionInvalid)?;
        if session
            .acknowledgments
            .iter()
            .any(|(stored, stored_operation)| *stored == token && stored_operation == operation)
        {
            return Ok(());
        }
        let prepared = session
            .preparations
            .iter()
            .find(|prepared| prepared.token == token && prepared.operation == operation)
            .ok_or(AdminCode::AdminReviewUnknown)?;
        let refused = match &prepared.state {
            PreparedState::Known { envelope, .. } => {
                envelope.get("ok") == Some(&serde_json::Value::Bool(false))
            }
            PreparedState::BodyUnavailable { refused } => *refused,
            PreparedState::Ready | PreparedState::Submitted | PreparedState::Unknown => {
                return Err(AdminCode::AdminReviewUnknown);
            }
        };
        if refused {
            session
                .preparations
                .retain(|prepared| prepared.token != token);
            session.reviews.retain(|review| review.token != token);
        } else {
            let review = session
                .reviews
                .iter_mut()
                .find(|review| review.token == token)
                .ok_or(AdminCode::AdminInternal)?;
            review.purpose = ReviewPurpose::Acknowledged;
        }
        while session.acknowledgments.len() >= MAX_REVIEWS_PER_SESSION {
            session.acknowledgments.pop_front();
        }
        session
            .acknowledgments
            .push_back((token, operation.to_owned()));
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn preparation_count(&self, cookie: &str) -> usize {
        self.find(cookie)
            .map_or(0, |session| session.preparations.len())
    }

    /// End one session; whether it existed.
    pub(super) fn remove(&mut self, cookie: &str) -> bool {
        let digest = digest(cookie);
        let before = self.sessions.len();
        self.sessions
            .retain(|session| !bool::from(session.cookie[..].ct_eq(&digest[..])));
        self.sessions.len() != before
    }

    /// Drop sessions past their idle or absolute expiry.
    pub(super) fn purge(&mut self, now_ms: u64) {
        self.sessions.retain(|session| !session.expired(now_ms));
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.sessions.len()
    }

    /// Observe the shared review budget in handler regressions without
    /// exposing any stored identity or token.
    #[cfg(test)]
    pub(super) fn review_count(&self, cookie: &str) -> usize {
        self.find(cookie).map_or(0, |session| session.reviews.len())
    }
}

#[cfg(test)]
pub(super) struct TestSessionFacts {
    pub(super) last_used_at_ms: u64,
    pub(super) same_instance: bool,
    pub(super) token_matches: bool,
}

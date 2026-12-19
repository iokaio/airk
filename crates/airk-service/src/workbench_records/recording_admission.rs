// SPDX-License-Identifier: Apache-2.0
//! Single-instance admission for the private Workbench recording endpoint.
use airk_core::{
    identity::Incarnation,
    index_catalog::{IndexId, SourceRootId},
    service::WindowLease,
    workbench_records::WorkbenchId,
};
#[cfg(target_os = "linux")]
use airk_ipc::endpoint;
use airk_ipc::endpoint::NativePeer;
#[cfg(not(target_os = "linux"))]
use airk_ipc::workbench_recording::FileTime;
use airk_ipc::workbench_recording::{Authorization, CHALLENGE_TIMEOUT, Claim, Code, Commitment};
use both::*;
use std::sync::Arc;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Instant,
};

mod both {
    pub(super) use Code::{
        RecordingBindingMismatch, RecordingCapacity, RecordingChallengeExpired,
        RecordingChallengeStale, RecordingPeerUnverified, RecordingScopeStale,
    };
    use airk_ipc::workbench_recording::Code;
}

const MAX_HOSTS: usize = 64;
const MAX_FENCES: usize = 4096;
type Click = (WorkbenchId, WorkbenchId);

#[cfg(not(target_os = "linux"))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ProcessIdentity {
    pub pid: u32,
    pub creation: FileTime,
}

#[cfg(not(target_os = "linux"))]
impl ProcessIdentity {
    pub fn from_peer(peer: &Arc<NativePeer>) -> Self {
        Self {
            pid: peer.pid(),
            creation: FileTime(airk_ipc::endpoint::peer_birth(peer)),
        }
    }

    fn valid(&self) -> bool {
        self.pid != 0 && self.creation.0 != 0
    }

    fn same_live(&self, other: &Self) -> bool {
        self == other
    }
}

#[cfg(target_os = "linux")]
#[derive(Clone)]
pub(crate) enum ProcessIdentity {
    Live(Arc<NativePeer>),
    #[cfg(test)]
    Fixture(u32, u64),
}

#[cfg(target_os = "linux")]
impl ProcessIdentity {
    pub fn from_peer(peer: &Arc<NativePeer>) -> Self {
        Self::Live(peer.clone())
    }

    fn valid(&self) -> bool {
        match self {
            Self::Live(peer) => peer.is_live(),
            #[cfg(test)]
            Self::Fixture(pid, incarnation) => *pid != 0 && *incarnation != 0,
        }
    }

    fn same_live(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Live(a), Self::Live(b)) => endpoint::same_live_peer(a, b),
            #[cfg(test)]
            (Self::Fixture(a, left), Self::Fixture(b, right)) => a == b && left == right,
            #[cfg(test)]
            _ => false,
        }
    }
}

/// Resolved by the scope owner while pinning the lease, grant and catalog.
pub(crate) struct LiveGrant {
    /// Canonical project order. Every entry is from the exact catalog revision.
    pub members: Vec<(IndexId, BTreeMap<SourceRootId, std::path::PathBuf>)>,
    pub owner_live: Box<dyn Fn() -> bool + Send + Sync>,
    pub selection: super::binding::RecordingSelection,
    pub window_selection: airk_core::service::WindowScopeSelection,
}

impl LiveGrant {
    fn is_live(&self) -> bool {
        (self.owner_live)() && self.selection.with_live(|| ()).is_ok()
    }
}

pub(crate) struct WindowAuthorization<'a> {
    pub window_id: Incarnation,
    pub lease: &'a WindowLease,
    pub claim: Claim,
}

pub(crate) enum Issuer {
    Window(ProcessIdentity),
    Browser(ProcessIdentity),
}

impl Issuer {
    fn process(&self) -> &ProcessIdentity {
        match self {
            Self::Window(process) | Self::Browser(process) => process,
        }
    }

    fn same_live(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Window(a), Self::Window(b)) | (Self::Browser(a), Self::Browser(b)) => {
                a.same_live(b)
            }
            _ => false,
        }
    }
}

struct Host {
    connection: Incarnation,
    issuer: Issuer,
    prepared: BTreeMap<Click, Claim>,
    challenges: usize,
}

struct Challenge {
    generation: Incarnation,
    connection: Incarnation,
    claim: Claim,
    expires: Instant,
    ready: bool,
    grant: LiveGrant,
}

pub(crate) struct Admission {
    hosts: BTreeMap<Incarnation, Host>,
    owner_fences: BTreeSet<Incarnation>,
    claim_fences: BTreeSet<Incarnation>,
    click_fences: BTreeSet<Click>,
    challenge_fences: BTreeSet<Incarnation>,
    challenges: BTreeMap<Incarnation, Challenge>,
}

impl Admission {
    pub fn new() -> Self {
        Self {
            hosts: BTreeMap::new(),
            owner_fences: BTreeSet::new(),
            claim_fences: BTreeSet::new(),
            click_fences: BTreeSet::new(),
            challenge_fences: BTreeSet::new(),
            challenges: BTreeMap::new(),
        }
    }

    /// The listener admits installed image, OS identity and instance before this call.
    pub fn open(
        &mut self,
        generation: Incarnation,
        connection: Incarnation,
        issuer: Issuer,
    ) -> Result<(), Code> {
        if zero(generation)
            || zero(connection)
            || !issuer.process().valid()
            || self.owner_fences.contains(&generation)
            || self
                .hosts
                .values()
                .any(|host| host.connection == connection)
        {
            return Err(RecordingPeerUnverified);
        }
        if self.hosts.len() >= MAX_HOSTS || self.owner_fences.len() >= MAX_FENCES {
            return Err(RecordingCapacity);
        }
        self.owner_fences.insert(generation);
        self.hosts.insert(
            generation,
            Host {
                connection,
                issuer,
                prepared: BTreeMap::new(),
                challenges: 0,
            },
        );
        Ok(())
    }

    fn host(
        &mut self,
        generation: Incarnation,
        connection: Incarnation,
    ) -> Result<&mut Host, Code> {
        self.hosts
            .get_mut(&generation)
            .filter(|host| host.connection == connection)
            .ok_or(RecordingPeerUnverified)
    }

    pub fn stage(
        &mut self,
        generation: Incarnation,
        connection: Incarnation,
        claim: Claim,
    ) -> Result<(), Code> {
        validate_claim(claim)?;
        if !claim.matches_prepared(generation)
            || self.claim_fences.contains(&claim.claim_id)
            || self.click_fences.contains(&claim.key())
        {
            return Err(RecordingBindingMismatch);
        }
        let host = self.host(generation, connection)?;
        if host.prepared.len() >= 64 {
            return Err(RecordingCapacity);
        }
        if host.prepared.contains_key(&claim.key())
            || host
                .prepared
                .values()
                .any(|held| held.claim_id == claim.claim_id)
        {
            return Err(RecordingChallengeStale);
        }
        host.prepared.insert(claim.key(), claim);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn authorize(
        &mut self,
        generation: Incarnation,
        issuer: ProcessIdentity,
        window_id: Incarnation,
        lease: &WindowLease,
        authorization: Authorization,
        challenge: Incarnation,
        now: Instant,
        resolve: impl FnOnce(WindowAuthorization<'_>) -> Result<LiveGrant, Code>,
    ) -> Result<(Incarnation, Claim), Code> {
        self.authorize_bound(
            generation,
            Issuer::Window(issuer),
            authorization,
            challenge,
            now,
            |claim| {
                if zero(window_id) {
                    return Err(RecordingBindingMismatch);
                }
                resolve(WindowAuthorization {
                    window_id,
                    lease,
                    claim,
                })
            },
        )
    }

    // Retained protocol cases exercise the former browser issuer without a runtime entry point.
    #[cfg(test)]
    pub fn authorize_browser(
        &mut self,
        generation: Incarnation,
        peer: ProcessIdentity,
        authorization: Authorization,
        challenge: Incarnation,
        now: Instant,
        resolve: impl FnOnce(Claim) -> Result<LiveGrant, Code>,
    ) -> Result<(Incarnation, Claim), Code> {
        self.authorize_bound(
            generation,
            Issuer::Browser(peer),
            authorization,
            challenge,
            now,
            resolve,
        )
    }

    fn authorize_bound(
        &mut self,
        generation: Incarnation,
        issuer: Issuer,
        authorization: Authorization,
        challenge: Incarnation,
        now: Instant,
        resolve: impl FnOnce(Claim) -> Result<LiveGrant, Code>,
    ) -> Result<(Incarnation, Claim), Code> {
        let host = self
            .hosts
            .get_mut(&generation)
            .filter(|host| host.issuer.same_live(&issuer))
            .ok_or(RecordingPeerUnverified)?;
        if zero(challenge) || self.challenge_fences.contains(&challenge) {
            return Err(RecordingBindingMismatch);
        }
        if host.challenges >= 32 || self.click_fences.len() >= MAX_FENCES {
            return Err(RecordingCapacity);
        }
        let claim = match authorization {
            Authorization::Transfer { claim }
                if matches!(issuer, Issuer::Window(_))
                    && matches!(claim.commitment, Commitment::Transfer { .. }) =>
            {
                claim
            }
            Authorization::Prepared {
                conversation_id,
                click_id,
                packet_id,
                packet_sha256,
                read_scope_id,
            } => *host
                .prepared
                .get(&(conversation_id, click_id))
                .filter(|held| {
                    held.packet_id == packet_id
                        && held.packet_sha256 == packet_sha256
                        && held.read_scope_id == read_scope_id
                })
                .ok_or(RecordingBindingMismatch)?,
            _ => return Err(RecordingBindingMismatch),
        };
        validate_claim(claim)?;
        if self.claim_fences.contains(&claim.claim_id) || self.click_fences.contains(&claim.key()) {
            return Err(RecordingChallengeStale);
        }
        let grant = resolve(claim)?;
        if grant.members.is_empty() || !grant.is_live() {
            return Err(RecordingScopeStale);
        }

        host.prepared.remove(&claim.key());
        host.challenges += 1;
        let connection = host.connection;
        self.claim_fences.insert(claim.claim_id);
        self.click_fences.insert(claim.key());
        self.challenge_fences.insert(challenge);
        self.challenges.insert(
            challenge,
            Challenge {
                generation,
                connection,
                claim,
                expires: now + CHALLENGE_TIMEOUT,
                ready: false,
                grant,
            },
        );
        Ok((connection, claim))
    }

    pub fn settle_delivery(
        &mut self,
        id: Incarnation,
        accepted: bool,
        now: Instant,
    ) -> Result<(), Code> {
        let challenge = self
            .challenges
            .get_mut(&id)
            .ok_or(RecordingChallengeStale)?;
        let refusal = if !accepted || challenge.ready {
            RecordingChallengeStale
        } else if !challenge.grant.is_live() {
            RecordingScopeStale
        } else if now >= challenge.expires {
            RecordingChallengeExpired
        } else {
            challenge.ready = true;
            return Ok(());
        };
        let generation = challenge.generation;
        self.challenges.remove(&id);
        if let Some(host) = self.hosts.get_mut(&generation) {
            host.challenges -= 1;
        }
        Err(refusal)
    }

    pub fn consume(
        &mut self,
        generation: Incarnation,
        connection: Incarnation,
        id: Incarnation,
        claim: Claim,
        now: Instant,
    ) -> Result<LiveGrant, Code> {
        self.host(generation, connection)?;
        let challenge = self.challenges.get(&id).ok_or(RecordingChallengeStale)?;
        if challenge.generation != generation || challenge.connection != connection {
            return Err(RecordingPeerUnverified);
        }
        let pending = self.challenges.remove(&id).ok_or(RecordingChallengeStale)?;
        if let Some(host) = self.hosts.get_mut(&generation) {
            host.challenges -= 1;
        }
        if !pending.grant.is_live() {
            return Err(RecordingScopeStale);
        }
        if now >= pending.expires {
            return Err(RecordingChallengeExpired);
        }
        if !pending.ready {
            return Err(RecordingChallengeStale);
        }
        if pending.claim != claim {
            return Err(RecordingBindingMismatch);
        }
        Ok(pending.grant)
    }

    pub fn close(&mut self, generation: Incarnation, connection: Incarnation) {
        if self.host(generation, connection).is_ok() {
            self.hosts.remove(&generation);
            self.challenges
                .retain(|_, entry| entry.connection != connection);
        }
    }
}

fn zero(id: Incarnation) -> bool {
    id.as_bytes() == &[0; 16]
}

fn validate_claim(claim: Claim) -> Result<(), Code> {
    if zero(claim.claim_id) || zero(claim.packet_id) {
        return Err(RecordingBindingMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: Apache-2.0
//! The service's in-memory window plane (contracts §2.5, split step 3f.2):
//! W1–W4. All state belongs to one `service_instance` and is lost on
//! restart. Time, identifiers, leases and the catalog scope check are
//! injected, so every rule is exercised under a manual clock.
//!
//! W4 grants carry an in-memory selection authority (selection authority
//! spec §3.1, step S1b): each stored grant draws a fresh nonce and registers
//! it live with the admission gate. Every path that drops a grant (sweep,
//! close, release, replace, service end) returns its nonce as a [`Dropped`]
//! value that the caller revokes after releasing the windows lock (§3.3,
//! §3.7, N4). The W4 check runs with the lock released.
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::CatalogRevision,
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    service::{ControlMethod, ControlResponse, WindowLease, WindowScopeSelection},
};
use std::{future::Future, sync::Mutex};

const MAX_WINDOWS: usize = 64;
const LABEL_BYTES: usize = 128;
const TTL_MS: u64 = 30_000;

const WINDOW_CAPACITY: &str = "window_capacity";
const WINDOW_LABEL_INVALID: &str = "window_label_invalid";
const WINDOW_UNKNOWN: &str = "window_unknown";
const WINDOW_LEASE_INVALID: &str = "window_lease_invalid";
#[cfg(test)]
const WINDOW_SCOPE_NOT_GRANTED: &str = "window_scope_not_granted";
const WINDOW_PLANE_UNAVAILABLE: &str = "window_plane_unavailable";
/// A stale, replaced or released grant, an unregistered nonce or a selection
/// without a project (§3.2, §3.5); an existing code.
const SCOPE_UNAVAILABLE: &str = "scoped_read_unavailable";
/// Milliseconds on the service's injected clock.
pub(super) type Clock = Box<dyn Fn() -> u64 + Send>;
pub(super) type IdSource = Box<dyn FnMut() -> Incarnation + Send>;
pub(super) type LeaseSource = Box<dyn FnMut() -> WindowLease + Send>;
/// The catalog check for a W4 selection: its scope identity and the catalog
/// revision, or the failure code (for example `scoped_read_unavailable`).
pub(super) type ScopeValidator =
    Box<dyn Fn(&WindowScopeSelection) -> Result<(Sha256Digest, CatalogRevision), String> + Send>;
/// The outcome of that check, as the unlocked W4 and read paths receive it.
pub(super) type CheckResult = Result<(Sha256Digest, CatalogRevision), String>;

/// Draws a fresh selection grant nonce (128 random bits in the service).
pub(super) type NonceSource = Box<dyn FnMut() -> Incarnation + Send>;
/// Registers a stored grant's nonce live with the admission gate. Called
/// nested inside the windows lock (§3.7: owner, then gate; the gate never
/// calls back into the plane).
pub(super) type SelectionRegistrar = Box<dyn Fn(&SelectionScopeRef) -> Result<(), ()> + Send>;

/// A window's in-memory scope grant (U77).
#[derive(Clone, Debug)]
pub(super) struct WindowGrant {
    /// The in-memory authority admission keys on (§3.1). Its `Debug`
    /// redacts the nonce; it never reaches a reply or failure body (N3).
    pub(super) selection_ref: SelectionScopeRef,
}

/// The selection nonces of the grants one plane call dropped. The caller
/// revokes them (`NativeCatalogAdmission::revoke_selection`) after it has
/// released the windows lock (§3.3, §3.7, N4).
#[must_use = "revoke every dropped selection nonce with no lock held"]
#[derive(Default)]
pub(super) struct Dropped(Vec<Incarnation>);

impl Dropped {
    fn push(&mut self, grant: Option<WindowGrant>) {
        if let Some(grant) = grant {
            self.0.push(grant.selection_ref.grant_nonce);
        }
    }
    fn absorb(&mut self, other: Dropped) {
        self.0.extend(other.0);
    }
    pub(super) fn into_nonces(self) -> Vec<Incarnation> {
        self.0
    }
}

impl std::fmt::Debug for Dropped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Dropped({} nonces)", self.0.len())
    }
}

/// A W4 attempt resolved under the lock: the window and its grant
/// generation, re-checked when the result is stored (§3.7 step 3).
struct GrantAttempt {
    window_id: Incarnation,
    lease: WindowLease,
    sequence: u64,
}

struct Window {
    id: Incarnation,
    lease: WindowLease,
    renewed_at_ms: u64,
    grant: Option<WindowGrant>,
    /// Bumped on every grant store, release and replace (§3.7).
    grant_sequence: u64,
}

impl Window {
    fn alive(&self, now: u64) -> bool {
        now < self.renewed_at_ms.saturating_add(TTL_MS)
    }
}

type Outcome = Result<ControlResponse, String>;

/// All W state of one service instance.
pub(super) struct WindowPlane {
    service_instance: Incarnation,
    clock: Clock,
    ids: IdSource,
    leases: LeaseSource,
    validate_scope: ScopeValidator,
    nonces: NonceSource,
    /// `None` without a catalog gate: the nonce is then never live and every
    /// read under the grant is refused at admission.
    registrar: Option<SelectionRegistrar>,
    /// Windows owned by this service instance.
    windows: Vec<Window>,
    last_report: std::collections::BTreeMap<airk_core::service::WindowConnectionClass, u64>,
}

impl WindowPlane {
    pub(super) fn new(
        service_instance: Incarnation,
        clock: Clock,
        ids: IdSource,
        leases: LeaseSource,
        validate_scope: ScopeValidator,
    ) -> Self {
        let mut drawn = 0u64;
        Self {
            service_instance,
            clock,
            ids,
            leases,
            validate_scope,
            // Deterministic and never registered: the service replaces it
            // through `with_selection_authority`.
            nonces: Box::new(move || {
                drawn += 1;
                let mut bytes = [0x5e; 16];
                bytes[1..9].copy_from_slice(&drawn.to_be_bytes());
                Incarnation::from_bytes(bytes)
            }),
            registrar: None,
            windows: Vec::new(),
            last_report: Default::default(),
        }
    }

    /// The service's nonce source and, with a catalog gate, its live-set
    /// registration (§3.1, §3.4).
    pub(super) fn with_selection_authority(
        mut self,
        nonces: NonceSource,
        registrar: Option<SelectionRegistrar>,
    ) -> Self {
        self.nonces = nonces;
        self.registrar = registrar;
        self
    }

    /// The window-plane methods without their dropped nonces (the fixture
    /// replay and the tests use this).
    #[cfg(test)]
    pub(super) fn handle(&mut self, method: &ControlMethod) -> Option<ControlResponse> {
        self.dispatch(method).map(|(response, _dropped)| response)
    }

    /// A diagnostic never participates in lease validation or grant decisions.
    pub(super) fn dispatch_reporting(
        &mut self,
        method: &ControlMethod,
        record: impl FnOnce(airk_core::service::WindowConnectionClass),
    ) -> Option<(ControlResponse, Dropped)> {
        let outcome = self.dispatch(method)?;
        if let ControlMethod::WindowRenew {
            connection_class: Some(class),
            ..
        } = method
            && matches!(outcome.0, ControlResponse::WindowRenewed { .. })
        {
            let now = (self.clock)();
            if self
                .last_report
                .get(class)
                .is_none_or(|at| now.saturating_sub(*at) >= TTL_MS)
            {
                self.last_report.insert(*class, now);
                record(*class);
            }
        }
        Some(outcome)
    }

    /// Answers the ten window-plane methods; `None` for every other method.
    /// W4 here runs the check inline; the service routes W4 through
    /// [`grant_unlocked`] instead, so the check never runs under its lock.
    pub(super) fn dispatch(
        &mut self,
        method: &ControlMethod,
    ) -> Option<(ControlResponse, Dropped)> {
        use ControlMethod as M;
        if !matches!(
            method,
            M::WindowOpen { .. }
                | M::WindowRenew { .. }
                | M::WindowClose { .. }
                | M::WindowScopeGrant { .. }
                | M::WindowScopeRelease { .. }
        ) {
            return None;
        }
        let now = (self.clock)();
        let mut dropped = self.sweep(now);
        let outcome = match method {
            M::WindowOpen {
                label,
                owner_pid: _,
            } => self.open(label, now),
            M::WindowRenew {
                window_id, lease, ..
            } => self.renew(window_id, lease, now),
            M::WindowClose { window_id, lease } => self.close(window_id, lease, now, &mut dropped),
            M::WindowScopeGrant {
                window_id,
                lease,
                selection,
            } => self.grant(window_id, lease, selection, now, &mut dropped),
            M::WindowScopeRelease { window_id, lease } => {
                self.release(window_id, lease, now, &mut dropped)
            }
            _ => return None,
        };
        Some((outcome.unwrap_or_else(grant_failure), dropped))
    }

    /// Inspect the live grant after a test transition.
    #[cfg(test)]
    pub(super) fn scope(
        &self,
        window_id: &Incarnation,
        lease: &WindowLease,
    ) -> Result<WindowGrant, String> {
        let index = locate(&self.windows, window_id, lease, (self.clock)())?;
        self.windows[index]
            .grant
            .clone()
            .ok_or_else(|| WINDOW_SCOPE_NOT_GRANTED.into())
    }

    /// Expired windows release their grant nonces for revocation.
    fn sweep(&mut self, now: u64) -> Dropped {
        let mut dropped = Dropped::default();
        self.windows.retain_mut(|window| {
            let alive = window.alive(now);
            if !alive {
                dropped.push(window.grant.take());
            }
            alive
        });
        dropped
    }

    /// Service end: every grant's nonce, revoked before the workers drain
    /// (§3.3).
    pub(super) fn end(&mut self) -> Dropped {
        let mut dropped = Dropped::default();
        for window in &mut self.windows {
            window.grant_sequence = window.grant_sequence.wrapping_add(1);
            dropped.push(window.grant.take());
        }
        dropped
    }

    fn open(&mut self, label: &str, now: u64) -> Outcome {
        if label.len() > LABEL_BYTES {
            return Err(WINDOW_LABEL_INVALID.into());
        }
        if self.windows.len() >= MAX_WINDOWS {
            return Err(WINDOW_CAPACITY.into());
        }
        let id = (self.ids)();
        let lease = (self.leases)();
        self.windows.push(Window {
            id,
            lease: lease.clone(),
            renewed_at_ms: now,
            grant: None,
            grant_sequence: 0,
        });
        Ok(ControlResponse::WindowOpened {
            window_id: id,
            lease,
            ttl_ms: TTL_MS,
            service_instance: self.service_instance,
        })
    }

    fn renew(&mut self, id: &Incarnation, lease: &WindowLease, now: u64) -> Outcome {
        let index = locate(&self.windows, id, lease, now)?;
        self.windows[index].renewed_at_ms = now;
        Ok(ControlResponse::WindowRenewed { ttl_ms: TTL_MS })
    }

    fn close(
        &mut self,
        id: &Incarnation,
        lease: &WindowLease,
        now: u64,
        dropped: &mut Dropped,
    ) -> Outcome {
        let index = locate(&self.windows, id, lease, now)?;
        dropped.push(self.windows.remove(index).grant);
        Ok(ControlResponse::WindowClosed {})
    }

    /// The inline W4 (fixture replay and tests): the steps of
    /// [`grant_unlocked`] with nothing released between them.
    fn grant(
        &mut self,
        id: &Incarnation,
        lease: &WindowLease,
        selection: &WindowScopeSelection,
        now: u64,
        dropped: &mut Dropped,
    ) -> Outcome {
        let attempt = self.grant_attempt(id, lease, selection, now)?;
        let checked = (self.validate_scope)(selection);
        self.store_grant(&attempt, checked, now, dropped)
    }

    fn grant_attempt(
        &self,
        id: &Incarnation,
        lease: &WindowLease,
        selection: &WindowScopeSelection,
        now: u64,
    ) -> Result<GrantAttempt, String> {
        let index = locate(&self.windows, id, lease, now)?;
        if self.windows[index].grant.as_ref().is_some_and(|grant| {
            grant.selection_ref.catalog_revision > selection.expected_catalog_revision
        }) {
            return Err(SCOPE_UNAVAILABLE.into());
        }
        Ok(GrantAttempt {
            window_id: *id,
            lease: lease.clone(),
            sequence: self.windows[index].grant_sequence,
        })
    }

    /// §3.7 step 3: the window must still be alive under the same lease
    /// (`window_unknown`) with no grant stored or released since the attempt
    /// began (`scoped_read_unavailable`: the last writer under the lock
    /// won). Then a fresh nonce is drawn and registered live (gate, nested),
    /// the replaced nonce collected and the grant stored. A successful grant
    /// renews the window, so the grant's `expires_at_ms` is the window's
    /// expiry. A failed grant leaves the previous one.
    fn store_grant(
        &mut self,
        attempt: &GrantAttempt,
        checked: CheckResult,
        now: u64,
        dropped: &mut Dropped,
    ) -> Outcome {
        let index = locate(&self.windows, &attempt.window_id, &attempt.lease, now)?;
        if self.windows[index].grant_sequence != attempt.sequence {
            return Err(SCOPE_UNAVAILABLE.into());
        }
        let (scope_identity, catalog_revision) = checked?;
        let selection_ref = SelectionScopeRef {
            owner: SelectionOwnerKind::Window,
            grant_nonce: (self.nonces)(),
            service_instance: self.service_instance,
            scope_identity,
            catalog_revision,
        };
        if let Some(register) = &self.registrar {
            register(&selection_ref).map_err(|()| SCOPE_UNAVAILABLE.to_owned())?;
        }
        let window = &mut self.windows[index];
        window.grant_sequence = window.grant_sequence.wrapping_add(1);
        window.renewed_at_ms = now;
        dropped.push(window.grant.replace(WindowGrant { selection_ref }));
        Ok(ControlResponse::WindowScopeGranted {
            scope_identity,
            catalog_revision,
            expires_at_ms: now.saturating_add(TTL_MS),
        })
    }

    fn release(
        &mut self,
        id: &Incarnation,
        lease: &WindowLease,
        now: u64,
        dropped: &mut Dropped,
    ) -> Outcome {
        let index = locate(&self.windows, id, lease, now)?;
        let window = &mut self.windows[index];
        window.grant_sequence = window.grant_sequence.wrapping_add(1);
        dropped.push(window.grant.take());
        Ok(ControlResponse::WindowScopeReleased {})
    }
}

/// W4 with the catalog check outside the windows lock (§3.7): resolve under
/// the lock, unlock, `check`, lock again and store only if the window and
/// its grant generation are unchanged. Returns the reply and every nonce the
/// sweeps and the replacement dropped, for revocation after this returns.
pub(super) async fn grant_unlocked<F, Fut>(
    plane: &Mutex<WindowPlane>,
    id: &Incarnation,
    lease: &WindowLease,
    selection: &WindowScopeSelection,
    check: F,
) -> (ControlResponse, Dropped)
where
    F: FnOnce(WindowScopeSelection) -> Fut,
    Fut: Future<Output = CheckResult>,
{
    let mut dropped = Dropped::default();
    let attempt = match plane.lock() {
        Ok(mut windows) => {
            let now = (windows.clock)();
            dropped.absorb(windows.sweep(now));
            windows.grant_attempt(id, lease, selection, now)
        }
        Err(_) => Err(WINDOW_PLANE_UNAVAILABLE.to_owned()),
    };
    let outcome = match attempt {
        Ok(attempt) => {
            let checked = check(selection.clone()).await;
            match plane.lock() {
                Ok(mut windows) => {
                    let now = (windows.clock)();
                    dropped.absorb(windows.sweep(now));
                    windows.store_grant(&attempt, checked, now, &mut dropped)
                }
                Err(_) => Err(WINDOW_PLANE_UNAVAILABLE.to_owned()),
            }
        }
        Err(code) => Err(code),
    };
    (outcome.unwrap_or_else(grant_failure), dropped)
}

fn grant_failure(code: String) -> ControlResponse {
    use airk_core::catalog_management::CATALOG_SAVE_READ_CODE;
    match code.as_str() {
        CATALOG_SAVE_READ_CODE => ControlResponse::folder_save_busy(),
        "registry_busy" => ControlResponse::registry_busy(),
        _ => ControlResponse::Failure { code },
    }
}

/// The live window `id` owned by `lease`. Unknown, closed or expired →
/// `window_unknown`; another lease → `window_lease_invalid`.
fn locate(
    windows: &[Window],
    id: &Incarnation,
    lease: &WindowLease,
    now: u64,
) -> Result<usize, String> {
    let index = windows
        .iter()
        .position(|window| window.id == *id && window.alive(now))
        .ok_or(WINDOW_UNKNOWN)?;
    if leases_equal(&windows[index].lease, lease) {
        Ok(index)
    } else {
        Err(WINDOW_LEASE_INVALID.into())
    }
}

/// Compares without an early exit on the first differing byte.
fn leases_equal(left: &WindowLease, right: &WindowLease) -> bool {
    let (left, right) = (left.as_str().as_bytes(), right.as_str().as_bytes());
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use airk_core::service::ControlRequest;
    use serde_json::{Value, json};
    use std::sync::{
        Arc,
        atomic::{AtomicU8, AtomicU64, Ordering},
    };

    const FIXTURE: &str = include_str!("../../../../fixtures/split/i1/window_plane.json");
    const INSTANCE_1: &str = "e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1";
    const INSTANCE_2: &str = "e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2e2";

    fn synthetic(tag: u8, number: u64) -> [u8; 16] {
        let mut bytes = [tag; 16];
        bytes[1..9].copy_from_slice(&number.to_be_bytes());
        bytes
    }

    /// Sources seeded with the fixture's identifiers: windows `a0`, `b0`
    /// (instance e1) or `a2` (e2), leases `1a`, `1b` or `2a`, grants `5c` then `5d`.
    fn fixture_plane(instance: &str, clock: &Arc<AtomicU64>) -> WindowPlane {
        let (windows, leases): (Vec<u8>, Vec<u8>) = if instance == INSTANCE_2 {
            (vec![0xa2], vec![0x2a])
        } else {
            (vec![0xa0, 0xb0], vec![0x1a, 0x1b])
        };
        let mut window_count = 0u64;
        let ids: IdSource = Box::new(move || {
            window_count += 1;
            windows
                .get(window_count as usize - 1)
                .map(|byte| Incarnation::from_bytes([*byte; 16]))
                .unwrap_or_else(|| Incarnation::from_bytes(synthetic(0x70, window_count)))
        });
        let mut lease_count = 0u64;
        let lease_source: LeaseSource = Box::new(move || {
            lease_count += 1;
            match leases.get(lease_count as usize - 1) {
                Some(byte) => WindowLease::from_bytes([*byte; 32]),
                None => {
                    let mut bytes = [0x60; 32];
                    bytes[..16].copy_from_slice(&synthetic(0x60, lease_count));
                    WindowLease::from_bytes(bytes)
                }
            }
        });
        let grants = AtomicU8::new(0x5c);
        let validate: ScopeValidator = Box::new(move |selection| {
            let indexes = serde_json::to_string(&selection.index_ids).unwrap();
            if selection.expected_catalog_revision.get() != 12 || indexes.contains("0f0f") {
                return Err("scoped_read_unavailable".into());
            }
            let byte = grants.fetch_add(1, Ordering::SeqCst);
            Ok((
                Sha256Digest::from_bytes([byte; 32]),
                selection.expected_catalog_revision,
            ))
        });
        let time = Arc::clone(clock);
        WindowPlane::new(
            instance.parse().unwrap(),
            Box::new(move || time.load(Ordering::SeqCst)),
            ids,
            lease_source,
            validate,
        )
    }

    fn call(plane: &mut WindowPlane, method: ControlMethod) -> Value {
        serde_json::to_value(plane.handle(&method).expect("a window-plane method")).unwrap()
    }

    fn open(plane: &mut WindowPlane, label: &str) -> (Incarnation, WindowLease) {
        let reply = call(
            plane,
            ControlMethod::WindowOpen {
                label: label.into(),
                owner_pid: 1,
            },
        );
        assert_eq!(reply["status"], "window_opened", "{reply}");
        (
            serde_json::from_value(reply["window_id"].clone()).unwrap(),
            serde_json::from_value(reply["lease"].clone()).unwrap(),
        )
    }

    fn renew(plane: &mut WindowPlane, window: (Incarnation, WindowLease)) -> Value {
        call(
            plane,
            ControlMethod::WindowRenew {
                connection_class: None,
                window_id: window.0,
                lease: window.1,
            },
        )
    }

    fn failure(code: &str) -> Value {
        json!({"status": "failure", "code": code})
    }

    fn new_plane() -> (Arc<AtomicU64>, WindowPlane) {
        let clock = Arc::new(AtomicU64::new(0));
        let plane = fixture_plane(INSTANCE_1, &clock);
        (clock, plane)
    }

    #[test]
    fn connection_reporting_requires_a_valid_live_lease_and_is_rate_limited() {
        use airk_core::service::WindowConnectionClass as Class;
        let (clock, mut plane) = new_plane();
        let (id, lease) = open(&mut plane, "test");
        let mut recorded = Vec::new();
        let mut renew = |id, lease, connection_class| {
            plane
                .dispatch_reporting(
                    &ControlMethod::WindowRenew {
                        window_id: id,
                        lease,
                        connection_class,
                    },
                    |class| recorded.push(class),
                )
                .unwrap()
                .0
        };
        assert!(matches!(
            renew(
                id,
                WindowLease::from_bytes([0; 32]),
                Some(Class::OwnerReplyTimeout)
            ),
            ControlResponse::Failure { .. }
        ));
        assert!(matches!(
            renew(
                Incarnation::from_bytes([0; 16]),
                lease.clone(),
                Some(Class::OwnerReplyTimeout)
            ),
            ControlResponse::Failure { .. }
        ));
        assert!(matches!(
            renew(id, lease.clone(), None),
            ControlResponse::WindowRenewed { .. }
        ));
        for class in [
            Class::OwnerReplyTimeout,
            Class::OwnerReplyTimeout,
            Class::OwnerChannelDisconnected,
            Class::ServiceChannelDisconnected,
        ] {
            assert!(matches!(
                renew(id, lease.clone(), Some(class)),
                ControlResponse::WindowRenewed { .. }
            ));
        }
        clock.store(TTL_MS + 1, Ordering::SeqCst);
        assert!(matches!(
            renew(id, lease, Some(Class::OwnerReplyTimeout)),
            ControlResponse::Failure { .. }
        ));
        assert_eq!(
            recorded,
            [
                Class::OwnerReplyTimeout,
                Class::OwnerChannelDisconnected,
                Class::ServiceChannelDisconnected
            ]
        );
    }

    #[test]
    fn limits_match_the_fixture() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        let limits = &fixture["limits"];
        let expected = [
            ("windows", MAX_WINDOWS as u64),
            ("label_bytes", LABEL_BYTES as u64),
            ("ttl_ms", TTL_MS),
        ];
        for (name, value) in expected {
            assert_eq!(limits[name].as_u64(), Some(value), "{name}");
        }
    }

    /// Replays each window-plane pipe call using its fixture clock, including
    /// expiry, bulk opens, session renewals and restarts.
    #[test]
    fn window_plane_replays_every_fixture_case() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
        let mut total = 0;
        for case in fixture["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let clock = Arc::new(AtomicU64::new(0));
            let mut plane = fixture_plane(INSTANCE_1, &clock);
            let mut renewals: Option<(u64, u64)> = None;
            let mut last_opened: Option<(Incarnation, WindowLease)> = None;
            let mut pending: Option<Value> = None;
            let mut asserted = 0;
            for step in case["transcript"].as_array().unwrap() {
                let at = step["at_ms"].as_u64().unwrap();
                if let (Some((every, next)), Some(window)) =
                    (renewals.as_mut(), last_opened.as_ref())
                {
                    while *next <= at {
                        clock.store(*next, Ordering::SeqCst);
                        let reply = renew(&mut plane, window.clone());
                        assert_eq!(
                            reply["status"], "window_renewed",
                            "{name} renewal at {next}"
                        );
                        *next += *every;
                    }
                }
                clock.store(at, Ordering::SeqCst);
                if let Some(what) = step["harness"].as_str() {
                    match what {
                        "windows_opened" => {
                            while plane.windows.len() < step["count"].as_u64().unwrap() as usize {
                                open(&mut plane, "harness");
                            }
                        }
                        "session_renews" => {
                            let every = step["every_ms"].as_u64().unwrap();
                            renewals = Some((every, at + every));
                        }
                        "service_restarts" => {
                            let instance = step["service_instance"].as_str().unwrap();
                            plane = fixture_plane(instance, &clock);
                            last_opened = None;
                        }
                        _ => {}
                    }
                    continue;
                }
                let channel = step["channel"].as_str().unwrap();
                if channel != "pipe" {
                    continue;
                }
                if let Some(send) = step.get("send") {
                    pending = None;
                    if send.to_string().contains("\"elided\"") {
                        continue;
                    }
                    let method = serde_json::from_value::<ControlRequest>(send.clone())
                        .unwrap()
                        .method;
                    pending = plane
                        .handle(&method)
                        .map(|reply| serde_json::to_value(reply).unwrap());
                    if let Some(reply) = pending
                        .as_ref()
                        .filter(|reply| reply["status"] == "window_opened")
                    {
                        last_opened = Some((
                            serde_json::from_value(reply["window_id"].clone()).unwrap(),
                            serde_json::from_value(reply["lease"].clone()).unwrap(),
                        ));
                    }
                } else if let (Some(reply), Some(actual)) = (step.get("reply"), pending.take()) {
                    assert_eq!(&actual, reply, "{name} at {at}");
                    asserted += 1;
                }
            }
            assert!(asserted > 0, "{name}: no reply asserted");
            total += asserted;
        }
        assert_eq!(total, 37);
    }

    #[test]
    fn non_window_methods_are_not_handled() {
        let (_, mut plane) = new_plane();
        assert!(plane.handle(&ControlMethod::RequestEpoch).is_none());
    }

    #[test]
    fn label_bound_counts_bytes_not_characters() {
        let (_, mut plane) = new_plane();
        open(&mut plane, &"é".repeat(64));
        let reply = call(
            &mut plane,
            ControlMethod::WindowOpen {
                label: format!("{}x", "é".repeat(64)),
                owner_pid: 1,
            },
        );
        assert_eq!(reply, failure(WINDOW_LABEL_INVALID));
        open(&mut plane, "");
    }

    #[test]
    fn closed_and_expired_windows_free_capacity() {
        let (clock, mut plane) = new_plane();
        let first = open(&mut plane, "first");
        clock.store(5, Ordering::SeqCst);
        let mut windows = vec![first.clone()];
        while plane.windows.len() < MAX_WINDOWS {
            windows.push(open(&mut plane, "later"));
        }
        let refused = call(
            &mut plane,
            ControlMethod::WindowOpen {
                label: "x".into(),
                owner_pid: 1,
            },
        );
        assert_eq!(refused, failure(WINDOW_CAPACITY));
        let last = windows.pop().unwrap();
        let closed = call(
            &mut plane,
            ControlMethod::WindowClose {
                window_id: last.0,
                lease: last.1.clone(),
            },
        );
        assert_eq!(closed, json!({"status": "window_closed"}));
        open(&mut plane, "reopened");
        clock.store(TTL_MS, Ordering::SeqCst);
        // The window opened at 0 expired; the others opened at 5 are live.
        assert_eq!(renew(&mut plane, first), failure(WINDOW_UNKNOWN));
        open(&mut plane, "after expiry");
        assert_eq!(renew(&mut plane, last), failure(WINDOW_UNKNOWN));
    }

    fn selection(index: &str) -> WindowScopeSelection {
        serde_json::from_value(json!({
            "namespace": "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a",
            "expected_catalog_revision": 12,
            "index_ids": [index],
            "project_ids": ["prj_02020202020202020202020202020202"],
        }))
        .unwrap()
    }

    fn grant(plane: &mut WindowPlane, window: &(Incarnation, WindowLease), index: &str) -> Value {
        call(
            plane,
            ControlMethod::WindowScopeGrant {
                window_id: window.0,
                lease: window.1.clone(),
                selection: selection(index),
            },
        )
    }

    #[test]
    fn scope_requires_lease_grant_and_live_window() {
        let (clock, mut plane) = new_plane();
        let window = open(&mut plane, "a");
        let other = open(&mut plane, "b");
        assert_eq!(
            plane.scope(&window.0, &window.1).unwrap_err(),
            WINDOW_SCOPE_NOT_GRANTED
        );
        let granted = grant(&mut plane, &window, "idx_01010101010101010101010101010101");
        assert_eq!(granted["status"], "window_scope_granted");
        let scope = plane.scope(&window.0, &window.1).unwrap();
        assert_eq!(
            scope.selection_ref.scope_identity,
            Sha256Digest::from_bytes([0x5c; 32])
        );
        assert_eq!(
            plane.scope(&window.0, &other.1).unwrap_err(),
            WINDOW_LEASE_INVALID
        );
        // A failed grant leaves the previous grant in place.
        let failed = grant(&mut plane, &window, "idx_0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f");
        assert_eq!(failed, failure("scoped_read_unavailable"));
        assert_eq!(
            plane
                .scope(&window.0, &window.1)
                .unwrap()
                .selection_ref
                .scope_identity,
            scope.selection_ref.scope_identity
        );
        clock.store(TTL_MS, Ordering::SeqCst);
        assert_eq!(
            plane.scope(&window.0, &window.1).unwrap_err(),
            WINDOW_UNKNOWN
        );
    }

    #[test]
    fn lease_never_appears_in_failures_or_debug() {
        let (_, mut plane) = new_plane();
        let window = open(&mut plane, "a");
        let other = open(&mut plane, "b");
        let refused = renew(&mut plane, (window.0, other.1.clone()));
        assert!(!refused.to_string().contains(other.1.as_str()));
        assert!(!refused.to_string().contains(window.1.as_str()));
        let granted = grant(&mut plane, &window, "idx_01010101010101010101010101010101");
        assert_eq!(granted["status"], "window_scope_granted");
        let debug = format!("{:?}", plane.scope(&window.0, &window.1).unwrap());
        assert!(!debug.contains(window.1.as_str()));
        assert!(leases_equal(&window.1, &window.1.clone()));
        assert!(!leases_equal(&window.1, &other.1));
    }

    // Selection authority step S1b (spec §3.2, §3.3, §3.7, N3, N4).

    const INDEX: &str = "idx_01010101010101010101010101010101";

    /// A plane whose registrar records every registered nonce and refuses
    /// while `refuse` is set.
    fn registering_plane(
        clock: &Arc<AtomicU64>,
    ) -> (Arc<Mutex<Vec<Incarnation>>>, Arc<AtomicU8>, WindowPlane) {
        let registered = Arc::new(Mutex::new(Vec::new()));
        let refuse = Arc::new(AtomicU8::new(0));
        let (log, gate) = (Arc::clone(&registered), Arc::clone(&refuse));
        let mut drawn = 0u8;
        let plane = fixture_plane(INSTANCE_1, clock).with_selection_authority(
            Box::new(move || {
                drawn += 1;
                Incarnation::from_bytes([0x90 + drawn; 16])
            }),
            Some(Box::new(move |selection: &SelectionScopeRef| {
                if gate.load(Ordering::SeqCst) != 0 {
                    return Err(());
                }
                log.lock().unwrap().push(selection.grant_nonce);
                Ok(())
            })),
        );
        (registered, refuse, plane)
    }

    fn nonce(plane: &WindowPlane, window: &(Incarnation, WindowLease)) -> Incarnation {
        plane
            .scope(&window.0, &window.1)
            .unwrap()
            .selection_ref
            .grant_nonce
    }

    fn dispatched(plane: &mut WindowPlane, method: ControlMethod) -> (Value, Vec<Incarnation>) {
        let (reply, dropped) = plane.dispatch(&method).expect("a window-plane method");
        (serde_json::to_value(reply).unwrap(), dropped.into_nonces())
    }

    #[test]
    fn a_stored_grant_registers_a_fresh_nonce_and_a_refused_registration_keeps_the_old_one() {
        let clock = Arc::new(AtomicU64::new(0));
        let (registered, refuse, mut plane) = registering_plane(&clock);
        let window = open(&mut plane, "a");
        assert_eq!(
            grant(&mut plane, &window, INDEX)["status"],
            "window_scope_granted"
        );
        let first = nonce(&plane, &window);
        assert_eq!(first, Incarnation::from_bytes([0x91; 16]));
        let scope = plane.scope(&window.0, &window.1).unwrap();
        assert_eq!(
            scope.selection_ref,
            SelectionScopeRef {
                owner: SelectionOwnerKind::Window,
                grant_nonce: first,
                service_instance: INSTANCE_1.parse().unwrap(),
                scope_identity: Sha256Digest::from_bytes([0x5c; 32]),
                catalog_revision: CatalogRevision::try_from(12u64).unwrap(),
            }
        );
        refuse.store(1, Ordering::SeqCst);
        assert_eq!(
            grant(&mut plane, &window, INDEX),
            failure("scoped_read_unavailable")
        );
        assert_eq!(nonce(&plane, &window), first, "the previous grant stays");
        assert_eq!(*registered.lock().unwrap(), vec![first]);
    }

    #[test]
    fn every_path_that_drops_a_grant_returns_its_nonce() {
        let clock = Arc::new(AtomicU64::new(0));
        let (_, _, mut plane) = registering_plane(&clock);
        let window = open(&mut plane, "a");
        let selection = selection(INDEX);
        let grant_method = |window: &(Incarnation, WindowLease)| ControlMethod::WindowScopeGrant {
            window_id: window.0,
            lease: window.1.clone(),
            selection: selection.clone(),
        };
        // A new grant replaces the old one: the old nonce is dropped.
        let (_, none) = dispatched(&mut plane, grant_method(&window));
        assert!(none.is_empty());
        let first = nonce(&plane, &window);
        let (reply, replaced) = dispatched(&mut plane, grant_method(&window));
        assert_eq!(reply["status"], "window_scope_granted");
        assert_eq!(replaced, vec![first]);
        // W4b release.
        let second = nonce(&plane, &window);
        let release = ControlMethod::WindowScopeRelease {
            window_id: window.0,
            lease: window.1.clone(),
        };
        assert_eq!(dispatched(&mut plane, release.clone()).1, vec![second]);
        assert!(dispatched(&mut plane, release).1.is_empty(), "idempotent");
        // W3 close.
        dispatched(&mut plane, grant_method(&window));
        let third = nonce(&plane, &window);
        let close = ControlMethod::WindowClose {
            window_id: window.0,
            lease: window.1.clone(),
        };
        assert_eq!(dispatched(&mut plane, close).1, vec![third]);
        // Expiry, swept by any window-plane method.
        let expiring = open(&mut plane, "b");
        dispatched(&mut plane, grant_method(&expiring));
        let fourth = nonce(&plane, &expiring);
        clock.store(TTL_MS, Ordering::SeqCst);
        let (_, swept) = dispatched(&mut plane, grant_method(&expiring));
        assert_eq!(swept, vec![fourth]);
        // Service end.
        let last = open(&mut plane, "c");
        dispatched(&mut plane, grant_method(&last));
        let fifth = nonce(&plane, &last);
        assert_eq!(plane.end().into_nonces(), vec![fifth]);
        assert!(plane.end().into_nonces().is_empty());
    }

    fn checked(
        identity: u8,
    ) -> impl FnOnce(WindowScopeSelection) -> std::future::Ready<CheckResult> {
        move |selection| {
            std::future::ready(Ok((
                Sha256Digest::from_bytes([identity; 32]),
                selection.expected_catalog_revision,
            )))
        }
    }

    #[tokio::test]
    async fn the_w4_check_runs_with_the_windows_lock_released() {
        let clock = Arc::new(AtomicU64::new(0));
        let (_, _, mut plane) = registering_plane(&clock);
        let window = open(&mut plane, "a");
        let plane = Arc::new(Mutex::new(plane));
        let (reply, dropped) = grant_unlocked(
            &plane,
            &window.0,
            &window.1,
            &selection(INDEX),
            |selection| {
                assert!(plane.try_lock().is_ok(), "the check runs unlocked");
                checked(0x77)(selection)
            },
        )
        .await;
        assert!(dropped.into_nonces().is_empty());
        assert_eq!(
            serde_json::to_value(reply).unwrap(),
            json!({"status": "window_scope_granted", "scope_identity": "77".repeat(32),
                "catalog_revision": 12, "expires_at_ms": TTL_MS})
        );
    }

    #[tokio::test]
    async fn first_renewal_after_an_idle_gap_distinguishes_kept_and_abandoned_windows() {
        let clock = Arc::new(AtomicU64::new(0));
        let (_, _, mut plane) = registering_plane(&clock);
        let abandoned = open(&mut plane, "pair without a lease owner");
        let owned = open(&mut plane, "fixed selection during retirement");
        grant(&mut plane, &owned, INDEX);
        let generation = plane
            .windows
            .iter()
            .find(|w| w.id == owned.0)
            .unwrap()
            .grant_sequence;
        for now in [10_000, 20_000, 30_000, 40_000] {
            clock.store(now, Ordering::SeqCst);
            assert_eq!(renew(&mut plane, owned.clone())["status"], "window_renewed");
        }
        assert_eq!(renew(&mut plane, abandoned), failure(WINDOW_UNKNOWN));
        assert_eq!(
            plane
                .windows
                .iter()
                .find(|w| w.id == owned.0)
                .unwrap()
                .grant_sequence,
            generation
        );
    }

    #[test]
    fn the_grant_nonce_never_reaches_a_reply_failure_or_debug() {
        let clock = Arc::new(AtomicU64::new(0));
        let (_, refuse, mut plane) = registering_plane(&clock);
        let window = open(&mut plane, "a");
        let granted = grant(&mut plane, &window, INDEX);
        let held = nonce(&plane, &window).to_string();
        refuse.store(1, Ordering::SeqCst);
        let refused = grant(&mut plane, &window, INDEX);
        let debug = format!(
            "{:?} {:?}",
            plane.scope(&window.0, &window.1).unwrap(),
            plane.end()
        );
        for text in [granted.to_string(), refused.to_string(), debug] {
            assert!(!text.contains(&held), "{text}");
            assert!(!text.contains(window.1.as_str()), "{text}");
        }
    }
}

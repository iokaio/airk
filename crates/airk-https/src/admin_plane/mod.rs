// SPDX-License-Identifier: Apache-2.0
//! Same-account loopback Admin HTTP and private native Admin dispatch.
mod access;
mod assets;
mod confirm;
mod events;
mod evidence;
mod local;
mod mutations;
mod native;
mod operations;
mod peer;
mod secrets;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use access::TEST_SECRET;
/// The embedded admin bundle's I4 digests `(inventory, bundle)` (split Phase 7).
pub use assets::digests as embedded_asset_digests;
pub use evidence::{BrowserEvidence, BrowserEvidenceRead};
pub(crate) use evidence::{ReplyDelivery, SessionHolds};
pub use local::BrowserCatalog;
pub use native::{NativeDelivery, NativeDispatch, NativeDispatchCheck, NativeServiceLive};
pub(crate) use peer::ConnectionPeer;

use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::CatalogRevision,
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    service::{ControlMethod, ControlResponse, ToolSelection, WindowScopeSelection},
};
use airk_endpoint::admin_contract::{
    self as contract, AdminCode, Effect, ErrorBody, ErrorClass, FailureEnvelope, KeyMode,
    MAX_REQUEST_BODY_BYTES, PeerProof, RequestKeyRule, RequestProgress, ResponseKind, ReviewedCall,
    Route, SuccessEnvelope,
};
use airk_mcp::remote::http::HttpResponse;
use bytes::Bytes;
use http::{HeaderMap, Request, Response};
use http_body::{Body, Frame, SizeHint};
use http_body_util::BodyExt;
use operations::Served;
use serde_json::Value;
use std::{
    convert::Infallible,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};

/// The injected service clock (Unix milliseconds).
pub(crate) type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;
/// 256 random bits per call; `None` when the OS source failed.
pub(crate) type Random = Arc<dyn Fn() -> Option<[u8; 32]> + Send + Sync>;
/// Sends one control method to this service instance's canonical handlers
/// (the service supplies its own control endpoint).
pub type Dispatch = Arc<
    dyn Fn(ControlMethod) -> Pin<Box<dyn Future<Output = anyhow::Result<ControlResponse>> + Send>>
        + Send
        + Sync,
>;

/// The A2 catalog check (the one W4 uses; `service_runtime::scope_grant`):
/// the selection's scope identity and catalog revision, or the refusal code.
pub type ScopeCheck = Arc<
    dyn Fn(
            WindowScopeSelection,
            Option<airk_mcp::read_attempt::ReadAttemptContext>,
        )
            -> Pin<Box<dyn Future<Output = Result<(Sha256Digest, CatalogRevision), String>> + Send>>
        + Send
        + Sync,
>;

/// The scoped-read admission gate's side of an A2 grant's in-memory read
/// authority (selection authority §3.1, §3.3), injected by
/// `service_runtime`. `register` makes a new grant's nonce live; it is
/// called nested inside the plane's lock (owner, then gate; §3.7) and
/// answers whether the gate accepted it. `revoke` revokes dropped nonces and
/// is called only after the plane's lock is released.
#[derive(Clone)]
pub struct SelectionAuthority {
    pub register: Arc<dyn Fn(&SelectionScopeRef) -> bool + Send + Sync>,
    pub revoke: Arc<dyn Fn(Vec<Incarnation>) + Send + Sync>,
}

/// One A2 read (selection authority S2): the session's checked grant and
/// the browser's tools call. The nonce inside `selection_ref` reaches only
/// the in-process admission; the answer never carries it (N3).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectedReadCaller {
    Browser,
    BrowserIndexStatus,
    NativeOwner,
}

pub struct SelectedRead {
    pub caller: SelectedReadCaller,
    /// Native carrier and an earlier same-process Admin parent, never output.
    pub read_attempt: Option<airk_core::read_attempt::ReadAttemptBudget>,
    pub parent_context: Option<airk_mcp::read_attempt::ReadAttemptContext>,
    pub selection: WindowScopeSelection,
    pub scope_identity: Sha256Digest,
    pub selection_ref: SelectionScopeRef,
    pub tool: String,
    pub arguments: serde_json::Map<String, Value>,
    pub mode: airk_core::service::ToolResponseMode,
    pub client: airk_core::usage::ClientFamily,
}

/// The canonical diagnostic read retains its original selection on the writer's context.
pub type ScopedLogReader = Arc<
    dyn Fn(
            airk_core::service_logs::ScopedLogRequest,
            WindowScopeSelection,
            SelectionScopeRef,
            airk_mcp::read_attempt::ReadAttemptContext,
        ) -> Pin<Box<dyn Future<Output = ControlResponse> + Send>>
        + Send
        + Sync,
>;

pub type SelectionReader = Arc<
    dyn Fn(SelectedRead) -> Pin<Box<dyn Future<Output = ControlResponse> + Send>> + Send + Sync,
>;

/// Bodies are read under this deadline (the listener's header deadline).
const BODY_SECONDS: u64 = 15;
/// Response frames stay well under the listener's 1 MiB frame bound.
const CHUNK_BYTES: usize = 256 * 1024;
/// At most 32 slots × 16 sessions × 64 KiB = 32 MiB of cached reply bodies.
const MAX_PREPARED_REPLY_BYTES: usize = 64 * 1024;

struct Secrets {
    sessions: secrets::Sessions,
    active_requests: usize,
    active_streams: usize,
    event_wait: Option<events::Wait>,
}

struct AdminRequestPermit(Arc<Mutex<Secrets>>);
impl Drop for AdminRequestPermit {
    fn drop(&mut self) {
        let mut secrets = self.0.lock().unwrap_or_else(|error| error.into_inner());
        secrets.active_requests = secrets.active_requests.saturating_sub(1);
    }
}

/// The admin plane of one service instance. Request custody lives in memory.
#[derive(Clone)]
pub struct AdminPlane {
    dispatch: Dispatch,
    instance: Incarnation,
    clock: Clock,
    random: Random,
    secrets: Arc<Mutex<Secrets>>,
    native: Arc<Mutex<native::Requests>>,
    native_admission: Option<Arc<dyn Fn() -> Result<(), AdminCode> + Send + Sync>>,
    /// Without it `search.select_scope` answers `not_yet_served`.
    scope_check: Option<ScopeCheck>,
    /// Without it an A2 grant holds no read authority.
    selection: Option<SelectionAuthority>,
    /// Without it a search under an A2 grant answers `not_yet_served`.
    selection_reader: Option<SelectionReader>,
    scoped_log_reader: Option<ScopedLogReader>,
    browser_access: access::BrowserAccess,
    browser_catalog: Option<BrowserCatalog>,
    browser_evidence: Option<BrowserEvidence>,
    delivery_guard_factory: Option<airk_mcp::read_attempt::ReadDeliveryGuardFactory>,
    read_parent: Option<airk_mcp::read_attempt::ReadAttemptContext>,
}

/// An unpublished slot reserved before dispatch. Read cancellation proves the
/// slot unused; cancellation after mutation dispatch does not prove no effects.
/// No lock is held while the native request runs.
struct ReviewReservation<'a> {
    plane: &'a AdminPlane,
    cookie: String,
    token: Incarnation,
    release_on_drop: bool,
}

impl ReviewReservation<'_> {
    fn dispatched(&mut self, mutation: bool) {
        self.release_on_drop = !mutation;
    }

    fn release(mut self) {
        self.release_on_drop = true;
    }

    fn finish(
        mut self,
        caller: Option<Value>,
        purpose: secrets::ReviewPurpose,
    ) -> Result<String, AdminCode> {
        let stored = {
            self.plane.secrets().sessions.finish_review(
                &self.cookie,
                self.token,
                caller,
                purpose,
                (self.plane.clock)(),
            )
        };
        stored.ok_or(AdminCode::AdminSessionInvalid)?;
        self.release_on_drop = false;
        Ok(self.token.to_string())
    }
}

impl Drop for ReviewReservation<'_> {
    fn drop(&mut self) {
        if self.release_on_drop {
            self.plane.secrets().sessions.release_review(
                &self.cookie,
                self.token,
                (self.plane.clock)(),
            );
        }
    }
}

struct GeneratedReview<'a> {
    key: mutations::Key,
    caller_generated: bool,
    reservation: ReviewReservation<'a>,
    recovery_receipt: Option<&'static str>,
}

/// The plane's lock. On release it revokes the selection nonces its holder
/// dropped (grant replacement, logout, expiry, eviction, service end), after
/// the lock itself is released (§3.3, §3.7, N4), so no path that drops a
/// grant can skip its revocation.
struct SecretsGuard<'a> {
    guard: Option<std::sync::MutexGuard<'a, Secrets>>,
    selection: Option<&'a SelectionAuthority>,
}

impl std::ops::Deref for SecretsGuard<'_> {
    type Target = Secrets;
    fn deref(&self) -> &Secrets {
        self.guard.as_ref().expect("held until drop")
    }
}

impl std::ops::DerefMut for SecretsGuard<'_> {
    fn deref_mut(&mut self) -> &mut Secrets {
        self.guard.as_mut().expect("held until drop")
    }
}

impl Drop for SecretsGuard<'_> {
    fn drop(&mut self) {
        let dropped = self
            .guard
            .as_mut()
            .map(|secrets| secrets.sessions.take_dropped())
            .unwrap_or_default();
        self.guard = None;
        if let (false, Some(selection)) = (dropped.is_empty(), self.selection) {
            (selection.revoke)(dropped);
        }
    }
}

fn system_clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or_default()
}

fn system_random() -> Random {
    let source = ring::rand::SystemRandom::new();
    Arc::new(move || {
        let mut bytes = [0u8; 32];
        ring::rand::SecureRandom::fill(&source, &mut bytes).ok()?;
        Some(bytes)
    })
}

impl AdminPlane {
    /// The plane of service `instance`, whose calls go to `dispatch`, with
    /// the system clock and the OS random source.
    pub fn new(dispatch: Dispatch, instance: Incarnation) -> Self {
        Self::with_sources(dispatch, instance, Arc::new(system_clock), system_random())
    }

    pub(crate) fn with_sources(
        dispatch: Dispatch,
        instance: Incarnation,
        clock: Clock,
        random: Random,
    ) -> Self {
        Self {
            dispatch,
            instance,
            clock,
            random,
            secrets: Arc::new(Mutex::new(Secrets {
                sessions: secrets::Sessions::new(instance),
                active_requests: 0,
                active_streams: 0,
                event_wait: None,
            })),
            native: Arc::new(Mutex::new(native::Requests::default())),
            native_admission: None,
            scope_check: None,
            selection: None,
            selection_reader: None,
            scoped_log_reader: None,
            browser_access: access::BrowserAccess::default(),
            browser_catalog: None,
            browser_evidence: None,
            delivery_guard_factory: None,
            read_parent: None,
        }
    }

    /// Internal service policy factory; no browser or native request can supply it.
    pub fn with_delivery_guard_factory(
        mut self,
        factory: airk_mcp::read_attempt::ReadDeliveryGuardFactory,
    ) -> Self {
        self.delivery_guard_factory = Some(factory);
        self
    }
    pub(crate) fn with_read_parent(
        &self,
        parent: airk_mcp::read_attempt::ReadAttemptContext,
    ) -> Self {
        Self {
            read_parent: Some(parent),
            ..self.clone()
        }
    }

    /// Serve searches under A2 grants (selection authority S2).
    pub fn with_scoped_log_reader(mut self, reader: ScopedLogReader) -> Self {
        self.scoped_log_reader = Some(reader);
        self
    }

    pub fn with_selection_reader(mut self, reader: SelectionReader) -> Self {
        self.selection_reader = Some(reader);
        self
    }

    /// Give each A2 grant an in-memory read authority whose nonce is live
    /// with the scoped-read admission gate while the grant is stored.
    pub fn with_selection_authority(mut self, selection: SelectionAuthority) -> Self {
        self.selection = Some(selection);
        self
    }

    /// Service end (§3.3): every session ends and every grant's nonce is
    /// revoked once the lock is released.
    pub fn end(&self) {
        self.secrets().sessions.end();
        self.native
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .end();
    }

    /// Serve A2 grants with the shared catalog check.
    pub fn with_scope_check(mut self, check: ScopeCheck) -> Self {
        self.scope_check = Some(check);
        self
    }

    fn secrets(&self) -> SecretsGuard<'_> {
        SecretsGuard {
            guard: Some(
                self.secrets
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()),
            ),
            selection: self.selection.as_ref(),
        }
    }

    /// Serve one admin-plane request (`contract::route` placed it here).
    /// `port` is the listener's; `draining` refuses API work while the
    /// listener closes.
    pub(crate) async fn handle<B>(
        &self,
        request: Request<B>,
        peer: Option<ConnectionPeer>,
        port: u16,
        draining: bool,
    ) -> HttpResponse
    where
        B: Body<Data = Bytes> + Send + 'static,
        B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        let target = request
            .uri()
            .path_and_query()
            .map_or_else(String::new, |target| target.as_str().to_owned());
        // Admission applies to static routes too. The TCP observation is
        // cached per accepted connection.
        let proof = match &peer {
            Some(peer) if peer.is_loopback() => peer.proof().await,
            _ => PeerProof::Unavailable,
        };
        let facts = request_facts(&request, target, port, proof);
        let route = match contract::route(facts.target.as_bytes()) {
            contract::PathMatch::Route { route } => Some(route),
            _ => None,
        };
        let launch = facts.target == airk_ipc::http_access::LAUNCH_PATH;
        let enter = request.uri().path() == airk_ipc::http_access::ENTER_PATH;
        let is_api = if launch || enter {
            Some(launch)
        } else {
            route.as_ref().map(Route::is_api)
        };
        let transport = local::transport_facts(&facts, request.uri(), peer.as_ref());
        if let Err(code) = contract::local::admit_transport(&transport, is_api) {
            return refusal(code);
        }
        if enter {
            return self.browser_access.enter(request.uri(), &self.clock).await;
        }
        let access = match self.browser_access.access().await {
            Ok(access) => access,
            Err(code) => return refusal(code),
        };
        let credential = access::credential(request.headers(), &access, (self.clock)());
        if launch {
            return if draining {
                refusal(AdminCode::ServiceDraining)
            } else if credential == Ok(access::Credential::Bearer) {
                self.browser_access
                    .launch(request.into_body(), &access.token)
                    .await
            } else {
                refusal(AdminCode::AdminBearerRefused)
            };
        }
        let Some(route) = route else {
            return refusal(AdminCode::AdminNotFound);
        };
        let session = match (credential, &route) {
            (Ok(access::Credential::Bearer), _) => None,
            (Ok(access::Credential::Cookie(cookie)), _) => {
                Some(self.browser_access.watch(cookie, &self.clock))
            }
            // A browser that has just signed out has no cookie left. It may ask
            // again that the sign-out is saved.
            (Err(AdminCode::AdminSessionInvalid), Route::Logout) => {
                return self.browser_access.logout(request.into_body(), None).await;
            }
            // Nothing of the old address is served or carried over.
            (Err(_), Route::Retired) => return respond_retired(),
            (Err(_), Route::Page { page })
                if !request.headers().contains_key(http::header::AUTHORIZATION) =>
            {
                return access::locked(*page);
            }
            (Err(code), _) => return refusal(code),
        };
        if route == Route::Logout {
            return match &session {
                Some(session) => {
                    let body = request.into_body();
                    self.browser_access.logout(body, Some(session)).await
                }
                None => refusal(AdminCode::AdminSessionInvalid),
            };
        }
        if draining && route.is_api() {
            return refusal(AdminCode::ServiceDraining);
        }
        let _permit = if route.is_api() {
            match self.admit_admin_request() {
                Ok(permit) => Some(permit),
                Err(code) => return refusal(code),
            }
        } else {
            None
        };
        match route {
            Route::Page { .. } => static_asset(assets::SHELL, ResponseKind::Shell),
            Route::Retired => respond_retired(),
            Route::Logout => refusal(AdminCode::AdminInternal),
            Route::Asset { name } => static_asset(&name, ResponseKind::Asset),
            Route::Call { operation }
                if operation == contract::local::CLIENT_INVENTORY_OPERATION =>
            {
                match read_body(request.into_body(), MAX_REQUEST_BODY_BYTES).await {
                    Ok(body) => self
                        .client_inventory(&body, local::installed_clients)
                        .await
                        .unwrap_or_else(refusal),
                    Err(code) => refusal(code),
                }
            }
            Route::Call { operation } if operation == contract::local::INDEX_STATUS_OPERATION => {
                match read_body(request.into_body(), MAX_REQUEST_BODY_BYTES).await {
                    Ok(body) => self.index_status(&body).await.unwrap_or_else(refusal),
                    Err(code) => refusal(code),
                }
            }
            // Only a signed-in browser: the bearer of the access secret is a
            // program, and it has the pipe.
            Route::Opening | Route::Call { .. } if session.is_none() && needs_session(&route) => {
                refusal(AdminCode::AdminSessionInvalid)
            }
            Route::Opening => {
                match (
                    read_body(request.into_body(), contract::MAX_OPENING_BODY_BYTES).await,
                    session,
                ) {
                    (Ok(body), Some(session)) => {
                        self.opening(&body, session).await.unwrap_or_else(refusal)
                    }
                    (Err(code), _) => refusal(code),
                    (_, None) => refusal(AdminCode::AdminSessionInvalid),
                }
            }
            Route::Call { operation } if is_evidence(&operation) => {
                match (
                    read_body(request.into_body(), MAX_REQUEST_BODY_BYTES).await,
                    session,
                ) {
                    (Ok(body), Some(session)) => self
                        .evidence(&operation, &body, session)
                        .await
                        .unwrap_or_else(refusal),
                    (Err(code), _) => refusal(code),
                    (_, None) => refusal(AdminCode::AdminSessionInvalid),
                }
            }
            Route::Call { operation } => {
                let cookie = Some(secrets::SERVICE_SPACE);
                match self
                    .call(
                        &operation,
                        cookie,
                        request.into_body(),
                        SelectedReadCaller::Browser,
                    )
                    .await
                {
                    Ok(response) => response,
                    Err(code) => refusal(code),
                }
            }
            Route::Events => match self.event_stream(request).await {
                Ok(response) => response,
                Err(code) => refusal(code),
            },
        }
    }

    fn admit_admin_request(&self) -> Result<AdminRequestPermit, AdminCode> {
        let mut secrets = self.secrets();
        if secrets.active_requests >= contract::MAX_ADMIN_REQUESTS {
            return Err(AdminCode::AdminStreamLimit);
        }
        secrets.active_requests += 1;
        Ok(AdminRequestPermit(self.secrets.clone()))
    }

    async fn event_stream<B>(&self, request: Request<B>) -> Result<HttpResponse, AdminCode>
    where
        B: Body<Data = Bytes> + Send + 'static,
        B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        let bytes = read_body(request.into_body(), MAX_REQUEST_BODY_BYTES).await?;
        let request =
            serde_json::from_slice(&bytes).map_err(|_| AdminCode::AdminMalformedRequest)?;
        events::open(self, secrets::SERVICE_SPACE, request)
    }

    /// One reviewed operation through the canonical control handler.
    async fn call<B>(
        &self,
        operation: &str,
        cookie: Option<&str>,
        body: B,
        caller: SelectedReadCaller,
    ) -> Result<HttpResponse, AdminCode>
    where
        B: Body<Data = Bytes> + Send + 'static,
        B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
    {
        self.require_native_admission()?;
        if caller != SelectedReadCaller::NativeOwner && browser_owner_policy(operation) {
            return Ok(settings_owner_required(operation));
        }
        if caller != SelectedReadCaller::NativeOwner && retired_for_browsers(operation) {
            return Err(AdminCode::AdminOperationUnknown);
        }
        let table = operations::table().map_err(|_| AdminCode::AdminInternal)?;
        let row = table
            .admin_row(operation)
            .ok_or(AdminCode::AdminOperationUnknown)?;
        let body = read_body(body, MAX_REQUEST_BODY_BYTES).await?;
        let body: Value =
            serde_json::from_slice(&body).map_err(|_| AdminCode::AdminMalformedRequest)?;
        if body.get("prepared").is_some()
            || body.get("recover").is_some()
            || body.get("acknowledged").is_some()
        {
            return self.prepared_call(operation, cookie, body).await;
        }
        // U98: a review-mode or destructive row takes a `ReviewedCall`; every
        // other row takes the bare method object.
        let review_rule = row
            .request_key
            .as_ref()
            .filter(|rule| rule.mode == KeyMode::Review);
        let (mut body, token, confirm_text) = if review_rule.is_some() || row.confirmation.is_some()
        {
            let call: ReviewedCall =
                serde_json::from_value(body).map_err(|_| AdminCode::AdminMalformedRequest)?;
            (call.method, call.review, call.confirm_text)
        } else {
            (body, None, None)
        };
        // Defense in depth: the validated table already names none of these.
        if table.never_over_http(&body) {
            return Err(AdminCode::AdminOperationUnknown);
        }
        let target = match operations::served(&row.method) {
            Served::Direct => row.method.as_str(),
            Served::Equivalent(method) => method,
            // Only the local route serves the roster; no control body names it.
            Served::ClientInventory => return Err(AdminCode::AdminMalformedRequest),
            // Served only by its own route and typed request.
            Served::Local => return Err(AdminCode::AdminMalformedRequest),
        };
        if !operations::names(target, &body) {
            return Err(AdminCode::AdminMalformedRequest);
        }
        let restored = match (review_rule, token) {
            (Some(rule), Some(token)) => {
                let token: Incarnation = serde_json::from_value(Value::String(token))
                    .map_err(|_| AdminCode::AdminReviewUnknown)?;
                let now = (self.clock)();
                let review = cookie
                    .and_then(|cookie| {
                        self.secrets()
                            .sessions
                            .review(cookie, &token, operation, now)
                    })
                    .ok_or(AdminCode::AdminReviewUnknown)?;
                mutations::restore(rule, &mut body, &review)?;
                Some(review)
            }
            (Some(_), None) => return Err(AdminCode::AdminReviewUnknown),
            (None, Some(_)) => return Err(AdminCode::AdminMalformedRequest),
            (None, None) => None,
        };
        let generate = row
            .request_key
            .as_ref()
            .filter(|rule| rule.mode == KeyMode::Generate);
        let key = match generate {
            Some(rule) => {
                match mutations::generate(&self.dispatch, &self.random, rule, &mut body).await? {
                    Ok(key) => Some(key),
                    Err(refused) => return Ok(native(operation, refused)),
                }
            }
            None => None,
        };
        let method: ControlMethod =
            serde_json::from_value(body).map_err(|_| AdminCode::AdminMalformedRequest)?;
        if let ControlMethod::AgentSettingsApply { request } = &method
            && let Some(code) =
                airk_core::agent_assist::settings::generic_key_refusal(&request.changes)
        {
            return Ok(native(
                operation,
                ControlResponse::Failure { code: code.into() },
            ));
        }
        if let Some(rule) = row.confirmation {
            match confirm::check(&self.dispatch, rule, &method, confirm_text.as_deref()).await {
                Ok(()) => {}
                Err(confirm::Refused::Admin(code)) => return Err(code),
                Err(confirm::Refused::Native(refused)) => return Ok(native(operation, *refused)),
            }
        } else if confirm_text.is_some() {
            return Err(AdminCode::AdminMalformedRequest);
        }
        // All generated issuance shares the same budget. Reserving even an
        // ordinary preview prevents it from evicting another request's live
        // reservation or failing to retain a normal success after effects.
        let mut generated = generate
            .zip(key.as_ref())
            .map(|(rule, key)| {
                self.reserve_review(
                    cookie,
                    rule,
                    key,
                    if row.effect == Effect::Read {
                        None
                    } else {
                        contract::recovery_receipt(operation)
                    },
                )
            })
            .transpose()?;
        if row.effect != Effect::Read
            && generate.is_some()
            && !mutations::JOURNALED.contains(
                &mutations::variant(
                    &serde_json::to_value(&method).map_err(|_| AdminCode::AdminInternal)?,
                )
                .unwrap_or_default(),
            )
        {
            let generated = generated.take().ok_or(AdminCode::AdminInternal)?;
            return self.prepare_mutation(operation, cookie, method, generated);
        }
        if row.effect == Effect::Read {
            let Some(mut generated) = generated else {
                return self
                    .read(operation, cookie, method, restored.as_ref(), caller)
                    .await;
            };
            // A draft or preview: the identity stays in the session.
            generated.reservation.dispatched(false);
            let response = (self.dispatch)(method)
                .await
                .map_err(|_| AdminCode::AdminInternal)?;
            return self.issue(operation, generated, response, None);
        }
        if let ControlMethod::AdminScopeGrant { selection } = method {
            return self.grant(operation, cookie, selection).await;
        }
        if let Some(generated) = generated.as_mut() {
            generated.reservation.dispatched(true);
        }
        match mutations::execute(&self.dispatch, &self.random, method, key).await? {
            mutations::Executed::Answered(response, request) => match generated {
                Some(generated) => self.issue(operation, generated, *response, request),
                None => Ok(native_request(
                    operation,
                    *response,
                    request,
                    restored.as_ref(),
                )),
            },
            mutations::Executed::Unknown => {
                let review = match generated {
                    Some(generated) => {
                        let GeneratedReview {
                            key,
                            caller_generated,
                            reservation,
                            recovery_receipt,
                        } = generated;
                        if let Some(receipt) = recovery_receipt {
                            Some(reservation.finish(
                                caller_generated.then(|| serde_json::json!(key.caller)),
                                secrets::ReviewPurpose::ReceiptOnly(receipt),
                            )?)
                        } else {
                            reservation.release();
                            None
                        }
                    }
                    None => None,
                };
                Ok(outcome_unknown(review))
            }
        }
    }

    fn prepare_mutation(
        &self,
        operation: &str,
        cookie: Option<&str>,
        method: ControlMethod,
        generated: GeneratedReview<'_>,
    ) -> Result<HttpResponse, AdminCode> {
        let cookie = cookie.ok_or(AdminCode::AdminSessionInvalid)?;
        let GeneratedReview {
            key,
            mut reservation,
            ..
        } = generated;
        let (receipt_operation, receipt_method) = prepared_receipt(&method);
        let token = reservation.token;
        self.require_native_admission()?;
        self.secrets().sessions.store_preparation(
            cookie,
            secrets::PreparedMutation {
                token,
                operation: operation.to_owned(),
                method,
                key,
                receipt_operation,
                receipt_method,
                state: secrets::PreparedState::Ready,
            },
            (self.clock)(),
        )?;
        reservation.release_on_drop = false;
        preparation_response(operation, token, receipt_operation)
    }

    async fn prepared_call(
        &self,
        operation: &str,
        cookie: Option<&str>,
        body: Value,
    ) -> Result<HttpResponse, AdminCode> {
        let cookie = cookie.ok_or(AdminCode::AdminSessionInvalid)?;
        if body.get("acknowledged").is_some() {
            let call: contract::AcknowledgedMutationCall =
                serde_json::from_value(body).map_err(|_| AdminCode::AdminMalformedRequest)?;
            let token: Incarnation = call
                .acknowledged
                .parse()
                .map_err(|_| AdminCode::AdminReviewUnknown)?;
            self.require_native_admission()?;
            self.secrets().sessions.acknowledge_preparation(
                cookie,
                token,
                operation,
                (self.clock)(),
            )?;
            return Ok(success(
                operation,
                serde_json::json!({"acknowledged":token}),
            ));
        }
        let (token, submit) = if body.get("prepared").is_some() {
            let call: contract::PreparedMutationCall =
                serde_json::from_value(body).map_err(|_| AdminCode::AdminMalformedRequest)?;
            (call.prepared, true)
        } else {
            let call: contract::RecoverMutationCall =
                serde_json::from_value(body).map_err(|_| AdminCode::AdminMalformedRequest)?;
            (call.recover, false)
        };
        let token: Incarnation = token.parse().map_err(|_| AdminCode::AdminReviewUnknown)?;
        self.require_native_admission()?;
        let prepared = {
            let mut secrets = self.secrets();
            self.require_native_admission()?;
            secrets
                .sessions
                .preparation(cookie, token, operation, submit, (self.clock)())?
        };
        let identity = secrets::Review {
            token,
            caller: Some(serde_json::json!(prepared.key.caller)),
            key: serde_json::json!(prepared.key.key),
            purpose: secrets::ReviewPurpose::Prepared,
        };
        match prepared.state {
            secrets::PreparedState::Known { status, envelope } => Ok(api(status, &envelope)),
            secrets::PreparedState::Ready if !submit => {
                preparation_response(operation, token, prepared.receipt_operation)
            }
            secrets::PreparedState::Ready => {
                let executed = mutations::execute(
                    &self.dispatch,
                    &self.random,
                    prepared.method,
                    Some(prepared.key),
                )
                .await;
                let (state, response) = match executed {
                    Ok(mutations::Executed::Answered(response, request)) => {
                        let disposition = mutations::outcome(&response);
                        let mut unknown =
                            matches!(disposition, mutations::NativeOutcome::Unknown(_));
                        let refused = matches!(disposition, mutations::NativeOutcome::Refused(_));
                        let result =
                            match mutations::public_projection(&response, Some(&identity.key)) {
                                Ok((value, _)) => native_value(
                                    operation,
                                    value,
                                    request,
                                    (unknown || (!refused && prepared.receipt_operation.is_some()))
                                        .then(|| token.to_string()),
                                    disposition,
                                ),
                                Err(code) => {
                                    unknown = true;
                                    refusal(code)
                                }
                            };
                        let (parts, body) = result.into_parts();
                        let bytes = body
                            .collect()
                            .await
                            .map_err(|_| AdminCode::AdminInternal)?
                            .to_bytes();
                        let state = if unknown {
                            secrets::PreparedState::Unknown
                        } else if bytes.len() <= MAX_PREPARED_REPLY_BYTES {
                            secrets::PreparedState::Known {
                                status: parts.status.as_u16(),
                                envelope: serde_json::from_slice(&bytes)
                                    .map_err(|_| AdminCode::AdminInternal)?,
                            }
                        } else {
                            secrets::PreparedState::BodyUnavailable { refused }
                        };
                        (state, Response::from_parts(parts, Chunks { bytes }.boxed()))
                    }
                    Ok(mutations::Executed::Unknown) | Err(_) => (
                        secrets::PreparedState::Unknown,
                        outcome_unknown(Some(token.to_string())),
                    ),
                };
                self.secrets().sessions.settle_preparation(
                    cookie,
                    token,
                    state,
                    false,
                    (self.clock)(),
                )?;
                Ok(response)
            }
            secrets::PreparedState::Submitted
            | secrets::PreparedState::Unknown
            | secrets::PreparedState::BodyUnavailable { .. } => {
                let unavailable = matches!(
                    prepared.state,
                    secrets::PreparedState::BodyUnavailable { .. }
                );
                if submit {
                    return Ok(prepared_unavailable(token, unavailable));
                }
                let Some(method) = prepared.receipt_method else {
                    return Ok(prepared_unavailable(token, unavailable));
                };
                let response = (self.dispatch)(method.clone()).await;
                // A receipt read cannot settle custody by absence or imply
                // mutation completion. Preserve its complete native evidence.
                Ok(match response {
                    Ok(response) => {
                        if prepared_receipt_known(&method, &response) {
                            let result = native_request(operation, response, None, Some(&identity));
                            let (parts, body) = result.into_parts();
                            let bytes = body
                                .collect()
                                .await
                                .map_err(|_| AdminCode::AdminInternal)?
                                .to_bytes();
                            let state = if bytes.len() <= MAX_PREPARED_REPLY_BYTES {
                                secrets::PreparedState::Known {
                                    status: parts.status.as_u16(),
                                    envelope: serde_json::from_slice(&bytes)
                                        .map_err(|_| AdminCode::AdminInternal)?,
                                }
                            } else {
                                secrets::PreparedState::BodyUnavailable { refused: false }
                            };
                            self.secrets().sessions.settle_preparation(
                                cookie,
                                token,
                                state,
                                true,
                                (self.clock)(),
                            )?;
                            Response::from_parts(parts, Chunks { bytes }.boxed())
                        } else {
                            match mutations::public_projection(&response, Some(&identity.key)) {
                                Ok((value, _)) => native_value(
                                    operation,
                                    value,
                                    None,
                                    Some(token.to_string()),
                                    mutations::NativeOutcome::Unknown(
                                        "service_request_outcome_unknown".into(),
                                    ),
                                ),
                                Err(code) => refusal(code),
                            }
                        }
                    }
                    Err(_) => prepared_unavailable(token, unavailable),
                })
            }
        }
    }

    fn reserve_review<'a>(
        &'a self,
        cookie: Option<&str>,
        rule: &RequestKeyRule,
        key: &mutations::Key,
        recovery_receipt: Option<&'static str>,
    ) -> Result<GeneratedReview<'a>, AdminCode> {
        let cookie = cookie.ok_or(AdminCode::AdminSessionInvalid)?;
        let token = mutations::identity(&self.random)?;
        let caller_generated = rule.caller.is_some();
        self.secrets().sessions.reserve_review(
            cookie,
            secrets::Review {
                token,
                caller: caller_generated.then(|| serde_json::json!(key.caller)),
                key: serde_json::json!(key.key),
                purpose: secrets::ReviewPurpose::Pending,
            },
            (self.clock)(),
        )?;
        Ok(GeneratedReview {
            key: key.clone(),
            caller_generated,
            recovery_receipt,
            reservation: ReviewReservation {
                plane: self,
                cookie: cookie.to_owned(),
                token,
                release_on_drop: true,
            },
        })
    }

    /// The answer of a generate-mode row: the identity leaves the native
    /// result and stays in the session under a new review token, which the
    /// success envelope names (contracts §4.3b). Unknown generated mutations
    /// expose only their approved receipt-only handle; no-effect refusals release
    /// their unused reservation. Every path redacts the original identity.
    fn issue(
        &self,
        operation: &str,
        generated: GeneratedReview<'_>,
        response: ControlResponse,
        request: Option<RequestProgress>,
    ) -> Result<HttpResponse, AdminCode> {
        let disposition = mutations::outcome(&response);
        let GeneratedReview {
            key,
            caller_generated,
            reservation,
            recovery_receipt,
        } = generated;
        let key_value = serde_json::json!(key.key);
        let (value, redacted) = mutations::public_projection(&response, Some(&key_value))?;
        let caller = caller_generated
            .then(|| serde_json::json!(key.caller))
            .or(redacted);
        let review = match &disposition {
            mutations::NativeOutcome::Success(_) => {
                Some(reservation.finish(caller, secrets::ReviewPurpose::Ordinary)?)
            }
            mutations::NativeOutcome::Unknown(_) => {
                if let Some(receipt) = recovery_receipt {
                    Some(reservation.finish(caller, secrets::ReviewPurpose::ReceiptOnly(receipt))?)
                } else {
                    reservation.release();
                    None
                }
            }
            mutations::NativeOutcome::Refused(_) => {
                reservation.release();
                None
            }
        };
        Ok(native_value(operation, value, request, review, disposition))
    }

    /// A read row. Search runs only unselected (help) or under the
    /// session's A2 grant; a browser never names a project, catalog grant,
    /// combined session or window.
    async fn read(
        &self,
        operation: &str,
        cookie: Option<&str>,
        method: ControlMethod,
        identity: Option<&secrets::Review>,
        caller: SelectedReadCaller,
    ) -> Result<HttpResponse, AdminCode> {
        if let ControlMethod::ScopedLogs { request } = method {
            return self.read_scoped_logs(operation, cookie, request).await;
        }
        if let ControlMethod::ToolsCall {
            selection,
            read_attempt,
            tool,
            ..
        } = &method
        {
            if matches!(selection, ToolSelection::Unselected)
                && !airk_frontend::tool_call::is_local_help(tool)
            {
                return Err(AdminCode::AdminMalformedRequest);
            }
            if let Some(attempt) = read_attempt {
                let admitted = airk_host::read_attempt::decode(*attempt).and_then(|context| {
                    anyhow::ensure!(
                        std::time::Instant::now() < context.deadline(),
                        "original canonical read deadline expired"
                    );
                    Ok(())
                });
                if let Err(error) = admitted {
                    return Ok(native(
                        operation,
                        ControlResponse::ToolCallFailed {
                            message: format!("{error:#}"),
                        },
                    ));
                }
            }
            match selection {
                ToolSelection::Unselected => {}
                ToolSelection::Admin => {
                    // The tool's own ceiling: Answer's 605 s, 125 s for the others.
                    let parent = match read_attempt {
                        Some(attempt) => airk_host::read_attempt::decode_for_tool(*attempt, tool)
                            .map_err(|_| AdminCode::AdminInternal)?,
                        None => airk_mcp::read_attempt::ReadAttemptContext::for_tool(
                            tool,
                            Default::default(),
                        ),
                    }
                    .within_operation(tool);
                    let parent = self.read_parent.as_ref().map_or_else(
                        || parent.clone(),
                        |original| original.narrowed(parent.deadline()),
                    );
                    let parent = match &self.delivery_guard_factory {
                        Some(factory) => parent.with_delivery_guard_factory(factory.clone()),
                        None => parent,
                    };
                    return self
                        .granted_read(operation, cookie, method, parent, caller)
                        .await;
                }
                _ => return Err(AdminCode::AdminMalformedRequest),
            }
        }
        let method = match (operation, method) {
            ("indexes.progress", ControlMethod::Progress { project, .. }) => {
                ControlMethod::Progress { project }
            }
            (_, method) => method,
        };
        let response = (self.dispatch)(method)
            .await
            .map_err(|_| AdminCode::AdminInternal)?;
        Ok(native_request(operation, response, None, identity))
    }

    async fn read_scoped_logs(
        &self,
        operation: &str,
        cookie: Option<&str>,
        request: airk_core::service_logs::ScopedLogRequest,
    ) -> Result<HttpResponse, AdminCode> {
        self.require_native_admission()?;
        let grant = |cookie| self.secrets().sessions.grant(cookie, (self.clock)());
        let Some(cookie) = cookie else {
            return Ok(native(
                operation,
                ControlResponse::Failure {
                    code: "admin_scope_not_granted".into(),
                },
            ));
        };
        let Some((selection, reference)) =
            grant(cookie).and_then(|grant| Some((grant.selection, grant.selection_ref?)))
        else {
            return Ok(native(
                operation,
                ControlResponse::Failure {
                    code: "admin_scope_not_granted".into(),
                },
            ));
        };
        let reader = self
            .scoped_log_reader
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?;
        let context = self.read_parent.clone().ok_or(AdminCode::AdminInternal)?;
        let response = reader(request, selection, reference, context).await;
        self.require_native_admission()?;
        if grant(cookie).and_then(|grant| grant.selection_ref) != Some(reference) {
            return Ok(native(
                operation,
                ControlResponse::Failure {
                    code: "scoped_read_unavailable".into(),
                },
            ));
        }
        Ok(native(operation, response))
    }

    /// M3 under the session's A2 grant. The grant is rechecked against the
    /// current catalog first; the read itself needs a scoped-read admission
    /// for in-memory grants, which does not exist yet (`CONTRACT.md`).
    async fn granted_read(
        &self,
        operation: &str,
        cookie: Option<&str>,
        method: ControlMethod,
        context: airk_mcp::read_attempt::ReadAttemptContext,
        caller: SelectedReadCaller,
    ) -> Result<HttpResponse, AdminCode> {
        let now = (self.clock)();
        let grant = cookie.and_then(|cookie| self.secrets().sessions.grant(cookie, now));
        let Some(grant) = grant else {
            let response = ControlResponse::Failure {
                code: "admin_scope_not_granted".into(),
            };
            return Ok(native(operation, response));
        };
        let check = self.scope_check.as_ref().ok_or(AdminCode::NotYetServed)?;
        match check(grant.selection.clone(), Some(context.clone())).await {
            Ok(current) if current == (grant.scope_identity, grant.catalog_revision) => {
                let (Some(reader), Some(selection_ref)) =
                    (self.selection_reader.as_ref(), grant.selection_ref)
                else {
                    return Err(AdminCode::NotYetServed);
                };
                let ControlMethod::ToolsCall {
                    tool,
                    arguments,
                    response_mode,
                    usage_client,
                    read_attempt,
                    ..
                } = method
                else {
                    return Err(AdminCode::AdminMalformedRequest);
                };
                let response = reader(SelectedRead {
                    caller,
                    read_attempt,
                    parent_context: Some(context),
                    selection: grant.selection,
                    scope_identity: grant.scope_identity,
                    selection_ref,
                    tool,
                    arguments,
                    mode: response_mode,
                    client: usage_client,
                })
                .await;
                Ok(native(operation, response))
            }
            Ok(_) => Ok(native(
                operation,
                ControlResponse::Failure {
                    code: "scoped_read_unavailable".into(),
                },
            )),
            Err(code) => Ok(native(operation, ControlResponse::Failure { code })),
        }
    }

    /// A2: check the selection, then bind the grant to this session and
    /// instance. A failed check leaves the previous grant (W4's rule).
    async fn grant(
        &self,
        operation: &str,
        cookie: Option<&str>,
        selection: WindowScopeSelection,
    ) -> Result<HttpResponse, AdminCode> {
        let check = self.scope_check.as_ref().ok_or(AdminCode::NotYetServed)?;
        let cookie = cookie.ok_or(AdminCode::AdminSessionInvalid)?;
        let (scope_identity, catalog_revision) =
            match check(selection.clone(), self.read_parent.clone()).await {
                Ok(checked) => checked,
                Err(code) => return Ok(native(operation, ControlResponse::Failure { code })),
            };
        self.require_native_admission()?;
        // A fresh nonce per stored grant (§3.1); a re-selection gets a new one.
        let selection_ref = match &self.selection {
            Some(_) => {
                let random = (self.random)().ok_or(AdminCode::AdminInternal)?;
                let mut nonce = [0u8; 16];
                nonce.copy_from_slice(&random[..16]);
                Some(SelectionScopeRef {
                    owner: SelectionOwnerKind::Admin,
                    grant_nonce: Incarnation::from_bytes(nonce),
                    service_instance: self.instance,
                    scope_identity,
                    catalog_revision,
                })
            }
            None => None,
        };
        let grant = secrets::Grant {
            selection,
            scope_identity,
            catalog_revision,
            instance: self.instance,
            selection_ref,
        };
        let now = (self.clock)();
        let mut secrets = self.secrets();
        self.require_native_admission()?;
        // Registered nested inside the plane's lock (owner, then gate), so a
        // concurrent replacement or logout revokes it after this store.
        if let (Some(selection), Some(selection_ref)) = (&self.selection, &selection_ref)
            && !(selection.register)(selection_ref)
        {
            return Ok(native(
                operation,
                ControlResponse::Failure {
                    code: "scoped_read_unavailable".into(),
                },
            ));
        }
        // The session may have ended while the catalog was read; a grant
        // that is not stored is revoked when the lock is released.
        let expires_at_ms = secrets
            .sessions
            .set_grant(cookie, grant, now)
            .ok_or(AdminCode::AdminSessionInvalid)?;
        drop(secrets);
        Ok(native(
            operation,
            ControlResponse::AdminScopeGranted {
                scope_identity,
                catalog_revision,
                expires_at_ms,
            },
        ))
    }

    fn require_native_admission(&self) -> Result<(), AdminCode> {
        self.native_admission
            .as_ref()
            .map_or(Ok(()), |admit| admit())
    }

    #[cfg(test)]
    fn sessions(&self) -> usize {
        self.secrets().sessions.len()
    }
}

fn preparation_response(
    operation: &str,
    token: Incarnation,
    receipt: Option<&str>,
) -> Result<HttpResponse, AdminCode> {
    let result = contract::MutationPreparation {
        preparation: token.to_string(),
        receipt_operation: receipt.map(str::to_owned),
    };
    Ok(success(
        operation,
        serde_json::to_value(result).map_err(|_| AdminCode::AdminInternal)?,
    ))
}

fn prepared_receipt(method: &ControlMethod) -> (Option<&'static str>, Option<ControlMethod>) {
    let (operation, method) = match method {
        ControlMethod::CatalogPolicyResume {
            index_id,
            operation_id,
            caller,
            key,
        } => (
            "catalog.policy_resume_receipt",
            ControlMethod::CatalogPolicyResumeReceipt {
                index_id: *index_id,
                operation_id: *operation_id,
                caller: *caller,
                key: key.clone(),
            },
        ),
        ControlMethod::Retry { caller, key, .. } => (
            "requests.receipt",
            ControlMethod::RequestReceipt {
                caller: *caller,
                key: key.clone(),
                project: None,
            },
        ),
        // Neither lifecycle nor plan/journal preparation has a canonical
        // exact-key receipt read in this plane. Never substitute status or
        // invent a receipt, and never replay an uncertain mutation.
        _ => return (None, None),
    };
    (Some(operation), Some(method))
}

fn prepared_receipt_known(method: &ControlMethod, response: &ControlResponse) -> bool {
    match (method, response) {
        (
            ControlMethod::CatalogPolicyResumeReceipt {
                index_id,
                operation_id,
                caller,
                key,
            },
            ControlResponse::CatalogPolicyResumeReceipt {
                index_id: found_index,
                operation_id: found_operation,
                caller: found_caller,
                key: found_key,
                receipt: Some(_),
                expired: false,
            },
        ) => {
            index_id == found_index
                && operation_id == found_operation
                && caller == found_caller
                && key == found_key
        }
        (
            ControlMethod::RequestReceipt { .. },
            ControlResponse::RequestReceipt {
                job: Some(_),
                expired: false,
                ..
            },
        ) => true,
        _ => false,
    }
}

fn values(headers: &HeaderMap, name: &'static str) -> Vec<String> {
    headers
        .get_all(name)
        .iter()
        .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
        .collect()
}

struct RequestFacts {
    listener_port: u16,
    method: String,
    target: String,
    host: Vec<String>,
    origin: Vec<String>,
    content_type: Vec<String>,
    content_length: Option<u64>,
    upgrade: bool,
    fetch_site: Vec<String>,
    request_header: Vec<String>,
    peer: PeerProof,
}

fn request_facts<B>(
    request: &Request<B>,
    target: String,
    port: u16,
    peer: PeerProof,
) -> RequestFacts {
    let headers = request.headers();
    let content_length = match values(headers, "content-length").as_slice() {
        [only] => only.trim().parse().ok(),
        _ => None,
    };
    let upgrade = headers.contains_key("upgrade")
        || values(headers, "connection").iter().any(|value| {
            value
                .split(',')
                .any(|token| token.trim().eq_ignore_ascii_case("upgrade"))
        });
    RequestFacts {
        listener_port: port,
        method: request.method().as_str().to_owned(),
        target,
        host: values(headers, "host"),
        origin: values(headers, "origin"),
        content_type: values(headers, "content-type"),
        content_length,
        upgrade,
        fetch_site: values(headers, "sec-fetch-site"),
        request_header: values(headers, "x-airk-request"),
        peer,
    }
}

async fn read_body<B>(body: B, limit: u64) -> Result<Bytes, AdminCode>
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let limited = http_body_util::Limited::new(body, limit);
    match tokio::time::timeout(Duration::from_secs(BODY_SECONDS), limited.collect()).await {
        Ok(Ok(collected)) => Ok(collected.to_bytes()),
        Ok(Err(error)) if error.is::<http_body_util::LengthLimitError>() => {
            Err(AdminCode::AdminRequestTooLarge)
        }
        _ => Err(AdminCode::AdminMalformedRequest),
    }
}

/// A body sent in bounded frames, so a large native result never exceeds
/// the listener's per-frame bound.
struct Chunks {
    bytes: Bytes,
}

impl Body for Chunks {
    type Data = Bytes;
    type Error = Infallible;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        if self.bytes.is_empty() {
            return Poll::Ready(None);
        }
        let take = self.bytes.len().min(CHUNK_BYTES);
        let frame = self.bytes.split_to(take);
        Poll::Ready(Some(Ok(Frame::data(frame))))
    }
    fn is_end_stream(&self) -> bool {
        self.bytes.is_empty()
    }
    fn size_hint(&self) -> SizeHint {
        SizeHint::with_exact(self.bytes.len() as u64)
    }
}

fn respond(
    status: u16,
    kind: ResponseKind,
    content_type: Option<&str>,
    body: Bytes,
) -> HttpResponse {
    let mut builder = Response::builder().status(status);
    for (name, value) in contract::response_headers(kind) {
        builder = builder.header(name, value);
    }
    if let Some(content_type) = content_type {
        builder = builder.header(http::header::CONTENT_TYPE, content_type);
    }
    builder = builder.header(http::header::CONTENT_LENGTH, body.len().to_string());
    builder
        .body(Chunks { bytes: body }.boxed())
        .unwrap_or_else(|_| {
            let mut response = Response::new(
                Chunks {
                    bytes: Bytes::new(),
                }
                .boxed(),
            );
            *response.status_mut() = http::StatusCode::INTERNAL_SERVER_ERROR;
            response
        })
}

fn api(status: u16, envelope: &impl serde::Serialize) -> HttpResponse {
    let body = serde_json::to_vec(envelope).unwrap_or_default();
    respond(status, ResponseKind::Api, None, Bytes::from(body))
}

/// An admin-plane refusal in the §4.4 envelope.
pub(crate) fn refusal(code: AdminCode) -> HttpResponse {
    api(code.status(), &FailureEnvelope::new(code))
}

fn success(operation: &str, result: Value) -> HttpResponse {
    success_request(operation, result, None)
}

fn success_request(
    operation: &str,
    result: Value,
    request: Option<RequestProgress>,
) -> HttpResponse {
    success_review(operation, result, request, None)
}

fn success_review(
    operation: &str,
    result: Value,
    request: Option<RequestProgress>,
    review: Option<String>,
) -> HttpResponse {
    let envelope = SuccessEnvelope {
        schema: contract::ENVELOPE_SCHEMA.to_owned(),
        ok: true,
        operation: operation.to_owned(),
        result,
        request,
        review,
    };
    api(200, &envelope)
}

/// A mutation whose reply was lost twice: it may have been accepted, so it
/// is neither refused nor retryable with a new key (§2.4). A journaled
/// request stays listed by `requests.list`.
fn outcome_unknown(review: Option<String>) -> HttpResponse {
    let envelope = FailureEnvelope {
        schema: contract::ENVELOPE_SCHEMA.to_owned(),
        ok: false,
        error: ErrorBody {
            code: "service_request_outcome_unknown".into(),
            class: ErrorClass::Unavailable,
            retryable: false,
            retry_after_ms: None,
            native: None,
        },
        review,
    };
    api(ErrorClass::Unavailable.status(), &envelope)
}

fn prepared_unavailable(token: Incarnation, body_unavailable: bool) -> HttpResponse {
    if !body_unavailable {
        return outcome_unknown(Some(token.to_string()));
    }
    let mut envelope = FailureEnvelope::new(AdminCode::AdminInternal);
    envelope.error.code = "admin_prepared_reply_unavailable".into();
    envelope.error.class = ErrorClass::Unavailable;
    envelope.error.retryable = false;
    envelope.review = Some(token.to_string());
    api(ErrorClass::Unavailable.status(), &envelope)
}

fn static_asset(name: &str, kind: ResponseKind) -> HttpResponse {
    match assets::find(name) {
        Some(asset) => {
            let content_type = (kind == ResponseKind::Asset).then_some(asset.content_type);
            respond(200, kind, content_type, Bytes::from_static(asset.bytes))
        }
        None => refusal(AdminCode::AdminNotFound),
    }
}

/// An address of an earlier release, answered with the landing page.
fn respond_retired() -> HttpResponse {
    respond(303, ResponseKind::Redirect, None, Bytes::new())
}

fn is_evidence(operation: &str) -> bool {
    matches!(
        operation,
        contract::local::EVIDENCE_READ_OPERATION | contract::local::EVIDENCE_LOCATIONS_OPERATION
    )
}

fn needs_session(route: &Route) -> bool {
    match route {
        Route::Opening => true,
        Route::Call { operation } => is_evidence(operation),
        _ => false,
    }
}

/// Rows that only the private native entry still serves. T13 removes them with
/// their last caller.
fn retired_for_browsers(operation: &str) -> bool {
    matches!(
        operation,
        "search.call" | "search.select_scope" | "usage.document" | "logs.project_recent"
    )
}

fn browser_owner_policy(operation: &str) -> bool {
    matches!(
        operation,
        "agents.settings_apply" | "workbench.record.disclosure"
    )
}

fn settings_owner_required(operation: &str) -> HttpResponse {
    let code = "settings_owner_required";
    native_value(
        operation,
        serde_json::json!({
            "status": "failure",
            "code": code,
            "hint": "Use the AIRK CLI or VS Code to change these settings.",
        }),
        None,
        None,
        mutations::NativeOutcome::Refused(code.into()),
    )
}

fn snake_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= 128
        && code
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// The complete native response with its typed success/refusal/unknown
/// disposition. Session-owned identities are removed only when available.
fn native(operation: &str, response: ControlResponse) -> HttpResponse {
    native_request(operation, response, None, None)
}

/// `native`, with a successful mutation's progress and any restored review
/// identity. Refused/unknown outcomes never claim completed request progress.
fn native_request(
    operation: &str,
    response: ControlResponse,
    request: Option<RequestProgress>,
    identity: Option<&secrets::Review>,
) -> HttpResponse {
    let disposition = mutations::outcome(&response);
    let Ok((value, _)) =
        mutations::public_projection(&response, identity.map(|identity| &identity.key))
    else {
        return refusal(AdminCode::AdminInternal);
    };
    native_value(operation, value, request, None, disposition)
}

/// `native_request` over an encoded response. A failure's optional `review`
/// is a receipt-only handle, never successful completion or mutation authority.
fn native_value(
    operation: &str,
    value: Value,
    request: Option<RequestProgress>,
    review: Option<String>,
    disposition: mutations::NativeOutcome,
) -> HttpResponse {
    if matches!(disposition, mutations::NativeOutcome::Success(_)) {
        return success_review(operation, value, request, review);
    }
    let (code, class) = match disposition {
        mutations::NativeOutcome::Refused(code) => (code, ErrorClass::Refused),
        mutations::NativeOutcome::Unknown(code) => (code, ErrorClass::Unavailable),
        mutations::NativeOutcome::Success(_) => unreachable!("success returned above"),
    };
    let code = if snake_code(&code) {
        code
    } else {
        "native_refusal".to_owned()
    };
    // A native code spelled like an admin code keeps that code's class.
    if let Some(admin) = AdminCode::parse(&code) {
        let mut envelope = FailureEnvelope::new(admin);
        envelope.error.native = Some(value);
        return api(admin.status(), &envelope);
    }
    let retry_after_ms = (value["status"] == "retry")
        .then(|| value["retry_after_ms"].as_u64())
        .flatten();
    let retryable = retry_after_ms.is_some()
        || class == ErrorClass::Refused
            && matches!(
                code.as_str(),
                "registry_busy"
                    | "runtime_upgrade_in_progress"
                    | airk_core::workbench_admission::PUBLICATION_UNVERIFIED
            );
    let envelope = FailureEnvelope {
        schema: contract::ENVELOPE_SCHEMA.to_owned(),
        ok: false,
        error: ErrorBody {
            code,
            class,
            retryable,
            retry_after_ms,
            native: Some(value),
        },
        review,
    };
    api(class.status(), &envelope)
}

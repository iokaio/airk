// SPDX-License-Identifier: Apache-2.0
//! Same-user native entry to the existing Admin plane. No HTTP peer is invented.
use super::*;
use airk_core::native_admin::{
    MAX_BODY_BYTES, MAX_CHUNK_BYTES, MAX_DEADLINE_NS, MAX_RESPONSE_BYTES, NativeAdminChunk,
    NativeAdminSessionSecret,
};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};

/// Rechecked by the service after acquiring canonical admission locks.
pub type NativeDispatchCheck = Arc<dyn Fn() -> Result<(), &'static str> + Send + Sync>;
pub type NativeServiceLive = Arc<dyn Fn() -> bool + Send + Sync>;
pub type NativeDispatch = Arc<
    dyn Fn(
            ControlMethod,
            NativeDispatchCheck,
        ) -> Pin<Box<dyn Future<Output = anyhow::Result<ControlResponse>> + Send>>
        + Send
        + Sync,
>;

/// Request IDs remembered until their own deadline, across all native sessions.
/// A finished entry holds no lease, timer or reply bytes, only its identity,
/// session permit and read context. Running calls are bounded by `charged`.
const MAX_REMEMBERED_REQUESTS: usize = 1_024;

type RequestId = ([u8; 32], Incarnation);
#[derive(Default)]
pub(super) struct Requests {
    entries: std::collections::HashMap<RequestId, Entry>,
    charged: Arc<AtomicUsize>,
}
struct Reservation(Arc<AtomicUsize>);
impl Drop for Reservation {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}
struct Entry {
    read_context: Option<airk_mcp::read_attempt::ReadAttemptContext>,
    deadline: u64,
    // 0: queued; 1: dispatch entered; 2/3: cancelled before/after dispatch.
    phase: Arc<AtomicU8>,
    body: Option<Reply>,
    reservation: Option<Arc<Reservation>>,
    session: Option<secrets::SessionPermit>,
    /// The whole reply of a Find or Read whose own time limit passed before the
    /// first byte of its reply. Any other operation has none.
    expiry: Option<NativeAdminChunk>,
}
impl Entry {
    /// The operation's own time limit passed, whatever its call still allows.
    fn expired(&self) -> bool {
        self.expiry.is_some()
            && self
                .read_context
                .as_ref()
                .is_some_and(|context| std::time::Instant::now() >= context.deadline())
    }
}
/// How the owner-pipe writer delivers a chunk.
pub struct NativeDelivery {
    pub context: airk_mcp::read_attempt::ReadAttemptContext,
    /// What the first chunk becomes when `context` ends before its first byte.
    pub expiry: Option<NativeAdminChunk>,
}
struct Reply {
    status: u16,
    bytes: Vec<u8>,
    next: usize,
}
fn now() -> Option<u64> {
    airk_process::monotonic::now_ns().ok()
}
fn failure(code: &str) -> ControlResponse {
    ControlResponse::Failure { code: code.into() }
}
/// The tool that the body of an operation calls, if it calls one. The body is
/// the method itself or a request that holds it.
fn called_tool(body: &str) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Call {
        tool: String,
    }
    #[derive(serde::Deserialize)]
    struct Body {
        tools_call: Option<Call>,
        method: Option<Box<Body>>,
    }
    let body: Body = serde_json::from_str(body).ok()?;
    match body.method {
        Some(method) => method.tools_call,
        None => body.tools_call,
    }
    .map(|call| call.tool)
}
/// The fixed expiry of a Find or Read, as a complete reply of `operation`.
async fn expiry(operation: &str) -> Option<NativeAdminChunk> {
    let error = airk_core::evidence_read::EvidenceRefused::ReadAttemptExpired.error();
    whole(native(
        operation,
        ControlResponse::ToolResult {
            result: airk_mcp::response::evidence_failure(&error),
        },
    ))
    .await
}
fn cancel(phase: &AtomicU8) {
    let _ = phase.try_update(Ordering::AcqRel, Ordering::Acquire, |state| {
        Some(if state == 0 || state == 2 { 2 } else { 3 })
    });
}
fn cancel_entry(entry: &Entry) {
    cancel(&entry.phase);
    if let Some(context) = &entry.read_context {
        context.cancellation().cancel();
    }
}
impl Requests {
    pub(super) fn end(&mut self) {
        for entry in self.entries.values() {
            cancel_entry(entry);
        }
        self.entries.clear();
    }
    fn purge(&mut self, now: u64) {
        self.entries.retain(|_, entry| {
            if entry.deadline <= now {
                cancel_entry(entry);
                false
            } else {
                // Nothing more of it is delivered, so it holds no capacity. A
                // reply that never started stays, without its bytes: its
                // caller still gets the fixed expiry.
                if entry.expired() {
                    entry.body.take_if(|reply| reply.next > 0);
                    if let Some(unstarted) = &mut entry.body {
                        unstarted.bytes = Vec::new();
                    }
                    entry.reservation = None;
                }
                true
            }
        });
    }
    fn chunk(&mut self, key: &RequestId, offset: u64, now_ms: u64) -> ControlResponse {
        let Some(entry) = self.entries.get_mut(key) else {
            return failure("admin_native_outcome_unknown");
        };
        // A Find or Read that ended before its reply started has its own fixed
        // reply. One that started stops here.
        if entry.expired()
            && entry.phase.load(Ordering::Acquire) < 2
            && entry
                .session
                .as_ref()
                .is_some_and(|permit| permit.valid(now_ms))
        {
            let unstarted = entry.body.take().is_some_and(|reply| reply.next == 0);
            entry.reservation = None;
            return match entry.expiry.clone().filter(|_| unstarted) {
                Some(chunk) => ControlResponse::AdminNativeChunk { chunk },
                None => failure("admin_native_outcome_unknown"),
            };
        }
        if now().is_none_or(|timestamp| timestamp >= entry.deadline) {
            cancel_entry(entry);
            entry.body = None;
            entry.reservation = None;
            return failure("admin_native_outcome_unknown");
        }
        if entry.phase.load(Ordering::Acquire) >= 2 {
            return failure("admin_native_outcome_unknown");
        }
        if !entry
            .session
            .as_ref()
            .is_some_and(|permit| permit.valid(now_ms))
        {
            entry.body = None;
            entry.reservation = None;
            return failure("admin_session_invalid");
        }
        let Some(reply) = entry.body.as_mut() else {
            return failure("admin_native_outcome_unknown");
        };
        if offset != reply.next as u64 {
            return failure("admin_native_outcome_unknown");
        }
        let end = reply.bytes.len().min(reply.next + MAX_CHUNK_BYTES);
        let chunk = NativeAdminChunk {
            http_status: reply.status,
            total_bytes: reply.bytes.len() as u64,
            offset,
            data: reply.bytes[reply.next..end].to_vec(),
            done: end == reply.bytes.len(),
        };
        reply.next = end;
        if chunk.done {
            entry.body = None;
            entry.reservation = None;
        }
        ControlResponse::AdminNativeChunk { chunk }
    }
}
impl AdminPlane {
    fn native_valid(&self, session: &NativeAdminSessionSecret) -> bool {
        self.secrets()
            .sessions
            .native_valid(session.cookie(), session.csrf(), (self.clock)())
    }

    /// Only the authenticated owner control endpoint may call this entry.
    /// The native session count, expiry and A2 authority apply to this slot.
    pub fn native_open(&self, deadline_ns: u64) -> ControlResponse {
        if now().is_none_or(|now| now >= deadline_ns || deadline_ns - now > MAX_DEADLINE_NS) {
            return failure("admin_native_deadline");
        }
        let (Some(cookie), Some(csrf)) = ((self.random)(), (self.random)()) else {
            return failure("admin_launch_unavailable");
        };
        let minted = {
            let mut secrets = self.secrets();
            if now().is_none_or(|now| now >= deadline_ns) {
                return failure("admin_native_deadline");
            }
            secrets.sessions.create(&cookie, &csrf, (self.clock)())
        };
        match NativeAdminSessionSecret::new(minted.cookie, minted.csrf) {
            Ok(session) => ControlResponse::AdminNativeOpened {
                session,
                service_instance: self.instance,
            },
            Err(_) => failure("admin_launch_unavailable"),
        }
    }

    /// Original custody for the owner-pipe writer of this exact native reply.
    /// Lookup is not the policy cut; the caller must poll its guard around IO.
    pub fn native_delivery(
        &self,
        session: &NativeAdminSessionSecret,
        request_id: Incarnation,
    ) -> anyhow::Result<NativeDelivery> {
        anyhow::ensure!(
            self.native_valid(session),
            "native Admin session invalid before delivery"
        );
        let key = (secrets::digest(session.cookie()), request_id);
        let requests = self
            .native
            .lock()
            .map_err(|_| anyhow::anyhow!("native Admin custody unavailable"))?;
        let entry = requests
            .entries
            .get(&key)
            .ok_or_else(|| anyhow::anyhow!("native Admin original custody missing"))?;
        // The writer itself judges the deadline of a Find or Read, which has a
        // reply for it.
        anyhow::ensure!(
            (entry.expiry.is_some() || now().is_some_and(|now| now < entry.deadline))
                && entry.phase.load(Ordering::Acquire) < 2,
            "native Admin original deadline/cancellation before delivery"
        );
        anyhow::ensure!(
            entry
                .session
                .as_ref()
                .is_some_and(|permit| permit.valid((self.clock)())),
            "native Admin original session permit expired"
        );
        let context = entry
            .read_context
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("native Admin original read context missing"))?;
        anyhow::ensure!(
            !context.cancellation().is_cancelled(),
            "native Admin original read canceled"
        );
        Ok(NativeDelivery {
            context: context.clone(),
            expiry: entry.expiry.clone(),
        })
    }

    /// Runs the very same operation admission, confirmation, key custody and
    /// result projection as HTTP. `dispatch` is the service's direct canonical
    /// handler, avoiding a nested owner-pipe admission while it owns this call.
    #[allow(clippy::too_many_arguments)]
    pub async fn native_call(
        &self,
        session: NativeAdminSessionSecret,
        request_id: Incarnation,
        operation: String,
        body: Box<serde_json::value::RawValue>,
        deadline_ns: u64,
        dispatch: NativeDispatch,
        live_service: NativeServiceLive,
    ) -> ControlResponse {
        let permit =
            self.secrets()
                .sessions
                .native_permit(session.cookie(), session.csrf(), (self.clock)());
        let Some(permit) = permit else {
            return self
                .native_reply(refusal(AdminCode::AdminSessionInvalid))
                .await;
        };
        if !live_service() {
            return self.native_reply(refusal(AdminCode::ServiceDraining)).await;
        }
        if body.get().len() > MAX_BODY_BYTES {
            return failure("admin_native_request_too_large");
        }
        let Some(timestamp) =
            now().filter(|now| *now < deadline_ns && deadline_ns - *now <= MAX_DEADLINE_NS)
        else {
            return failure("admin_native_deadline");
        };
        let read_context =
            match airk_host::read_attempt::decode(airk_core::read_attempt::ReadAttemptBudget {
                schema: 1,
                request_id,
                clock: if cfg!(windows) {
                    airk_core::read_attempt::ReadClock::WindowsPerformanceCounter
                } else {
                    airk_core::read_attempt::ReadClock::UnixMonotonic
                },
                expires_monotonic_ns: deadline_ns,
                remaining_ns: deadline_ns.saturating_sub(timestamp),
                native_retry_expires_monotonic_ns: None,
            }) {
                Ok(context) => context,
                Err(_) => return failure("admin_native_deadline"),
            };
        // The saved context is the one that the grant, the read and each chunk
        // of the reply use, so it has the operation's own limit from the start.
        let (read_context, expiry) = match called_tool(body.get())
            .filter(|tool| airk_mcp::read_attempt::evidence_limit(tool).is_some())
        {
            Some(tool) => {
                let Some(expiry) = expiry(&operation).await else {
                    return failure("admin_native_outcome_unknown");
                };
                (read_context.within_operation(&tool), Some(expiry))
            }
            None => (read_context, None),
        };
        let read_context = match &self.delivery_guard_factory {
            Some(factory) => read_context.with_delivery_guard_factory(factory.clone()),
            None => read_context,
        };
        let key = (secrets::digest(session.cookie()), request_id);
        let phase = Arc::new(AtomicU8::new(0));
        let _reservation = {
            let mut requests = self.native.lock().unwrap_or_else(|e| e.into_inner());
            requests.purge(timestamp);
            // Completed/cancelled identifiers remain tombstones until their
            // original deadline: duplicate calls cannot re-execute an effect.
            if requests.entries.contains_key(&key) {
                return failure("admin_native_outcome_unknown");
            }
            if requests.entries.len() >= MAX_REMEMBERED_REQUESTS
                || requests.charged.load(Ordering::Acquire) >= 2
            {
                return failure("admin_native_busy");
            }
            requests.charged.fetch_add(1, Ordering::AcqRel);
            let reservation = Arc::new(Reservation(requests.charged.clone()));
            requests.entries.insert(
                key,
                Entry {
                    read_context: Some(read_context.clone()),
                    deadline: deadline_ns,
                    phase: phase.clone(),
                    body: None,
                    reservation: Some(reservation.clone()),
                    session: Some(permit.clone()),
                    expiry: expiry.clone(),
                },
            );
            reservation
        };
        let clock = self.clock.clone();
        let admission_permit = permit.clone();
        let admission_clock = self.clock.clone();
        let dispatch_phase = phase.clone();
        let dispatch_live = live_service.clone();
        let check: NativeDispatchCheck = Arc::new(move || {
            if !dispatch_live() {
                return Err("service_draining");
            }
            if now().is_none_or(|now| now >= deadline_ns) {
                return Err("admin_native_deadline");
            }
            if dispatch_phase.load(Ordering::Acquire) >= 2 {
                return Err("admin_native_cancelled");
            }
            if !permit.valid(clock()) {
                return Err("admin_session_invalid");
            }
            if now().is_none_or(|now| now >= deadline_ns) {
                return Err("admin_native_deadline");
            }
            if dispatch_phase.load(Ordering::Acquire) >= 2 {
                return Err("admin_native_cancelled");
            }
            Ok(())
        });
        let dispatch_phase = phase.clone();
        let guarded: Dispatch = Arc::new(move |method| {
            let dispatch = dispatch.clone();
            let check = check.clone();
            let phase = dispatch_phase.clone();
            Box::pin(async move {
                check().map_err(anyhow::Error::msg)?;
                let prior = phase.compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire);
                anyhow::ensure!(matches!(prior, Ok(0) | Err(1)), "native Admin cancelled");
                dispatch(method, check).await
            })
        });
        let admission_phase = phase.clone();
        // Selected reads bypass the generic dispatch closure, so bind its
        // original native parent explicitly, including the same cancellation.
        let selection_reader = self.selection_reader.as_ref().map(|reader| {
            let reader = reader.clone();
            let parent = read_context.clone();
            Arc::new(move |mut read: SelectedRead| {
                let reader = reader.clone();
                let parent = read.parent_context.take().map_or_else(
                    || parent.clone(),
                    |earlier| parent.narrowed(earlier.deadline()),
                );
                read.parent_context = Some(parent);
                Box::pin(async move { reader(read).await })
                    as Pin<Box<dyn Future<Output = ControlResponse> + Send>>
            }) as SelectionReader
        });
        let view = Self {
            dispatch: guarded,
            instance: self.instance,
            clock: self.clock.clone(),
            random: self.random.clone(),
            secrets: self.secrets.clone(),
            native: self.native.clone(),
            scope_check: self.scope_check.clone(),
            selection: self.selection.clone(),
            selection_reader,
            scoped_log_reader: self.scoped_log_reader.clone(),
            browser_access: Default::default(),
            browser_catalog: self.browser_catalog.clone(),
            browser_evidence: None,
            delivery_guard_factory: self.delivery_guard_factory.clone(),
            read_parent: Some(read_context.clone()),
            native_admission: Some(Arc::new(move || {
                if !live_service() {
                    Err(AdminCode::ServiceDraining)
                } else if !admission_permit.valid(admission_clock()) {
                    Err(AdminCode::AdminSessionInvalid)
                } else if admission_phase.load(Ordering::Acquire) >= 2
                    || now().is_none_or(|now| now >= deadline_ns)
                {
                    Err(AdminCode::AdminInternal)
                } else {
                    Ok(())
                }
            })),
        };
        let prepared = async {
            // This read has its own request type, so the generic call has no handler for it.
            let reply = if operation == contract::local::INDEX_STATUS_OPERATION {
                view.index_status(body.get().as_bytes()).await
            } else {
                view.call(
                    &operation,
                    Some(session.cookie()),
                    http_body_util::Full::new(Bytes::copy_from_slice(body.get().as_bytes())),
                    SelectedReadCaller::NativeOwner,
                )
                .await
            };
            let response = reply.unwrap_or_else(refusal);
            if phase.load(Ordering::Acquire) >= 2 || now().is_none_or(|now| now >= deadline_ns) {
                return None;
            }
            Some((response.status().as_u16(), collect(response).await?))
        };
        // A Find or Read ends at its own limit, prepared or not.
        let prepared = match expiry {
            None => prepared.await,
            Some(expiry) => {
                match tokio::time::timeout_at(read_context.deadline().into(), prepared).await {
                    Ok(prepared) => prepared,
                    Err(_) if phase.load(Ordering::Acquire) >= 2 => None,
                    Err(_) => {
                        self.native_finish_failed(&key);
                        return ControlResponse::AdminNativeChunk { chunk: expiry };
                    }
                }
            }
        };
        let Some((status, bytes)) = prepared else {
            self.native_finish_failed(&key);
            return failure("admin_native_outcome_unknown");
        };
        let mut requests = self.native.lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = requests.entries.get_mut(&key) else {
            return failure("admin_native_outcome_unknown");
        };
        if phase.load(Ordering::Acquire) >= 2
            || (!entry.expired() && now().is_none_or(|now| now >= deadline_ns))
        {
            entry.reservation = None;
            return failure("admin_native_outcome_unknown");
        }
        if !entry
            .session
            .as_ref()
            .is_some_and(|permit| permit.valid((self.clock)()))
        {
            entry.body = None;
            entry.reservation = None;
            return failure("admin_session_invalid");
        }
        entry.body = Some(Reply {
            status,
            bytes,
            next: 0,
        });
        requests.chunk(&key, 0, (self.clock)())
    }

    async fn native_reply(&self, response: HttpResponse) -> ControlResponse {
        match whole(response).await {
            Some(chunk) => ControlResponse::AdminNativeChunk { chunk },
            None => failure("admin_native_outcome_unknown"),
        }
    }
    fn native_finish_failed(&self, key: &RequestId) {
        if let Some(entry) = self
            .native
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .get_mut(key)
        {
            entry.body = None;
            entry.reservation = None;
        }
    }
    pub fn native_read(
        &self,
        session: NativeAdminSessionSecret,
        request_id: Incarnation,
        offset: u64,
    ) -> ControlResponse {
        if !self.native_valid(&session) {
            return failure("admin_session_invalid");
        }
        let Some(timestamp) = now() else {
            return failure("admin_native_deadline");
        };
        let mut requests = self.native.lock().unwrap_or_else(|e| e.into_inner());
        requests.purge(timestamp);
        requests.chunk(
            &(secrets::digest(session.cookie()), request_id),
            offset,
            (self.clock)(),
        )
    }
    pub fn native_cancel(
        &self,
        session: NativeAdminSessionSecret,
        request_id: Incarnation,
    ) -> ControlResponse {
        if !self.native_valid(&session) {
            return failure("admin_session_invalid");
        }
        let Some(timestamp) = now() else {
            return failure("admin_native_deadline");
        };
        let mut requests = self.native.lock().unwrap_or_else(|e| e.into_inner());
        requests.purge(timestamp);
        let key = (secrets::digest(session.cookie()), request_id);
        if let Some(entry) = requests.entries.get_mut(&key) {
            cancel_entry(entry);
            entry.body = None;
            entry.reservation = None;
        } else if requests.entries.len() < MAX_REMEMBERED_REQUESTS {
            // The I2 client deadline is at most 120 s. Cancellation can race
            // owner-pipe delivery, so keep a no-dispatch tombstone for that span.
            requests.entries.insert(
                key,
                Entry {
                    read_context: None,
                    deadline: timestamp.saturating_add(MAX_DEADLINE_NS),
                    phase: Arc::new(AtomicU8::new(2)),
                    body: None,
                    reservation: None,
                    session: None,
                    expiry: None,
                },
            );
        } else {
            return failure("admin_native_busy");
        }
        ControlResponse::AdminNativeCancelled {}
    }
    pub fn native_close(&self, session: NativeAdminSessionSecret) -> ControlResponse {
        if !self.native_valid(&session) {
            return failure("admin_session_invalid");
        }
        self.secrets().sessions.remove(session.cookie());
        let cookie = secrets::digest(session.cookie());
        self.native
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entries
            .retain(|(owner, _), entry| {
                if owner == &cookie {
                    cancel_entry(entry);
                    false
                } else {
                    true
                }
            });
        ControlResponse::AdminNativeClosed {}
    }
}
/// A short response as one complete chunk.
async fn whole(response: HttpResponse) -> Option<NativeAdminChunk> {
    let http_status = response.status().as_u16();
    let data = collect(response).await?;
    Some(NativeAdminChunk {
        http_status,
        total_bytes: data.len() as u64,
        offset: 0,
        data,
        done: true,
    })
}
async fn collect(response: HttpResponse) -> Option<Vec<u8>> {
    let mut body = response.into_body();
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        if let Ok(data) = frame.ok()?.into_data() {
            if bytes.len().checked_add(data.len())? > MAX_RESPONSE_BYTES as usize {
                return None;
            }
            bytes.extend_from_slice(&data);
        }
    }
    (!bytes.is_empty()).then_some(bytes)
}

#[cfg(test)]
mod tests;

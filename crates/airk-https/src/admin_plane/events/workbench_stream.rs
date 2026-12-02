// SPDX-License-Identifier: Apache-2.0
//! Workbench observations on the existing bounded Admin NDJSON body.
use super::*;
use crate::admin_plane::workbench::{Access, Cursor};
use WorkbenchStreamResync as End;
use airk_core::service_events::workbench::{WorkbenchEventPosition, WorkbenchEventScope};
use contract::workbench_events::{WorkbenchEventSubscription, WorkbenchReplayStart};

#[derive(Clone)]
pub(super) struct Watch {
    access: Access,
    scope: WorkbenchEventScope,
    generation: Incarnation,
    grant: Option<SelectionScopeRef>,
    clock: Clock,
    secrets: Arc<Mutex<Secrets>>,
    cookie: String,
    selection: Option<SelectionAuthority>,
    native_admission: Option<Arc<dyn Fn() -> Result<(), AdminCode> + Send + Sync>>,
}

impl Watch {
    pub(super) fn end(&self, session_state: u8) -> Option<End> {
        match session_state {
            1 => return Some(End::SessionExpired),
            2 => return Some(End::SessionEnded),
            3 => return Some(End::ServiceRestarted),
            _ => {}
        }
        if self
            .native_admission
            .as_ref()
            .is_some_and(|check| check().is_err())
        {
            return Some(End::ServiceRestarted);
        }
        if !self.access.live() {
            return Some(End::OwnerEnded);
        }
        if let Some(grant) = self.grant {
            let current = guarded(&self.secrets, self.selection.as_ref())
                .sessions
                .grant(&self.cookie, (self.clock)())
                .and_then(|grant| grant.selection_ref);
            if current != Some(grant) {
                return Some(End::ScopeEnded);
            }
        }
        if !self.access.source.scope_live(&self.scope, self.grant) {
            return Some(End::ScopeEnded);
        }
        None
    }

    fn end_for_permit(&self, lease: &AtomicU8) -> Option<End> {
        guarded(&self.secrets, self.selection.as_ref())
            .sessions
            .stream_live(&self.cookie, (self.clock)());
        self.end(lease.load(Ordering::SeqCst))
    }
}

pub(in crate::admin_plane) fn open_workbench(
    plane: &AdminPlane,
    cookie: &str,
    access: Access,
    request: WorkbenchEventSubscription,
) -> Result<HttpResponse, AdminCode> {
    plane.require_native_admission()?;
    let (scope, cursor, current) = match request {
        WorkbenchEventSubscription::Resume(request) => (request.scope, Some(request.cursor), false),
        WorkbenchEventSubscription::Start(request) => (
            request.scope,
            None,
            request.start_at == Some(WorkbenchReplayStart::Current),
        ),
    };
    let now = (plane.clock)();
    let (grant, generation) = match scope {
        WorkbenchEventScope::Turn { .. } => (None, access.source.owner_id()),
        WorkbenchEventScope::Trail { .. } => {
            let grant = plane
                .secrets()
                .sessions
                .grant(cookie, now)
                .and_then(|grant| grant.selection_ref)
                .ok_or(AdminCode::AdminSessionInvalid)?;
            (Some(grant), plane.instance)
        }
    };
    if !access.live() || !access.source.scope_live(&scope, grant) {
        return Err(AdminCode::AdminSessionInvalid);
    }
    let (lease, position, wait) = {
        let mut secrets = plane.secrets();
        if secrets.active_streams >= contract::MAX_STREAMS {
            return Err(AdminCode::AdminStreamLimit);
        }
        let position = cursor
            .and_then(|cursor| secrets.sessions.workbench_cursor(cookie, cursor, now))
            .filter(|cursor| {
                Arc::ptr_eq(&access.lease, &cursor.lease)
                    && cursor.grant == grant
                    && cursor.position.scope == scope
                    && cursor.position.source_generation == generation
            })
            .map(|cursor| cursor.position);
        let (lease, _, _) = secrets.sessions.reserve_stream(cookie, None, now)?;
        secrets.active_streams += 1;
        (lease, position, secrets.event_wait.clone())
    };
    let permit = Permit {
        secrets: plane.secrets.clone(),
        cookie: cookie.into(),
        lease: lease.clone(),
        selection: plane.selection.clone(),
    };
    let watch = Watch {
        access,
        scope,
        generation,
        grant,
        clock: plane.clock.clone(),
        secrets: plane.secrets.clone(),
        cookie: cookie.into(),
        selection: plane.selection.clone(),
        native_admission: plane.native_admission.clone(),
    };
    let lost = cursor.is_some() && position.is_none();
    let queued = Arc::new(AtomicUsize::new(0));
    let terminal: Terminal = Arc::new(Mutex::new(None));
    let (sender, receiver) = mpsc::channel(contract::STREAM_BUFFER_EVENTS);
    let producer = Producer {
        watch: watch.clone(),
        lease,
        queued: queued.clone(),
        sender,
        random: plane.random.clone(),
    };
    let ending = terminal.clone();
    let task = tokio::spawn(async move {
        let end = if lost {
            Some(End::CursorUnavailable)
        } else {
            producer.run(position, current, wait).await.err()
        };
        if let Some(end) = end {
            record_terminal(&ending, StreamEnd::Workbench(end));
        }
        // Keep the sender alive until the terminal reason is visible to the body.
        drop(producer);
    });
    let body = StreamBody {
        receiver,
        queued,
        terminal,
        workbench: Some(watch),
        permit: Some(permit),
        clock: plane.clock.clone(),
        task: task.abort_handle(),
        stage: 0,
    };
    let mut response = Response::builder().status(200);
    for (name, value) in contract::response_headers(ResponseKind::Events) {
        response = response.header(name, value);
    }
    response
        .body(body.boxed())
        .map_err(|_| AdminCode::AdminInternal)
}

struct Producer {
    watch: Watch,
    lease: Arc<AtomicU8>,
    queued: Arc<AtomicUsize>,
    sender: mpsc::Sender<Bytes>,
    random: Random,
}

impl Producer {
    fn queue(
        &self,
        position: WorkbenchEventPosition,
        make_line: impl FnOnce(Incarnation) -> WorkbenchStreamLine,
    ) -> Result<bool, End> {
        if let Some(end) = self.watch.end_for_permit(&self.lease) {
            return Err(end);
        }
        let permit = match self.sender.try_reserve() {
            Ok(permit) => permit,
            Err(mpsc::error::TrySendError::Closed(())) => return Ok(false),
            Err(mpsc::error::TrySendError::Full(())) => return Err(End::Overflow),
        };
        let token = mutations::identity(&self.random).map_err(|_| End::NativeGap)?;
        let event_line = make_line(token);
        airk_core::index_catalog::encoded_size(&event_line, contract::STREAM_BUFFER_BYTES - 1)
            .map_err(|_| End::Overflow)?;
        let bytes = line(event_line);
        let len = bytes.len();
        let previous = self.queued.fetch_add(len, Ordering::SeqCst);
        if previous.saturating_add(len) > contract::STREAM_BUFFER_BYTES {
            self.queued.fetch_sub(len, Ordering::SeqCst);
            return Err(End::Overflow);
        }
        let cursor = Cursor {
            lease: self.watch.access.lease.clone(),
            grant: self.watch.grant,
            position,
        };
        let registered = guarded(&self.watch.secrets, self.watch.selection.as_ref())
            .sessions
            .store_workbench_cursor(&self.watch.cookie, token, cursor, (self.watch.clock)());
        if registered.is_err() {
            self.queued.fetch_sub(len, Ordering::SeqCst);
            return Err(self
                .watch
                .end_for_permit(&self.lease)
                .unwrap_or(End::SessionEnded));
        }
        permit.send(bytes);
        Ok(true)
    }

    async fn run(
        &self,
        mut position: Option<WorkbenchEventPosition>,
        mut current: bool,
        wait: Option<Wait>,
    ) -> Result<(), End> {
        let clock = &self.watch.clock;
        let started = clock();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(contract::STREAM_SECONDS);
        loop {
            if let Some(end) = self.watch.end_for_permit(&self.lease) {
                return Err(end);
            }
            if clock().saturating_sub(started) >= contract::STREAM_SECONDS * 1000 {
                return Ok(());
            }
            let query = WorkbenchRead {
                scope: self.watch.scope.clone(),
                grant: self.watch.grant,
                position: position.clone(),
                current,
            };
            let Ok(page) =
                tokio::time::timeout_at(deadline, self.watch.access.source.read(query)).await
            else {
                return Ok(());
            };
            let page = page?;
            page.validate(
                &self.watch.scope,
                self.watch.generation,
                position.as_ref(),
                current,
            )
            .map_err(|_| End::NativeGap)?;
            if page.gap {
                return Err(End::NativeGap);
            }
            if current {
                let snapshot = page.snapshot.ok_or(End::NativeGap)?;
                if !self.queue(page.tail.clone(), |cursor| {
                    WorkbenchStreamLine::Checkpoint { cursor, snapshot }
                })? {
                    return Ok(());
                }
                current = false;
            }
            for event in page.events {
                let after = event
                    .scoped_sequence(&self.watch.scope, self.watch.generation)
                    .map_err(|_| End::NativeGap)?;
                if !self.queue(
                    WorkbenchEventPosition {
                        after,
                        ..page.tail.clone()
                    },
                    |cursor| WorkbenchStreamLine::Event { cursor, event },
                )? {
                    return Ok(());
                }
            }
            if let Some(next) = page.next {
                position = Some(next);
                continue;
            }
            let mut tail = page.tail;
            if let Some(through) = position.as_ref().and_then(|position| position.through) {
                // A later observation can expose a newer native tail while
                // this page was still pinned to the previous snapshot.
                tail.after = through;
            }
            position = Some(tail);
            let poll = async {
                if let Some(wait) = &wait {
                    wait().await;
                } else {
                    tokio::time::sleep(Duration::from_millis(contract::EVENT_POLL_MS)).await;
                }
            };
            if tokio::time::timeout_at(deadline, poll).await.is_err() {
                return Ok(());
            }
        }
    }
}

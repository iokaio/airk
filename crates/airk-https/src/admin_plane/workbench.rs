// SPDX-License-Identifier: Apache-2.0
//! Workbench bootstrap custody and the protected observation provider.
use super::*;
use airk_core::service_events::workbench::{
    WorkbenchEventPage, WorkbenchEventPosition, WorkbenchEventScope,
};
use contract::workbench_events::{
    WORKBENCH_PAGE_HEADER, WORKBENCH_PAGE_LEASE_MS, WorkbenchPageBootstrapRequest,
    WorkbenchPageBootstrapResult, WorkbenchPageRenewRequest, WorkbenchPageRenewResult,
    WorkbenchStreamResync,
};
use std::{net::SocketAddr, time::Instant};
use subtle::ConstantTimeEq;

/// Observations from the accepted HTTP connection, never from the request body.
#[derive(Clone, Copy)]
pub struct WorkbenchPeer {
    pub client: SocketAddr,
    pub listener: SocketAddr,
}

/// The trusted launcher retains this exact lifetime in its native owner.
pub struct WorkbenchPageLease(Mutex<Option<Instant>>);

impl WorkbenchPageLease {
    fn new() -> Self {
        Self(Mutex::new(Some(Self::deadline())))
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_millis(WORKBENCH_PAGE_LEASE_MS)
    }

    pub fn is_live(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .is_some_and(|deadline| Instant::now() < deadline)
    }

    fn renew(&self) -> bool {
        let mut expiry = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if expiry.is_none_or(|deadline| Instant::now() >= deadline) {
            return false;
        }
        *expiry = Some(Self::deadline());
        true
    }

    fn revoke(&self) {
        *self.0.lock().unwrap_or_else(|error| error.into_inner()) = None;
    }

    #[cfg(test)]
    pub(super) fn test_deadline(&self) -> Option<Instant> {
        *self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    #[cfg(test)]
    pub(super) fn set_test_deadline(&self, deadline: Instant) {
        *self.0.lock().unwrap_or_else(|error| error.into_inner()) = Some(deadline);
    }
}

/// The native provider holds the original checked launcher and host generation.
/// Its synchronous observations must not block or call back into Admin.
pub trait WorkbenchPageSource: Send + Sync {
    fn owner_id(&self) -> Incarnation;
    fn is_live(&self) -> bool;
    fn admits_peer(&self, peer: WorkbenchPeer) -> bool;
    /// Validate the exact host scope or current admitted 1D grant and privacy.
    fn scope_live(&self, scope: &WorkbenchEventScope, grant: Option<SelectionScopeRef>) -> bool;
    /// Observe a bounded page. This interface has no mutation or permission method.
    fn read(
        &self,
        query: WorkbenchRead,
    ) -> Pin<Box<dyn Future<Output = Result<WorkbenchEventPage, WorkbenchStreamResync>> + Send>>;
}

pub struct WorkbenchRead {
    pub scope: WorkbenchEventScope,
    pub grant: Option<SelectionScopeRef>,
    pub position: Option<WorkbenchEventPosition>,
    pub current: bool,
}

pub type WorkbenchLauncher = Arc<
    dyn Fn(
            WorkbenchPeer,
            Arc<WorkbenchPageLease>,
        ) -> Result<Arc<dyn WorkbenchPageSource>, AdminCode>
        + Send
        + Sync,
>;

#[derive(Clone)]
pub(super) struct Access {
    pub(super) source: Arc<dyn WorkbenchPageSource>,
    pub(super) lease: Arc<WorkbenchPageLease>,
}

#[derive(Clone)]
pub(super) struct Cursor {
    pub(super) lease: Arc<WorkbenchPageLease>,
    pub(super) grant: Option<SelectionScopeRef>,
    pub(super) position: WorkbenchEventPosition,
}

impl Access {
    pub(super) fn live(&self) -> bool {
        if !self.lease.is_live() {
            return false;
        }
        if self.source.is_live() {
            return true;
        }
        self.lease.revoke();
        false
    }
}

struct Page {
    lease: Arc<WorkbenchPageLease>,
    secret: [u8; 32],
    state: PageState,
}

enum PageState {
    Reserving,
    Prepared(Arc<dyn WorkbenchPageSource>),
    Bound(Arc<dyn WorkbenchPageSource>),
}

impl Drop for Page {
    fn drop(&mut self) {
        self.lease.revoke();
    }
}

#[derive(Default)]
pub(super) struct Pages(Vec<Page>);

impl Pages {
    pub(super) fn prune(&mut self) {
        self.0.retain(|page| {
            page.lease.is_live()
                && match &page.state {
                    PageState::Reserving => true,
                    PageState::Prepared(source) | PageState::Bound(source) => source.is_live(),
                }
        });
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn reserve(&mut self, secret: [u8; 32]) -> Arc<WorkbenchPageLease> {
        let lease = Arc::new(WorkbenchPageLease::new());
        self.0.push(Page {
            lease: lease.clone(),
            secret,
            state: PageState::Reserving,
        });
        lease
    }

    fn reservation(&mut self, lease: &Arc<WorkbenchPageLease>) -> Option<&mut Page> {
        self.0
            .iter_mut()
            .find(|page| Arc::ptr_eq(&page.lease, lease) && lease.is_live())
    }

    fn attach(
        &mut self,
        lease: &Arc<WorkbenchPageLease>,
        source: Arc<dyn WorkbenchPageSource>,
    ) -> bool {
        let Some(page) = self.reservation(lease) else {
            return false;
        };
        if !matches!(page.state, PageState::Reserving) || !page.lease.renew() {
            return false;
        }
        page.state = PageState::Prepared(source);
        true
    }

    fn access(&self, secret: &str, bound: bool) -> Option<Access> {
        if !contract::is_secret_text(secret) {
            return None;
        }
        let digest = secrets::digest(secret);
        self.0.iter().find_map(|page| {
            if !bool::from(page.secret.ct_eq(&digest)) || !page.lease.is_live() {
                return None;
            }
            let source = match &page.state {
                PageState::Prepared(source) if !bound => source,
                PageState::Bound(source) if bound => source,
                _ => return None,
            };
            Some(Access {
                lease: page.lease.clone(),
                source: source.clone(),
            })
        })
    }

    fn bind(&mut self, access: &Access, bootstrap: &str, credential: [u8; 32]) -> bool {
        let Some(page) = self.reservation(&access.lease) else {
            return false;
        };
        if !matches!(page.state, PageState::Prepared(_))
            || !bool::from(page.secret.ct_eq(&secrets::digest(bootstrap)))
            || !page.lease.renew()
        {
            return false;
        }
        page.secret = credential;
        page.state = PageState::Bound(access.source.clone());
        true
    }
}

pub(super) fn page_access(
    plane: &AdminPlane,
    cookie: &str,
    headers: &HeaderMap,
    peer: WorkbenchPeer,
) -> Result<Access, AdminCode> {
    let header = headers.get_all(WORKBENCH_PAGE_HEADER);
    let mut values = header.iter();
    let Some(text) = values.next().and_then(|value| value.to_str().ok()) else {
        return Err(AdminCode::AdminSessionInvalid);
    };
    if values.next().is_some() {
        return Err(AdminCode::AdminSessionInvalid);
    }
    let access = plane
        .secrets()
        .sessions
        .workbench_pages(cookie, (plane.clock)())
        .and_then(|pages| pages.access(text, true))
        .ok_or(AdminCode::AdminSessionInvalid)?;
    if !access.live() || !access.source.admits_peer(peer) {
        return Err(AdminCode::AdminSessionInvalid);
    }
    Ok(access)
}

fn secret(plane: &AdminPlane) -> Result<String, AdminCode> {
    (plane.random)()
        .map(|bytes| secrets::secret_text(&bytes))
        .ok_or(AdminCode::AdminInternal)
}

pub(super) fn bootstrap(
    plane: &AdminPlane,
    cookie: &str,
    peer: WorkbenchPeer,
    body: &[u8],
) -> Result<HttpResponse, AdminCode> {
    let launcher = plane
        .workbench_launcher
        .as_ref()
        .ok_or(AdminCode::NotYetServed)?;
    plane.require_native_admission()?;
    let request = serde_json::from_slice(body).map_err(|_| AdminCode::AdminMalformedRequest)?;
    let result = match request {
        WorkbenchPageBootstrapRequest::Prepare {} => {
            let bootstrap = secret(plane)?;
            let lease = plane.secrets().sessions.reserve_workbench_page(
                cookie,
                secrets::digest(&bootstrap),
                (plane.clock)(),
            )?;
            let source = match launcher(peer, lease.clone()) {
                Ok(source) if source.is_live() && source.admits_peer(peer) => source,
                result => {
                    lease.revoke();
                    return Err(result.err().unwrap_or(AdminCode::AdminSessionInvalid));
                }
            };
            let attached = plane
                .secrets()
                .sessions
                .workbench_pages(cookie, (plane.clock)())
                .is_some_and(|pages| pages.attach(&lease, source));
            if !attached {
                lease.revoke();
                return Err(AdminCode::AdminSessionInvalid);
            }
            WorkbenchPageBootstrapResult::Prepared {
                bootstrap,
                expires_in_ms: WORKBENCH_PAGE_LEASE_MS,
            }
        }
        WorkbenchPageBootstrapRequest::Bind { bootstrap } => {
            let access = plane
                .secrets()
                .sessions
                .workbench_pages(cookie, (plane.clock)())
                .and_then(|pages| pages.access(&bootstrap, false))
                .ok_or(AdminCode::AdminSessionInvalid)?;
            if !access.live() || !access.source.admits_peer(peer) {
                return Err(AdminCode::AdminSessionInvalid);
            }
            let page_credential = secret(plane)?;
            let bound = plane
                .secrets()
                .sessions
                .workbench_pages(cookie, (plane.clock)())
                .is_some_and(|pages| {
                    pages.bind(&access, &bootstrap, secrets::digest(&page_credential))
                });
            if !bound {
                return Err(AdminCode::AdminSessionInvalid);
            }
            WorkbenchPageBootstrapResult::Bound {
                page_credential,
                owner_id: access.source.owner_id(),
                lease_ms: WORKBENCH_PAGE_LEASE_MS,
            }
        }
    };
    reply("workbench.bootstrap", result)
}

pub(super) fn renew(
    plane: &AdminPlane,
    cookie: &str,
    headers: &HeaderMap,
    peer: WorkbenchPeer,
    body: &[u8],
) -> Result<HttpResponse, AdminCode> {
    if plane.workbench_launcher.is_none() {
        return Err(AdminCode::NotYetServed);
    }
    plane.require_native_admission()?;
    serde_json::from_slice::<WorkbenchPageRenewRequest>(body)
        .map_err(|_| AdminCode::AdminMalformedRequest)?;
    let access = page_access(plane, cookie, headers, peer)?;
    // Session revocation drops Page and marks this exact generation dead.
    if !access.lease.renew() {
        return Err(AdminCode::AdminSessionInvalid);
    }
    reply(
        "workbench.renew",
        WorkbenchPageRenewResult::V1 {
            owner_id: access.source.owner_id(),
            lease_ms: WORKBENCH_PAGE_LEASE_MS,
        },
    )
}

fn reply(operation: &str, result: impl serde::Serialize) -> Result<HttpResponse, AdminCode> {
    let value = serde_json::to_value(result).map_err(|_| AdminCode::AdminInternal)?;
    Ok(success(operation, value, None))
}

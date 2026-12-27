// SPDX-License-Identifier: Apache-2.0
//! The status of one index, read under a selection of its own that lasts for
//! the one request.
#[cfg(test)]
mod tests;

use super::*;
use airk_core::agent_scope::CatalogListing;
use contract::local::{self, LocalRequest};
use http_body_util::combinators::BoxBody;

pub type BrowserCatalog = Arc<
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<CatalogListing, &'static str>> + Send>>
        + Send
        + Sync,
>;

/// The tool `airk index status` calls (`airkctl::cli::workbench::index`).
const INDEX_STATUS_TOOL: &str = "airk_status";

struct SelectionHold {
    authority: SelectionAuthority,
    nonce: Incarnation,
}

impl Drop for SelectionHold {
    fn drop(&mut self) {
        (self.authority.revoke)(vec![self.nonce]);
    }
}

struct ScopedBody {
    inner: BoxBody<Bytes, std::convert::Infallible>,
    _scope: Arc<SelectionHold>,
}

impl Body for ScopedBody {
    type Data = Bytes;
    type Error = std::convert::Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        Pin::new(&mut self.inner).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

pub(super) fn transport_facts<'a>(
    facts: &'a RequestFacts,
    uri: &http::Uri,
    peer: Option<&ConnectionPeer>,
) -> LocalRequest<'a> {
    LocalRequest {
        target: &facts.target,
        origin_form: uri.scheme().is_none() && uri.authority().is_none(),
        loopback_connection: peer.is_some_and(ConnectionPeer::is_loopback),
        listener_port: facts.listener_port,
        method: &facts.method,
        host: &facts.host,
        origin: &facts.origin,
        fetch_site: &facts.fetch_site,
        request_header: &facts.request_header,
        content_type: &facts.content_type,
        content_length: facts.content_length,
        upgrade: facts.upgrade,
        peer: facts.peer,
    }
}

impl AdminPlane {
    pub fn with_browser_catalog(mut self, reader: BrowserCatalog) -> Self {
        self.browser_catalog = Some(reader);
        self
    }

    /// The status of one folder for its owner: the canonical
    /// `airk_status` tool read
    /// over a single-index selection of the current catalog, held for this
    /// request only.
    pub(super) async fn index_status(&self, body: &[u8]) -> Result<HttpResponse, AdminCode> {
        use airk_endpoint::admin_contract::Authorization;

        let request = local::decode_object::<local::IndexStatusRequest>(body)?;
        self.require_native_admission()?;
        let operation = local::INDEX_STATUS_OPERATION;
        let table = operations::table().map_err(|_| AdminCode::AdminInternal)?;
        let row = table
            .admin_row(operation)
            .ok_or(AdminCode::AdminOperationUnknown)?;
        if row.method != "IndexStatus"
            || !row.authorization.contains(&Authorization::AdminLocalRead)
        {
            return Err(AdminCode::AdminInternal);
        }
        let catalog = self
            .browser_catalog
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?;
        let listing = match catalog().await {
            Ok(listing) => listing,
            Err("registry_busy") => return Ok(native(operation, ControlResponse::registry_busy())),
            Err(code) => return Ok(native(operation, index_status_refusal(code))),
        };
        let Some(revision) = listing.revision else {
            return Ok(scope_refusal(operation));
        };
        let selection = WindowScopeSelection {
            namespace: listing.namespace,
            expected_catalog_revision: revision,
            index_ids: vec![request.index_id],
            project_ids: vec![],
        };

        let check = self.scope_check.as_ref().ok_or(AdminCode::NotYetServed)?;
        let authority = self.selection.as_ref().ok_or(AdminCode::NotYetServed)?;
        let reader = self
            .selection_reader
            .as_ref()
            .ok_or(AdminCode::NotYetServed)?;
        let parent = airk_mcp::read_attempt::ReadAttemptContext::for_tool(
            INDEX_STATUS_TOOL,
            Default::default(),
        )
        .within_operation(INDEX_STATUS_TOOL);
        let parent = self.read_parent.as_ref().map_or_else(
            || parent.clone(),
            |transport| transport.narrowed(parent.deadline()),
        );
        let context = match &self.delivery_guard_factory {
            Some(factory) => parent.with_delivery_guard_factory(factory.clone()),
            None => parent,
        };
        let (scope_identity, catalog_revision) =
            match check(selection.clone(), Some(context.clone())).await {
                Ok(checked) => checked,
                Err(code) => {
                    return Ok(native(operation, index_status_refusal(&code)));
                }
            };
        let random = (self.random)().ok_or(AdminCode::AdminInternal)?;
        let mut nonce = [0; 16];
        nonce.copy_from_slice(&random[..16]);
        let selection_ref = SelectionScopeRef {
            owner: SelectionOwnerKind::Admin,
            grant_nonce: Incarnation::from_bytes(nonce),
            service_instance: self.instance,
            scope_identity,
            catalog_revision,
        };
        if !(authority.register)(&selection_ref) {
            return Ok(scope_refusal(operation));
        }
        let hold = Arc::new(SelectionHold {
            authority: authority.clone(),
            nonce: selection_ref.grant_nonce,
        });
        // The transport can still be flushing after Hyper has consumed the
        // final frame. Keep the selection on the original delivery context.
        context
            .retain_lifetime_guard(hold.clone())
            .map_err(|_| AdminCode::AdminInternal)?;
        let response = reader(SelectedRead {
            context,
            selection,
            scope_identity,
            selection_ref,
        })
        .await;
        let response = native(operation, response);
        Ok(response.map(|inner| {
            ScopedBody {
                inner,
                _scope: hold,
            }
            .boxed()
        }))
    }
}

fn index_status_refusal(code: &str) -> ControlResponse {
    use airk_core::service::ManagementRetry;
    ManagementRetry::for_catalog_read(code).map_or_else(
        || ControlResponse::Failure { code: code.into() },
        ControlResponse::Retry,
    )
}

fn scope_refusal(operation: &str) -> HttpResponse {
    native(
        operation,
        ControlResponse::Failure {
            code: "scoped_read_unavailable".into(),
        },
    )
}

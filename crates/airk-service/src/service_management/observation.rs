// SPDX-License-Identifier: Apache-2.0
//! Observe committed metadata independently while the mutable registry and
//! coordinator belong to maintenance. Only that owner can reconcile a clock.
use super::{
    CatalogRuntime, ControlMethod, ControlResponse, Envelope, ServiceRegistry, effect_refusal,
    mailbox::Queued, registry_failure_code, registry_request, request_is_read_only,
};
use airk_catalog_control::catalog_admission::NativeCatalogAdmission;
use airk_core::identity::Incarnation;
use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

pub(super) const REPLY_TIMEOUT: Duration = Duration::from_secs(3);

impl Envelope {
    pub(super) fn is_saved_observation(&self) -> bool {
        // A CatalogReceipt can settle a retained native fence and its cleanup.
        // A request for a scoped worker connection also changes live admission.
        matches!(self, Self::Request(method, _, _) if
            request_is_read_only(method) && !matches!(**method, ControlMethod::CatalogReceipt { .. }))
    }
}

pub(super) struct SavedObservations {
    namespace: Result<Incarnation, &'static str>,
    instance: Incarnation,
    gate: Option<NativeCatalogAdmission>,
}

impl SavedObservations {
    pub(super) fn new(
        registry: &anyhow::Result<ServiceRegistry>,
        catalog: Option<&CatalogRuntime>,
        instance: Incarnation,
    ) -> Self {
        let namespace = match registry {
            Ok(registry) => registry.incarnation().map_err(|_| "registry_unavailable"),
            Err(error) => Err(registry_failure_code(error, "registry_unavailable")),
        };
        Self {
            namespace,
            instance,
            gate: catalog.map(|native| native.gate.clone()),
        }
    }

    fn current(&self, registry: &ServiceRegistry, namespace: Incarnation) -> anyhow::Result<bool> {
        if registry.incarnation()? != namespace
            || registry.recorded_service_instance()? != Some(self.instance)
        {
            return Ok(false);
        }
        let Some(gate) = &self.gate else {
            return Ok(true);
        };
        let (namespace, revision) = super::catalog_clock(registry)?;
        Ok(gate
            .catalog_clock()
            .is_some_and(|clock| clock.namespace == namespace && clock.revision == revision))
    }

    /// A changed clock returns the original queued request to its serialized
    /// owner. The saved connection is query-only and has no authority to advance it.
    pub(super) fn serve(
        &self,
        root: &Path,
        queued: Queued,
        pending: &AtomicUsize,
        frozen: bool,
    ) -> Option<Queued> {
        let Envelope::Request(method, _, check) = &queued.request else {
            unreachable!()
        };
        let dispatched = Instant::now();
        let deadline = queued.admitted + REPLY_TIMEOUT;
        let failed = |code: &str| ControlResponse::Failure { code: code.into() };
        let response = if frozen {
            failed("runtime_upgrade_in_progress")
        } else if let Some(refused) = effect_refusal(check.as_ref()) {
            refused
        } else {
            let observed = match self.namespace {
                Err(code) => Ok(Some(failed(code))),
                Ok(namespace) => {
                    ServiceRegistry::with_unchanged_saved_before(root, deadline, |registry| {
                        if !self.current(registry, namespace)? {
                            return Ok(None);
                        }
                        let response = registry_request(registry, root, (**method).clone(), None);
                        Ok(self.current(registry, namespace)?.then_some(response))
                    })
                    .map(Option::flatten)
                }
            };
            match observed {
                Ok(Some(response)) => response,
                Ok(None) => return Some(queued),
                Err(error) if airk_store::service::registry::source_scope_retryable(&error) => {
                    let now = Instant::now();
                    let detail = error.context(format!(
                        "phase=saved_observation queue_ms={} remaining_at_dispatch_ms={} remaining_ms={}",
                        dispatched.saturating_duration_since(queued.admitted).as_millis(),
                        deadline.saturating_duration_since(dispatched).as_millis(),
                        deadline.saturating_duration_since(now).as_millis()
                    ));
                    let _ = airk_host::service_logs::record_service_error(
                        root,
                        "registry_observation",
                        "registry_busy",
                        &detail,
                    );
                    failed("registry_busy")
                }
                Err(_) => return Some(queued),
            }
        };
        let Envelope::Request(_, reply, _) = queued.request else {
            unreachable!()
        };
        pending.fetch_sub(1, Ordering::AcqRel);
        let _ = reply.send(response);
        None
    }
}

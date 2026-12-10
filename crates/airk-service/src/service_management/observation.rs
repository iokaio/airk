// SPDX-License-Identifier: Apache-2.0
//! Observe committed metadata independently while the mutable registry and
//! coordinator belong to maintenance. Only that owner can reconcile a clock.
use super::{
    CatalogRuntime, ControlResponse, Envelope, ServiceRegistry, effect_refusal, mailbox::Queued,
    registry_failure_code, registry_request,
};
use airk_catalog_control::catalog_admission::NativeCatalogAdmission;
use airk_core::identity::Incarnation;
use std::{
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};

impl Envelope {
    pub(super) fn is_saved_observation(&self) -> bool {
        matches!(self, Self::Request(method, _, _) if method.is_saved_registry_observation())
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

    fn current(
        &self,
        registry: &ServiceRegistry,
        namespace: Incarnation,
        catalog_dependent: bool,
    ) -> anyhow::Result<bool> {
        if registry.incarnation()? != namespace
            || registry.recorded_service_instance()? != Some(self.instance)
        {
            return Ok(false);
        }
        let Some(gate) = self.gate.as_ref().filter(|_| catalog_dependent) else {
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
        let deadline = queued.observation_deadline(dispatched);
        let failed = |code: &str| ControlResponse::Failure { code: code.into() };
        let response = if frozen {
            failed("runtime_upgrade_in_progress")
        } else if let Some(refused) = effect_refusal(check.as_ref()) {
            refused
        } else {
            let catalog_dependent = !matches!(method.as_ref(), super::ControlMethod::Job { .. });
            let observed = match self.namespace {
                Err(code) => Ok(Some(failed(code))),
                Ok(namespace) => {
                    let observe = |registry: &mut ServiceRegistry| {
                        if !self.current(registry, namespace, catalog_dependent)? {
                            return Ok(None);
                        }
                        let response = registry_request(registry, root, (**method).clone(), None);
                        Ok(self
                            .current(registry, namespace, catalog_dependent)?
                            .then_some(response))
                    };
                    if catalog_dependent {
                        ServiceRegistry::with_unchanged_saved_before(root, deadline, observe)
                            .map(Option::flatten)
                    } else {
                        // A committed Job is one SQLite row, independent of the catalog clock.
                        ServiceRegistry::with_saved_before(root, Some(deadline), None, observe)
                    }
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
                    ControlResponse::registry_busy()
                }
                Err(error) if error.is::<airk_store::service::registry::RegistryWalRefusal>() => {
                    let refusal = error
                        .downcast_ref::<airk_store::service::registry::RegistryWalRefusal>()
                        .expect("typed WAL refusal");
                    let _ = airk_host::service_logs::record_service_error(
                        root,
                        "registry_observation",
                        refusal.code(),
                        &error,
                    );
                    failed(refusal.code())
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

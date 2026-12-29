// SPDX-License-Identifier: Apache-2.0
//! Observe committed metadata independently while the mutable registry and
//! coordinator belong to maintenance.
use super::{
    CatalogRuntime, ControlMethod, ControlResponse, Envelope, ServiceRegistry, effect_refusal,
    logs_response, mailbox::Queued, registry_error_response, registry_failure_code,
    registry_request, retirement_diagnostic_operation, reviewed_setup, under_look,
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
        matches!(self, Self::Request(method, _, _) | Self::Looked(method, _, _, _)
            if method.is_saved_registry_observation()
                || matches!(method.as_ref(), ControlMethod::Logs { .. } | ControlMethod::CatalogReceipt { .. }))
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

    fn read(
        &self,
        registry: &mut ServiceRegistry,
        root: &Path,
        namespace: Incarnation,
        method: &ControlMethod,
    ) -> anyhow::Result<Option<ControlResponse>> {
        if registry.incarnation()? != namespace
            || registry.recorded_service_instance()? != Some(self.instance)
        {
            return Ok(Some(ControlResponse::Failure {
                code: "service_instance_changed".into(),
            }));
        }
        let response = reviewed_setup(
            self.gate.as_ref(),
            registry_request(registry, root, method.clone(), None),
        );
        if let ControlMethod::CatalogReceipt { caller, key } = method
            && matches!(
                response,
                ControlResponse::CatalogReceipt {
                    receipt: None,
                    fence: None
                }
            )
            && let Some(gate) = &self.gate
        {
            match gate.retained_request(*caller, key) {
                // Store proves no durable receipt. The matching in-memory
                // intent still needs its serialized owner to settle.
                Ok(Some(_)) => return Ok(None),
                Ok(None) => {}
                Err(_) => {
                    return Ok(Some(ControlResponse::Failure {
                        code: "catalog_receipt_outcome_unknown".into(),
                    }));
                }
            }
        }
        Ok(Some(response))
    }

    /// A saved read answers from one committed snapshot. Only a receipt
    /// that requires reconciliation of a retained intent waits for the owner.
    pub(super) fn serve(
        &self,
        root: &Path,
        queued: Queued,
        pending: &AtomicUsize,
        frozen: bool,
    ) -> Option<Queued> {
        let (method, look, check) = match &queued.request {
            Envelope::Request(method, _, check) => (method, None, check),
            Envelope::Looked(method, look, _, check) => (method, Some(look), check),
            _ => unreachable!(),
        };
        let dispatched = Instant::now();
        let deadline = queued.observation_deadline(dispatched, true);
        let failed = |code: &str| ControlResponse::Failure { code: code.into() };
        let response = if frozen {
            failed("runtime_upgrade_in_progress")
        } else if let Some(refused) = effect_refusal(check.as_ref()) {
            refused
        } else if deadline <= Instant::now() {
            ControlResponse::registry_busy()
        } else if let ControlMethod::Logs { limit } = method.as_ref() {
            logs_response(root, *limit)
        } else {
            let observed = match self.namespace {
                Err(code) => Ok(Some(failed(code))),
                Ok(namespace) => {
                    ServiceRegistry::with_saved_snapshot_before(root, deadline, |registry| {
                        under_look(registry, look, |registry| {
                            self.read(registry, root, namespace, method)
                        })
                    })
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
                Err(error) => registry_error_response(
                    root,
                    retirement_diagnostic_operation(method),
                    &error,
                    true,
                ),
            }
        };
        let reply = match queued.request {
            Envelope::Request(_, reply, _) | Envelope::Looked(_, _, reply, _) => reply,
            _ => unreachable!(),
        };
        pending.fetch_sub(1, Ordering::AcqRel);
        let _ = reply.send(response);
        None
    }
}

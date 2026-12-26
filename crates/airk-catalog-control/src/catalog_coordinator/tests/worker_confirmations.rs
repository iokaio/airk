// SPDX-License-Identifier: Apache-2.0
//! What a change knows about a worker that it stopped, while the registry is busy.
use super::*;
use airk_core::{
    catalog_management::{CatalogEntity, CatalogItem},
    catalog_source_change::IndexRetirementReason,
    index_catalog::IndexId,
    service::ProjectBinding,
};
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

/// Its worker leaves when it is asked to. Another connection takes the registry
/// at that moment and keeps it until the test gives it back.
struct Leaving {
    gate: NativeCatalogAdmission,
    worker: WorkerIdentity,
    other: Connection,
    asked: RefCell<usize>,
}

impl CatalogControl for Leaving {
    fn uses_gate(&self, gate: &NativeCatalogAdmission) -> bool {
        self.gate.same_instance(gate)
    }
    fn revoke(&self, _: &FenceTicket, _: &FenceTarget) -> Result<()> {
        anyhow::bail!("fixture has no installed native scopes")
    }
    fn confirm_reaped(&self, _: WorkerIdentity) -> Result<bool> {
        Ok(false)
    }
    fn capture_workers(
        &self,
        ticket: &FenceTicket,
        backing: ProjectBinding,
    ) -> Result<crate::catalog_admission::FencePlan> {
        self.gate
            .capture_retirement_workers(ticket, backing, vec![self.worker])
    }
    fn drain_worker(&self, ticket: &FenceTicket, worker: WorkerIdentity) -> Result<()> {
        *self.asked.borrow_mut() += 1;
        self.gate.begin_worker_drain(ticket, worker)?;
        self.gate.observe_worker_reaped(worker)?;
        self.gate.observe_worker_resources_drained(worker)?;
        self.other.execute_batch("BEGIN IMMEDIATE")?;
        Ok(())
    }
}

/// The worker is asked only once, so the next attempt has to save what is known
/// about it. Otherwise the change stays pending, and so does every later one.
#[test]
fn a_worker_that_left_while_the_registry_was_busy_does_not_hold_up_the_change() -> Result<()> {
    let (root, mut registry, like, _, gate) = fixture()?;
    let store = root.path().join("service-1.4.sqlite3");
    let other = Connection::open(&store)?;
    let id: String = other.query_row("SELECT id FROM index_definitions", [], |row| row.get(0))?;
    let id: IndexId = id.parse()?;
    let detail = registry.catalog_detail(&CatalogEntity::Index { id }, None)?;
    let Some(CatalogItem::Index(index)) = detail.item else {
        anyhow::bail!("fixture index missing");
    };
    let request = CatalogRequest {
        operation: CatalogOperation::RetireIndex {
            id,
            expected_definition_revision: index.definition_revision,
            expected_source_revision: index.source_revision,
            reason: IndexRetirementReason::Explicit,
        },
        ..like
    };
    let preview = registry.catalog_preview(&request)?.identity()?;
    let worker = WorkerIdentity {
        service: Incarnation::from_bytes([1; 16]),
        worker: Incarnation::from_bytes([70; 16]),
        project: index.backing.binding,
        fencing_generation: 1,
    };
    gate.register_worker(worker)?;
    let control = Leaving {
        gate: gate.clone(),
        worker,
        other,
        asked: RefCell::new(0),
    };
    let mut coordinator = CatalogCoordinator::new(gate.clone(), control)?;

    let soon = Instant::now() + Duration::from_secs(2);
    let error = registry
        .with_busy_deadline(soon, |registry| {
            coordinator.apply_fenced(registry, &request, preview)
        })
        .err()
        .context("the busy registry must refuse")?;
    assert!(error.is::<CatalogApplyOutcomeUnknown>(), "{error:?}");
    let pending = (registry.catalog_pending_fence()?).context("the accepted change is kept")?;
    assert_eq!(pending.worker_confirmations, []);

    coordinator.control.other.execute_batch("ROLLBACK")?;
    let receipt = (coordinator.resume_pending(&mut registry)?).context("not finished")?;
    assert_eq!(receipt.request, request);
    assert_eq!(*coordinator.control.asked.borrow(), 1);
    assert!(registry.catalog_pending_fence()?.is_none());
    gate.begin_issue(request.key.namespace, receipt.metadata.catalog_revision)?;
    Ok(())
}

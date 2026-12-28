// SPDX-License-Identifier: Apache-2.0
//! A change that closed the admission and then met a busy registry. Nothing was
//! saved for it, so the reads of every folder go on.
use super::*;
use airk_core::{
    catalog_management::{CatalogEntity, CatalogItem},
    catalog_source_draft::{SourceMutationDraftSelection, SourceMutationSelection},
    index_catalog::{IndexId, PathScope},
    service::ProjectBinding,
};
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

/// Another connection takes the registry when the workers are counted.
pub(super) struct Busy {
    gate: NativeCatalogAdmission,
    other: Connection,
    /// How the other connection takes it.
    lock: Cell<Option<&'static str>>,
    no_census: Cell<bool>,
    no_release: Cell<bool>,
    /// The folders whose watcher is stopped.
    stopped: RefCell<Vec<(ProjectBinding, Incarnation)>>,
}

impl CatalogControl for Busy {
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
        ensure!(!self.no_census.get(), "the workers did not answer");
        if let Some(lock) = self.lock.take() {
            self.other.execute_batch(lock)?;
        }
        self.gate
            .capture_retirement_workers(ticket, backing, Vec::new())
    }
    fn fence_source_policy(&self, project: ProjectBinding, operation: Incarnation) -> Result<()> {
        let mut stopped = self.stopped.borrow_mut();
        ensure!(
            stopped
                .iter()
                .all(|(other, by)| *other != project || *by == operation),
            "stopped by another change"
        );
        if !stopped.contains(&(project, operation)) {
            stopped.push((project, operation));
        }
        Ok(())
    }
    fn release_source_policy(&self, project: ProjectBinding, operation: Incarnation) -> Result<()> {
        ensure!(!self.no_release.get(), "the watcher did not answer");
        (self.stopped.borrow_mut()).retain(|entry| *entry != (project, operation));
        Ok(())
    }
}

/// Holds the registry, and everybody can still read it.
const WRITES: &str = "BEGIN IMMEDIATE";
/// Holds the registry, and nobody else can read it either.
const EVERYTHING: &str = "BEGIN EXCLUSIVE";

pub(super) struct Fixture {
    pub(super) registry: ServiceRegistry,
    pub(super) coordinator: CatalogCoordinator<Busy>,
    pub(super) gate: NativeCatalogAdmission,
    pub(super) index: IndexId,
    pub(super) root: PrivateRuntimeFixture,
}

pub(super) fn busy(lock: Option<&'static str>) -> Result<Fixture> {
    let (root, registry, _, _, gate) = fixture()?;
    // An exclusion is checked against the storage of its folder.
    let namespace = registry.incarnation()?;
    {
        let lease = airk_store::service::ServiceLease::acquire(root.path())?;
        airk_host::install_layout::record_registry_root(&lease, namespace)?;
    }
    let data = root._owner.path().canonicalize()?.join("folder-30-data");
    std::fs::create_dir(&data)?;
    airk_store::service::data_scope::bind(&data, root.path(), namespace)?;
    airk_store::service::collection::Collection::initialize(
        &data,
        (data.with_file_name("folder-30").to_str()).context("fixture folder path")?,
        "folder-30",
        Incarnation::from_bytes([10; 16]),
    )?;
    let other = Connection::open(root.path().join("service-1.4.sqlite3"))?;
    let index: String =
        other.query_row("SELECT id FROM index_definitions", [], |row| row.get(0))?;
    let control = Busy {
        gate: gate.clone(),
        other,
        lock: Cell::new(lock),
        no_census: Cell::new(false),
        no_release: Cell::new(false),
        stopped: RefCell::default(),
    };
    Ok(Fixture {
        registry,
        coordinator: CatalogCoordinator::new(gate.clone(), control)?,
        gate,
        index: index.parse()?,
        root,
    })
}

impl Fixture {
    /// A reviewed exclusion of the file `path`.
    fn exclusion(&mut self, nonce: u8, path: &str) -> Result<(CatalogRequest, Sha256Digest)> {
        self.exclusion_of(nonce, PathScope::Exact, path)
    }

    pub(super) fn exclusion_of(
        &mut self,
        nonce: u8,
        kind: PathScope,
        path: &str,
    ) -> Result<(CatalogRequest, Sha256Digest)> {
        let (namespace, epoch) = self.registry.saved_request_epoch()?;
        let revision = (self.registry.catalog_state()?.context("catalog")?).revision;
        let index = CatalogEntity::Index { id: self.index };
        let Some(CatalogItem::Index(index)) = self.registry.catalog_detail(&index, None)?.item
        else {
            anyhow::bail!("fixture index missing");
        };
        let source = self
            .registry
            .catalog_index_sources(index.backing.binding)?
            .remove(0);
        let draft = crate::catalog_source_change_control::draft(
            &mut self.registry,
            self.root.path(),
            &SourceMutationDraftSelection {
                key: RequestKey {
                    namespace,
                    epoch,
                    nonce: Incarnation::from_bytes([nonce; 16]),
                },
                expected_catalog_revision: revision,
                index_id: self.index,
                change: SourceMutationSelection::TrimPath {
                    source_root_id: source.source_root_id,
                    kind,
                    path: path.into(),
                },
            },
        )?;
        Ok((draft.request, draft.preview_digest))
    }

    /// One turn of the service, which waits at most `wait` for the registry.
    fn turn<T>(
        &mut self,
        wait: Duration,
        turn: impl FnOnce(&mut CatalogCoordinator<Busy>, &mut ServiceRegistry) -> Result<T>,
    ) -> Result<T> {
        let coordinator = &mut self.coordinator;
        self.registry
            .with_busy_deadline(Instant::now() + wait, |registry| {
                turn(coordinator, registry)
            })
    }

    fn refused(&mut self, own: bool, change: &(CatalogRequest, Sha256Digest)) -> anyhow::Error {
        self.turn(Duration::from_millis(100), |coordinator, registry| {
            if own {
                coordinator.apply_own_fenced(registry, &change.0, change.1)
            } else {
                coordinator.apply_fenced(registry, &change.0, change.1)
            }
        })
        .expect_err("the busy registry must refuse")
    }

    /// Whether folders can be read, which every read asks the gate first.
    pub(super) fn reads(&self) -> bool {
        let clock = self.gate.catalog_clock().unwrap();
        self.gate
            .begin_issue(clock.namespace, clock.revision)
            .is_ok()
    }

    fn free(&self) -> Result<()> {
        Ok((self.coordinator.control.other).execute_batch("ROLLBACK")?)
    }

    pub(super) fn stopped(&self) -> usize {
        self.coordinator.control.stopped.borrow().len()
    }
}

#[test]
fn busy_at_prepare_saves_nothing_and_reads_go_on() -> Result<()> {
    for own in [true, false] {
        let mut at = busy(Some(WRITES))?;
        let change = at.exclusion(90, "a.txt")?;
        let error = at.refused(own, &change);
        assert!(error.is::<CatalogApplyRejectedNoEffects>(), "{error:?}");
        assert!(airk_store::service::registry::is_sqlite_contention(&error));
        // The registry is still busy.
        assert!(at.reads(), "the refused change holds up every read");
        assert_eq!(at.stopped(), 0, "the watcher of the folder stays stopped");
        assert!(!at.coordinator.has_pending_cleanup());

        at.free()?;
        assert!(at.registry.catalog_pending_fence()?.is_none());
        // The client was told to try again, and sends the same request.
        at.coordinator
            .apply_fenced(&mut at.registry, &change.0, change.1)?;
        assert_eq!(at.stopped(), 0);
        assert!(at.reads());
    }
    Ok(())
}

/// Nobody can tell yet that nothing was saved. The next turns of the service
/// find it out, without a question from a client.
#[test]
fn busy_at_prepare_and_at_the_proof_ends_with_the_contention() -> Result<()> {
    for (own, repeats) in [(true, false), (false, false), (false, true)] {
        let mut at = busy(Some(EVERYTHING))?;
        let change = at.exclusion(90, "a.txt")?;
        let error = at.refused(own, &change);
        assert!(error.is::<CatalogApplyOutcomeUnknown>(), "{error:?}");
        assert!(!at.reads(), "unknown is not the same as nothing saved");
        let soon = Duration::from_millis(100);
        assert!(at.turn(soon, |at, db| at.resume_pending(db)).is_err());
        assert!(!at.reads());

        at.free()?;
        assert_eq!(at.turn(soon, |at, db| at.resume_pending(db))?, None);
        assert!(at.reads(), "nobody finishes the change");
        assert_eq!(at.stopped(), 0);
        if repeats {
            // The CLI repeats a request whose outcome it does not know.
            at.coordinator
                .apply_fenced(&mut at.registry, &change.0, change.1)?;
            assert!(at.reads());
            continue;
        }
        // A client still learns what became of its own change.
        let answer = CatalogCoordinator::observe_receipt(
            &at.registry,
            Some(&mut at.coordinator),
            change.0.caller,
            &change.0.key,
        )?;
        use airk_core::service::ControlResponse;
        match answer {
            ControlResponse::CatalogReceiptUnprepared { request, .. } if !own => {
                assert_eq!(request, change.0)
            }
            ControlResponse::CatalogReceipt {
                receipt: None,
                fence: None,
            } if own => {}
            _ => anyhow::bail!("another answer"),
        }
        // Whoever knows that nothing was saved cannot save it any more.
        let late = (at.coordinator).apply_fenced(&mut at.registry, &change.0, change.1);
        assert_eq!(late.is_err(), !own);
        if own {
            continue;
        }
        let change = at.exclusion(91, "a.txt")?;
        at.coordinator
            .apply_fenced(&mut at.registry, &change.0, change.1)?;
        assert!(at.reads());
    }
    Ok(())
}

/// A client that asks first opens the admission. The watcher of the folder then
/// goes on as well.
#[test]
fn a_receipt_that_opens_the_admission_does_not_leave_the_watcher_stopped() -> Result<()> {
    let mut at = busy(Some(EVERYTHING))?;
    let change = at.exclusion(90, "a.txt")?;
    at.refused(false, &change);
    at.free()?;
    CatalogCoordinator::observe_receipt(
        &at.registry,
        Some(&mut at.coordinator),
        change.0.caller,
        &change.0.key,
    )?;
    assert!(at.reads());
    assert!(at.coordinator.has_pending_cleanup());
    // The next change of the folder does not have to wait for a turn.
    let change = at.exclusion(91, "a.txt")?;
    at.coordinator
        .apply_fenced(&mut at.registry, &change.0, change.1)?;
    assert_eq!(at.stopped(), 0);
    Ok(())
}

/// The watcher or the workers do not answer for a moment.
#[test]
fn a_failure_before_prepare_or_of_the_release_ends_by_itself() -> Result<()> {
    let mut at = busy(None)?;
    at.coordinator.control.no_census.set(true);
    let change = at.exclusion(90, "a.txt")?;
    let error = at.refused(false, &change);
    assert!(error.is::<CatalogApplyOutcomeUnknown>(), "{error:?}");
    assert!(at.reads());
    assert!(at.coordinator.has_pending_cleanup(), "forgot the watcher");
    at.coordinator.control.no_census.set(false);
    at.coordinator.control.no_release.set(true);
    let soon = Duration::from_millis(100);
    assert!(at.turn(soon, |at, db| at.resume_pending(db)).is_err());
    assert_eq!(at.stopped(), 1);
    at.coordinator.control.no_release.set(false);
    assert_eq!(at.turn(soon, |at, db| at.resume_pending(db))?, None);
    assert_eq!(at.stopped(), 0);
    assert!(!at.coordinator.has_pending_cleanup());

    // The same with a registry that is busy at that moment.
    at.coordinator.control.no_release.set(true);
    at.coordinator.control.lock.set(Some(WRITES));
    let change = at.exclusion(91, "a.txt")?;
    let error = at.refused(false, &change);
    assert!(error.is::<CatalogApplyRejectedNoEffects>(), "{error:?}");
    assert!(at.reads());
    at.free()?;
    at.coordinator.control.no_release.set(false);
    at.turn(soon, |at, db| at.resume_pending(db))?;
    assert_eq!(at.stopped(), 0);
    let change = at.exclusion(92, "a.txt")?;
    at.coordinator
        .apply_fenced(&mut at.registry, &change.0, change.1)?;
    Ok(())
}

/// AIRK tries again each second, for as long as it takes. Its own refused
/// changes must not use up the room for the changes of clients.
#[test]
fn many_refused_attempts_of_airk_leave_room_for_a_change_of_a_client() -> Result<()> {
    let mut at = busy(None)?;
    at.coordinator.control.no_census.set(true);
    for nonce in 100..150 {
        let change = at.exclusion(nonce, "a.txt")?;
        at.refused(true, &change);
        at.coordinator.resume_pending(&mut at.registry)?;
    }
    at.coordinator.control.no_census.set(false);
    let change = at.exclusion(90, "a.txt")?;
    at.coordinator
        .apply_fenced(&mut at.registry, &change.0, change.1)?;
    Ok(())
}

/// Something else than the start of the transaction failed. The client is told
/// that the outcome is unknown, and the next turn settles it all the same, also
/// when the key of the request has expired meanwhile.
#[test]
fn an_unknown_failure_is_settled_by_the_next_turn() -> Result<()> {
    let (root, mut registry, request, preview, gate) = fixture()?;
    let sql = Connection::open(root.path().join("service-1.4.sqlite3"))?;
    let mut coordinator = CatalogCoordinator::new(gate.clone(), NoTargets { gate: gate.clone() })?;
    let error = coordinator
        .apply_with_hook(&mut registry, &request, preview, || {
            sql.execute(
                "UPDATE service_meta SET request_epoch=request_epoch+1 WHERE id=1",
                [],
            )
            .unwrap();
        })
        .err()
        .context("the expired key must refuse")?;
    assert!(!error.is::<CatalogApplyRejectedNoEffects>(), "{error:?}");
    let open = || gate.begin_issue(request.key.namespace, request.expected_catalog_revision);
    assert!(open().is_err());
    assert_eq!(coordinator.resume_pending(&mut registry)?, None);
    open()?;
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! Changes and connections that rest on a look at the registered directories.
use super::*;
use crate::catalog_authority::{OpenConnectRequest, build_open_read_authority};
use airk_core::{
    agent_availability::AgentAvailability,
    catalog_management::{CatalogEntity, CatalogItem},
    index_catalog::IndexId,
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
};
use airk_store::service::registry::{
    catalog::look::{Look, LookMissing, look_here},
    source_scope_retryable,
};

struct Catalog {
    root: PrivateRuntimeFixture,
    registry: ServiceRegistry,
    gate: NativeCatalogAdmission,
    folder: IndexId,
    /// A request of the owner, for its caller and its key.
    like: CatalogRequest,
}

impl Catalog {
    fn new() -> Result<Self> {
        let (root, registry, like, _, gate) = fixture()?;
        let folder: String = Connection::open(root.path().join("service-1.4.sqlite3"))?.query_row(
            "SELECT id FROM index_definitions",
            [],
            |row| row.get(0),
        )?;
        Ok(Self {
            root,
            registry,
            gate,
            folder: folder.parse()?,
            like,
        })
    }

    fn record(&mut self) -> Result<Option<AgentAvailability>> {
        let index_id = self.folder;
        let detail =
            (self.registry).catalog_detail(&CatalogEntity::Availability { index_id }, None)?;
        Ok(match detail.item {
            Some(CatalogItem::Availability(record)) => Some(record),
            _ => None,
        })
    }

    fn enabled(&mut self) -> Result<bool> {
        Ok(self.record()?.is_some_and(|record| record.enabled))
    }

    fn allows(&mut self, nonce: u8, enabled: bool) -> Result<CatalogRequest> {
        let mut request = self.like.clone();
        request.key.nonce = Incarnation::from_bytes([nonce; 16]);
        request.expected_catalog_revision = self.revision()?;
        request.operation = CatalogOperation::SetAgentAvailability {
            id: self.folder,
            expected_revision: self.record()?.map(|record| record.revision),
            enabled,
            exclusions: Vec::new(),
        };
        Ok(request)
    }

    fn revision(&mut self) -> Result<CatalogRevision> {
        Ok((self.registry.catalog_state()?)
            .context("active catalog")?
            .revision)
    }

    fn reviewed(&mut self, request: &CatalogRequest) -> Result<(Sha256Digest, Look)> {
        look_here(&mut self.registry, |registry| {
            let look = registry.look().cloned().context("a look")?;
            Ok((registry.catalog_preview(request)?.identity()?, look))
        })
    }

    fn coordinator(&self) -> Result<CatalogCoordinator<NoTargets>> {
        let gate = self.gate.clone();
        CatalogCoordinator::new(gate.clone(), NoTargets { gate })
    }

    /// Apply `request` under `look`. Its commit fails after it was admitted, so
    /// it stays pending.
    fn left_pending(
        &mut self,
        coordinator: &mut CatalogCoordinator<NoTargets>,
        request: &CatalogRequest,
        digest: Sha256Digest,
        look: &Look,
    ) -> Result<()> {
        let sql = Connection::open(self.root.path().join("service-1.4.sqlite3"))?;
        let failed = self.registry.with_look(look, |registry| {
            coordinator.apply_fenced_after_prepare(registry, request, digest, || {
                sql.execute_batch("BEGIN").unwrap();
                sql.query_row("SELECT revision FROM index_catalog_meta", [], |_| Ok(()))
                    .unwrap();
            })
        });
        assert!(
            (failed.err().context("the commit fails")?).is::<CatalogApplyOutcomeUnknown>(),
            "the change stays pending"
        );
        assert!(self.registry.catalog_pending_fence()?.is_some());
        Ok(())
    }
}

/// A change that lets agents read a folder and that still waits for its commit is
/// finished with the look that it was admitted with. The caller that asks for it
/// again, and one that asks for something else meanwhile, bring no other one.
#[test]
fn a_pending_change_is_finished_with_the_look_of_its_admission() -> Result<()> {
    let mut catalog = Catalog::new()?;
    if catalog.enabled()? {
        let off = catalog.allows(20, false)?;
        let digest = catalog.registry.catalog_preview(&off)?.identity()?;
        catalog
            .coordinator()?
            .apply_fenced(&mut catalog.registry, &off, digest)?;
    }
    let mut coordinator = catalog.coordinator()?;
    let on = catalog.allows(21, true)?;
    // Without a look nothing is reviewed and nothing is prepared.
    let blind = Look::default();
    let early = catalog.allows(23, true)?;
    let unseen = (catalog.registry)
        .with_look(&blind, |registry| registry.catalog_preview(&early))
        .err()
        .context("nobody looked")?;
    assert!(unseen.is::<LookMissing>() && source_scope_retryable(&unseen));
    let (digest, _) = catalog.reviewed(&early)?;
    let unseen = (catalog.registry)
        .with_look(&blind, |registry| {
            coordinator.apply_fenced(registry, &early, digest)
        })
        .err()
        .context("nobody looked")?;
    assert_eq!(
        unseen.downcast_ref(),
        Some(&FencePrepareRejected::StaleReview)
    );
    assert!(unseen.is::<CatalogApplyRejectedNoEffects>());
    assert!(catalog.registry.catalog_pending_fence()?.is_none());

    let (digest, look) = catalog.reviewed(&on)?;
    catalog.left_pending(&mut coordinator, &on, digest, &look)?;
    let check_preview = |registry: &mut ServiceRegistry, request: &CatalogRequest| -> Result<()> {
        registry.with_look(&blind, |registry| {
            registry.require_request_look(request, true)?;
            assert!(
                registry
                    .require_request_look(request, false)
                    .is_err_and(|error| error.is::<LookMissing>())
            );
            Ok::<_, anyhow::Error>(())
        })?;
        look_here(registry, |registry| {
            registry.require_request_look(request, false)?;
            registry.catalog_preview(request)?;
            Ok(())
        })
    };
    check_preview(&mut catalog.registry, &on)?;
    let other = catalog.allows(22, true)?;
    let refused = (catalog.registry).with_look(&blind, |registry| {
        coordinator.apply_fenced(registry, &other, digest)
    });
    assert!(refused.is_err());
    assert!(!catalog.enabled()?);
    (catalog.registry).with_look(&blind, |registry| {
        coordinator.apply_fenced(registry, &on, digest)
    })?;
    assert!(catalog.enabled()?);
    let finished_key = catalog.allows(21, true)?;
    check_preview(&mut catalog.registry, &finished_key)?;
    Ok(())
}

/// The service ends while such a change waits for its commit. The next one takes
/// it back before anything else: it holds no look, and a drive that hangs must
/// not keep the owner from withholding the folder. A change that withholds a
/// folder is kept and finished.
#[test]
fn a_service_that_starts_takes_back_only_a_change_that_lets_agents_read() -> Result<()> {
    let mut catalog = Catalog::new()?;
    let blind = Look::default();
    for enabled in [true, false] {
        // The other state first, each time by a coordinator that finishes.
        for (nonce, state) in [(30, enabled), (31, !enabled)] {
            if catalog.enabled()? != state {
                let nonce = nonce + 2 * u8::from(enabled);
                let first = catalog.allows(nonce, state)?;
                let (digest, look) = catalog.reviewed(&first)?;
                let mut coordinator = catalog.coordinator()?;
                (catalog.registry).with_look(&look, |registry| {
                    coordinator.apply_fenced(registry, &first, digest)
                })?;
            }
        }
        let change = catalog.allows(40 + u8::from(enabled), enabled)?;
        let (digest, look) = catalog.reviewed(&change)?;
        let revision = catalog.revision()?;
        let mut before = catalog.coordinator()?;
        catalog.left_pending(&mut before, &change, digest, &look)?;
        drop(before);

        // A new process: a new gate at the saved revision, and no look.
        let clock = catalog.like.key.namespace;
        catalog.gate = NativeCatalogAdmission::new(catalog.like.caller, clock, revision, 1)?;
        let mut coordinator = catalog.coordinator()?;
        let kept = (catalog.registry)
            .with_look(&blind, |registry| coordinator.restore_pending(registry))?;
        assert_eq!(kept.is_some(), !enabled, "enabled: {enabled}");
        assert_eq!(
            catalog.registry.catalog_pending_fence()?.is_some(),
            !enabled
        );
        assert_eq!(catalog.revision()?, revision);
        assert_eq!(catalog.enabled()?, !enabled);
        if enabled {
            // Its receipt is gone as well, so the owner may ask for it again.
            let left = (catalog.registry).catalog_fence_observation(change.caller, &change.key)?;
            assert!(left.is_none());
            catalog.gate.begin_issue(clock, revision)?;
        } else {
            (catalog.registry).with_look(&blind, |registry| {
                coordinator.apply_fenced(registry, &change, digest)
            })?;
            assert!(!catalog.enabled()?);
        }
    }
    Ok(())
}

/// The authority of an agent's connection is built from a look that was taken
/// before. It asks no directory itself: what the look does not hold, because it
/// was not asked or because a folder was registered since, ends the connection
/// as one that may be asked again.
#[test]
fn a_connection_is_proven_against_the_look_before_it() -> Result<()> {
    let mut catalog = Catalog::new()?;
    if !catalog.enabled()? {
        let on = catalog.allows(20, true)?;
        let (digest, look) = catalog.reviewed(&on)?;
        let mut coordinator = catalog.coordinator()?;
        (catalog.registry).with_look(&look, |registry| {
            coordinator.apply_fenced(registry, &on, digest)
        })?;
    }
    let connects = |catalog: &mut Catalog| -> Result<OpenConnectRequest> {
        Ok(OpenConnectRequest {
            selection_ref: SelectionScopeRef {
                owner: SelectionOwnerKind::Agent,
                grant_nonce: Incarnation::from_bytes([50; 16]),
                service_instance: catalog.like.caller,
                scope_identity: Sha256Digest::from_bytes([7; 32]),
                catalog_revision: catalog.revision()?,
            },
            namespace: catalog.like.key.namespace,
            index_id: catalog.folder,
            member: None,
        })
    };
    let request = connects(&mut catalog)?;
    let look = look_here(&mut catalog.registry, |registry| {
        request.require_look(registry)?;
        registry.look().cloned().context("a look")
    })?;
    let build = |catalog: &mut Catalog, request: &OpenConnectRequest, look: &Look| {
        (catalog.registry).with_look(look, |registry| {
            build_open_read_authority(registry, request)
        })
    };
    build(&mut catalog, &request, &look)?;
    let unseen = build(&mut catalog, &request, &Look::default());
    let unseen = unseen.err().context("nobody looked")?;
    assert!(unseen.is::<LookMissing>() && source_scope_retryable(&unseen));

    let parent = catalog.root._owner.path().to_path_buf();
    airk_host::catalog_test_fixture::empty_folder(&mut catalog.registry, &parent, 90)?;
    let request = connects(&mut catalog)?;
    let moved = build(&mut catalog, &request, &look);
    let moved = moved.err().context("nobody looked at the new folder")?;
    assert!(moved.is::<LookMissing>(), "{moved:#}");
    Ok(())
}

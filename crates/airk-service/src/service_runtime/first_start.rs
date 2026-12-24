// SPDX-License-Identifier: Apache-2.0
//! Fresh catalog Genesis on an admitted service's first start (split contracts
//! §4 (I3), "Genesis on first start"; docs/split/inventory/dependencies.md B1).
//!
//! Before the split, the staged installer ran fresh Genesis before the first
//! service probe. The split setup role places files and starts the service, so
//! the installed service owns it: an admitted start on a control root without a
//! catalog runs the store's own `CatalogGenesis` (admission, the catalog rows,
//! qualification, activation, settlement) before any supervisor, log writer or
//! registry actor starts. Without it the catalog never exists, every catalog request
//! fails and no HTTPS listener (and so no AIRK Admin) starts.
//!
//! Genesis admits only an empty registry of the current schema with no history. A
//! control root that already ran a service without a catalog is refused with
//! `catalog_genesis_refused`, and the start fails with that reason instead of
//! serving without a catalog.
use airk_core::identity::{Incarnation, Sha256Digest};
use airk_store::service::{
    ServiceLease,
    registry::{
        ServiceRegistry,
        catalog::{
            RegistrySchemaUnsupported,
            genesis::{
                self, CatalogGenesis, GenesisRefused, GenesisStage,
                activation::{
                    AuthorityV1CandidateObservation, AuthorityV1NativeQualification,
                    AuthorityV1ReadinessProducer, observe_authority_v1,
                },
            },
        },
    },
};
use anyhow::{Result, ensure};
use std::path::Path;

const REGISTRY: &str = "service-1.4.sqlite3";

/// The reason an admitted start refuses a control root it cannot give a catalog.
pub(super) const REFUSED: &str = "catalog_genesis_refused";
/// The reason when Genesis could not run now (a held lease, a disk error).
pub(super) const FAILED: &str = "catalog_genesis_failed";

/// Run fresh Genesis when the lease's control root has no catalog, holding
/// `lease` throughout; return the same lease. An existing activated catalog
/// returns the lease untouched; an interrupted Genesis of this build resumes.
///
/// The caller runs this before anything else opens the registry: `begin`
/// fences ordinary registry admission until settlement, so an interrupted
/// Genesis is only completed here.
pub(super) fn ensure_catalog(lease: ServiceLease) -> Result<ServiceLease> {
    let root = lease.root().to_path_buf();
    let root = root.as_path();
    let saved = genesis::pending(root).map_err(classify)?;
    if saved
        .as_ref()
        .is_some_and(|receipt| receipt.stage == GenesisStage::Settled)
    {
        // A settled receipt is only trusted with its live, activated catalog.
        let live = root.join(REGISTRY).try_exists()?
            && ServiceRegistry::open_saved(root)?
                .catalog_state()?
                .is_some_and(|catalog| catalog.activated);
        ensure!(
            live,
            "{FAILED}: the index catalog recorded as created is missing or not activated"
        );
        return Ok(lease);
    }
    if saved.is_none()
        && root.join(REGISTRY).try_exists()?
        && ServiceRegistry::open_saved(root)?
            .catalog_state()?
            .is_some()
    {
        return Ok(lease);
    }
    run_genesis(lease, saved.map(|receipt| receipt.operation)).map_err(classify)
}

/// The leading code of a Genesis failure. Only the store's typed refusals need
/// a reinstall: this state was already used, or another build half-prepared it.
/// A registry of another version says so itself. Anything else is a failed
/// attempt that the next start resumes.
fn classify(error: anyhow::Error) -> anyhow::Error {
    if error.is::<RegistrySchemaUnsupported>() {
        error
    } else if error.is::<GenesisRefused>() {
        error.context(format!(
            "{REFUSED}: this AIRK Service state has no index catalog and cannot be given one; \
             it was used or left half-prepared by another build. Uninstall AIRK Service, choose \
             to delete its data, and install it again"
        ))
    } else {
        error.context(format!(
            "{FAILED}: the index catalog could not be created yet; the next start continues"
        ))
    }
}

fn run_genesis(lease: ServiceLease, resumed: Option<Incarnation>) -> Result<ServiceLease> {
    let root = lease.root().to_path_buf();
    let root = root.as_path();
    let installer = airk_host::runtime_pair::engine_identity()?;
    let operation = match resumed {
        Some(operation) => operation,
        None => airk_kernel::service_broker::new_instance_id()?,
    };
    let mut owner = CatalogGenesis::begin(lease, installer, operation)?;
    let mut receipt = owner.receipt()?;
    if receipt.authority_v1.is_none() {
        owner.initialize()?;
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        if resumed.is_none()
            && let Some(port) = fixture_rendezvous_port()?
        {
            use std::io::Read as _;
            use std::net::{Ipv4Addr, SocketAddr, TcpStream};
            use std::time::Duration;

            let until = Duration::from_secs(10);
            let mut signal =
                TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), until)?;
            signal.set_read_timeout(Some(until))?;
            let _ = signal.read(&mut [0])?;
        }
        receipt = owner.record_authority_v1_readiness(
            airk_kernel::service_broker::new_instance_id()?,
            &RunningService {
                root,
                operation,
                installer,
            },
        )?;
    }
    ensure!(
        receipt.authority_v1.is_some(),
        "native genesis qualification missing"
    );
    owner.settle_authority_v1()?;
    Ok(owner.into_service_lease())
}

/// The candidate is the running service itself: it observes the owned
/// registry in process (the pre-split `catalog-authority-probe`, without a
/// child process) and proves it is the executable Genesis admitted.
struct RunningService<'a> {
    root: &'a Path,
    operation: Incarnation,
    installer: Sha256Digest,
}

impl AuthorityV1ReadinessProducer for RunningService<'_> {
    /// Fresh Genesis has no refused predecessor.
    fn required_predecessor_identities(&self) -> Result<Vec<Sha256Digest>> {
        Ok(Vec::new())
    }

    fn qualify(
        &self,
        expected: &AuthorityV1CandidateObservation,
    ) -> Result<AuthorityV1NativeQualification> {
        ensure!(
            expected.installer_identity == self.installer
                && airk_host::runtime_pair::engine_identity()? == self.installer,
            "catalog authority candidate differs from the admitted installer"
        );
        let observation = observe_authority_v1(self.root, self.operation, expected.nonce)?;
        airk_host::install_layout::validate_catalog_control(
            self.root,
            observation.catalog.namespace,
        )?;
        Ok(AuthorityV1NativeQualification {
            candidate: observation,
            predecessor_refusals: Vec::new(),
        })
    }
}

/// The private, admitted foreground fixture can exercise the first-start path.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(super) fn fixture_rendezvous_port() -> Result<Option<u16>> {
    let Some(root) = airk_process::user_folders::i4_fixture_root() else {
        return Ok(None);
    };
    let marker = root.join("tmp").join("genesis-test-rendezvous");
    match std::fs::read_to_string(marker) {
        Ok(port) => Ok(Some(port.parse()?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: Apache-2.0
//! Owned incarnation selection and replacement handoff; never rename a live DB.
use super::acquire_file;
use crate::{
    FileStore,
    current::{CurrentToken, gate::Gate},
    quota::Quota,
};
use airk_core::{
    generated_files::GeneratedFilesDefault,
    identity::{Incarnation, Sha256Digest, framed_digest},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_METADATA: usize = 16384;
const MAX_RETIRED: usize = 8;

pub(crate) mod retention_barrier;

mod setup;
pub(crate) use setup::initial_metadata as initial_setup_metadata;

mod cleanup;
pub mod integrity;
mod purge;
#[cfg(test)]
pub(crate) use purge::held::STEPS as REMOVAL_STEPS;
pub(crate) use purge::held::reached as removal_step;

mod settings_capture;
pub use settings_capture::CapturedCollectionSettings;

#[derive(Clone, Copy, Debug)]
pub struct SelectionContention;
impl SelectionContention {
    pub const RETRY_AFTER_MS: u32 = 25;
}
impl std::fmt::Display for SelectionContention {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("service incarnation selection is busy; retry after 25 ms")
    }
}
impl std::error::Error for SelectionContention {}

fn manifest_lock(directory: &Path) -> Result<super::OwnershipFile> {
    retry_manifest_lock(|| acquire_file(directory, "manifest.lock"))
}

/// For work that only needs the selection to stay as it is. Reads go on.
fn shared_manifest_lock(directory: &Path) -> Result<super::OwnershipFile> {
    retry_manifest_lock(|| super::acquire_shared_file(directory, "manifest.lock"))
}

/// Whether this error of a read says only that a lock or a database is busy,
/// so that the same step can succeed a moment later.
pub fn only_busy(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref(),
        Some(std::fs::TryLockError::WouldBlock)
    ) || matches!(
        error
            .downcast_ref::<rusqlite::Error>()
            .and_then(rusqlite::Error::sqlite_error_code),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

fn retry_manifest_lock(
    acquire: impl FnMut() -> Result<super::OwnershipFile>,
) -> Result<super::OwnershipFile> {
    retry_manifest_lock_before(acquire, None)
}

fn retry_manifest_lock_before(
    mut acquire: impl FnMut() -> Result<super::OwnershipFile>,
    until: Option<std::time::Instant>,
) -> Result<super::OwnershipFile> {
    let limit = std::time::Instant::now() + std::time::Duration::from_millis(100);
    let deadline = until.map_or(limit, |until| until.min(limit));
    loop {
        match acquire() {
            Ok(lease) => return Ok(lease),
            Err(error)
                if matches!(
                    error.downcast_ref::<std::fs::TryLockError>(),
                    Some(std::fs::TryLockError::WouldBlock)
                ) =>
            {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                if remaining.is_zero() {
                    return Err(error.context(SelectionContention));
                }
                std::thread::sleep(remaining.min(std::time::Duration::from_millis(5)));
            }
            Err(error) => return Err(error),
        }
    }
}
/// Required capabilities use an exact numeric wire value. Unsupported values
/// refuse even metadata-only reopening; absence preserves historical bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub(crate) struct RequiredExtractionContract(u32);
impl TryFrom<u32> for RequiredExtractionContract {
    type Error = anyhow::Error;
    fn try_from(value: u32) -> Result<Self> {
        ensure!(value == 3, "unsupported required extraction contract");
        Ok(Self(value))
    }
}
impl From<RequiredExtractionContract> for u32 {
    fn from(value: RequiredExtractionContract) -> Self {
        value.0
    }
}

/// Native stable owner capability, reread when constructing every new slot owner.
pub(crate) fn required_extraction_contract_for_store(
    store: &FileStore,
) -> Result<Option<RequiredExtractionContract>> {
    let Ok(managed) = store.managed_path() else {
        return Ok(None);
    };
    if managed.namespace != "collections-1.4" || managed.slot.is_none() {
        return Ok(None);
    }
    let pin = crate::store_fs::SetupDirectory::open_canonical(managed.logical)?;
    let owner: Owner =
        retention_barrier::read_json(&pin, "service-owner.json", MAX_METADATA as u64)?;
    ensure!(
        owner.version == 140
            && Path::new(&owner.data_root) == managed.root
            && owner.collection == managed.collection,
        "foreign extraction capability owner"
    );
    Ok(owner.required_extraction_contract)
}
pub(crate) fn required_extraction_contract_for_scope(
    store: &FileStore,
    scope: &crate::current::CurrentScope,
) -> Result<Option<RequiredExtractionContract>> {
    let managed = store.managed_path()?;
    ensure!(
        managed.namespace == "collections-1.4" && managed.slot.is_some(),
        "retained contract requires native service incarnation"
    );
    let pin = crate::store_fs::SetupDirectory::open_canonical(managed.logical)?;
    let owner: Owner =
        retention_barrier::read_json(&pin, "service-owner.json", MAX_METADATA as u64)?;
    ensure!(
        owner.version == 140
            && Path::new(&owner.data_root) == managed.root
            && owner.collection == managed.collection
            && owner.root == scope.root
            && owner.collection == scope.collection
            && store.service_incarnation()? == Some(scope.incarnation),
        "foreign scoped extraction capability owner"
    );
    Ok(owner.required_extraction_contract)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Owner {
    version: u32,
    root: String,
    data_root: String,
    collection: String,
    /// Relocation changes the physical root without changing published ownership.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity_data_root: Option<String>,
    /// Required reader capability, deliberately outside immutable ownership.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    required_source_policy: Option<airk_core::index_catalog::PolicyReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    required_extraction_contract: Option<RequiredExtractionContract>,
}

fn owner_registration(owner: &Owner) -> Result<airk_core::service::ProjectRegistration> {
    airk_core::service::ProjectRegistration::new(
        owner.root.clone(),
        owner.data_root.clone(),
        owner.collection.clone(),
    )
}

fn owner_digest(owner: &Owner) -> Result<Sha256Digest> {
    let mut identity = owner.clone();
    identity.required_source_policy = None;
    identity.required_extraction_contract = None;
    if let Some(original) = identity.identity_data_root.take() {
        identity.data_root = original;
    }
    digest(&identity)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Retired {
    slot: Incarnation,
    incarnation: Option<Incarnation>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    owner: Sha256Digest,
    epoch: u64,
    active: Incarnation,
    retired: Vec<Retired>,
    last_rebuild: Option<RebuildReceipt>,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u32,
    owner: Sha256Digest,
    expected: Sha256Digest,
    slot: Incarnation,
    job: Sha256Digest,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Initial {
    version: u32,
    owner: Sha256Digest,
    slot: Incarnation,
}

#[derive(Clone)]
pub struct Collection {
    directory: PathBuf,
    owner: Owner,
    binding: Sha256Digest,
}
pub struct Selection {
    pub store: FileStore,
    _gate: Gate,
}
pub struct Replacement {
    collection: Collection,
    intent: Intent,
    _lease: super::OwnershipFile,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RebuildReceipt {
    pub job: Sha256Digest,
    pub token: CurrentToken,
}
#[derive(Clone, Copy)]
pub(super) enum HandoffStage {
    BeforeSwitch,
    AfterSwitch,
}
#[derive(Default, Clone, serde::Serialize)]
pub struct RetirementReport {
    pub removed_directories: u32,
    pub removed_files: u32,
    pub pending: usize,
    pub pending_objects: bool,
}

fn retirement_inventory(directory: &Path) -> Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    retirement_inventory_of(directory, |_, _| Ok(()))
}

/// `seen` gets each directory before its entries are read, and each file, with
/// whether it is a directory.
fn retirement_inventory_of(
    directory: &Path,
    mut seen: impl FnMut(&Path, bool) -> Result<()>,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let mut pending = vec![(directory.to_path_buf(), 0usize)];
    let mut files = Vec::new();
    let mut directories = Vec::new();
    let mut visited = 0usize;
    while let Some((path, depth)) = pending.pop() {
        ensure!(depth <= 4, "retirement directory depth exceeded");
        ensure!(plain(&path)?.is_dir(), "invalid retirement directory");
        seen(&path, true)?;
        directories.push(path.clone());
        for entry in fs::read_dir(&path)? {
            visited += 1;
            ensure!(visited <= 1_000_000, "retirement inventory budget exceeded");
            let path = entry?.path();
            let metadata = plain(&path)?;
            ensure!(
                path.canonicalize()?.starts_with(directory.canonicalize()?),
                "retirement escaped owned incarnation"
            );
            let relative = path.strip_prefix(directory)?;
            let parts = relative
                .iter()
                .map(|part| part.to_str().context("non-UTF-8 retirement entry"))
                .collect::<Result<Vec<_>>>()?;
            let digest_name = |name: &str| {
                name.len() == 64
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            };
            let known = match parts.as_slice() {
                [name] if metadata.is_file() && crate::index::is_index_file(name) => true,
                [name] if metadata.is_file() => matches!(
                    *name,
                    "writer.lock"
                        | "current.sqlite3"
                        | "current.sqlite3-wal"
                        | "current.sqlite3-shm"
                        | "current-owner.json"
                        | "current-bootstrap.json"
                        | "current-runtime-bootstrap.json"
                        | "roots.json"
                        | GeneratedFilesDefault::FILE
                        | "extraction-policy.json"
                        | "vector-policy.json"
                        | "compression-policy.json"
                        | "scan-limits.json"
                        | "usage-policy.json"
                        | "coverage.json"
                ),
                [name] if metadata.is_dir() => {
                    matches!(*name, "objects" | "current-metadata" | "current-resources")
                }
                ["objects", kind] if metadata.is_dir() => matches!(
                    *kind,
                    "artifacts" | "sources" | "models" | "embedding-packs"
                ),
                ["objects", _, name] if metadata.is_file() => digest_name(name),
                ["current-metadata" | "current-resources", name] if metadata.is_file() => {
                    name.strip_suffix(".json").is_some_and(digest_name)
                }
                _ => false,
            };
            ensure!(
                known,
                "unmanaged retirement entry; preserve it for explicit review"
            );
            if metadata.is_dir() {
                pending.push((path, depth + 1));
            } else {
                seen(&path, false)?;
                files.push(path);
                if files.len() > 4096 {
                    // The retired receipt and exclusion already prove this
                    // incarnation is unused. Validate one bounded batch rather
                    // than refusing cleanup when old objects exceed the census
                    // budget. Directories are removed only after a full pass.
                    return Ok((files, directories));
                }
            }
        }
    }
    Ok((files, directories))
}

fn plain(path: &Path) -> Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.is_file() {
        crate::managed_collection::reject_file_aliases(path, &metadata)?;
    }
    ensure!(
        !metadata.file_type().is_symlink(),
        "linked service collection state"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            !metadata.is_file() || metadata.nlink() == 1,
            "hard-linked service collection metadata"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "redirected service collection state"
        );
    }
    Ok(metadata)
}
/// Read the index's `active.json` manifest. Empty, truncated, or invalid JSON
/// bytes prove on-disk damage (`CorruptIndex`) and allow rebuild; valid JSON
/// that this build does not understand returns an ordinary refusal error.
fn read_manifest_file(path: &Path) -> Result<Manifest> {
    let metadata = plain(path)?;
    ensure!(
        metadata.is_file() && metadata.len() <= MAX_METADATA as u64,
        "invalid service collection metadata"
    );
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_METADATA as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_METADATA,
        "service collection metadata too large"
    );
    if let Err(error) = serde_json::from_slice::<serde_json::Value>(&bytes)
        && (error.is_syntax() || error.is_eof())
    {
        return Err(crate::index::CorruptIndex::proved_by(
            "service selection manifest active.json is empty, truncated or invalid JSON",
            error,
        ));
    }
    let value: Manifest = serde_json::from_slice(&bytes)
        .context("service selection manifest active.json is not understood by this AIRK version")?;
    ensure!(
        serde_json::to_vec(&value)? == bytes,
        "noncanonical service collection metadata"
    );
    Ok(value)
}

fn json<T: serde::de::DeserializeOwned + Serialize>(path: &Path) -> Result<T> {
    let metadata = plain(path)?;
    ensure!(
        metadata.is_file() && metadata.len() <= MAX_METADATA as u64,
        "invalid service collection metadata"
    );
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_METADATA as u64 + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= MAX_METADATA,
        "service collection metadata too large"
    );
    let value: T = serde_json::from_slice(&bytes)?;
    ensure!(
        serde_json::to_vec(&value)? == bytes,
        "noncanonical service collection metadata"
    );
    Ok(value)
}
fn digest<T: Serialize>(value: &T) -> Result<Sha256Digest> {
    Ok(framed_digest(
        b"service-collection-metadata/1.4",
        &[&serde_json::to_vec(value)?],
    ))
}
struct PreparedMetadata {
    temporary: tempfile::NamedTempFile,
    _reservation: crate::quota::Reservation,
}
fn prepare<T: Serialize>(collection: &Collection, value: &T) -> Result<PreparedMetadata> {
    let quota = collection.context_quota()?;
    prepare_with_quota(collection, value, &quota)
}
fn prepare_with_quota<T: Serialize>(
    collection: &Collection,
    value: &T,
    quota: &Quota,
) -> Result<PreparedMetadata> {
    ensure!(
        quota.root() == Path::new(&collection.owner.data_root),
        "service metadata quota root differs"
    );
    let bytes = serde_json::to_vec(value)?;
    ensure!(
        bytes.len() <= MAX_METADATA,
        "service collection metadata too large"
    );
    let reservation = quota.reserve(&collection.owner.collection, MAX_METADATA as u64 * 2)?;
    reservation.charge(bytes.len() as u64)?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".service-metadata-")
        .tempfile_in(&collection.directory)?;
    temporary.write_all(&bytes)?;
    temporary.as_file().sync_all()?;
    Ok(PreparedMetadata {
        temporary,
        _reservation: reservation,
    })
}
fn write<T: Serialize>(collection: &Collection, name: &str, value: &T) -> Result<()> {
    let prepared = prepare(collection, value)?;
    crate::durability::persist_synced(prepared.temporary, &collection.directory.join(name))
}

impl Collection {
    fn copy_store_context(&self, store: FileStore) -> FileStore {
        store
    }
    fn context_store(&self, directory: PathBuf) -> Result<FileStore> {
        Ok(FileStore::new(directory))
    }
    fn context_quota(&self) -> Result<Quota> {
        Quota::open_service(Path::new(&self.owner.data_root))
    }
    /// Native reviewed migration barrier; excludes every recoverable slot reader.
    pub fn require_extraction_contract(
        &self,
        store: &FileStore,
        writer: &crate::WriterLock,
        quota: &Quota,
        contract: u32,
    ) -> Result<()> {
        retention_barrier::install(self, store, writer, quota, contract, || Ok(()))
    }

    /// Reference observed when this stable collection owner was opened.
    pub fn required_source_policy(&self) -> Option<airk_core::index_catalog::PolicyReference> {
        self.owner.required_source_policy.clone()
    }

    /// The native caller retains worker exclusion and its metadata quota grant.
    /// Older owners reject this required field before read/rebuild/purge setup.
    pub fn retain_source_policy(
        &self,
        policy: &airk_core::source_policy::SourcePolicy,
    ) -> Result<()> {
        let quota = self.context_quota()?;
        self.retain_source_policy_with_quota(policy, &quota)
    }
    /// Preserve the exact native caller's prepaid metadata allowance.
    pub fn retain_source_policy_with_quota(
        &self,
        policy: &airk_core::source_policy::SourcePolicy,
        quota: &Quota,
    ) -> Result<()> {
        ensure!(
            quota.root() == Path::new(&self.owner.data_root),
            "source policy quota root differs"
        );
        policy.validate()?;
        let registration = airk_core::service::ProjectRegistration::new(
            self.owner.root.clone(),
            self.owner.data_root.clone(),
            self.owner.collection.clone(),
        )?;
        ensure!(
            policy.owner_binding == registration.binding
                && policy.collection == registration.collection,
            "source policy differs from stable collection owner"
        );
        let reference = airk_core::index_catalog::PolicyReference {
            epoch: policy.epoch,
            digest: policy.identity()?,
        };
        let _lock = manifest_lock(&self.directory)?;
        let mut owner: Owner = json(&self.directory.join("service-owner.json"))?;
        ensure!(
            owner_digest(&owner)? == self.binding
                && owner.root == self.owner.root
                && owner.data_root == self.owner.data_root
                && owner.collection == self.owner.collection,
            "stable collection ownership changed"
        );
        if let Some(existing) = &owner.required_source_policy {
            ensure!(
                existing.epoch <= reference.epoch,
                "source policy owner epoch regressed"
            );
            if existing.epoch == reference.epoch {
                ensure!(
                    *existing == reference,
                    "source policy owner epoch was reused"
                );
                return Ok(());
            }
        }
        owner.required_source_policy = Some(reference);
        let prepared = prepare_with_quota(self, &owner, quota)?;
        crate::durability::persist_synced(
            prepared.temporary,
            &self.directory.join("service-owner.json"),
        )
    }

    fn sweep_metadata_scratch(&self) -> Result<()> {
        let mut removed = 0usize;
        for (count, entry) in fs::read_dir(&self.directory)?.enumerate() {
            ensure!(count < 4096, "service metadata inventory bound exceeded");
            let entry = entry?;
            if !entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with(".service-metadata-") && name.len() <= 80)
                || !entry.file_type()?.is_file()
                || removed >= 64
            {
                continue;
            }
            let path = entry.path();
            let owned = integrity::owned_scratch(&path, self.binding)
                || cleanup::owned_scratch(&path, self.binding)
                || purge::owned_clean_break_scratch(&path, self.binding)
                || json::<Manifest>(&path)
                    .is_ok_and(|value| value.version == 140 && value.owner == self.binding)
                || json::<Intent>(&path)
                    .is_ok_and(|value| value.version == 140 && value.owner == self.binding)
                || json::<Initial>(&path)
                    .is_ok_and(|value| value.version == 140 && value.owner == self.binding)
                || json::<Owner>(&path).is_ok_and(|value| {
                    owner_digest(&value).is_ok_and(|binding| binding == self.binding)
                });
            if owned {
                fs::remove_file(path)?;
                removed += 1;
            }
        }
        Ok(())
    }
    /// Never hold the selection lock while walking/removing old derived files.
    /// A live old request defers retirement, including after its timer expires.
    pub fn retire(&self) -> Result<RetirementReport> {
        let _lease = acquire_file(&self.directory, "replacement.lock")?;
        self.retire_locked()
    }
    fn retire_locked(&self) -> Result<RetirementReport> {
        let snapshot = {
            let _lock = shared_manifest_lock(&self.directory)?;
            self.manifest()?
        };
        let disposable = self.disposable_retired_slots(&snapshot)?;
        let mut report = RetirementReport {
            pending: disposable.len(),
            ..Default::default()
        };
        for retired in disposable.into_iter().take(1) {
            let directory = self.slot(retired.slot);
            // Recreate only a receipt-bound empty slot when a crash separated
            // deletion from allowance retirement; never initialize a database.
            let store = self.context_store(directory.clone())?;
            let writer = store.lock()?;
            if directory.try_exists()? {
                if directory.join("current-owner.json").try_exists()? {
                    let scope = store
                        .current_scope(&self.owner.root, &self.owner.collection)?
                        .context("retirement ownership missing")?;
                    ensure!(
                        Some(scope.incarnation) == retired.incarnation,
                        "retirement ownership differs from receipt"
                    );
                }
                let _gate = match Gate::exclusive(&store, &writer) {
                    Ok(gate) => gate,
                    Err(error)
                        if error
                            .downcast_ref::<crate::current::CurrentGateContention>()
                            .is_some() =>
                    {
                        return Ok(report);
                    }
                    Err(error) => return Err(error),
                };
                let quota = Quota::for_store(&store)?;
                let incarnation = retired.incarnation.unwrap_or(retired.slot);
                let (files, mut directories) = retirement_inventory(&directory)?;
                for file in files
                    .iter()
                    .filter(|file| {
                        file.file_name()
                            .is_none_or(|name| name != "current-owner.json")
                    })
                    .take(4096)
                {
                    fs::remove_file(file)?;
                    report.removed_files += 1;
                }
                if files.len() > 4096 {
                    return Ok(report);
                }
                for grant in quota.current_grants(&writer)? {
                    if grant.scope().incarnation == incarnation {
                        grant.release(&writer)?;
                    }
                }
                if directory.join("current-owner.json").try_exists()? {
                    fs::remove_file(directory.join("current-owner.json"))?;
                    report.removed_files += 1;
                }
                directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
                for directory in directories {
                    fs::remove_dir(directory)?;
                }
            }
            // The receipt remains until removal is proven, so interrupted cleanup
            // resumes without adopting an arbitrary surviving directory.
            let _lock = manifest_lock(&self.directory)?;
            let mut manifest = self.manifest()?;
            ensure!(manifest.active != retired.slot, "active retirement target");
            manifest.retired.retain(|entry| entry.slot != retired.slot);
            write(self, "active.json", &manifest)?;
            report.removed_directories += 1;
            report.pending = self.disposable_retired_slots(&manifest)?.len();
        }
        Ok(report)
    }
    /// Explicit worker activation creates only owned metadata and an empty slot.
    pub fn initialize(
        data_root: &Path,
        root: &str,
        collection: &str,
        initial: Incarnation,
    ) -> Result<Self> {
        crate::validate_collection(collection)?;
        let data_root = data_root.canonicalize()?;
        let directory = data_root.join("collections-1.4").join(collection);
        crate::managed_collection::validate_ancestors(&directory)?;
        fs::create_dir_all(&directory)?;
        for path in [
            &data_root,
            &directory
                .parent()
                .context("namespace missing")?
                .to_path_buf(),
            &directory,
        ] {
            ensure!(
                plain(path)?.is_dir(),
                "invalid service collection directory"
            );
        }
        let owner = setup::initial_owner(&data_root, root, collection)?;
        let mut selected = Self {
            binding: owner_digest(&owner)?,
            directory,
            owner,
        };
        let _lock = manifest_lock(&selected.directory)?;
        let owner_path = selected.directory.join("service-owner.json");
        if owner_path.try_exists()? {
            let existing: Owner = json(&owner_path)?;
            ensure!(
                existing.version == 140
                    && existing.root == selected.owner.root
                    && existing.data_root == selected.owner.data_root
                    && existing.collection == selected.owner.collection,
                "foreign service collection owner"
            );
            selected.binding = owner_digest(&existing)?;
            selected.owner = existing;
        } else {
            for entry in fs::read_dir(&selected.directory)? {
                let entry = entry?;
                ensure!(
                    entry.file_name() == "manifest.lock",
                    "unowned service collection state; preserve it and select fresh service storage"
                );
            }
            write(&selected, "service-owner.json", &selected.owner)?;
        }
        let incarnations = selected.directory.join("incarnations");
        fs::create_dir_all(&incarnations)?;
        ensure!(plain(&incarnations)?.is_dir(), "invalid incarnation root");
        if !selected.directory.join("active.json").try_exists()? {
            let initial_path = selected.directory.join("initial-slot.json");
            let initial = if initial_path.try_exists()? {
                let receipt: Initial = json(&initial_path)?;
                ensure!(
                    receipt.version == 140 && receipt.owner == selected.binding,
                    "foreign initial slot receipt"
                );
                receipt.slot
            } else {
                write(
                    &selected,
                    "initial-slot.json",
                    &Initial {
                        version: 140,
                        owner: selected.binding,
                        slot: initial,
                    },
                )?;
                initial
            };
            let slot = selected.slot(initial);
            if !slot.try_exists()? {
                fs::create_dir(&slot)?;
            }
            ensure!(plain(&slot)?.is_dir(), "invalid initial incarnation");
            write(
                &selected,
                "active.json",
                &Manifest {
                    version: 140,
                    owner: selected.binding,
                    epoch: 1,
                    active: initial,
                    retired: vec![],
                    last_rebuild: None,
                },
            )?;
        }
        match selected.manifest() {
            Ok(_) => {}
            Err(error) if crate::index::is_corrupt_index_error(&error) => {}
            Err(error) => return Err(error),
        }
        if selected.directory.join("initial-slot.json").try_exists()? {
            let receipt: Initial = json(&selected.directory.join("initial-slot.json"))?;
            ensure!(
                receipt.owner == selected.binding && receipt.version == 140,
                "foreign initial slot receipt"
            );
            fs::remove_file(selected.directory.join("initial-slot.json"))?;
        }
        Ok(selected)
    }
    pub fn existing(data_root: &Path, root: &str, collection: &str) -> Result<Self> {
        crate::validate_collection(collection)?;
        let data_root = data_root.canonicalize()?;
        let directory = data_root.join("collections-1.4").join(collection);
        crate::managed_collection::validate_ancestors(&directory)?;
        ensure!(plain(&directory)?.is_dir(), "service collection missing");
        let owner: Owner = json(&directory.join("service-owner.json"))?;
        ensure!(
            owner.version == 140
                && owner.root == root
                && owner.collection == collection
                && Path::new(&owner.data_root) == data_root,
            "foreign service collection binding"
        );
        Ok(Self {
            binding: owner_digest(&owner)?,
            owner,
            directory,
        })
    }
    /// Inspect an already registered publication before admitting background work.
    /// Registrations with no collection yet keep the normal initial setup path.
    pub fn check_registered_index_format(
        project: &airk_core::service::ProjectRegistration,
    ) -> Result<()> {
        crate::validate_collection(&project.collection)?;
        let data = Path::new(&project.data_root);
        if !data
            .join("collections-1.4")
            .join(&project.collection)
            .try_exists()?
        {
            return Ok(());
        }
        let collection = Self::existing(data, &project.root, &project.collection)?;
        let selection = collection.select_existing_locked()?;
        selection
            .store
            .check_index_format(&project.root, &project.collection)
    }

    fn slot(&self, slot: Incarnation) -> PathBuf {
        self.directory.join("incarnations").join(slot.to_string())
    }
    fn manifest(&self) -> Result<Manifest> {
        let manifest = read_manifest_file(&self.directory.join("active.json"))?;
        ensure!(
            manifest.version == 140
                && manifest.owner == self.binding
                && manifest.epoch > 0
                && manifest.retired.len() <= MAX_RETIRED,
            "invalid service selection manifest"
        );
        ensure!(
            manifest
                .retired
                .iter()
                .all(|retired| retired.slot != manifest.active),
            "active incarnation listed for retirement"
        );
        let slot_path = self.slot(manifest.active);
        match fs::symlink_metadata(&slot_path) {
            Ok(meta) if !meta.file_type().is_symlink() && meta.is_dir() => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(crate::index::CorruptIndex::proved_by(
                    "selected service incarnation missing",
                    error,
                ));
            }
            Ok(meta) if meta.file_type().is_symlink() => {
                anyhow::bail!("linked service collection metadata");
            }
            Ok(_) => anyhow::bail!("selected service incarnation is not a directory"),
            Err(error) => return Err(error.into()),
        }
        Ok(manifest)
    }
    fn corrupt_manifest_digest(&self) -> Result<Sha256Digest> {
        let path = self.directory.join("active.json");
        let metadata = plain(&path)?;
        ensure!(
            metadata.is_file() && metadata.len() <= MAX_METADATA as u64,
            "invalid service collection metadata"
        );
        let mut bytes = Vec::new();
        File::open(&path)?
            .take(MAX_METADATA as u64 + 1)
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= MAX_METADATA,
            "service collection metadata too large"
        );
        Ok(framed_digest(b"airk/corrupt-active-manifest/1", &[&bytes]))
    }
    /// The OS object lease is acquired while manifest replacement is excluded.
    /// Keep it through the whole request, not in an idle kernel/session cache.
    pub fn select(&self) -> Result<Selection> {
        // Concurrent readers only exclude manifest replacement, not each other.
        let _lock = shared_manifest_lock(&self.directory)?;
        self.select_locked()
    }
    /// [`Self::select`] without a wait, for a caller with a limit of its own.
    pub fn try_select(&self) -> Result<Selection> {
        let _lock =
            super::acquire_shared_file(&self.directory, "manifest.lock").map_err(|error| {
                if only_busy(&error) {
                    error.context(SelectionContention)
                } else {
                    error
                }
            })?;
        self.select_locked()
    }
    /// The caller holds the manifest lock, shared.
    fn select_locked(&self) -> Result<Selection> {
        let manifest = self.manifest()?;
        let store = self.context_store(self.slot(manifest.active))?;
        let gate = Gate::shared(&store)?;
        Ok(Selection { store, _gate: gate })
    }
    /// The publication that a new request would read now, or `None` when a
    /// replacement switched the slot during this look. `between` runs after the
    /// slot was read and before its token is.
    ///
    /// This looks once and never waits. Each reading of the slot takes the
    /// manifest lock once, shared, and lets it go; nothing is held while the
    /// token is read except the slot's own object lease, which only defers its
    /// removal. A lock or a database that is busy is an error ([`only_busy`]),
    /// after which the caller may look again.
    pub fn look_at_selected(&self, between: impl FnOnce()) -> Result<Option<CurrentToken>> {
        self.look_with(
            || super::acquire_shared_file(&self.directory, "manifest.lock"),
            between,
        )
    }

    fn look_with(
        &self,
        mut acquire: impl FnMut() -> Result<super::OwnershipFile>,
        between: impl FnOnce(),
    ) -> Result<Option<CurrentToken>> {
        let mut active = || {
            let _lock = acquire()?;
            Ok::<_, anyhow::Error>(self.manifest()?.active)
        };
        let slot = active()?;
        between();
        let token = (|| {
            let store = self.context_store(self.slot(slot))?;
            let _gate = Gate::shared_existing(&store)?;
            store.plain_token_nowait(&self.owner.root, &self.owner.collection)
        })();
        // A slot that was replaced says nothing, whatever its token was.
        if active()? != slot {
            return Ok(None);
        }
        token.map(Some)
    }

    pub(crate) fn select_existing_locked(&self) -> Result<ExistingSelection> {
        self.select_existing(false, None)?
            .context("existing publication selection missing")
    }

    /// Setup can inspect a verified empty slot without opening an object gate
    /// that is created only when the index is first opened.
    pub(crate) fn select_existing_for_setup(
        &self,
        until: std::time::Instant,
    ) -> Result<Option<ExistingSelection>> {
        self.select_existing(true, Some(until))
    }

    fn select_existing(
        &self,
        allow_empty: bool,
        until: Option<std::time::Instant>,
    ) -> Result<Option<ExistingSelection>> {
        let lock = retry_manifest_lock_before(
            || super::acquire_existing_file(&self.directory, "manifest.lock"),
            until,
        )?;
        let manifest = self.manifest()?;
        let store = self.context_store(self.slot(manifest.active))?;
        if allow_empty
            && std::fs::symlink_metadata(store.directory().join(crate::index::DATABASE_FILE))
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
        {
            match std::fs::symlink_metadata(store.directory().join("current.sqlite3")) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Ok(metadata) if metadata.is_file() => {
                    return Err(anyhow::Error::new(crate::index::IncompatibleIndex)
                        .context("storage uses an obsolete publication format"));
                }
                _ => anyhow::bail!("storage uses an unreadable publication format"),
            }
            store.ensure_index_ready()?;
            return Ok(None);
        }
        let gate = Gate::shared_existing(&store)?;
        Ok(Some(ExistingSelection {
            store,
            _gate: gate,
            _manifest: lock,
        }))
    }
    pub fn selected_store(&self) -> Result<FileStore> {
        Ok(self.select()?.store)
    }
    /// Read-only diagnostics: the exact active slot under the shared manifest
    /// lock, after checking that the saved ownership is unchanged.
    pub fn select_for_diagnostics(&self) -> Result<FileStore> {
        let owner: Owner = json(&self.directory.join("service-owner.json"))?;
        ensure!(
            owner_digest(&owner)? == self.binding
                && owner_registration(&owner)? == owner_registration(&self.owner)?,
            "diagnostic collection ownership changed"
        );
        let _lock = shared_manifest_lock(&self.directory)?;
        Ok(FileStore::new(self.slot(self.manifest()?.active)))
    }
    /// Pin the exact active slot with replacement ownership and its writer.
    /// Release this operation's shared selection before calling the operation,
    /// so it can take the exclusive reader gate. Other readers retain theirs.
    pub fn with_selected_writer<T>(
        &self,
        operation: impl FnOnce(&FileStore, &crate::WriterLock) -> Result<T>,
    ) -> Result<T> {
        let _replacement = acquire_file(&self.directory, "replacement.lock")?;
        let selection = self.select()?;
        let store = selection.store.clone();
        let writer = store.lock()?;
        drop(selection);
        operation(&store, &writer)
    }

    /// Other selections/readers can defer deletion through the slot's gate.
    pub fn reclaim_current_objects(
        &self,
        limit: usize,
    ) -> Result<crate::current::maintenance::ReclamationReport> {
        self.with_selected_writer(|store, writer| {
            let Some(scope) = store.current_scope(&self.owner.root, &self.owner.collection)? else {
                return Ok(Default::default());
            };
            store.reclaim_current_objects_with_limit(writer, &scope, limit)
        })
    }
    pub fn completed_rebuild(&self, job: Sha256Digest) -> Result<bool> {
        let _lock = shared_manifest_lock(&self.directory)?;
        Ok(self
            .manifest()?
            .last_rebuild
            .is_some_and(|receipt| receipt.job == job))
    }
    pub fn last_rebuild_receipt(&self) -> Result<Option<RebuildReceipt>> {
        let _lock = shared_manifest_lock(&self.directory)?;
        Ok(self.manifest()?.last_rebuild)
    }
    pub fn begin_replacement(&self, slot: Incarnation, job: Sha256Digest) -> Result<Replacement> {
        let lease = acquire_file(&self.directory, "replacement.lock")?;
        let _lock = manifest_lock(&self.directory)?;
        ensure!(
            !self.directory.join("replacement.json").try_exists()?,
            "interrupted replacement requires owned recovery"
        );
        let expected = match self.manifest() {
            Ok(manifest) => {
                ensure!(
                    manifest.retired.len() < MAX_RETIRED,
                    "retired incarnation capacity; finish reader drain and cleanup before rebuilding"
                );
                digest(&manifest)?
            }
            Err(error) if crate::index::is_corrupt_index_error(&error) => {
                self.corrupt_manifest_digest()?
            }
            Err(error) => return Err(error),
        };
        let intent = Intent {
            version: 140,
            owner: self.binding,
            expected,
            slot,
            job,
        };
        let incarnations = self.directory.join("incarnations");
        match fs::symlink_metadata(&incarnations) {
            Ok(meta) if !meta.file_type().is_symlink() && meta.is_dir() => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&incarnations)?;
                crate::store_fs::sync_parent(&self.directory)?;
            }
            Ok(_) => anyhow::bail!("invalid service incarnations directory"),
            Err(error) => return Err(error.into()),
        }
        crate::managed_collection::validate_ancestors(&self.slot(slot))?;
        ensure!(
            !self.slot(slot).try_exists()?,
            "replacement directory already exists"
        );
        write(self, "replacement.json", &intent)?;
        fs::create_dir(self.slot(slot))?;
        crate::store_fs::sync_parent(&incarnations)?;
        Ok(Replacement {
            collection: self.clone(),
            intent,
            _lease: lease,
        })
    }
    /// An available replacement lock proves the old build owner no longer runs.
    /// Selection remains usable even when classification/cleanup needs a retry.
    pub fn pending_retirements(&self) -> Result<usize> {
        let _lock = shared_manifest_lock(&self.directory)?;
        Ok(self.disposable_retired_slots(&self.manifest()?)?.len())
    }

    fn disposable_retired_slots<'a>(&self, manifest: &'a Manifest) -> Result<Vec<&'a Retired>> {
        let mut slots = Vec::with_capacity(manifest.retired.len());
        for retired in &manifest.retired {
            if crate::reset::retired_vector_assets(&self.slot(retired.slot))?.is_empty() {
                slots.push(retired);
            }
        }
        Ok(slots)
    }

    pub fn retained_retired_vector_assets(&self) -> Result<Vec<&'static str>> {
        let _lock = shared_manifest_lock(&self.directory)?;
        let mut assets = std::collections::BTreeSet::new();
        for retired in &self.manifest()?.retired {
            assets.extend(crate::reset::retired_vector_assets(
                &self.slot(retired.slot),
            )?);
        }
        Ok(assets.into_iter().collect())
    }
    pub fn recover_abandoned_replacement(&self) -> Result<()> {
        let _lease = acquire_file(&self.directory, "replacement.lock")?;
        self.recover_abandoned_replacement_locked()
    }
    fn recover_abandoned_replacement_locked(&self) -> Result<()> {
        let _lock = manifest_lock(&self.directory)?;
        self.sweep_metadata_scratch()?;
        let path = self.directory.join("replacement.json");
        if !path.try_exists()? {
            return Ok(());
        }
        let intent: Intent = json(&path)?;
        ensure!(
            intent.version == 140 && intent.owner == self.binding,
            "foreign replacement intent"
        );
        let manifest = match self.manifest() {
            Ok(manifest) => Some(manifest),
            Err(error) if crate::index::is_corrupt_index_error(&error) => None,
            Err(error) => return Err(error),
        };
        if let Some(mut manifest) = manifest
            && manifest.active != intent.slot
            && self.slot(intent.slot).try_exists()?
        {
            ensure!(
                manifest.retired.len() < MAX_RETIRED,
                "retired incarnation capacity"
            );
            // Intent was durable before the unique directory was created, and
            // service scope incarnation equals its slot. Classification never
            // opens a half-built database or blocks the verified active index.
            let incarnation = Some(intent.slot);
            if !manifest.retired.iter().any(|old| old.slot == intent.slot) {
                manifest.retired.push(Retired {
                    slot: intent.slot,
                    incarnation,
                });
                write(self, "active.json", &manifest)?;
            }
        }
        fs::remove_file(path)?;
        crate::store_fs::sync_parent(&self.directory)
    }
}

impl Replacement {
    pub fn store(&self) -> FileStore {
        self.collection
            .copy_store_context(FileStore::new(self.collection.slot(self.intent.slot)))
    }
    /// Kernel validation must also verify retained inputs and applied/live source
    /// configuration before this coherent, revision-bound handoff.
    pub fn commit(
        &mut self,
        expected_head: Option<CurrentToken>,
        expected_settings: Sha256Digest,
    ) -> Result<CurrentToken> {
        self.commit_observed(expected_head, expected_settings, None, &mut |_| Ok(()))
    }

    /// Retain the selected service model authority while rechecking a replacement base.
    pub fn commit_from_store(
        &mut self,
        expected_head: Option<CurrentToken>,
        expected_settings: Sha256Digest,
        selected: &FileStore,
    ) -> Result<CurrentToken> {
        self.commit_observed(
            expected_head,
            expected_settings,
            Some(selected),
            &mut |_| Ok(()),
        )
    }
    pub(super) fn commit_observed(
        &mut self,
        expected_head: Option<CurrentToken>,
        expected_settings: Sha256Digest,
        selected: Option<&FileStore>,
        observer: &mut dyn FnMut(HandoffStage) -> Result<()>,
    ) -> Result<CurrentToken> {
        let store = self.store();
        let _writer = store.lock()?;
        let (mut manifest, old_scope, recovering_corrupt_manifest) =
            match self.collection.manifest() {
                Ok(manifest) => {
                    ensure!(
                        digest(&manifest)? == self.intent.expected,
                        "replacement selection plan expired"
                    );
                    let old = self
                        .collection
                        .context_store(self.collection.slot(manifest.active))?;
                    let old_scope = match old.current_scope(
                        &self.collection.owner.root,
                        &self.collection.owner.collection,
                    ) {
                        Ok(scope) => scope,
                        Err(error)
                            if expected_head.is_none()
                                && (error.is::<crate::index::IncompatibleIndex>()
                                    || crate::index::is_corrupt_index_error(&error)) =>
                        {
                            None
                        }
                        Err(error) => return Err(error),
                    };
                    if let Some(expected) = expected_head {
                        let scope = old_scope.as_ref().context("replacement base disappeared")?;
                        let base = selected.unwrap_or(&old);
                        ensure!(
                            base.directory() == old.directory(),
                            "replacement selection differs from reviewed base"
                        );
                        let token = base.current_read(scope)?.token()?;
                        ensure!(token == expected, "replacement publication base changed");
                    }
                    ensure!(
                        settings_id(&settings(&old, &self.collection.owner.root)?)
                            == expected_settings
                            && settings_id(&settings(&store, &self.collection.owner.root)?)
                                == expected_settings,
                        "replacement configuration changed before handoff"
                    );
                    (manifest, old_scope, false)
                }
                Err(error)
                    if expected_head.is_none()
                        && selected.is_none()
                        && crate::index::is_corrupt_index_error(&error) =>
                {
                    ensure!(
                        self.collection.corrupt_manifest_digest()? == self.intent.expected,
                        "replacement selection plan expired"
                    );
                    ensure!(
                        settings_id(&settings(&store, &self.collection.owner.root)?)
                            == expected_settings,
                        "replacement configuration changed before handoff"
                    );
                    let mut retired = Vec::new();
                    let incarnations = self.collection.directory.join("incarnations");
                    if incarnations.try_exists()? {
                        for entry in fs::read_dir(&incarnations)? {
                            let entry = entry?;
                            if let Some(name) = entry.file_name().to_str()
                                && let Ok(slot) = name.parse::<Incarnation>()
                                && slot != self.intent.slot
                                && retired.len() < MAX_RETIRED
                            {
                                retired.push(Retired {
                                    slot,
                                    incarnation: Some(slot),
                                });
                            }
                        }
                    }
                    (
                        Manifest {
                            version: 140,
                            owner: self.collection.binding,
                            epoch: 0,
                            active: self.intent.slot,
                            retired,
                            last_rebuild: None,
                        },
                        None,
                        true,
                    )
                }
                Err(error) => return Err(error),
            };
        let scope = store
            .current_scope(
                &self.collection.owner.root,
                &self.collection.owner.collection,
            )?
            .context("replacement has no owned head")?;
        ensure!(
            scope.incarnation == self.intent.slot,
            "replacement scope differs from owned incarnation directory"
        );
        ensure!(
            old_scope
                .as_ref()
                .is_none_or(|old| old.incarnation != scope.incarnation),
            "replacement must have a fresh incarnation"
        );
        let read = store.current_read(&scope)?;
        ensure!(
            !read.has_prepared_update()?,
            "replacement publication is incomplete"
        );
        read.verify_lexical_integrity()?;
        // The plain index has no keyed map: SQLite's own checks of the
        // replacement database stand in for the map traversal.
        crate::index::IndexWriter::open(store.directory())?.verify()?;
        let token = read.token()?;
        if !recovering_corrupt_manifest {
            manifest.retired.push(Retired {
                slot: manifest.active,
                incarnation: Some(old_scope.map_or(manifest.active, |scope| scope.incarnation)),
            });
        }
        manifest.active = self.intent.slot;
        manifest.epoch = manifest
            .epoch
            .checked_add(1)
            .context("manifest epoch exhausted")?;
        manifest.last_rebuild = Some(RebuildReceipt {
            job: self.intent.job,
            token,
        });
        // Complete authentication, quota inventory, serialization and sync before
        // excluding new request selection. Only the pointer replacement is gated.
        let prepared = prepare(&self.collection, &manifest)?;
        observer(HandoffStage::BeforeSwitch)?;
        let _lock = manifest_lock(&self.collection.directory)?;
        let current_expected = if recovering_corrupt_manifest {
            self.collection.corrupt_manifest_digest()?
        } else {
            digest(&self.collection.manifest()?)?
        };
        ensure!(
            current_expected == self.intent.expected,
            "replacement selection changed before handoff"
        );
        crate::durability::persist_synced(
            prepared.temporary,
            &self.collection.directory.join("active.json"),
        )?;
        observer(HandoffStage::AfterSwitch)?;
        fs::remove_file(self.collection.directory.join("replacement.json"))?;
        crate::store_fs::sync_parent(&self.collection.directory)?;
        Ok(token)
    }
}

#[cfg(test)]
mod tests;

/// Helper capabilities admit only the registered project's explicit store layout.
pub fn validate_location(path: &Path, data_root: &Path, collection: &str) -> Result<()> {
    let store = FileStore::new(path.canonicalize()?);
    let managed = store.managed_path()?;
    ensure!(
        managed.namespace == "collections-1.4"
            && managed.collection == collection
            && managed.root == data_root.canonicalize()?,
        "foreign service collection location"
    );
    Ok(())
}
/// The last one names no index and no source folder, and digests and captures
/// hold it only where it is present, so older indexes keep theirs.
const SETTINGS: [&str; 5] = [
    "roots.json",
    "extraction-policy.json",
    "compression-policy.json",
    "scan-limits.json",
    GeneratedFilesDefault::FILE,
];
fn settings(source: &FileStore, root: &str) -> Result<Vec<(&'static str, Vec<u8>)>> {
    let mut result = Vec::new();
    let mut total = 0usize;
    for name in SETTINGS {
        let path = source.directory().join(name);
        if !path.try_exists()? {
            continue;
        }
        let metadata = plain(&path)?;
        ensure!(
            metadata.is_file() && metadata.len() <= 262144,
            "invalid saved service configuration"
        );
        let mut bytes = Vec::new();
        File::open(path)?.take(262145).read_to_end(&mut bytes)?;
        total = total
            .checked_add(bytes.len())
            .context("saved configuration size overflow")?;
        ensure!(
            bytes.len() <= 262144 && total <= 1 << 20,
            "saved configuration budget exceeded"
        );
        if name == GeneratedFilesDefault::FILE {
            GeneratedFilesDefault::read(&bytes)?;
            result.push((name, bytes));
            continue;
        }
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        ensure!(
            value
                .get("owner_root")
                .or_else(|| value.get("root"))
                .and_then(serde_json::Value::as_str)
                == Some(root),
            "foreign saved service configuration"
        );
        if let Some(collection) = value.get("collection") {
            ensure!(
                collection.as_str() == Some(source.collection_id()?),
                "foreign configuration collection"
            );
        }
        result.push((name, bytes));
    }
    Ok(result)
}
fn settings_id(settings: &[(&str, Vec<u8>)]) -> Sha256Digest {
    let mut parts = Vec::new();
    for (name, bytes) in settings {
        parts.push(name.as_bytes());
        parts.push(bytes.as_slice());
    }
    framed_digest(b"service-saved-configuration/1.10", &parts)
}
/// Read-only native review uses the already existing writer advisory without
/// creating or rewriting a writer marker.
pub fn inspect_settings_digest(source: &FileStore, root: &str) -> Result<Sha256Digest> {
    let _writer = source.existing_writer_exclusion()?;
    Ok(settings_id(&settings(source, root)?))
}
/// Lock-free read of the atomically persisted settings files under an already
/// selected shared slot gate. Used by read-only previews so a running Verify
/// turn holding the slot writer lock never blocks previews with `registry_busy`.
/// Writers still re-verify under the exclusive writer lock before mutating.
pub fn read_settings_digest(source: &FileStore, root: &str) -> Result<Sha256Digest> {
    Ok(settings_id(&settings(source, root)?))
}
pub fn settings_digest(source: &FileStore, root: &str) -> Result<Sha256Digest> {
    let _writer = source.lock()?;
    Ok(settings_id(&settings(source, root)?))
}
/// Read the canonical saved-settings digest while retaining the native writer
/// across review and mutation. Never reacquire the same writer lock.
pub fn settings_digest_with_writer(
    source: &FileStore,
    root: &str,
    writer: &crate::WriterLock,
) -> Result<Sha256Digest> {
    crate::current::gate::check_writer(source, writer)?;
    Ok(settings_id(&settings(source, root)?))
}
pub fn copy_settings(
    source: &FileStore,
    target: &FileStore,
    root: &str,
    quota: &Quota,
) -> Result<Sha256Digest> {
    let _writer = target.lock()?;
    ensure!(
        source.managed_path()?.logical.canonicalize()?
            == target.managed_path()?.logical.canonicalize()?
            && source.directory() != target.directory(),
        "replacement configuration owner mismatch"
    );
    let settings = settings(source, root)?;
    let reservation = quota.reserve(source.collection_id()?, 1 << 20)?;
    for (name, bytes) in &settings {
        let mut destination = reservation.create_file(target.directory().join(name))?;
        destination.write_all(bytes)?;
        destination.sync_all()?;
    }
    Ok(settings_id(&settings))
}

/// Give a rebuilt index the setting for generated files of the index that it
/// replaces, also when that one had none.
pub fn restore_generated_files_setting(
    store: &FileStore,
    setting: Option<GeneratedFilesDefault>,
) -> Result<()> {
    let _writer = store.lock()?;
    let directory = store.directory();
    if crate::generated_files::load(directory)? == setting {
        return Ok(());
    }
    let path = directory.join(GeneratedFilesDefault::FILE);
    let Some(setting) = setting else {
        fs::remove_file(&path)?;
        return crate::store_fs::sync_parent(directory);
    };
    let bytes = setting.bytes()?;
    let reservation =
        Quota::for_store(store)?.reserve(store.collection_id()?, bytes.len() as u64)?;
    reservation.charge(bytes.len() as u64)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(&bytes)?;
    file.as_file().sync_all()?;
    file.persist(&path)
        .context("publish the setting for generated files")?;
    crate::store_fs::sync_parent(directory)
}

/// Retains selection replacement exclusion through a short owning control commit.
pub(crate) struct ExistingSelection {
    pub(crate) store: FileStore,
    _gate: Gate,
    _manifest: super::OwnershipFile,
}

// SPDX-License-Identifier: Apache-2.0
//! Explicit native filesystem preparation after an exact catalog reservation.
//! No evidence read, indexing job, watcher or model setup is performed here.
use airk_core::{
    catalog_setup::{IndexSetupReceipt, IndexSetupRequest, SetupStage, SetupStorageAction},
    identity::{Incarnation, Sha256Digest, framed_digest},
};
use airk_store::service::{
    collection::Collection,
    data_scope,
    registry::{ServiceRegistry, catalog::setup::IndexSetupConflict},
};
#[cfg(test)]
use airk_store::{WriterLock, roots::RootConfig, service::collection::Selection};
use anyhow::{Context, Result, ensure};
#[cfg(test)]
use std::ffi::OsStr;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::{Path, PathBuf},
};

/// A read-only validation failure after the review verified receipt absence.
#[derive(Debug)]
pub(crate) struct IndexSetupReviewRejected;

impl std::fmt::Display for IndexSetupReviewRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("native index setup review rejected")
    }
}

pub struct NativeSetupReview {
    control: PathBuf,
    request: IndexSetupRequest,
    parent: DirectoryPin,
    existing_data: Option<DirectoryPin>,
    sources: Vec<DirectoryPin>,
    storage_action: SetupStorageAction,
    metadata_plan: Sha256Digest,
    legacy_adoption: Option<Sha256Digest>,
}
impl NativeSetupReview {
    pub(crate) fn storage_action(&self) -> SetupStorageAction {
        self.storage_action
    }
    pub(crate) fn review_digest(&self) -> Result<Sha256Digest> {
        self.parent.check()?;
        let data = self
            .existing_data
            .as_ref()
            .map(|pin| {
                pin.check()?;
                pin.identity()
            })
            .transpose()?;
        let sources = self
            .sources
            .iter()
            .map(|pin| {
                pin.check()?;
                pin.identity()
            })
            .collect::<Result<Vec<_>>>()?;
        let digest = framed_digest(
            b"airk/catalog-native-setup-review/1",
            &[&serde_json::to_vec(&(
                self.request.identity()?,
                self.storage_action,
                self.metadata_plan,
                self.parent.identity()?,
                data,
                sources,
            ))?],
        );
        Ok(match self.legacy_adoption {
            None => digest,
            Some(plan) => framed_digest(
                b"airk/catalog-native-legacy-adoption-review/1",
                &[digest.as_bytes(), plan.as_bytes()],
            ),
        })
    }
}

/// Pins actual native owners until the preparation receipt has committed.
/// The opaque Store proof is never returned to a frontend or extracted alone.
pub enum PreparedIndexSetup {
    Anchored(airk_store::service::registry::catalog::setup::storage::PreparedStorage),
}
impl PreparedIndexSetup {
    pub fn record(self, registry: &mut ServiceRegistry) -> Result<IndexSetupReceipt> {
        match self {
            Self::Anchored(storage) => storage.record(registry),
        }
    }
}

/// Read-only review. New custom storage requires an existing canonical parent;
/// only its explicitly selected leaf can be created by `prepare`.
pub fn review(control: &Path, request: &IndexSetupRequest) -> Result<NativeSetupReview> {
    review_inner(control, request, None)
}
fn review_inner(
    control: &Path,
    request: &IndexSetupRequest,
    legacy_adoption: Option<Sha256Digest>,
) -> Result<NativeSetupReview> {
    airk_host::install_layout::validate_control_root(control)?;
    let control = control.canonicalize()?;
    let registry = ServiceRegistry::open_saved(&control)?;
    let state = registry
        .catalog_state()?
        .context("native catalog unavailable")?;
    ensure!(
        state.namespace == request.key.namespace && state.activated,
        "native setup catalog changed"
    );
    let previous = registry.index_setup_receipt(request.caller, &request.key)?;
    if let Some(previous) = &previous {
        ensure!(
            previous.request == *request && previous.legacy_adoption == legacy_adoption,
            "native setup request key conflict"
        );
        ensure!(
            previous.stage != SetupStage::Ready,
            "index setup is already ready; read its saved receipt"
        );
    } else {
        if state.revision != request.expected_catalog_revision {
            return Err(anyhow::Error::new(IndexSetupConflict::StaleRevision)
                .context(IndexSetupReviewRejected));
        }
        if legacy_adoption.is_none() {
            // Refuse a source or data root inside AIRK-private locations at
            // review time. The reservation repeats this in its transaction.
            let additional = request
                .sources
                .iter()
                .filter(|source| !source.owner)
                .map(|source| source.canonical_path.clone())
                .collect::<Vec<_>>();
            registry
                .preflight_source_isolation(&request.registration, &additional)
                .context(IndexSetupReviewRejected)?;
        }
    }
    let mut review = if previous.is_some() {
        review_filesystem(control, request, true)?
    } else {
        review_filesystem(control, request, false).context(IndexSetupReviewRejected)?
    };
    review.legacy_adoption = legacy_adoption;
    Ok(review)
}

/// Split review pins the same physical inputs, while its distinct native intent
/// owns preparation and keeps all destination evidence sealed.
pub(crate) fn review_split(
    control: &Path,
    request: &airk_core::catalog_split::SplitRequest,
) -> Result<NativeSetupReview> {
    airk_host::install_layout::validate_control_root(control)?;
    request.validate()?;
    let context = split_format_request(request)?;
    let mut review = review_filesystem(control.canonicalize()?, &context, false)?;
    let collection = Path::new(&context.registration.data_root)
        .join("collections-1.4")
        .join(&context.registration.collection);
    match fs::symlink_metadata(&collection) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
        Ok(_) => anyhow::bail!("split destination collection must be fresh independent storage"),
    }
    review.metadata_plan = framed_digest(
        b"airk/split-native-setup-review/1",
        &[
            review.metadata_plan.as_bytes(),
            request.identity()?.as_bytes(),
        ],
    );
    Ok(review)
}
fn split_format_request(
    request: &airk_core::catalog_split::SplitRequest,
) -> Result<IndexSetupRequest> {
    Ok(IndexSetupRequest {
        caller: request.caller,
        key: request.key.clone(),
        expected_catalog_revision: request.expected_catalog_revision,
        name: request.destination_name.clone(),
        registration: request.destination_registration.clone(),
        sources: airk_core::catalog_setup::canonical_setup_sources(
            &request
                .source_configuration
                .aliases
                .iter()
                .map(|(alias, path)| airk_core::catalog_setup::SetupSource {
                    canonical_path: path.clone(),
                    aliases: vec![alias.clone()],
                    owner: false,
                })
                .chain(std::iter::once(airk_core::catalog_setup::SetupSource {
                    canonical_path: request.original_registration.root.clone(),
                    aliases: vec![],
                    owner: true,
                }))
                .collect::<Vec<_>>(),
        )?,
        setup_watch: false,
    })
}
pub(crate) fn prepare_split(
    registry: &ServiceRegistry,
    control: &Path,
    state: &airk_store::service::registry::catalog::split::NativeSplitState,
) -> Result<airk_store::service::registry::catalog::setup::storage::PreparedSplitStorage> {
    let context = split_format_request(&state.snapshot().request)?;
    // Exact accepted partial state may now exist; revalidate its owned prefix,
    // preserving the original parent/source directory objects through Store CAS.
    let review = review_filesystem(control.canonicalize()?, &context, true)?;
    review.review_digest()?;
    let pins = split_pins(review);
    airk_store::service::registry::catalog::setup::storage::prepare_split_storage(
        registry, control, state, pins,
    )
}
fn split_pins(
    review: NativeSetupReview,
) -> airk_store::service::registry::catalog::setup::storage::NativeSetupPins {
    #[cfg(unix)]
    {
        airk_store::service::registry::catalog::setup::storage::NativeSetupPins::from_native_review(
            review.parent.file,
            review.existing_data.map(|pin| pin.file),
            review.sources.into_iter().map(|pin| pin.file).collect(),
        )
    }
    #[cfg(windows)]
    {
        let mut ancestors = review.parent._ancestors;
        let data = review.existing_data.map(|pin| {
            ancestors.extend(pin._ancestors);
            pin.file
        });
        let sources = review
            .sources
            .into_iter()
            .map(|pin| {
                ancestors.extend(pin._ancestors);
                pin.file
            })
            .collect();
        airk_store::service::registry::catalog::setup::storage::NativeSetupPins::from_native_review_with_ancestors(review.parent.file,data,sources,ancestors)
    }
}

fn review_filesystem(
    control: PathBuf,
    request: &IndexSetupRequest,
    reserved: bool,
) -> Result<NativeSetupReview> {
    validate_request(&control, request)?;
    let metadata_plan =
        airk_store::service::registry::catalog::setup::validate_setup_metadata_plan(
            &control, request,
        )?;
    let data = Path::new(&request.registration.data_root);
    let parent = DirectoryPin::open(
        data.parent()
            .context("custom index storage has no parent")?,
    )?;
    let storage_action = validate_destination(data, &control, request.key.namespace, reserved)?;
    if !reserved {
        let collection = data
            .join("collections-1.4")
            .join(&request.registration.collection);
        match fs::symlink_metadata(&collection) {
            Ok(_) => {
                Collection::existing(
                    data,
                    &request.registration.root,
                    &request.registration.collection,
                )?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
    }
    let existing_data = if matches!(storage_action, SetupStorageAction::CreateMissingLeaf) {
        None
    } else {
        Some(DirectoryPin::open(data)?)
    };
    let sources = request
        .sources
        .iter()
        .map(|source| DirectoryPin::open(Path::new(&source.canonical_path)))
        .collect::<Result<Vec<_>>>()?;
    Ok(NativeSetupReview {
        control,
        request: request.clone(),
        parent,
        existing_data,
        sources,
        storage_action,
        metadata_plan,
        legacy_adoption: None,
    })
}

pub fn prepare(
    registry: &ServiceRegistry,
    control: &Path,
    review: NativeSetupReview,
) -> Result<PreparedIndexSetup> {
    ensure!(
        control.canonicalize()? == review.control,
        "native setup control changed after review"
    );
    let receipt = registry
        .index_setup_receipt(review.request.caller, &review.request.key)?
        .context("native setup requires its saved reservation before filesystem preparation")?;
    ensure!(
        receipt.request == review.request && receipt.legacy_adoption == review.legacy_adoption,
        "native setup reservation request changed"
    );
    review.review_digest()?;
    #[cfg(unix)]
    let pins =
        airk_store::service::registry::catalog::setup::storage::NativeSetupPins::from_native_review(
            review.parent.file,
            review.existing_data.map(|pin| pin.file),
            review.sources.into_iter().map(|pin| pin.file).collect(),
        );
    #[cfg(windows)]
    let pins = {
        // Retain every original deny-delete ancestor through Store's CAS. Private
        // staged children use HANDLE-relative writes and never path constructors.
        let mut ancestors = review.parent._ancestors;
        let data = review.existing_data.map(|pin| {
            ancestors.extend(pin._ancestors);
            pin.file
        });
        let sources = review
            .sources
            .into_iter()
            .map(|pin| {
                ancestors.extend(pin._ancestors);
                pin.file
            })
            .collect();
        airk_store::service::registry::catalog::setup::storage::NativeSetupPins::from_native_review_with_ancestors(review.parent.file,data,sources,ancestors)
    };
    let storage = airk_store::service::registry::catalog::setup::storage::prepare_index_storage(
        registry, control, &receipt, pins,
    )?;
    Ok(PreparedIndexSetup::Anchored(storage))
}

fn validate_request(
    control: &Path,
    request: &IndexSetupRequest,
) -> Result<BTreeMap<String, String>> {
    request.validate()?;
    let registration = &request.registration;
    ensure!(
        airk_kernel::service_projects::planned_registration(
            Path::new(&registration.root),
            Path::new(&registration.data_root),
            &registration.collection,
        )? == *registration,
        "native setup paths must be canonical"
    );
    let data = Path::new(&registration.data_root);
    ensure!(
        !data.starts_with(control) && !control.starts_with(data),
        "index storage overlaps service control"
    );
    let mut accepted = Vec::<PathBuf>::new();
    let mut aliases = BTreeMap::new();
    for source in &request.sources {
        let path = Path::new(&source.canonical_path);
        let metadata = fs::symlink_metadata(path)?;
        plain_directory(&metadata)?;
        ensure!(
            path.canonicalize()? == path,
            "native source root redirected"
        );
        ensure!(
            !path.starts_with(data)
                && !data.starts_with(path)
                && !path.starts_with(control)
                && !control.starts_with(path),
            "native setup source overlaps private storage"
        );
        ensure!(
            !accepted
                .iter()
                .any(|old| old.starts_with(path) || path.starts_with(old)),
            "native setup source roots overlap"
        );
        accepted.push(path.into());
        for alias in &source.aliases {
            airk_store::roots::validate_alias(alias)?;
            ensure!(
                fs::symlink_metadata(Path::new(&registration.root).join(format!("@{alias}")))
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                "native source alias namespace is occupied or unavailable"
            );
            aliases.insert(alias.clone(), source.canonical_path.clone());
        }
    }
    airk_store::roots::validate_planned_sources(Path::new(&registration.root), data, &aliases)?;
    Ok(aliases)
}

fn validate_destination(
    data: &Path,
    control: &Path,
    namespace: Incarnation,
    reserved: bool,
) -> Result<SetupStorageAction> {
    let metadata = match fs::symlink_metadata(data) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(SetupStorageAction::CreateMissingLeaf);
        }
        Err(e) => return Err(e.into()),
    };
    plain_directory(&metadata)?;
    ensure!(
        data.canonicalize()? == data,
        "native setup destination redirected"
    );
    if data_scope::has_saved_binding(data, control, namespace)? {
        return Ok(SetupStorageAction::ReuseOwnedStorage);
    }
    if fs::read_dir(data)?.next().transpose()?.is_none() {
        return Ok(SetupStorageAction::ClaimExistingEmptyStorage);
    }
    ensure!(
        reserved && data_scope::recoverable_setup_binding(data, control, namespace)?,
        "custom index storage is occupied without matching native ownership"
    );
    Ok(SetupStorageAction::ResumeReservedStorageClaim)
}

#[cfg(test)]
fn prepare_configuration(
    selection: &Selection,
    writer: &WriterLock,
    request: &IndexSetupRequest,
) -> Result<Sha256Digest> {
    let mut aliases = BTreeMap::new();
    for source in &request.sources {
        for alias in &source.aliases {
            aliases.insert(alias.clone(), source.canonical_path.clone());
        }
    }
    airk_store::roots::validate_sources(
        Path::new(&request.registration.root),
        Path::new(&request.registration.data_root),
        &aliases,
    )?;
    let directory = selection.store.directory();
    let config_path = directory.join("roots.json");
    if let Ok(metadata) = fs::symlink_metadata(&config_path) {
        plain_file(&config_path, &metadata)?;
    }
    let mut config = RootConfig::load(directory, &request.registration.root)?;
    ensure!(
        config
            .roots
            .iter()
            .all(|(alias, path)| aliases.get(alias) == Some(path)),
        "saved source configuration differs from the reserved setup"
    );
    if config.roots != aliases || !config_path.try_exists()? {
        config.roots = aliases;
        let quota = airk_store::quota::Quota::for_store(&selection.store)?;
        let reservation = quota.reserve(&request.registration.collection, 96 * 1024)?;
        reservation.charge(96 * 1024)?;
        selection
            .store
            .invalidate_owned_state_before_mutation(writer)?;
        config.save(directory)?;
    }
    let actual = RootConfig::load(directory, &request.registration.root)?;
    Ok(framed_digest(
        b"airk/catalog-source-configuration/1",
        &[
            request.registration.root.as_bytes(),
            &serde_json::to_vec(&actual.roots)?,
        ],
    ))
}

fn plain_directory(metadata: &fs::Metadata) -> Result<()> {
    ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "native setup requires a plain directory"
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "native setup refuses redirected directories"
        );
    }
    Ok(())
}
#[cfg(test)]
fn plain_file(path: &Path, metadata: &fs::Metadata) -> Result<()> {
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink(),
        "native setup refuses linked metadata"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(
            metadata.nlink() == 1,
            "native setup refuses hard-linked metadata"
        );
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "native setup refuses redirected metadata"
        );
        ensure!(
            file_identity(&File::open(path)?)?.2 == 1,
            "native setup refuses hard-linked metadata"
        );
    }
    #[cfg(not(windows))]
    let _ = path;
    Ok(())
}

/// Native object identity, with no timestamp/content-derived ownership shortcut.
struct DirectoryPin {
    path: PathBuf,
    file: File,
    #[cfg(windows)]
    _ancestors: Vec<File>,
}
impl DirectoryPin {
    fn identity(&self) -> Result<(u64, u64)> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let metadata = self.file.metadata()?;
            Ok((metadata.dev(), metadata.ino()))
        }
        #[cfg(windows)]
        {
            let (volume, index, _) = file_identity(&self.file)?;
            Ok((u64::from(volume), index))
        }
    }
    fn open(path: &Path) -> Result<Self> {
        ensure!(
            path.is_absolute() && path.canonicalize()? == path,
            "custom storage parent must already exist at its canonical location"
        );
        let metadata = fs::symlink_metadata(path)?;
        plain_directory(&metadata)?;
        #[cfg(unix)]
        let file = {
            use std::os::unix::fs::OpenOptionsExt;
            fs::OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC)
                .open(path)?
        };
        #[cfg(windows)]
        let (file, ancestors) = {
            use std::os::windows::fs::OpenOptionsExt;
            let paths: Vec<_> = path.ancestors().collect();
            ensure!(
                paths.len() <= 128,
                "native setup path component budget exceeded"
            );
            let mut ancestors = Vec::new();
            for ancestor in paths.into_iter().rev() {
                let handle = fs::OpenOptions::new()
                    .read(true)
                    // Attribute-only handles do not participate in Windows
                    // delete sharing. FILE_TRAVERSE activates read/execute
                    // sharing without requesting directory enumeration.
                    .access_mode(0x80 | 0x20)
                    .share_mode(3)
                    .custom_flags(0x02000000 | 0x00200000)
                    .open(ancestor)?;
                plain_directory(&handle.metadata()?)?;
                ancestors.push(handle);
            }
            let file = ancestors.pop().context("directory pin missing")?;
            (file, ancestors)
        };
        let pin = Self {
            path: path.into(),
            file,
            #[cfg(windows)]
            _ancestors: ancestors,
        };
        pin.check()?;
        Ok(pin)
    }
    fn check(&self) -> Result<()> {
        let metadata = fs::symlink_metadata(&self.path)?;
        plain_directory(&metadata)?;
        ensure!(
            self.path.canonicalize()? == self.path,
            "native setup directory redirected"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let pinned = self.file.metadata()?;
            ensure!(
                metadata.dev() == pinned.dev() && metadata.ino() == pinned.ino(),
                "native setup directory object changed"
            );
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let current = fs::OpenOptions::new()
                .read(true)
                .access_mode(0x80 | 0x20)
                .share_mode(3)
                .custom_flags(0x02000000 | 0x00200000)
                .open(&self.path)?;
            let (volume, index, _) = file_identity(&current)?;
            ensure!(
                self.identity()? == (u64::from(volume), index),
                "native setup directory object changed"
            );
        }
        Ok(())
    }
    #[cfg(test)]
    fn create_leaf(&self, name: &OsStr) -> Result<()> {
        self.check()?;
        ensure!(
            Path::new(name).components().count() == 1,
            "invalid custom storage leaf"
        );
        #[cfg(unix)]
        {
            use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
            let name = std::ffi::CString::new(name.as_bytes())?;
            // SAFETY: the retained directory descriptor and terminated single
            // leaf name are live; mkdirat never resolves a mutable parent path.
            let result = unsafe { libc::mkdirat(self.file.as_raw_fd(), name.as_ptr(), 0o700) };
            if result != 0 {
                return Err(std::io::Error::last_os_error())
                    .context("create explicitly selected index leaf");
            }
        }
        #[cfg(windows)]
        fs::create_dir(self.path.join(name))?;
        self.check()?;
        Ok(())
    }
}

#[cfg(windows)]
fn file_identity(file: &File) -> Result<(u32, u64, u32)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut information = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the retained handle and correctly sized output remain live.
    ensure!(
        unsafe {
            GetFileInformationByHandle(file.as_raw_handle().cast(), information.as_mut_ptr())
        } != 0,
        "native setup file identity inspection failed"
    );
    // SAFETY: the successful native call initialized the full output.
    let information = unsafe { information.assume_init() };
    Ok((
        information.dwVolumeSerialNumber,
        (u64::from(information.nFileIndexHigh) << 32) | u64::from(information.nFileIndexLow),
        information.nNumberOfLinks,
    ))
}

#[cfg(test)]
mod tests;

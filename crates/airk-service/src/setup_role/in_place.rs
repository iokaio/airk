// SPDX-License-Identifier: Apache-2.0
//! Admission for verified managed replacement and repair.
use super::*;
use airk_core::install_record::{
    IndexDeletion, OperationKind,
    setup_recovery::{InstallationImage, active::Target},
};
use airk_host::user_paths::canonical_location;
use airk_installer::runtime_install::state_contract::release_version;
use airk_process::directory::{self, ObjectIdentity, OpenedDirectory};
use airk_store::service::registry::{catalog, checkpoint, runtime_contract};
use std::{
    collections::HashSet,
    io::ErrorKind,
    time::{Duration, Instant},
};

fn replacement_package(requester: &str) -> Option<(plan::Host, Installer)> {
    match requester {
        "inno" => Some((plan::Host::Windows, Installer::Inno)),
        "install-sh" => Some((plan::Host::Linux, Installer::InstallSh)),
        "dmg" => Some((plan::Host::Macos, Installer::Dmg)),
        _ => None,
    }
}

fn requested_replacement(operation: &SetupOperation) -> Option<(plan::Host, Installer)> {
    match operation.kind {
        OperationKind::Repair | OperationKind::Upgrade => {
            replacement_package(&operation.requested_by)
        }
        _ => None,
    }
}

pub(super) fn is_unix_installer_request(host: plan::Host, operation: &SetupOperation) -> bool {
    matches!(
        replacement_package(&operation.requested_by),
        Some((plan::Host::Linux, Installer::InstallSh)) if host == plan::Host::Linux
    ) || matches!(
        replacement_package(&operation.requested_by),
        Some((plan::Host::Macos, Installer::Dmg)) if host == plan::Host::Macos
    )
}

pub(super) fn managed_request(host: Host, operation: &SetupOperation) -> bool {
    replacement_package(&operation.requested_by).is_some_and(|(platform, _)| platform == host)
}

pub(super) fn same_package(
    host: plan::Host,
    operation: &SetupOperation,
    installed: &InstallRecord,
) -> bool {
    replacement_package(&operation.requested_by) == Some((host, installed.installed_by.installer))
}

pub(super) fn is_replacement_request(operation: &SetupOperation) -> bool {
    requested_replacement(operation).is_some()
}

pub(super) fn is_unix_replacement(operation: &SetupOperation, installed: &InstallRecord) -> bool {
    requested_replacement(operation).is_some_and(|(host, installer)| {
        host != plan::Host::Windows && installer == installed.installed_by.installer
    })
}

pub(super) fn managed(installer: Installer) -> bool {
    matches!(
        installer,
        Installer::Inno | Installer::InstallSh | Installer::Dmg
    )
}

/// Whether this build shares the storage a record names.
pub(super) fn current_state(record: &InstallRecord) -> bool {
    record.schema == RECORD_SCHEMA
        && record.contracts.state == state_contract_for(record.installed_by.installer)
}

/// Whether a verified record is a replacement source: a managed installation
/// whose storage belongs to another generation. Setup reads its metadata only;
/// its folders stay as they are and the replacement gets fresh ones.
pub(super) fn replaces_storage(record: &InstallRecord) -> bool {
    record.schema == RECORD_SCHEMA
        && managed(record.installed_by.installer)
        && !current_state(record)
}

/// The operation and transition that take a verified managed record to
/// `version`. Every stage of setup uses this one rule.
fn transition(installed: &InstallRecord, version: &str) -> Result<(OperationKind, Transition)> {
    let old = release_version(&installed.version)
        .with_context(|| format!("in_place_version_unverified: {}", installed.version))?;
    let new = release_version(version)
        .with_context(|| format!("in_place_version_unverified: {version}"))?;
    ensure!(
        new >= old,
        "in_place_downgrade_refused: AIRK {version} is older than the installed AIRK {}",
        installed.version
    );
    let kind = if new == old {
        OperationKind::Repair
    } else {
        OperationKind::Upgrade
    };
    if !replaces_storage(installed) {
        return Ok((kind, Transition::Retain));
    }
    ensure!(
        new > old,
        "in_place_downgrade_refused: AIRK {} uses {}; a newer AIRK package is required to replace it",
        installed.version,
        installed.contracts.state
    );
    Ok((kind, Transition::Replace))
}

pub(super) fn require_start_state(record: &InstallRecord) -> Result<()> {
    ensure!(
        record.installed_by.installer != Installer::Portable || portable_fixture_selected(),
        "portable_registration_retired: open a current managed AIRK installer for instructions on preserving the old registration"
    );
    ensure!(
        !managed(record.installed_by.installer) || current_state(record),
        "in_place_state_incompatible: managed startup requires {STATE_CONTRACT}; replace the installed AIRK package to create fresh storage"
    );
    Ok(())
}

pub(super) fn replacement_kind(
    host: plan::Host,
    installed: &InstallRecord,
    operation: &SetupOperation,
    version: &str,
) -> Result<OperationKind> {
    ensure!(
        same_package(host, operation, installed) && installed.schema == RECORD_SCHEMA,
        "clean_break_uninstall_required: complete the original owned uninstall before replacing this installation"
    );

    ensure!(
        operation.options.delete_indexes == IndexDeletion::Keep,
        "in_place_reset_refused: an upgrade or repair must keep the installed data"
    );

    let (kind, transition) = transition(installed, version)?;
    // Placement has to stop the installed service first. Refuse before
    // admission when this build cannot speak the protocol its record names.
    effects::lifecycle::recorded_protocol(installed, setup_protocol())?;
    if transition == Transition::Replace {
        ensure!(
            operation.locations.program == installed.locations.program,
            "in_place_program_mismatch: use the verified installed program location"
        );
        for (index, (role, path)) in plan::roles(&operation.locations)
            .into_iter()
            .skip(1)
            .enumerate()
        {
            ensure!(
                path.ends_with(plan::managed_storage_suffix(installed.install_id, index)),
                "in_place_location_unreviewed: {role} does not use this build's fresh folder for the installation"
            );
        }
    } else {
        ensure!(
            operation.locations == installed.locations,
            "in_place_locations_mismatch: use the installed program, data, state, cache and log locations"
        );
    }
    Ok(kind)
}

struct LocationIdentity {
    path: PathBuf,
    /// Existing directories paired with the remaining path below each one.
    ancestors: Vec<(ObjectIdentity, PathBuf)>,
}

impl LocationIdentity {
    fn read(path: &Path) -> Result<Self> {
        files::no_links(path)?;
        let path = canonical_location(path)?;
        let ancestor =
            files::existing_ancestor(&path).context("location has no accessible ancestor")?;
        let opened = OpenedDirectory::open(&ancestor)?;
        let ancestors = std::iter::once(opened.as_file())
            .chain(opened.ancestor_files())
            .zip(ancestor.ancestors())
            .map(|(file, parent)| {
                Ok((
                    directory::identity(file)?,
                    path.strip_prefix(parent)?.to_path_buf(),
                ))
            })
            .collect::<Result<_>>()?;
        Ok(Self { path, ancestors })
    }

    fn overlaps(&self, other: &Self) -> bool {
        let fold_case = cfg!(any(windows, target_os = "macos"));
        plan::related(&self.path, &other.path, fold_case)
            || self.ancestors.iter().any(|(left, left_suffix)| {
                other.ancestors.iter().any(|(right, right_suffix)| {
                    left == right && plan::related(left_suffix, right_suffix, fold_case)
                })
            })
    }
}

/// Compare a new location with a folder that Setup leaves alone. Without a
/// readable identity of that folder, the two paths decide.
pub(super) fn locations_overlap(selected: &Path, kept: &Path) -> Result<bool> {
    let selected = LocationIdentity::read(selected)?;
    Ok(match LocationIdentity::read(kept) {
        Ok(kept) => selected.overlaps(&kept),
        Err(_) => plan::related(
            &selected.path,
            kept,
            cfg!(any(windows, target_os = "macos")),
        ),
    })
}

pub(super) fn managed_location_problems(
    selected: &airk_core::install_record::Locations,
    prior: Option<&airk_core::install_record::Locations>,
) -> Result<Vec<String>> {
    let observe = |locations: &airk_core::install_record::Locations| {
        plan::roles(locations)
            .into_iter()
            .map(|(role, path)| Ok((role, LocationIdentity::read(&path)?)))
            .collect::<Result<Vec<_>>>()
    };
    let chosen = observe(selected)?;
    let previous = prior.map(observe).transpose()?.unwrap_or_default();
    let mut problems = Vec::new();
    for (index, (role, location)) in chosen.iter().enumerate() {
        for (other_role, other) in &chosen[index + 1..] {
            if location.overlaps(other) {
                problems.push(format!(
                    "managed_location_overlap: {role} location {} overlaps the selected {other_role} location {}",
                    display_path(&location.path), display_path(&other.path)
                ));
            }
        }
        for (old_role, old) in &previous {
            if *role == "program"
                && *old_role == "program"
                && prior.is_some_and(|prior| selected.program == prior.program)
            {
                continue;
            }
            if location.overlaps(old) {
                problems.push(format!(
                    "predecessor_location_overlap: {role} location {} overlaps the original {old_role} location {}",
                    display_path(&location.path), display_path(&old.path)
                ));
            }
        }
    }
    Ok(problems)
}

#[cfg(test)]
#[test]
fn managed_overlap_checks_native_aliases_with_missing_suffixes() {
    let shared = ObjectIdentity::Unix {
        device: 17,
        inode: 42,
    };
    let first = LocationIdentity {
        path: PathBuf::from("/mount/old/data"),
        ancestors: vec![(shared, PathBuf::from("data"))],
    };
    let beneath = LocationIdentity {
        path: PathBuf::from("/alias/new/data/indexes"),
        ancestors: vec![(shared, PathBuf::from("data/indexes"))],
    };
    let sibling = LocationIdentity {
        path: PathBuf::from("/alias/new/database"),
        ancestors: vec![(shared, PathBuf::from("database"))],
    };
    assert!(first.overlaps(&beneath));
    assert!(beneath.overlaps(&first));
    assert!(!first.overlaps(&sibling));
}

pub(super) struct Placement {
    pub locations: airk_core::install_record::Locations,
    pub kind: OperationKind,
    pub install_id: Incarnation,
    pub transition: Transition,
    pub prior_digest: Option<Sha256Digest>,
    pub bases: Option<[PathBuf; 4]>,
    /// `installed`, `new`, `kept` or `kept_reindex`.
    pub storage: &'static str,
    /// Kept data that this placement leaves where it is.
    pub left: Vec<kept::Left>,
}

impl Placement {
    pub(super) fn write_scalars(
        &self,
        folder: &Path,
        location_problems: bool,
        blockers: bool,
        needs_predecessor_acknowledgement: bool,
        operation_id: Incarnation,
    ) -> Result<()> {
        let kind = match self.kind {
            OperationKind::Install => "install",
            OperationKind::Repair => "repair",
            OperationKind::Upgrade => "upgrade",
            _ => bail!("setup_review_refused: cannot project a removal as placement"),
        };
        let fields = [
            ("operation-id", operation_id.to_string()),
            ("kind", kind.to_owned()),
            ("transition", self.transition.as_str().to_owned()),
            ("install-id", self.install_id.to_string()),
            ("storage", self.storage.to_owned()),
            (
                "prior-record-sha256",
                self.prior_digest
                    .map_or_else(|| "none".into(), |digest| digest.to_string()),
            ),
            ("has-location-problems", location_problems.to_string()),
            ("has-blockers", blockers.to_string()),
            (
                "needs-predecessor-acknowledgement",
                needs_predecessor_acknowledgement.to_string(),
            ),
        ];
        for (name, value) in fields {
            write_scalar(folder, &format!("plan-{name}.txt"), &value)?;
        }
        for (role, path) in plan::roles(&self.locations) {
            let value = path.to_str().context("non-UTF-8 location")?;
            write_scalar(folder, &format!("plan-location-{role}.txt"), value)?;
        }
        if let Some(bases) = &self.bases {
            for ((role, _), base) in plan::STORAGE_SUFFIXES.into_iter().zip(bases) {
                write_scalar(
                    folder,
                    &format!("plan-base-{role}.txt"),
                    &display_path(base),
                )?;
            }
        }
        Ok(())
    }
}

pub(super) fn write_scalar(folder: &Path, name: &str, value: &str) -> Result<()> {
    ensure!(
        value.len() < airk_core::install_record::MAX_SETUP_OPERATION_BYTES && !value.contains('\0'),
        "setup_review_refused: scalar is too large or contains a NUL"
    );
    files::write_owner_file(folder, name, format!("{value}\n").as_bytes())
}

fn account_base(_host: Host) -> Result<PathBuf> {
    use airk_process::user_folders;
    #[cfg(all(test, windows))]
    if let Some(account) = in_place_journey::account_base() {
        return Ok(account);
    }
    #[cfg(windows)]
    if _host == Host::Windows {
        #[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
        if let Some(root) = user_folders::i4_fixture_root() {
            return Ok(root.to_owned());
        }
        return user_folders::known_folder(user_folders::KnownFolder::LocalAppData);
    }
    user_folders::home()
}

/// `DefaultRootName` of the Windows installer.
const DEFAULT_ROOT: &str = "AIRK Service";

fn platform_bases(host: Host) -> Result<[PathBuf; 4]> {
    let xdg = ["XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME"]
        .map(|name| std::env::var_os(name).map(PathBuf::from));
    Ok(plan::managed_bases(host, &account_base(host)?, xdg))
}

fn reviewed_path(path: &Path) -> Result<PathBuf> {
    use std::path::Component;
    ensure!(
        path.is_absolute()
            && !path
                .components()
                .any(|part| matches!(part, Component::CurDir | Component::ParentDir)),
        "location_refused: use an absolute location without traversal"
    );
    files::no_links(path)?;
    let ancestor = files::existing_ancestor(path).context("location has no accessible ancestor")?;
    require_parent(&ancestor, path)?;
    canonical_location(path)
}

/// The existing folder that will hold a new location. The Windows installer
/// creates its default root private to this account before it places anything.
/// A review does not create it, so it accepts that one folder as missing.
pub(super) fn require_parent(ancestor: &Path, path: &Path) -> Result<()> {
    if cfg!(windows)
        && account_base(Host::Windows)? == ancestor
        && path.ancestors().any(|part| {
            part.parent() == Some(ancestor)
                && part
                    .file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case(DEFAULT_ROOT))
        })
    {
        return files::no_links(ancestor);
    }
    files::safe_parent(ancestor)
}

/// The base folders of a review, for data, state, cache and logs. `unchosen`
/// marks the ones that the installer page shows and nobody chose.
pub(super) struct ReviewBases {
    pub given: [Option<PathBuf>; 4],
    pub unchosen: [bool; 4],
}

/// Storage outcome for Row 5 (`current.json` exists, `<program>` is gone, and
/// neither `active-setup.json` nor `setup-history` has a settled record for it),
/// or an unsettled Row 5 `KeepStorage` setup whose pointer was already removed.
#[derive(Clone, Debug)]
pub(super) enum OrphanedStorage {
    /// `<program>`, `<data>`, and `<state>` are all definitely missing in the
    /// checked locations.
    AllGone {
        pointer: InstallPointer,
        checked_data: PathBuf,
        checked_state: PathBuf,
    },
    /// `<state>` is readable (and `<data>` is readable or definitely missing);
    /// Setup keeps the surviving storage and replaces the orphaned pointer (if
    /// still present on disk).
    KeepStorage {
        pointer: Option<InstallPointer>,
        locations: Box<airk_core::install_record::Locations>,
        bases: Box<[PathBuf; 4]>,
        has_rebuildable: bool,
        data_missing: bool,
    },
}

impl OrphanedStorage {
    pub(super) fn pointer(&self) -> Option<&InstallPointer> {
        match self {
            Self::AllGone { pointer, .. } => Some(pointer),
            Self::KeepStorage { pointer, .. } => pointer.as_ref(),
        }
    }

    pub(super) fn keeps_storage(&self) -> bool {
        matches!(self, Self::KeepStorage { .. })
    }

    pub(super) fn disclosure(&self) -> String {
        match self {
            Self::AllGone {
                pointer,
                checked_data,
                checked_state,
            } => format!(
                "Setup replaces the leftover install pointer for the deleted AIRK folder {} and installs AIRK fresh. AIRK found no indexes or settings of that installation in {} and {}. Indexes in another folder are not deleted and not used; if you had chosen other folders, choose them again in Setup.\r\n",
                display_path(Path::new(&pointer.program)),
                display_path(checked_data),
                display_path(checked_state),
            ),
            Self::KeepStorage {
                pointer: Some(pointer),
                data_missing: true,
                ..
            } => format!(
                "Setup replaces the leftover install pointer for the deleted AIRK folder {} and keeps the saved service settings. {}\r\n",
                display_path(Path::new(&pointer.program)), kept::REBUILD_REQUEST,
            ),
            Self::KeepStorage {
                pointer: Some(pointer),
                data_missing: false,
                has_rebuildable: true,
                ..
            } => format!(
                "Setup replaces the leftover install pointer for the deleted AIRK folder {} and keeps the saved service settings and any healthy indexes.\r\n",
                display_path(Path::new(&pointer.program)),
            ),
            Self::KeepStorage {
                pointer: Some(pointer),
                data_missing: false,
                has_rebuildable: false,
                ..
            } => format!(
                "Setup replaces the leftover install pointer for the deleted AIRK folder {} and keeps its indexes and saved service settings.\r\n",
                display_path(Path::new(&pointer.program)),
            ),
            Self::KeepStorage {
                pointer: None,
                data_missing: true,
                ..
            } => format!(
                "Setup keeps the saved service settings from the earlier interrupted setup. {}\r\n",
                kept::REBUILD_REQUEST
            ),
            Self::KeepStorage {
                pointer: None,
                data_missing: false,
                has_rebuildable: true,
                ..
            } => "Setup keeps the saved service settings and any healthy indexes from the earlier interrupted setup.\r\n"
                .into(),
            Self::KeepStorage {
                pointer: None,
                data_missing: false,
                has_rebuildable: false,
                ..
            } => "Setup keeps the indexes and settings from the earlier interrupted setup.\r\n"
                .into(),
        }
    }
}

pub(super) const ORPHANED_POINTER_FILE: &str = "orphaned-pointer.json";
pub(super) const PROGRAM_REVIEW_FILE: &str = "plan-program-review.json";

pub(super) fn write_orphaned_pointer(folder: &Path, pointer: &InstallPointer) -> Result<()> {
    files::write_owner_file(folder, ORPHANED_POINTER_FILE, &canonical(pointer))
}

pub(super) fn read_orphaned_pointer(folder: &Path) -> Result<Option<InstallPointer>> {
    let path = folder.join(ORPHANED_POINTER_FILE);
    match std::fs::symlink_metadata(&path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    let bytes = files::read_bounded(&path, airk_core::install_record::MAX_POINTER_BYTES, true)?;
    let pointer = InstallPointer::decode(&bytes)
        .map_err(|error| anyhow::anyhow!("setup_review_changed: {}", error.code()))?;
    Ok(Some(pointer))
}

pub(super) fn remove_private_review_file(folder: &Path, name: &str) -> Result<()> {
    let path = folder.join(name);
    if matches!(
        std::fs::symlink_metadata(&path),
        Err(error) if error.kind() == ErrorKind::NotFound
    ) {
        return Ok(());
    }
    let bytes = files::read_bounded(
        &path,
        airk_core::install_record::setup_recovery::MAX_RECOVERY_BYTES,
        true,
    )?;
    let dir = OpenedDirectory::open(folder)?;
    airk_ipc::private_record::remove_private_at(&dir, name, &bytes)
        .with_context(|| format!("could not remove private review file {name}"))?;
    Ok(())
}

/// Private per-run snapshot of the `<program>` directory observed at review
/// time so `Prepare` can verify nothing changed before writing.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct ProgramReviewSnapshot {
    pub operation_id: Incarnation,
    pub program: String,
    pub identity: Option<airk_core::install_record::setup_recovery::RootIdentity>,
    pub recreated: bool,
    pub unlisted_files: Vec<String>,
}

pub(super) fn observe_program_review(
    host: Host,
    operation: &SetupOperation,
    installed: &Installed,
) -> Result<ProgramReviewSnapshot> {
    use airk_installer::path_absence::PathProbe;

    let pointer_path = files::pointer_path()?;
    let program = Path::new(&installed.record.locations.program);
    let probe = files::probe_installation_path(program)?;
    if probe == PathProbe::DefinitelyMissing {
        return Ok(ProgramReviewSnapshot {
            operation_id: operation.operation_id,
            program: installed.record.locations.program.clone(),
            identity: None,
            recreated: false,
            unlisted_files: Vec::new(),
        });
    }
    let opened = OpenedDirectory::open(program)?;
    airk_ipc::endpoint::require_private_directory_handle(opened.as_file())?;
    let live_id = transaction::native(&opened)?;
    let settled_id = transaction::settled_program_identity(&pointer_path, &installed.pointer)?;
    let recreated = settled_id.is_some_and(|expected| !expected.matches_live(&live_id));
    let unix = is_unix_installer_request(host, operation);
    let image = InstallationImage {
        pointer: installed.pointer.clone(),
        record: installed.record.clone(),
    };
    let original = transaction::replacement_inventory(&pointer_path, &image)?.and_then(|digest| {
        let inventory_path = program.join(INVENTORY_FILE);
        if inventory_path.try_exists().unwrap_or(false) {
            files::read_inventory(&inventory_path, digest).ok()
        } else {
            transaction::find_prior_inventory_in_state(
                Path::new(&installed.record.locations.state),
                digest,
            )
            .ok()
            .flatten()
        }
    });
    let actual_files = files::list_files(program)?;
    let mut unlisted_files: Vec<String> = actual_files
        .into_iter()
        .filter(|rel| {
            !is_known_program_metadata(rel, host, unix)
                && !original
                    .as_ref()
                    .is_some_and(|inv| inv.files.contains_key(rel.as_str()))
        })
        .collect();
    unlisted_files.sort();
    unlisted_files.dedup();
    Ok(ProgramReviewSnapshot {
        operation_id: operation.operation_id,
        program: installed.record.locations.program.clone(),
        identity: Some(live_id),
        recreated,
        unlisted_files,
    })
}

pub(super) fn write_program_review(folder: &Path, snapshot: &ProgramReviewSnapshot) -> Result<()> {
    files::write_owner_file(folder, PROGRAM_REVIEW_FILE, &canonical(snapshot))
}

pub(super) fn verify_program_review(
    host: Host,
    folder: &Path,
    operation: &SetupOperation,
    installed: &Installed,
) -> Result<()> {
    let live = observe_program_review(host, operation, installed)?;
    let path = folder.join(PROGRAM_REVIEW_FILE);
    match std::fs::symlink_metadata(&path) {
        Ok(_) => {
            let bytes = files::read_bounded(
                &path,
                airk_core::install_record::setup_recovery::MAX_RECOVERY_BYTES,
                true,
            )?;
            let reviewed: ProgramReviewSnapshot = serde_json::from_slice(&bytes)
                .context("setup_review_changed: invalid reviewed program snapshot")?;
            ensure!(
                reviewed == live,
                "setup_review_changed: the program folder {} changed since the review; run Setup again",
                display_path(Path::new(&installed.record.locations.program))
            );
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            ensure!(
                !live.recreated,
                "setup_review_changed: the program folder {} was created again after AIRK was installed; run Setup again to review it",
                display_path(Path::new(&installed.record.locations.program))
            );
            let plan_path = folder.join("plan.json");
            if plan_path.try_exists()? {
                let bytes = files::read_bounded(
                    &plan_path,
                    airk_core::install_record::setup_recovery::MAX_RECOVERY_BYTES,
                    true,
                )?;
                if let Ok(report) = serde_json::from_slice::<serde_json::Value>(&bytes)
                    && report["operation_id"].as_str() == Some(&operation.operation_id.to_string())
                    && report["blockers"]
                        .as_array()
                        .is_some_and(|blockers| blockers.is_empty())
                {
                    bail!(
                        "setup_review_changed: the reviewed program folder state for {} is missing; run Setup again",
                        display_path(Path::new(&installed.record.locations.program))
                    );
                }
            }
            Ok(())
        }
        Err(error) => Err(error.into()),
    }
}

/// Infer chosen storage base folders from `operation.locations` when a run did
/// not pass explicit `--review-*-base` flags (e.g. direct `--plan` / `--prepare`).
pub(super) fn infer_storage_bases(
    operation: &SetupOperation,
    orphan_id: Incarnation,
) -> [Option<PathBuf>; 4] {
    let fresh_id = plan::fresh_install_id(operation.operation_id);
    let paths = [
        &operation.locations.data,
        &operation.locations.state,
        &operation.locations.cache,
        &operation.locations.logs,
    ];
    std::array::from_fn(|index| {
        let path = Path::new(paths[index]);
        for id in [orphan_id, fresh_id] {
            let suffix = plan::managed_storage_suffix(id, index);
            if path.ends_with(&suffix) {
                let components = suffix.components().count();
                let mut base = path;
                for _ in 0..components {
                    base = base.parent()?;
                }
                if !base.as_os_str().is_empty() {
                    return Some(base.to_path_buf());
                }
            }
        }
        None
    })
}

pub(super) fn inspect_unsettled_keep_storage(
    host: Host,
    locations: &airk_core::install_record::Locations,
) -> Result<OrphanedStorage> {
    let bases = if let Some((bases, _)) = plan::managed_storage(locations) {
        bases
    } else {
        platform_bases(host)?
    };
    let state = Path::new(&locations.state);
    let found = recoverable_publications(state, Some(Path::new(&locations.data)), false)?;
    let has_rebuildable = !found.unavailable.is_empty()
        || !found.unreadable.is_empty()
        || !found.old_format.is_empty();
    let data_missing = !Path::new(&locations.data).try_exists().unwrap_or(false);
    Ok(OrphanedStorage::KeepStorage {
        pointer: None,
        locations: Box::new(locations.clone()),
        bases: Box::new(bases),
        has_rebuildable,
        data_missing,
    })
}

pub(super) fn inspect_orphaned_pointer(
    host: Host,
    pointer: &InstallPointer,
    overrides: &[Option<PathBuf>; 4],
    before_changes: bool,
) -> Result<OrphanedStorage> {
    use airk_installer::path_absence::PathProbe;
    use airk_store::service::{data_scope, registry::retained_namespace};

    let mut bases = platform_bases(host)?;
    for (base, selected) in bases.iter_mut().zip(overrides) {
        if let Some(selected) = selected {
            let _ = files::probe_installation_path(selected)?;
            *base = reviewed_path(selected)?;
        }
    }
    let paths = std::array::from_fn(|index| {
        bases[index].join(plan::managed_storage_suffix(pointer.install_id, index))
    });
    let [data, state, cache, logs] = &paths;
    let data_probe = files::probe_installation_path(data)?;
    let state_probe = files::probe_installation_path(state)?;
    match (data_probe.clone(), state_probe) {
        (PathProbe::DefinitelyMissing, PathProbe::DefinitelyMissing) => {
            Ok(OrphanedStorage::AllGone {
                pointer: pointer.clone(),
                checked_data: data.clone(),
                checked_state: state.clone(),
            })
        }
        (PathProbe::Present, PathProbe::DefinitelyMissing) => {
            bail!(
                "installation_state_missing: AIRK found index data at {} for the deleted installation {}, but its settings folder {} is missing. Nothing was replaced or deleted. Restore {} or move {} away before installing again",
                display_path(data),
                display_path(Path::new(&pointer.program)),
                display_path(state),
                display_path(state),
                display_path(data),
            )
        }
        (PathProbe::Present, PathProbe::Present)
        | (PathProbe::DefinitelyMissing, PathProbe::Present) => {
            files::owned_folder(state).with_context(|| {
                format!(
                    "setup_owner_refused: restore the original state folder at {}",
                    state.display()
                )
            })?;
            let data_present = data_probe == PathProbe::Present;
            let state_context =
                || orphaned_state_context(state, data, data_present, before_changes);
            let deadline = checkpoint::retained_publication_deadline();
            read_retained_state(state, before_changes, deadline, state_context, |until| {
                require_state_database_when_data_bound(
                    state,
                    data_present.then_some(data.as_path()),
                )?;
                require_registry_format(state, until)
            })?;
            let namespace = retained_namespace(state).with_context(state_context)?;
            if data_present {
                files::owned_folder(data).with_context(|| {
                    format!(
                        "setup_owner_refused: restore the original data folder at {}",
                        data.display()
                    )
                })?;
                ensure!(
                    data_scope::has_saved_binding(data, state, namespace)?,
                    "setup_owner_refused: data folder {} is not bound to settings folder {}",
                    display_path(data),
                    display_path(state)
                );
            } else {
                files::no_links(data)?;
                let parent =
                    files::existing_ancestor(data).context("data folder has no existing parent")?;
                require_parent(&parent, data)?;
            }
            let found =
                read_retained_state(state, before_changes, deadline, state_context, |until| {
                    checkpoint::inspect_recoverable_publications_before(state, until)
                })?;
            let has_rebuildable = !found.unavailable.is_empty()
                || !found.unreadable.is_empty()
                || !found.old_format.is_empty();
            let locations = airk_core::install_record::Locations {
                program: pointer.program.clone(),
                data: display_path(data),
                state: display_path(state),
                cache: display_path(cache),
                logs: display_path(logs),
            };
            let data_missing = !data_present;
            Ok(OrphanedStorage::KeepStorage {
                pointer: Some(pointer.clone()),
                locations: Box::new(locations),
                bases: Box::new(bases),
                has_rebuildable,
                data_missing,
            })
        }
        _ => unreachable!("probe_installation_path only returns Present or DefinitelyMissing"),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn placement(
    host: Host,
    operation: &SetupOperation,
    inventory: &PayloadInventory,
    installed: Option<&Installed>,
    orphaned: Option<&OrphanedStorage>,
    ReviewBases {
        given: overrides,
        unchosen,
    }: ReviewBases,
    program_explicit: bool,
    now_unix_ms: u64,
) -> Result<Placement> {
    let package =
        replacement_package(&operation.requested_by).filter(|(platform, _)| *platform == host);
    ensure!(
        package.is_some() && !plan::removes(operation.kind),
        "setup_review_refused: placement review requires the matching managed installer"
    );
    let mut locations = operation.locations.clone();
    let (install_id, prior_digest, transition, kind) = if let Some(installed) = installed {
        let record = &installed.record;
        ensure!(
            package == Some((host, record.installed_by.installer))
                && record.schema == RECORD_SCHEMA
                && record.target == inventory.target,
            "clean_break_uninstall_required: the installed AIRK package or custody is incompatible"
        );
        let program = canonical_location(Path::new(&record.locations.program))?;
        ensure!(
            !program_explicit || reviewed_path(Path::new(&locations.program))? == program,
            "in_place_program_mismatch: This installer must keep the verified program location at {}. Omit the program override or use that location.",
            display_path(&program)
        );
        locations.program.clone_from(&record.locations.program);
        let (kind, transition) = transition(record, &inventory.version)?;
        (
            record.install_id,
            Some(installed.pointer.record_sha256),
            transition,
            kind,
        )
    } else {
        let program = if program_explicit {
            PathBuf::from(&locations.program)
        } else {
            account_base(host)?.join(match host {
                Host::Windows => Path::new(DEFAULT_ROOT).join("program"),
                Host::Linux => ".local/lib/airk-service".into(),
                Host::Macos => "Library/Application Support/AIRK/program".into(),
            })
        };
        locations.program = display_path(&reviewed_path(&program)?);
        (
            plan::fresh_install_id(operation.operation_id),
            None,
            Transition::Fresh,
            OperationKind::Install,
        )
    };
    let kept::Selection {
        reused,
        left,
        others,
    } = if installed.is_none() && host == Host::Windows {
        let chosen =
            std::array::from_fn(|role| overrides[role].clone().filter(|_| !unchosen[role]));
        kept::select(operation, &locations.program, &chosen, now_unix_ms)?
    } else {
        kept::Selection::default()
    };
    let mut storage = "new";
    let bases = if let Some(OrphanedStorage::KeepStorage {
        locations: kept_locations,
        bases: kept_bases,
        has_rebuildable,
        ..
    }) = orphaned
    {
        storage = if *has_rebuildable {
            "kept_reindex"
        } else {
            "kept"
        };
        let selected_program = locations.program.clone();
        locations = (**kept_locations).clone();
        if program_explicit {
            locations.program = selected_program;
        }
        Some((**kept_bases).clone())
    } else if let Some(reused) = reused {
        storage = if reused.reindex {
            "kept_reindex"
        } else {
            "kept"
        };
        locations = reused.locations;
        Some(reused.bases)
    } else if transition == Transition::Retain {
        storage = "installed";
        let installed = installed.context("retained Trim installation missing")?;
        locations.clone_from(&installed.record.locations);
        for ((role, path), selected) in plan::roles(&locations).into_iter().skip(1).zip(overrides) {
            if let Some(selected) = selected {
                ensure!(
                    reviewed_path(&selected)? == canonical_location(&path)?,
                    "in_place_locations_mismatch: use the installed {role} location. Use the recorded storage locations to repair or update this AIRK installation"
                );
            }
        }
        None
    } else {
        let mut bases = platform_bases(host)?;
        for (base, selected) in bases.iter_mut().zip(overrides) {
            *base = reviewed_path(selected.as_deref().unwrap_or(base))?;
        }
        let [data, state, cache, logs] = std::array::from_fn(|index| {
            display_path(&bases[index].join(plan::managed_storage_suffix(install_id, index)))
        });
        locations.data = data;
        locations.state = state;
        locations.cache = cache;
        locations.logs = logs;
        Some(bases)
    };
    kept::require_apart(&locations, &others)?;
    Ok(Placement {
        locations,
        kind,
        install_id,
        transition,
        prior_digest,
        bases,
        storage,
        left,
    })
}

/// The storage that the review in `folder` chose. Only the Windows installer
/// can use kept data, so only its choice can change without another location.
fn reviewed_storage(folder: &Path) -> Result<String> {
    let bytes = files::read_bounded(&folder.join("plan-storage.txt"), 64, true).context(
        "setup_review_changed: the reviewed storage choice is missing; review setup again",
    )?;
    Ok(String::from_utf8(bytes)?.trim_end().to_owned())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_review(
    host: Host,
    folder: &Path,
    operation: &SetupOperation,
    inventory: &PayloadInventory,
    installed: Option<&Installed>,
    orphaned: Option<&OrphanedStorage>,
    reviewed: &ReviewedPlacement,
    now_unix_ms: u64,
) -> Result<Vec<kept::Left>> {
    let actual = placement(
        host,
        operation,
        inventory,
        installed,
        orphaned,
        ReviewBases {
            given: reviewed.bases.clone(),
            unchosen: reviewed.unchosen,
        },
        true,
        now_unix_ms,
    )?;
    let projected_bases = actual.bases.map_or_else(
        || [None, None, None, None],
        |bases| bases.map(|base| Some(PathBuf::from(display_path(&base)))),
    );
    ensure!(
        actual.transition == reviewed.transition
            && actual.prior_digest == reviewed.prior_digest
            && actual.locations == operation.locations
            && actual.kind == operation.kind
            && reviewed.bases == projected_bases
            && (host != Host::Windows
                || actual.transition != Transition::Fresh
                || reviewed_storage(folder)? == actual.storage),
        "setup_review_changed: installation or reviewed locations changed; review setup again"
    );
    if let Some(installed) = installed {
        verify_program_review(host, folder, operation, installed)?;
    }
    Ok(actual.left)
}

#[derive(Debug)]
pub(super) struct SetupStateBusy(String);

impl std::fmt::Display for SetupStateBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SetupStateBusy {}

fn read_retained_state<T>(
    control: &Path,
    before_changes: bool,
    deadline: Instant,
    context: impl FnOnce() -> String,
    read: impl FnMut(Instant) -> Result<T>,
) -> Result<T> {
    read_retained_state_with(
        control,
        before_changes,
        deadline,
        Instant::now,
        std::thread::sleep,
        context,
        read,
    )
}

fn read_retained_state_with<T>(
    control: &Path,
    before_changes: bool,
    deadline: Instant,
    now: impl Fn() -> Instant,
    pause: impl Fn(Duration),
    context: impl FnOnce() -> String,
    mut read: impl FnMut(Instant) -> Result<T>,
) -> Result<T> {
    let mut busy = None;
    loop {
        match read(deadline) {
            Err(error) if checkpoint::is_read_contention(&error) => {
                busy = Some(error);
            }
            Err(error) if checkpoint::retained_observation_expired(&error) => break,
            result => return result.with_context(context),
        }
        let remaining = deadline.saturating_duration_since(now());
        if remaining.is_zero() {
            break;
        }
        pause(remaining.min(Duration::from_millis(25)));
        if now() >= deadline {
            break;
        }
    }
    let target = busy
        .as_ref()
        .and_then(checkpoint::busy_retained_index)
        .map_or_else(
            || {
                format!(
                    "the settings database at {}",
                    display_path(&control.join(SETTINGS_DB_FILE))
                )
            },
            |name| format!("index {name:?}"),
        );
    let unchanged = if before_changes {
        " Nothing was changed."
    } else {
        ""
    };
    Err(SetupStateBusy(format!(
        "setup_index_busy: AIRK is using {target}.{unchanged} Close Setup. Wait until indexing has finished or stop AIRK with airk service stop, then start Setup again."
    )).into())
}

const SETTINGS_DB_FILE: &str = "service-1.4.sqlite3";
const DATA_OWNER_FILE: &str = "service-data-1.4.owner.json";

fn require_registry_format(control: &Path, until: Instant) -> Result<()> {
    runtime_contract::required_capabilities_before(control, Some(until))?
        .require_supported(&catalog::capabilities())
}

fn read_publications(
    control: &Path,
    data: Option<&Path>,
    before_changes: bool,
    context: impl FnOnce() -> String,
) -> Result<checkpoint::RetainedPublications> {
    read_retained_state(
        control,
        before_changes,
        checkpoint::retained_publication_deadline(),
        context,
        |until| {
            require_state_database_when_data_bound(control, data)?;
            require_registry_format(control, until)?;
            checkpoint::inspect_recoverable_publications_before(control, until)
        },
    )
}

/// Guard against an empty or stripped state folder when the data folder is
/// already bound to an earlier registry. A fresh installation that never
/// opened a database has no `service-data-1.4.owner.json` and still passes.
fn require_state_database_when_data_bound(control: &Path, data: Option<&Path>) -> Result<()> {
    let Some(data) = data else {
        return Ok(());
    };
    if !control.join(SETTINGS_DB_FILE).try_exists()?
        && data.try_exists()?
        && data.join(DATA_OWNER_FILE).try_exists()?
    {
        bail!(
            "the settings database is missing while the data folder is bound to an earlier registry"
        );
    }
    Ok(())
}

fn in_place_state_context(control: &Path, data: Option<&Path>, before_changes: bool) -> String {
    let state = display_path(control);
    let db = display_path(&control.join(SETTINGS_DB_FILE));
    let setup = display_path(&control.join("setup"));
    let unchanged = if before_changes {
        " Nothing was changed."
    } else {
        ""
    };
    let move_data = match data {
        Some(path) if path.try_exists().unwrap_or(true) => {
            format!(", move {} to another folder,", display_path(path))
        }
        Some(_) => ",".into(),
        None => ", move the data folder to another folder,".into(),
    };
    format!(
        "in_place_state_incompatible: cannot read the AIRK settings database {db} in {state}.{unchanged} Close any program using it, or restore {db} from a backup and run Setup again. Without a backup, stop AIRK, move {SETTINGS_DB_FILE} (and any -wal, -shm, service-1.4.owner.json and index-catalog-genesis.json files) out of {state} while leaving {setup} in place{move_data} and run Setup again. You will then have to add your folders again. Cause"
    )
}

fn orphaned_state_context(
    state: &Path,
    data: &Path,
    data_present: bool,
    before_changes: bool,
) -> String {
    let state_str = display_path(state);
    let db = display_path(&state.join(SETTINGS_DB_FILE));
    let unchanged = if before_changes {
        " Nothing was replaced or deleted."
    } else {
        ""
    };
    let move_target = if data_present {
        format!("{state_str} and {}", display_path(data))
    } else {
        state_str.clone()
    };
    format!(
        "in_place_state_incompatible: cannot read the AIRK settings database {db} in {state_str}.{unchanged} Close any program using it, or restore {state_str} from a backup and run Setup again. Without a backup, move {move_target} to another folder and run Setup again to install AIRK fresh. You will then have to add your folders again. Cause"
    )
}

fn kept_state_context(control: &Path, before_changes: bool) -> String {
    let state = display_path(control);
    let db = display_path(&control.join(SETTINGS_DB_FILE));
    let unchanged = if before_changes {
        " Nothing was changed."
    } else {
        ""
    };
    format!(
        "kept_data_format_unsupported: cannot read the retained AIRK settings database {db} in {state}.{unchanged} {}. Cause",
        kept::START_SEPARATE
    )
}

fn unavailable_notices(unavailable: Vec<checkpoint::UnavailablePublication>) -> Vec<Leftover> {
    unavailable
        .into_iter()
        .map(|entry| Leftover {
            item: entry.name,
            reason: if entry.can_rebuild {
                format!(
                    "index storage is unavailable at {}",
                    entry.storage.display()
                )
            } else {
                kept::INDEX_STORAGE_CANNOT_REBUILD.into()
            },
            restarts_old_service: false,
        })
        .collect()
}

fn unreadable_notices(unreadable: Vec<checkpoint::UnreadablePublication>) -> Vec<Leftover> {
    unreadable
        .into_iter()
        .map(|entry| Leftover {
            item: entry.name,
            reason: format!("index at {} is unreadable", entry.storage.display()),
            restarts_old_service: false,
        })
        .collect()
}

fn never_indexed_notices(names: Vec<String>) -> impl Iterator<Item = Leftover> {
    names.into_iter().map(|item| Leftover {
        item,
        reason: kept::NEVER_INDEXED.into(),
        restarts_old_service: false,
    })
}

pub(super) fn recoverable_publications(
    control: &Path,
    data: Option<&Path>,
    before_changes: bool,
) -> Result<checkpoint::RetainedPublications> {
    read_publications(control, data, before_changes, || {
        in_place_state_context(control, data, before_changes)
    })
}

pub(super) fn verify_state(
    control: &Path,
    data: Option<&Path>,
    before_changes: bool,
) -> Result<Vec<Leftover>> {
    let found = recoverable_publications(control, data, before_changes)?;
    let mut notices = unavailable_notices(found.unavailable);
    notices.extend(unreadable_notices(found.unreadable));
    notices.extend(never_indexed_notices(found.never_indexed));
    Ok(notices)
}

/// The indexes of kept data. Another registry, catalog, or future index version
/// is a typed refusal that `kept` reads; older-format, missing, and unreadable
/// indexes are listed for automatic rebuild while healthy siblings stay untouched.
pub(super) fn kept_publications(
    control: &Path,
    data: Option<&Path>,
    before_changes: bool,
) -> Result<checkpoint::RetainedPublications> {
    read_publications(control, data, before_changes, || {
        kept_state_context(control, before_changes)
    })
}

pub(super) fn verify_kept_state(
    control: &Path,
    data: &Path,
    before_changes: bool,
) -> Result<(Vec<Leftover>, Vec<String>, Vec<String>)> {
    let found = kept_publications(control, Some(data), before_changes)?;
    let mut rebuild_indexes = Vec::new();
    for index in found.unavailable.iter().filter(|entry| entry.can_rebuild) {
        if !rebuild_indexes.contains(&index.name) {
            rebuild_indexes.push(index.name.clone());
        }
    }
    for index in &found.unreadable {
        if !rebuild_indexes.contains(&index.name) {
            rebuild_indexes.push(index.name.clone());
        }
    }
    let mut notices = unavailable_notices(found.unavailable);
    notices.extend(unreadable_notices(found.unreadable));
    notices.extend(never_indexed_notices(found.never_indexed));
    Ok((
        notices,
        found
            .old_format
            .into_iter()
            .map(|index| index.name)
            .collect(),
        rebuild_indexes,
    ))
}

#[cfg(any(unix, test))]
pub(super) fn unix_package_metadata_allowed(
    is_file: bool,
    uid: u32,
    effective_uid: u32,
    mode: u32,
    links: u64,
) -> bool {
    is_file && uid == effective_uid && links == 1 && mode & 0o022 == 0
}

pub(super) fn require_replacement_payload(path: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        airk_ipc::endpoint::require_owner_private(path)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::symlink_metadata(path)?;
        ensure!(
            unix_package_metadata_allowed(
                metadata.is_file(),
                metadata.uid(),
                // SAFETY: geteuid has no pointer arguments or failure mode.
                unsafe { libc::geteuid() },
                metadata.mode(),
                metadata.nlink(),
            ),
            "file is not an owned, single-link package payload"
        );
        Ok(())
    }
}

/// The old images can be absent after quarantine. Each image that still exists
/// has to match the original I4 record before its replacement is authorized.
fn verify_repairable_executables(program: &Path, record: &InstallRecord) -> Result<()> {
    let mut present = Vec::new();
    for executable in [&record.executables.airk, &record.executables.airkctl] {
        let path = plan::program_file(program, &executable.path);
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| path.display().to_string()),
            Ok(_) => {}
        }
        let (digest, bytes) = files::digest_file(&path).with_context(|| {
            format!(
                "in_place_payload_unverified: {} could not be verified",
                executable.path
            )
        })?;
        ensure!(
            (digest, bytes) == (executable.sha256, executable.bytes),
            "in_place_payload_unverified: {} changed since installation",
            executable.path
        );
        present.push(path);
    }
    if !present.is_empty() {
        let paths: Vec<_> = present.iter().map(PathBuf::as_path).collect();
        verify_signature(&record.signing, &paths)
            .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
    }
    Ok(())
}

pub(super) const STRAY_PROGRAM_FILE_REASON: &str =
    "AIRK kept this unlisted file in the program folder";

fn path_collides_with_new_package(
    relative: &str,
    inventory: &PayloadInventory,
    host: Host,
) -> bool {
    let fold = matches!(host, Host::Windows | Host::Macos);
    let eq = |a: &str, b: &str| {
        if fold {
            a.eq_ignore_ascii_case(b)
        } else {
            a == b
        }
    };
    let is_prefix = |prefix: &str, path: &str| {
        if path.len() <= prefix.len() {
            return false;
        }
        let (head, rest) = path.split_at(prefix.len());
        eq(head, prefix) && rest.starts_with('/')
    };
    if eq(relative, RECORD_FILE) || eq(relative, INVENTORY_FILE) {
        return true;
    }
    if host == Host::Windows {
        let lower = relative.to_ascii_lowercase();
        if lower == airk_core::install_record::inno_handoff::HANDOFF_FILE
            || (lower.starts_with("unins") && (lower.ends_with(".exe") || lower.ends_with(".dat")))
        {
            return true;
        }
    }
    inventory.files.keys().any(|needed| {
        eq(relative, needed) || is_prefix(relative, needed) || is_prefix(needed, relative)
    })
}

fn is_known_program_metadata(relative: &str, host: Host, unix: bool) -> bool {
    if relative == RECORD_FILE || relative == INVENTORY_FILE {
        return true;
    }
    if host == Host::Windows {
        let lower = relative.to_ascii_lowercase();
        if lower == airk_core::install_record::inno_handoff::HANDOFF_FILE
            || (lower.starts_with("unins")
                && !lower.contains('/')
                && (lower.ends_with(".exe") || lower.ends_with(".dat")))
        {
            return true;
        }
    }
    unix && (relative.starts_with(".airk-replacement-")
        || matches!(
            relative,
            shortcuts::RECEIPT
                | "airkctl-aliases.txt"
                | "cli-alias-note-owner.json"
                | "airkctl-link-owner.txt"
        ))
}

pub(super) fn verify_installation(setup: &Setup, installed: &Installed) -> Result<Vec<Leftover>> {
    use airk_installer::path_absence::PathProbe;

    let pointer_path = files::pointer_path()?;
    let program = Path::new(&installed.record.locations.program);
    let replaces_storage = replaces_storage(&installed.record);
    let mut program_missing = false;
    // Check the package destinations before the wrapper can overwrite them.
    // Program ownership by itself does not authorize an unrelated file.
    for (role, path) in plan::roles(&installed.record.locations) {
        let probe = files::probe_installation_path(&path)?;
        let may_be_missing = match role {
            "cache" | "logs" => true,
            "data" => true,
            "state" => replaces_storage,
            "program" => !replaces_storage,
            _ => false,
        };
        if probe == PathProbe::DefinitelyMissing {
            if may_be_missing {
                files::no_links(&path)?;
                let parent =
                    files::existing_ancestor(&path).context("folder has no existing parent")?;
                require_parent(&parent, &path)?;
                if role == "program" {
                    program_missing = true;
                }
            } else {
                files::owned_folder(&path).with_context(|| {
                    format!(
                        "setup_owner_refused: restore the original {role} folder at {}",
                        path.display()
                    )
                })?;
            }
        } else {
            files::owned_folder(&path).with_context(|| {
                format!(
                    "setup_owner_refused: restore the original {role} folder at {}",
                    path.display()
                )
            })?;
        }
    }
    let unix = is_unix_installer_request(setup.host, &setup.operation);
    let image = InstallationImage {
        pointer: installed.pointer.clone(),
        record: installed.record.clone(),
    };
    if program_missing {
        inno::require_repair_custody(&image)?;
        let _digest = transaction::replacement_inventory(&pointer_path, &image)?
            .context("in_place_payload_unverified: the original package payload inventory has no completed setup proof")?;
        return Ok(Vec::new());
    }
    let actual_files = files::list_files(program)?;
    if replaces_storage {
        for executable in [
            &installed.record.executables.airk,
            &installed.record.executables.airkctl,
        ] {
            ensure!(
                plan::program_file(program, &executable.path).is_file(),
                "in_place_payload_unverified: restore the original {}",
                executable.path
            );
        }
        ensure!(
            installed.record.target == setup.inventory.target,
            "in_place_payload_unverified: the replacement package has a different target"
        );
    }
    verify_repairable_executables(program, &installed.record)?;
    inno::require_repair_custody(&image)?;
    let digest = transaction::replacement_inventory(&pointer_path, &image)?
        .context("in_place_payload_unverified: the original package payload inventory has no completed setup proof")?;
    let non_stage_files: Vec<&String> = actual_files
        .iter()
        .filter(|rel| !(unix && rel.starts_with(".airk-replacement-")))
        .collect();
    if non_stage_files.is_empty() && !replaces_storage {
        return Ok(Vec::new());
    }
    let inventory_path = program.join(INVENTORY_FILE);
    let original = if inventory_path.try_exists()? {
        files::read_inventory(&inventory_path, digest)?
    } else if let Some(saved) = transaction::find_prior_inventory_in_state(
        Path::new(&installed.record.locations.state),
        digest,
    )? {
        saved
    } else {
        bail!(
            "in_place_payload_unverified: cannot verify the surviving files in {} because the original payload inventory is missing. Rename {} to another name and run Setup again",
            display_path(program),
            display_path(program)
        );
    };
    let record = &installed.record;
    ensure!(
        original.version == record.version
            && original.executables.airk == record.executables.airk.path
            && original.executables.airkctl == record.executables.airkctl.path,
        "in_place_payload_unverified: the original inventory names a different installed pair"
    );
    if setup.host == plan::Host::Macos && unix && program.join("AIRK.app").try_exists()? {
        super::unix_replacement::verify_original_app(program, &original)?;
    }
    // Check every surviving file in `<program>`:
    // - Listed file whose bytes differ -> refuse.
    // - Unlisted file colliding with any path the new package needs -> refuse and name it.
    // - Other unlisted stray file -> leave untouched, name it in the review, and continue.
    let mut stray_notices = Vec::new();
    for relative in &actual_files {
        if is_known_program_metadata(relative, setup.host, unix) {
            continue;
        }
        let path = plan::program_file(program, relative);
        for parent in path
            .ancestors()
            .skip(1)
            .take_while(|parent| *parent != program)
        {
            if parent.try_exists()? {
                files::owned_folder(parent)?;
            }
        }
        if let Some(known) = original.files.get(relative.as_str()) {
            let inspect = || {
                require_replacement_payload(&path)?;
                files::digest_file(&path)
            };
            let actual = if unix {
                inspect().with_context(|| {
                    format!("in_place_payload_unverified: {relative} could not be verified")
                })?
            } else {
                inspect()?
            };
            if unix
                && setup
                    .inventory
                    .files
                    .get(relative.as_str())
                    .is_some_and(|entry| actual == (entry.sha256, entry.bytes))
            {
                continue;
            }
            ensure!(
                actual == (known.sha256, known.bytes),
                "in_place_payload_unverified: {relative} changed since installation"
            );
        } else if path_collides_with_new_package(relative, &setup.inventory, setup.host) {
            if unix
                && let Some(new_entry) = setup.inventory.files.get(relative.as_str())
                && require_replacement_payload(&path).is_ok()
                && files::digest_file(&path)
                    .is_ok_and(|actual| actual == (new_entry.sha256, new_entry.bytes))
            {
                continue;
            }
            bail!("in_place_payload_unverified: {relative} belongs to no verified payload");
        } else {
            stray_notices.push(Leftover {
                item: path.display().to_string(),
                reason: STRAY_PROGRAM_FILE_REASON.into(),
                restarts_old_service: false,
            });
        }
    }
    Ok(stray_notices)
}

#[cfg(windows)]
pub(super) fn verify_interrupted_inno_destinations(setup: &Setup) -> Result<()> {
    let owner = setup.owner.as_ref().context("setup owner missing")?;
    let Target::Place { publication } = &owner.active.target else {
        bail!("removal cannot be replaced by Inno placement");
    };
    let program = setup.program();
    if !program.try_exists()? {
        return Ok(());
    }
    files::list_files(&program)?;
    let original = if let Some(prior) = &publication.prior {
        let pointer = files::pointer_path()?;
        let digest = transaction::replacement_inventory(&pointer, prior)?
            .context("interrupted Inno placement has no original inventory proof")?;
        use airk_core::install_record::setup_recovery::active::Stage;
        let inventory = if owner.active.stage == Stage::Admitted {
            // Prepare has not released placement to Inno yet. A crash during
            // root creation can leave the new state and its saved inventory absent.
            files::read_inventory(&program.join(INVENTORY_FILE), digest)?
        } else {
            let held = OpenedDirectory::open(&program)?;
            owner.prior_inventory(&held, digest)?
        };
        Some(inventory)
    } else {
        None
    };
    for (relative, candidate) in &setup.inventory.files {
        let path = plan::program_file(&program, relative);
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| path.display().to_string()),
            Ok(_) => {}
        }
        require_replacement_payload(&path)?;
        let observed = files::digest_file(&path)?;
        let previous_matches = original
            .as_ref()
            .and_then(|inventory| inventory.files.get(relative))
            .is_some_and(|file| observed == (file.sha256, file.bytes));
        ensure!(
            previous_matches || observed == (candidate.sha256, candidate.bytes),
            "in_place_payload_unverified: {relative} differs from both approved packages"
        );
    }
    let inventory = program.join(INVENTORY_FILE);
    if inventory.try_exists()? {
        let digest = files::digest_file(&inventory)?.0;
        let previous = publication
            .prior
            .as_ref()
            .map(|image| transaction::replacement_inventory(&files::pointer_path()?, image))
            .transpose()?
            .flatten();
        ensure!(
            digest == setup.operation.payload_inventory_sha256 || previous == Some(digest),
            "in_place_payload_unverified: {INVENTORY_FILE} differs from both approved packages"
        );
    }
    Ok(())
}

pub(super) fn optional_retained_prior_inventory(
    setup: &Setup,
) -> Result<(
    Option<PayloadInventory>,
    airk_process::directory::OpenedDirectory,
)> {
    let owner = setup.owner.as_ref().context("setup owner missing")?;
    let Target::Place { publication } = &owner.active.target else {
        bail!("in-place replacement has no placement owner");
    };
    let prior = publication
        .prior
        .as_ref()
        .context("in-place replacement has no predecessor")?;
    ensure!(
        prior.record.locations.program == setup.operation.locations.program
            && (replaces_storage(&prior.record)
                || prior.record.locations == setup.operation.locations),
        "in_place_locations_mismatch: predecessor cleanup requires the original program root"
    );
    let pointer = files::pointer_path()?;
    let digest = transaction::replacement_inventory(&pointer, prior)?
        .context("in_place_payload_unverified: the original package payload inventory has no completed setup proof")?;
    let program = owner
        .pinned_root("program")?
        .context("program root not pinned")?;
    if owner.active.prior_roots.as_ref().is_some_and(|roots| {
        roots.program == airk_core::install_record::setup_recovery::RootObservation::Absent
    }) {
        return Ok((None, program));
    }
    match owner.prior_inventory(&program, digest) {
        Ok(inventory) => Ok((Some(inventory), program)),
        Err(error) => {
            // If `<program>` was empty at Prepare (or newly recreated for Unix
            // staging), no prior inventory existed to retain. At Complete, if
            // every file currently in `<program>` belongs to the newly verified
            // package (or known metadata), no prior files remain to retire.
            let files = files::list_files(&setup.program())?;
            let unix = is_unix_installer_request(setup.host, &setup.operation);
            let no_prior_files_to_retire = files.iter().all(|rel| {
                (unix && rel.starts_with(".airk-replacement-"))
                    || (setup.mode == Mode::Complete
                        && (is_known_program_metadata(rel, setup.host, unix)
                            || setup.inventory.files.contains_key(rel.as_str())))
            });
            if no_prior_files_to_retire && !replaces_storage(&prior.record) {
                Ok((None, program))
            } else {
                Err(error)
            }
        }
    }
}

pub(super) fn retained_prior_inventory(
    setup: &Setup,
) -> Result<(PayloadInventory, airk_process::directory::OpenedDirectory)> {
    let (prior, program) = optional_retained_prior_inventory(setup)?;
    let prior = prior.context("in_place_payload_unverified: original payload inventory missing")?;
    Ok((prior, program))
}

pub(super) fn retain_prior_inventory(setup: &Setup) -> Result<()> {
    optional_retained_prior_inventory(setup)?;
    Ok(())
}

pub(super) fn retire_prior_payload(setup: &Setup) -> Result<(usize, usize)> {
    use effects::program_files::{Removal, remove};

    let (Some(prior), root) = optional_retained_prior_inventory(setup)? else {
        return Ok((0, 0));
    };
    let obsolete: Vec<_> = prior
        .files
        .iter()
        .filter(|(relative, _)| !setup.inventory.files.contains_key(*relative))
        .collect();
    if obsolete.is_empty() {
        return Ok((0, 0));
    }
    let program = setup.program();
    // Windows resolves different spellings and short names to the same file.
    // Never retire a name that resolves to one of the verified placed files.
    let placed = setup
        .inventory
        .files
        .keys()
        .map(|relative| plan::program_file(&program, relative).canonicalize())
        .collect::<std::io::Result<HashSet<_>>>()?;
    let mut removed = 0;
    for &(relative, entry) in &obsolete {
        match plan::program_file(&program, relative).canonicalize() {
            Ok(path) if placed.contains(&path) => continue,
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error).with_context(|| format!("cannot resolve {relative}")),
        }
        match remove(&root, relative, entry.sha256, Some(entry.bytes))
            .with_context(|| format!("in_place_payload_unverified: cannot retire {relative}"))?
        {
            Removal::Absent => {}
            Removal::Removed => removed += 1,
            Removal::Changed => {
                bail!("in_place_payload_unverified: {relative} changed since installation")
            }
        }
    }
    #[cfg(windows)]
    let folders = retire_prior_folders(
        &root,
        &setup.inventory,
        &obsolete
            .into_iter()
            .map(|(relative, _)| relative.clone())
            .collect::<Vec<_>>(),
    )?;
    #[cfg(not(windows))]
    let folders = 0;
    Ok((removed, folders))
}

#[cfg(windows)]
fn retire_prior_folders(
    root: &airk_process::directory::OpenedDirectory,
    incoming: &PayloadInventory,
    obsolete: &[String],
) -> Result<usize> {
    use effects::program_files::{open_folder, remove_folder};

    let incoming_names: Vec<_> = incoming.files.keys().cloned().collect();
    let incoming_folders = plan::program_folders(&incoming_names)
        .into_iter()
        .map(|name| open_folder(root, &name))
        .collect::<Result<Vec<_>>>()?;
    let needed = incoming_folders
        .iter()
        .map(|folder| folder.identity())
        .collect::<std::io::Result<Vec<_>>>()?;
    let mut removed = 0;
    for directory in plan::program_folders(obsolete) {
        let result = (|| -> Result<bool> {
            let identity = open_folder(root, &directory)?.identity()?;
            // Compare the native objects so case differences and short names
            // cannot retire a directory needed by the placed payload.
            if needed.contains(&identity) {
                return Ok(false);
            }
            remove_folder(root, &directory, identity)?;
            Ok(true)
        })();
        match result {
            Ok(true) => removed += 1,
            Ok(false) => {}
            Err(error)
                if error.downcast_ref::<std::io::Error>().is_some_and(|error| {
                    matches!(
                        error.kind(),
                        ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty
                    )
                }) => {}
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("cannot retire program directory {directory}"));
            }
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod busy_tests {
    use super::*;
    use std::{
        cell::Cell,
        time::{Duration, Instant},
    };

    #[test]
    fn busy_index_review_reports_first_read_expiry_as_busy() {
        use airk_store::service::registry::SavedScopeExpired;

        for cause in [
            anyhow::Error::new(SavedScopeExpired),
            anyhow::Error::new(checkpoint::CheckpointLimit(
                "publication observation deadline",
            )),
        ] {
            let now = Cell::new(Instant::now());
            let deadline = now.get() + Duration::from_millis(25);
            let mut cause = Some(cause);
            let error = read_retained_state_with::<()>(
                Path::new("state"),
                true,
                deadline,
                || now.get(),
                |_| panic!("an expired read must not wait again"),
                || "restore or move the database".into(),
                |until| {
                    assert_eq!(until, deadline);
                    now.set(deadline);
                    Err(cause
                        .take()
                        .expect("only one observation")
                        .context("wrapped observation"))
                },
            )
            .unwrap_err();
            let message = format!("{error:#}");
            assert!(error.is::<SetupStateBusy>(), "{message}");
            assert!(message.starts_with("setup_index_busy:"), "{message}");
            assert!(message.contains("settings database"), "{message}");
            for advice in ["restore", "move", "remove"] {
                assert!(!message.contains(advice), "{message}");
            }
        }
    }

    #[test]
    fn busy_index_review_preserves_damage_and_other_limit_context() {
        for cause in [
            anyhow::Error::new(checkpoint::CheckpointLimit("catalog index count")),
            anyhow::anyhow!("the saved settings database is damaged"),
        ] {
            let now = Instant::now();
            let mut cause = Some(cause);
            let error = read_retained_state_with::<()>(
                Path::new("state"),
                true,
                now + Duration::from_millis(25),
                || now,
                |_| panic!("a real damage or capacity refusal must not retry"),
                || "existing repair guidance".into(),
                |_| Err(cause.take().expect("only one observation")),
            )
            .unwrap_err();
            assert_eq!(error.to_string(), "existing repair guidance");
            assert!(!error.is::<SetupStateBusy>());
        }
    }

    #[test]
    fn busy_retry_succeeds_when_the_lock_clears() -> Result<()> {
        let now = Cell::new(Instant::now());
        let attempts = Cell::new(0);
        let value = read_retained_state_with(
            Path::new("state"),
            true,
            now.get() + Duration::from_millis(75),
            || now.get(),
            |delay| now.set(now.get() + delay),
            || "restore the database".into(),
            |_| {
                attempts.set(attempts.get() + 1);
                if attempts.get() == 1 {
                    return Err(std::fs::TryLockError::WouldBlock).context("wrapped lock");
                }
                Ok(42)
            },
        )?;
        assert_eq!(value, 42);
        assert_eq!(attempts.get(), 2);
        Ok(())
    }

    #[test]
    fn busy_retry_refuses_without_damage_advice_at_the_deadline() {
        for before_changes in [true, false] {
            let now = Cell::new(Instant::now());
            let deadline = now.get() + Duration::from_millis(75);
            let attempts = Cell::new(0);
            let error = read_retained_state_with::<()>(
                Path::new("state"),
                before_changes,
                deadline,
                || now.get(),
                |delay| now.set(now.get() + delay),
                || "restore the database".into(),
                |limit| {
                    assert_eq!(limit, deadline);
                    assert!(now.get() < limit);
                    attempts.set(attempts.get() + 1);
                    Err(std::fs::TryLockError::WouldBlock).context("wrapped lock")
                },
            )
            .unwrap_err();
            let message = format!("{error:#}");
            assert!(message.starts_with("setup_index_busy:"), "{message}");
            assert!(message.contains("settings database"), "{message}");
            assert!(message.contains("Close Setup."), "{message}");
            assert!(
                message.contains("airk service stop, then start Setup again."),
                "{message}"
            );
            assert_eq!(message.contains("Nothing was changed."), before_changes);
            for advice in ["restore", "move", "remove"] {
                assert!(!message.contains(advice), "{message}");
            }
            assert_eq!(now.get(), deadline);
            assert_eq!(attempts.get(), 3);
        }
    }
}

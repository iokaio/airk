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
use std::{collections::HashSet, io::ErrorKind};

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

pub(super) fn placement(
    host: Host,
    operation: &SetupOperation,
    inventory: &PayloadInventory,
    installed: Option<&Installed>,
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
    let bases = if let Some(reused) = reused {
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

pub(super) fn validate_review(
    host: Host,
    folder: &Path,
    operation: &SetupOperation,
    inventory: &PayloadInventory,
    installed: Option<&Installed>,
    reviewed: &ReviewedPlacement,
    now_unix_ms: u64,
) -> Result<Vec<kept::Left>> {
    let actual = placement(
        host,
        operation,
        inventory,
        installed,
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
    Ok(actual.left)
}

fn require_registry_format(control: &Path) -> Result<()> {
    runtime_contract::required_capabilities(control)?.require_supported(&catalog::capabilities())
}

fn unavailable_notices(unavailable: Vec<checkpoint::UnavailablePublication>) -> Vec<Leftover> {
    unavailable
        .into_iter()
        .map(|entry| Leftover {
            item: entry.name,
            reason: format!(
                "index storage is unavailable at {}",
                entry.storage.display()
            ),
            restarts_old_service: false,
        })
        .collect()
}

pub(super) fn verify_state(control: &Path) -> Result<Vec<Leftover>> {
    require_registry_format(control)
        .and_then(|()| checkpoint::verify_retained_publication_formats(control))
        .map(unavailable_notices)
        .context("in_place_state_incompatible: cannot read the retained catalog or index format")
}

/// The indexes of kept data. Another registry or catalog version is a typed
/// refusal that `kept` reads; an older index format is listed.
pub(super) fn kept_publications(control: &Path) -> Result<checkpoint::RetainedPublications> {
    require_registry_format(control)
        .and_then(|()| checkpoint::inspect_kept_publications(control))
        .context("kept_data_format_unsupported: cannot read the retained service registry, catalog or index format")
}

pub(super) fn verify_kept_state(control: &Path) -> Result<(Vec<Leftover>, Vec<String>)> {
    let found = kept_publications(control)?;
    Ok((
        unavailable_notices(found.unavailable),
        found
            .old_format
            .into_iter()
            .map(|index| index.name)
            .collect(),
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

pub(super) fn verify_installation(setup: &Setup, installed: &Installed) -> Result<()> {
    let pointer_path = files::pointer_path()?;
    let program = Path::new(&installed.record.locations.program);
    let replaces_storage = replaces_storage(&installed.record);
    // Check the package destinations before the wrapper can overwrite them.
    // Program ownership by itself does not authorize an unrelated file.
    for (role, path) in plan::roles(&installed.record.locations) {
        let may_be_missing =
            matches!(role, "cache" | "logs") || (replaces_storage && role != "program");
        if may_be_missing && !path.try_exists()? {
            files::no_links(&path)?;
            let parent =
                files::existing_ancestor(&path).context("folder has no existing parent")?;
            files::safe_parent(&parent)?;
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
    if !unix {
        files::list_files(program)?;
    }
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
    let image = InstallationImage {
        pointer: installed.pointer.clone(),
        record: installed.record.clone(),
    };
    inno::require_repair_custody(&image)?;
    let digest = transaction::replacement_inventory(&pointer_path, &image)?
        .context("in_place_payload_unverified: the original package payload inventory has no completed setup proof")?;
    let original = files::read_inventory(&program.join(INVENTORY_FILE), digest)?;
    let record = &installed.record;
    ensure!(
        original.version == record.version
            && original.executables.airk == record.executables.airk.path
            && original.executables.airkctl == record.executables.airkctl.path,
        "in_place_payload_unverified: the original inventory names a different installed pair"
    );
    if setup.host == plan::Host::Macos && unix {
        super::unix_replacement::verify_original_app(program, &original)?;
    }
    let replaced = setup.inventory.files.keys();
    let retired = original
        .files
        .keys()
        .filter(|relative| !unix && !setup.inventory.files.contains_key(*relative));
    for relative in replaced.chain(retired) {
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
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        let known = original.files.get(relative);
        if !unix && known.is_none() {
            bail!("in_place_payload_unverified: {relative} belongs to no verified payload");
        }
        let inspect = || {
            require_replacement_payload(&path)?;
            files::digest_file(&path)
        };
        let actual = if is_unix_installer_request(setup.host, &setup.operation) {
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
                .get(relative)
                .is_some_and(|entry| actual == (entry.sha256, entry.bytes))
        {
            continue;
        }
        let known = known.with_context(|| {
            format!("in_place_payload_unverified: {relative} belongs to no verified payload")
        })?;
        ensure!(
            actual == (known.sha256, known.bytes),
            "in_place_payload_unverified: {relative} changed since installation"
        );
    }
    Ok(())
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

pub(super) fn retained_prior_inventory(
    setup: &Setup,
) -> Result<(PayloadInventory, airk_process::directory::OpenedDirectory)> {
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
    let inventory = owner.prior_inventory(&program, digest)?;
    Ok((inventory, program))
}

pub(super) fn retain_prior_inventory(setup: &Setup) -> Result<()> {
    retained_prior_inventory(setup)?;
    Ok(())
}

pub(super) fn retire_prior_payload(setup: &Setup) -> Result<(usize, usize)> {
    use effects::program_files::{Removal, remove};

    let (prior, root) = retained_prior_inventory(setup)?;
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

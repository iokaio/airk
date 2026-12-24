// SPDX-License-Identifier: Apache-2.0
//! Pure setup decisions (split plan §9.1–§9.6; `docs/split/contracts.md`
//! §5.5–§5.6): which actions an operation runs, which of them its receipt
//! already satisfied, whether a receipt admits a resume, and the location
//! rules (U39, U50). No filesystem, process or clock access. Tested against
//! `fixtures/split/i4/interruptions.json`.
use airk_core::{
    identity::{Incarnation, Sha256Digest, framed_digest},
    install_record::{
        IndexDeletion, Locations, OperationKind, SetupOperation, SetupOptions, SetupPhase,
        SetupReceipt,
    },
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::{Component, Path, PathBuf},
};

/// The payload inventory file in the program folder (and, for `--prepare`,
/// beside the operation file).
pub(crate) const INVENTORY_FILE: &str = "payload-inventory.json";
/// The Windows installer's ownership receipt of its user `PATH` entry.
#[cfg(any(test, windows))]
pub(super) const PATH_RECEIPT: &str = "user-path-owner.txt";
/// The macOS and Linux installers' ownership receipt of the `airk` link in
/// `~/.local/bin` (§9.5), written beside the record after setup completes:
/// `airk-airkctl-link/1`, the link path and its target, one per line.
pub(crate) const LINK_RECEIPT: &str = "airkctl-link-owner.txt";
const LINK_RECEIPT_SCHEMA: &str = "airk-airkctl-link/1";

/// The platform whose adapters an action uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Host {
    Windows,
    Macos,
    Linux,
}

impl Host {
    pub(crate) fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Macos
        } else {
            Self::Linux
        }
    }
}

/// `Prepare` runs only the steps that must precede file placement (the
/// installer then places the files and runs `Complete` with the same
/// operation); `Complete` runs every remaining step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Prepare,
    Complete,
}

/// One setup action. Each records one or more `SetupPhase` steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Action {
    Lock,
    RetirePredecessors,
    Drain,
    VerifyPlacement,
    WriteRecord,
    WritePointer,
    RegisterLogin,
    Start,
    /// Local trust plan C: remove an HTTPS build's owned CA from this user's
    /// trust store and delete its TLS files (remove-only, in the user's
    /// session; macOS may ask the user).
    RetireLegacyTrust,
    UnregisterLogin,
    RemovePointer,
    RemoveRecord,
    PurgeData,
    Close,
}

/// Uninstall and purge remove an installation; every other kind places one.
/// Pure: `path` is the native `airk` of a pre-split AIRK editor extension
/// (`…/extensions/iokaio.airk-<version>/…/airk[.exe]`, any VS Code-family
/// editor). Split VSIXs (1.8.24 and later) carry no native files, so any such
/// process is a pre-split extension, which sets the old AIRK up again.
pub(crate) fn pre_split_extension_image(path: &Path) -> bool {
    let text = path.to_string_lossy().to_lowercase();
    let parts: Vec<&str> = text.split(['/', '\\']).collect();
    let named_airk = parts.last().is_some_and(|name| pre_split_name(name));
    named_airk
        && parts
            .windows(2)
            .any(|pair| pair[0] == "extensions" && pair[1].starts_with("iokaio.airk-"))
}

const PRE_SPLIT_IMAGE_NAMES: [&str; 2] = ["airk", "airk.exe"];

fn pre_split_name(name: &str) -> bool {
    PRE_SPLIT_IMAGE_NAMES.contains(&name)
}

pub(crate) fn pre_split_extension_comm(comm: &[u8]) -> bool {
    let name = String::from_utf8_lossy(comm).to_lowercase();
    PRE_SPLIT_IMAGE_NAMES.iter().any(|basename| {
        let bytes = basename.as_bytes();
        name.as_bytes() == &bytes[..bytes.len().min(15)]
    })
}

pub(crate) fn removes(kind: OperationKind) -> bool {
    matches!(kind, OperationKind::Uninstall | OperationKind::Purge)
}

/// Read the recorded deletion scope, including when resuming an original removal.
pub(crate) fn purges(kind: OperationKind, options: &SetupOptions) -> bool {
    kind == OperationKind::Purge || options.delete_indexes == IndexDeletion::Purge
}

/// The complete ordered action list of an operation.
///
/// Placing kinds retire an HTTPS build's trust (local trust plan C) after
/// the drain and placement and before the start, so the new service never
/// sees the old TLS files; removing kinds retire it where the trust removal
/// used to run.
pub(crate) fn actions(
    kind: OperationKind,
    options: &SetupOptions,
    mode: Mode,
) -> Result<Vec<Action>, &'static str> {
    use Action::*;
    if removes(kind) {
        if mode == Mode::Prepare {
            return Err("setup_prepare_not_applicable");
        }
        let mut list = vec![
            Lock,
            Drain,
            UnregisterLogin,
            RetireLegacyTrust,
            RemovePointer,
            RemoveRecord,
        ];
        if purges(kind, options) {
            list.push(PurgeData);
        }
        list.push(Close);
        return Ok(list);
    }
    let mut list = vec![Lock, RetirePredecessors, Drain];
    if mode == Mode::Prepare {
        return Ok(list);
    }
    if purges(kind, options) {
        list.push(PurgeData);
    }
    list.extend([VerifyPlacement, WriteRecord, WritePointer]);
    if options.login_startup {
        list.push(RegisterLogin);
    }
    list.push(RetireLegacyTrust);
    if options.start {
        list.push(Start);
    }
    list.push(Close);
    Ok(list)
}

/// A new removal requires explicit acknowledgement of the purge. A resumed
/// removal stays bound to the original operation, including its deletion scope.
pub(super) fn reset_admission(
    kind: OperationKind,
    options: &SetupOptions,
    acknowledged: bool,
    resuming: bool,
    keep_data_supported: bool,
) -> Result<(), &'static str> {
    let purge = purges(kind, options);
    let keep = keep_data_supported
        && kind == OperationKind::Uninstall
        && options.delete_indexes == IndexDeletion::Keep;
    if removes(kind) && !resuming && !purge && !keep {
        return Err("uninstall requires an acknowledged purge of owned local data");
    }
    if purge && !acknowledged {
        return Err("purge requires explicit reset acknowledgement");
    }
    Ok(())
}

/// Whether the recorded phases already satisfy `action`. The lock is taken
/// on every run. A drain is re-observed until the step after it is durable
/// (contracts §5.6: "resume re-observes").
pub(crate) fn satisfied(action: Action, kind: OperationKind, recorded: &[SetupPhase]) -> bool {
    use SetupPhase as P;
    let has = |phase: P| recorded.contains(&phase);
    match action {
        Action::Lock => false,
        Action::RetirePredecessors => has(P::PredecessorsRetired),
        Action::Drain if removes(kind) => has(P::LoginUnregistered),
        Action::Drain => has(P::Placed),
        Action::VerifyPlacement => has(P::Placed),
        Action::WriteRecord => has(P::RecordWritten),
        Action::WritePointer => has(P::PointerWritten),
        Action::RegisterLogin => {
            has(P::LoginRegistered) || has(P::LoginFailed) || has(P::LoginUnsupported)
        }
        Action::Start => has(P::Healthy),
        // Historical trust phases do not witness the current removal step.
        Action::RetireLegacyTrust => has(P::LegacyTrustRetired),
        Action::UnregisterLogin => has(P::LoginUnregistered),
        Action::RemovePointer => has(P::PointerRemoved),
        Action::RemoveRecord => has(P::RecordRemoved),
        Action::PurgeData => has(P::DataPurged),
        Action::Close => has(P::Complete),
    }
}

/// Whether an existing receipt admits this operation again. A receipt binds
/// the exact operation bytes; a closed receipt makes the operation consumed.
pub(crate) fn admit_resume(
    receipt: &SetupReceipt,
    operation: &SetupOperation,
    operation_sha256: Sha256Digest,
) -> Result<(), &'static str> {
    if receipt.operation_sha256 != operation_sha256
        || receipt.operation_id != operation.operation_id
        || receipt.kind != operation.kind
    {
        return Err("setup_operation_changed");
    }
    if receipt.closed {
        return Err("setup_operation_consumed");
    }
    Ok(())
}

/// The actions still to run for `receipt` (none recorded: all of them).
pub(crate) fn remaining(
    kind: OperationKind,
    options: &SetupOptions,
    mode: Mode,
    recorded: &[SetupPhase],
) -> Result<Vec<Action>, &'static str> {
    Ok(actions(kind, options, mode)?
        .into_iter()
        .filter(|action| !satisfied(*action, kind, recorded))
        .collect())
}

/// U13: an install that found a predecessor proceeds only when the caller
/// acknowledged both its removal and the index reset.
pub(crate) fn acknowledged(
    operation: &SetupOperation,
    predecessors: usize,
) -> Result<(), &'static str> {
    if predecessors > 0
        && !(operation.acknowledgements.predecessor_removal
            && operation.acknowledgements.index_reset)
    {
        return Err("predecessor_acknowledgement_required");
    }
    Ok(())
}

/// The five chosen locations with their role names.
pub(crate) fn roles(locations: &Locations) -> [(&'static str, PathBuf); 5] {
    [
        ("program", PathBuf::from(&locations.program)),
        ("data", PathBuf::from(&locations.data)),
        ("state", PathBuf::from(&locations.state)),
        ("cache", PathBuf::from(&locations.cache)),
        ("logs", PathBuf::from(&locations.logs)),
    ]
}

/// Whether a non-empty location that no installation owns was evidently made
/// by AIRK for `role`, from its top-level entry names and (for data) the names
/// inside its `airk` folder. Recognized folders are set aside instead of
/// refused (recorded decision 15 Nov 2026, setup_role CONTRACT "Unowned AIRK
/// folders"); anything else keeps the "choose an empty folder" refusal.
pub(crate) fn recognizably_airk(role: &str, top: &[String], airk_child: &[String]) -> bool {
    let has =
        |names: &[String], wanted: &str| names.iter().any(|name| name.eq_ignore_ascii_case(wanted));
    let shaped = |names: &[String], prefix: &str, suffix: &str| {
        names.iter().any(|name| {
            let name = name.to_ascii_lowercase();
            name.len() > prefix.len() + suffix.len()
                && name.starts_with(prefix)
                && name.ends_with(suffix)
        })
    };
    match role {
        "program" => has(top, "payload-inventory.json") || has(top, "install-record.json"),
        "state" => {
            has(top, "index-catalog-genesis.json")
                || shaped(top, "service-", ".owner.json")
                || (has(top, "setup") && has(top, "http-1"))
        }
        "data" => has(top, "airk") && shaped(airk_child, "service-data-", ".owner.json"),
        "logs" => shaped(top, "logs-", ".owner.json") || shaped(top, "job-errors-", ".owner.json"),
        "cache" => shaped(top, "service-", ".owner.json") || shaped(top, "cache-", ".owner.json"),
        _ => false,
    }
}

/// A path as compared for nesting: case-folded on Windows.
pub(super) const STORAGE_SUFFIXES: [(&str, &str); 4] = [
    ("data", "indexes"),
    ("state", "service"),
    ("cache", "service"),
    ("logs", "service"),
];

pub(super) fn fresh_install_id(operation_id: Incarnation) -> Incarnation {
    let digest = framed_digest(b"airk/install-id/1", &[operation_id.as_bytes()]);
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    Incarnation::from_bytes(bytes)
}

pub(super) fn managed_bases(host: Host, account: &Path, xdg: [Option<PathBuf>; 3]) -> [PathBuf; 4] {
    match host {
        Host::Windows => std::array::from_fn(|_| account.join("AIRK Service")),
        Host::Macos => [
            account.join("Library/Application Support/AIRK"),
            account.join("Library/Application Support/AIRK"),
            account.join("Library/Caches/AIRK"),
            account.join("Library/Logs/AIRK"),
        ],
        Host::Linux => {
            let [data, state, cache] = xdg;
            let base = |value: Option<PathBuf>, fallback: &str| {
                value
                    .filter(|path| path.is_absolute())
                    .unwrap_or_else(|| account.join(fallback))
                    .join("airk")
            };
            let state = base(state, ".local/state");
            [
                base(data, ".local/share"),
                state.clone(),
                base(cache, ".cache"),
                state,
            ]
        }
    }
}

/// One role's folder below its base: the installation, then the storage
/// generation, so a replacement never shares a folder with the generation
/// before it.
pub(super) fn managed_storage_suffix(install_id: Incarnation, role: usize) -> PathBuf {
    let (parent, leaf) = STORAGE_SUFFIXES[role];
    PathBuf::from("trim")
        .join(install_id.to_string())
        .join(airk_installer::runtime_install::state_contract::managed_generation_folder())
        .join(parent)
        .join(leaf)
}

/// The base folders and the install ID of storage in this build's layout. The
/// ID belongs to the installation that created the storage.
pub(super) fn managed_storage(
    locations: &airk_core::install_record::Locations,
) -> Option<([PathBuf; 4], Incarnation)> {
    let paths = locations.retained_paths().map(Path::new);
    let id: Incarnation = paths[0]
        .ancestors()
        .nth(3)
        .and_then(|folder| folder.file_name()?.to_str()?.parse().ok())?;
    let mut bases = [(); 4].map(|()| PathBuf::new());
    for (role, (path, base)) in paths.into_iter().zip(&mut bases).enumerate() {
        let suffix = managed_storage_suffix(id, role);
        let parts = suffix.components().count();
        let root = path.ancestors().nth(parts)?;
        if folded(path.strip_prefix(root).ok()?, true) != folded(&suffix, true) {
            return None;
        }
        *base = root.to_owned();
    }
    Some((bases, id))
}

fn folded(path: &Path, fold_case: bool) -> PathBuf {
    if fold_case {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}

pub(super) fn related(left: &Path, right: &Path, fold_case: bool) -> bool {
    let (left, right) = (folded(left, fold_case), folded(right, fold_case));
    left.starts_with(&right) || right.starts_with(&left)
}

/// U39/U50 relationship rules that need no filesystem: every location is an
/// absolute, non-top-level folder without parent traversal; no two chosen
/// locations nest; none equals, contains or lies inside a pre-split root.
/// Returns one message per problem (empty: acceptable).
pub(crate) fn location_conflicts(
    locations: &Locations,
    pre_split: &[PathBuf],
    fold_case: bool,
) -> Vec<String> {
    let roles = roles(locations);
    let mut problems = Vec::new();
    for (role, path) in &roles {
        let normal = path
            .components()
            .filter(|part| matches!(part, Component::Normal(_)))
            .count();
        if !path.is_absolute()
            || normal < 2
            || path
                .components()
                .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
        {
            problems.push(format!(
                "{role} location {} must be an absolute folder below a top-level folder",
                super::display_path(path)
            ));
        }
        for root in pre_split {
            if related(path, root, fold_case) {
                problems.push(format!(
                    "{role} location {} overlaps the earlier AIRK location {}",
                    super::display_path(path),
                    super::display_path(root)
                ));
            }
        }
    }
    for (index, (role, path)) in roles.iter().enumerate() {
        for (other, other_path) in &roles[index + 1..] {
            if related(path, other_path, fold_case) {
                problems.push(format!(
                    "{role} location {} and {other} location {} overlap",
                    super::display_path(path),
                    super::display_path(other_path)
                ));
            }
        }
    }
    problems
}

/// The files of a program folder (relative, `/`-separated) that neither the
/// payload inventory lists nor setup or the platform installer own (its
/// uninstaller files, `PATH` receipt or `airk` link receipt). A chosen
/// program folder holding any of them is not adopted (U50).
#[cfg(test)]
pub(crate) fn foreign_program_entries(
    entries: &[String],
    listed: &BTreeSet<String>,
) -> Vec<String> {
    let uninstaller = |name: &str| {
        let Some(stem) = name.strip_prefix("unins") else {
            return false;
        };
        match (stem.get(..3), stem.get(3..)) {
            (Some(number), Some(extension)) => {
                number.bytes().all(|byte| byte.is_ascii_digit())
                    && matches!(extension, ".exe" | ".dat" | ".msg")
            }
            _ => false,
        }
    };
    entries
        .iter()
        .filter(|entry| {
            !listed.contains(entry.as_str())
                && entry.as_str() != INVENTORY_FILE
                && entry.as_str() != airk_core::install_record::RECORD_FILE
                && entry.as_str() != PATH_RECEIPT
                && entry.as_str() != LINK_RECEIPT
                && !uninstaller(entry)
        })
        .cloned()
        .collect()
}

/// A program-relative `/`-separated path: no absolute path, no backslash, no
/// empty, `.` or `..` component.
#[cfg(test)]
pub(crate) use airk_core::install_record::payload_inventory::relative_inside;

/// `program` joined with a validated program-relative path, one native
/// component at a time (so Windows paths never mix separators).
pub(crate) fn program_file(program: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .fold(program.to_path_buf(), |path, part| path.join(part))
}

/// Whether a removal also deletes the placed program files. On macOS and
/// Linux `airk service uninstall` is the uninstaller (§9.5), so setup
/// removes them; on Windows the Inno uninstaller does after setup returns.
pub(crate) fn removes_program_files(host: Host) -> bool {
    host != Host::Windows
}

pub(crate) fn removes_owned_program(
    host: Host,
    installer: airk_core::install_record::Installer,
) -> bool {
    use airk_core::install_record::Installer;
    match installer {
        Installer::Portable => true,
        Installer::Inno | Installer::Dmg | Installer::AppFirstLaunch | Installer::InstallSh => {
            removes_program_files(host)
        }
    }
}

/// Dynamic shortcut cleanup belongs to native setup on every platform,
/// independently of which owner removes the static payload.
pub(crate) fn removes_owned_shortcuts(installer: airk_core::install_record::Installer) -> bool {
    installer != airk_core::install_record::Installer::Portable
}

/// The link a link receipt owns, when the receipt is well formed and names
/// exactly this installation's `airk` as its target. Only an absolute
/// `…/.local/bin/airk` without `.`/`..` components is accepted.
pub(crate) fn owned_link(receipt: &str, airkctl: &Path) -> Result<PathBuf, &'static str> {
    let body = receipt.strip_suffix('\n').ok_or("link_receipt_malformed")?;
    let lines: Vec<&str> = body.split('\n').collect();
    let [schema, link, target] = lines.as_slice() else {
        return Err("link_receipt_malformed");
    };
    let link = PathBuf::from(*link);
    if *schema != LINK_RECEIPT_SCHEMA
        || !link.is_absolute()
        || !link.ends_with(".local/bin/airk")
        || link
            .components()
            .any(|part| matches!(part, Component::ParentDir | Component::CurDir))
    {
        return Err("link_receipt_malformed");
    }
    if Path::new(*target) != airkctl {
        return Err("link_receipt_foreign");
    }
    Ok(link)
}

/// What is at a receipt's link path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkObservation {
    Absent,
    /// A symbolic link and its target as read (not followed).
    Link(PathBuf),
    /// Anything else: a file, a folder, or an unreadable link.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LinkAction {
    Remove,
    AlreadyGone,
    /// Left in place with the reason; the receipt's claim has lapsed.
    Leave(&'static str),
}

/// Receipts only (§9.3): the link is removed only while it still points at
/// exactly this installation's `airk`.
pub(crate) fn link_action(observed: &LinkObservation, airkctl: &Path) -> LinkAction {
    match observed {
        LinkObservation::Absent => LinkAction::AlreadyGone,
        LinkObservation::Link(target) if target == airkctl => LinkAction::Remove,
        LinkObservation::Link(_) => {
            LinkAction::Leave("the airk link now points elsewhere, so it was left")
        }
        LinkObservation::Other => {
            LinkAction::Leave("the airk link path is no longer a link, so it was left")
        }
    }
}

/// The program files a removal deletes, in order: every listed file except
/// the running `airk`, then the payload inventory, then the running `airk`
/// last, so an interruption before the end leaves an image that can resume.
pub(crate) fn program_removal(listed: &BTreeSet<String>, own: &str) -> Vec<String> {
    let mut order: Vec<String> = listed
        .iter()
        .filter(|name| name.as_str() != own)
        .cloned()
        .collect();
    order.push(INVENTORY_FILE.to_owned());
    if listed.contains(own) {
        order.push(own.to_owned());
    }
    order
}

/// The folders holding `files` (program-relative), deepest first; each is
/// removed only when it is empty.
pub(crate) fn program_folders(files: &[String]) -> Vec<String> {
    let mut folders = BTreeSet::new();
    for file in files {
        let mut folder = file.as_str();
        while let Some((parent, _)) = folder.rsplit_once('/') {
            folders.insert(parent.to_owned());
            folder = parent;
        }
    }
    let mut folders: Vec<String> = folders.into_iter().collect();
    folders.sort_by(|left, right| {
        right
            .matches('/')
            .count()
            .cmp(&left.matches('/').count())
            .then_with(|| left.cmp(right))
    });
    folders
}

pub(crate) fn cleanup_candidates(
    inventory: &airk_core::install_record::payload_inventory::PayloadInventory,
    record: &airk_core::install_record::InstallRecord,
    inventory_sha: Sha256Digest,
    full_proof: bool,
) -> Vec<(String, Sha256Digest, Option<u64>)> {
    if !full_proof {
        return [&record.executables.airkctl, &record.executables.airk]
            .into_iter()
            .map(|image| (image.path.clone(), image.sha256, Some(image.bytes)))
            .collect();
    }
    let listed = inventory.files.keys().cloned().collect();
    program_removal(&listed, &inventory.executables.airk)
        .into_iter()
        .map(|name| {
            let file = inventory.files.get(&name);
            let sha = file.map_or(inventory_sha, |file| file.sha256);
            let bytes = file.map(|file| file.bytes);
            (name, sha, bytes)
        })
        .collect()
}

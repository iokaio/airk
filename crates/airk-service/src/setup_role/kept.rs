// SPDX-License-Identifier: Apache-2.0
//! The data of "Keep my indexes and settings": which kept folders a new Windows
//! installation uses again, and what the review and the result say about them.
//! The checks of the kept data itself belong to `transaction::Owner::kept_removal`.
use super::*;
use airk_core::install_record::{
    Locations, OperationKind,
    setup_recovery::{
        InstallationImage,
        active::{ActiveSetup, Stage},
    },
};
use airk_host::user_paths::canonical_location;
use airk_ipc::install_reader;
use airk_store::service::registry::{
    catalog::RegistrySchemaUnsupported, runtime_contract::RuntimeContractUnsupported,
};
use std::collections::BTreeMap;

/// Receipt reasons. The result text of a completed setup reads them back. An
/// old index starts as `INDEX_OLD`. The answer of its rebuild job replaces that.
pub(super) const LEFT_SEPARATE: &str = "kept after uninstall and left in place by fresh setup";
const LEFT_OTHER_VERSION: &str =
    "kept after uninstall in a format this AIRK does not use; left in place";
pub(super) const INDEX_OLD: &str =
    "index uses an older format; Setup has not queued its new index yet";
const INDEX_AGAIN: &str = "index uses an older format; AIRK queued it for rebuilding";
const INDEX_UNREADABLE_AGAIN: &str = "index was unreadable; AIRK queued it for rebuilding";
const INDEX_MISSING_AGAIN: &str = "index storage was missing; AIRK queued it for rebuilding";
pub(super) const INDEX_STORAGE_CANNOT_REBUILD: &str =
    "stored index folder is missing; AIRK cannot rebuild it";
pub(super) const NEVER_INDEXED: &str = "the folder has never been indexed";
pub(super) const REBUILD_REQUEST: &str = "Setup will request a rebuild for these indexes.";
const REBUILD_QUEUED: &str =
    "AIRK queued these indexes for rebuilding. Check their status in AIRK Management.";
const REBUILD_RECOVERY: &str = "If the rebuild fails, open the Storage page for the folder in AIRK Management and choose Review removal, then Remove folder. Use Add folder with a new name and check its exclusions and other settings.";
const INDEX_REFUSED: &str = "AIRK could not queue the new index";

pub(super) const START_SEPARATE: &str = "To start empty and leave the kept files untouched, choose other data folders: go back in Setup, or pass /DATA and /CACHE";
/// The most indexes, or kept folders, that one text names.
const MAX_NAMED: usize = 20;

/// Why a new installation leaves kept data where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// Another state contract, registry, catalog or folder layout.
    OtherVersion,
    /// The person chose other base folders, or newer kept data decided.
    OtherFolders,
    /// The data and the state folder no longer exist.
    Gone,
}

#[derive(Clone, Debug)]
pub(super) struct Left {
    pub locations: Locations,
    version: String,
    why: Why,
}

impl Left {
    /// The kept folders that still exist, with the reason for the receipt.
    pub(super) fn leftovers(&self) -> impl Iterator<Item = (&str, &'static str)> {
        let reason = match self.why {
            Why::OtherVersion => Some(LEFT_OTHER_VERSION),
            Why::OtherFolders => Some(LEFT_SEPARATE),
            Why::Gone => None,
        };
        self.locations
            .retained_paths()
            .into_iter()
            .filter(|path| present(path))
            .filter_map(move |path| Some((path, reason?)))
    }
}

pub(super) struct Reused {
    pub locations: Locations,
    pub bases: [PathBuf; 4],
    pub reindex: bool,
}

/// What a new installation does with the data of earlier uninstalls.
#[derive(Default)]
pub(super) struct Selection {
    pub reused: Option<Reused>,
    pub left: Vec<Left>,
    /// Every other Keep, also one without data. New storage stays out of its
    /// folders.
    pub others: Vec<Locations>,
}

/// Settled setups that share their storage: the same base folders in this
/// build's layout, or the same four folders in another one.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Storage {
    Bases([String; 4]),
    Folders([String; 4]),
}

fn folded(path: &str) -> String {
    if cfg!(windows) {
        path.to_lowercase()
    } else {
        path.to_owned()
    }
}

fn storage(locations: &Locations) -> Storage {
    match plan::managed_storage(locations) {
        Some((bases, _)) => Storage::Bases(bases.map(|base| folded(&display_path(&base)))),
        None => Storage::Folders(locations.retained_paths().map(folded)),
    }
}

/// Anything but a proven absence counts: an unreadable folder is still named.
fn present(path: &str) -> bool {
    std::fs::symlink_metadata(path)
        .err()
        .is_none_or(|error| error.kind() != std::io::ErrorKind::NotFound)
}

/// The reset and the removal of earlier releases kept empty folders and their
/// setup receipts. Those are no kept data. An unreadable folder still counts.
fn holds_files(path: &str) -> bool {
    match std::fs::read_dir(path) {
        Ok(mut entries) => {
            entries.any(|entry| entry.map_or(true, |entry| entry.file_name() != "setup"))
        }
        Err(_) => present(path),
    }
}

/// The base folders of kept data. Earlier layouts also ended in the folder names
/// of `plan::STORAGE_SUFFIXES`, directly in the base folder or below a `trim`
/// folder of another storage generation.
pub(super) fn bases(locations: &Locations) -> [PathBuf; 4] {
    if let Some((bases, _)) = plan::managed_storage(locations) {
        return bases;
    }
    let paths = locations.retained_paths();
    std::array::from_fn(|role| {
        let path = Path::new(paths[role]);
        let (parent, leaf) = plan::STORAGE_SUFFIXES[role];
        let suffix = Path::new(parent).join(leaf);
        let Some(root) = path
            .ancestors()
            .nth(2)
            .filter(|root| storage_key(&root.join(suffix)) == storage_key(path))
        else {
            return path.to_owned();
        };
        root.ancestors()
            .nth(2)
            .filter(|trim| trim.file_name().is_some_and(|name| name == "trim"))
            .and_then(Path::parent)
            .unwrap_or(root)
            .to_owned()
    })
}

fn storage_key(path: &Path) -> String {
    folded(&display_path(path))
}

/// A base that the person named must be the base of the kept data. Setup
/// follows the kept data for a base that nobody named.
fn chosen(bases: &[PathBuf; 4], overrides: &[Option<PathBuf>; 4]) -> bool {
    let resolved = |path: &Path| {
        canonical_location(path)
            .map(|path| folded(&display_path(&path)))
            .ok()
    };
    bases.iter().zip(overrides).all(|(base, selected)| {
        selected.as_ref().is_none_or(|selected| {
            folded(&display_path(selected)) == folded(&display_path(base))
                || resolved(selected)
                    .zip(resolved(base))
                    .is_some_and(|(left, right)| left == right)
        })
    })
}

/// The stores name another version with these types. Every other refusal is
/// damage, a missing proof or a state that Setup cannot tell from damage.
fn is_other_version(error: &anyhow::Error) -> bool {
    error.is::<RegistrySchemaUnsupported>() || error.is::<RuntimeContractUnsupported>()
}

/// The refusal keeps its own code and says how to start without the kept data.
fn stopped(reason: impl std::fmt::Display) -> anyhow::Error {
    let reason = reason.to_string();
    let reason = reason.trim_end().trim_end_matches('.');
    anyhow::anyhow!("{reason}. Nothing was changed. {START_SEPARATE}")
}

fn ambiguous() -> anyhow::Error {
    stopped(
        "kept_data_ambiguous: multiple settlements match the locations at the newest admission time",
    )
}

/// The same storage grouping and recency used for a Setup review and for
/// retiring the history of a finished removal.
pub(super) fn newest_by_storage(records: Vec<ActiveSetup>) -> Vec<(ActiveSetup, bool)> {
    let mut newest: BTreeMap<Storage, (ActiveSetup, bool)> = BTreeMap::new();
    for setup in records {
        match newest.entry(storage(&setup.operation.locations)) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert((setup, false));
            }
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                let (saved, tied) = entry.get_mut();
                match setup.admitted_unix_ms.cmp(&saved.admitted_unix_ms) {
                    std::cmp::Ordering::Less => {}
                    std::cmp::Ordering::Equal => {
                        *tied |= install_reader::keep_locations(&setup).is_some()
                            || install_reader::keep_locations(saved).is_some();
                    }
                    std::cmp::Ordering::Greater => {
                        entry.insert((setup, false));
                    }
                }
            }
        }
    }
    let mut newest: Vec<_> = newest.into_values().collect();
    newest.sort_by_key(|(setup, _)| std::cmp::Reverse(setup.admitted_unix_ms));
    newest
}

pub(super) fn same_storage(left: &Locations, right: &Locations) -> bool {
    storage(left) == storage(right)
}

/// Find the data that a new installation uses again. The newest settled setup of
/// the same storage decides whether its data is still kept, so a later
/// installation or "Remove everything" there ends an earlier Keep. The newest
/// Keep that fits the chosen base folders then decides alone: an older one is
/// used only when the person names its base folders. `overrides` holds only the
/// bases that the person chose.
pub(super) fn select(
    operation: &SetupOperation,
    program: &str,
    overrides: &[Option<PathBuf>; 4],
    now_unix_ms: u64,
) -> Result<Selection> {
    let pointer = files::pointer_path()?;
    let active = install_reader::active_owner_for_setup_review(&pointer)?;
    if active
        .as_ref()
        .is_some_and(|owner| owner.stage != Stage::Settled)
        && transaction::abandoned_owner(&pointer, operation, now_unix_ms)?.is_none()
    {
        // This request, or a setup that is still at work, owns the choice.
        return Ok(Selection::default());
    }
    let newest = newest_by_storage(install_reader::settled_setups(&pointer, active.as_ref())?);

    let mut found = Selection::default();
    let mut decided = None;
    for (setup, tied) in newest {
        let locations = &setup.operation.locations;
        let kept = setup
            .kept_installation()
            .filter(|kept| kept.installation.record.installed_by.installer == Installer::Inno);
        if kept.is_none() && !tied {
            continue;
        }
        let exists = present(&locations.data) || present(&locations.state);
        let current = kept.as_ref().is_some_and(|kept| {
            plan::managed_storage(locations).is_some()
                && in_place::current_state(&kept.installation.record)
        });
        found.others.push(locations.clone());
        if exists && !current && !tied && !locations.retained_paths().into_iter().any(holds_files) {
            continue;
        }
        let bases = bases(locations);
        let decides = chosen(&bases, overrides)
            && match decided {
                None => true,
                Some(at) if at == setup.admitted_unix_ms => {
                    return Err(ambiguous());
                }
                Some(_) => false,
            };
        if decides {
            decided = Some(setup.admitted_unix_ms);
            if tied {
                return Err(ambiguous());
            }
        }
        let Some(kept) = kept else {
            continue;
        };
        let version = kept.installation.record.version;
        let mut leave = |why| {
            found.left.push(Left {
                locations: locations.clone(),
                version: version.clone(),
                why,
            });
        };
        if !current || !decides {
            if exists {
                leave(if current {
                    Why::OtherFolders
                } else {
                    Why::OtherVersion
                });
            } else if decides {
                leave(Why::Gone);
            }
            continue;
        }
        if let Some(base) = bases
            .iter()
            .find(|base| files::existing_ancestor(base).is_none())
        {
            return Err(stopped(format!(
                "kept_data_unverified: {} is not reachable. Connect its drive and run Setup again",
                display_path(base)
            )));
        }
        let mut candidate = operation.clone();
        candidate.locations = Locations {
            program: program.to_owned(),
            ..setup.operation.locations.clone()
        };
        match transaction::Owner::kept_removal(&pointer, &candidate, now_unix_ms, true) {
            Ok(Some(kept)) => {
                found.others.pop();
                found.reused = Some(Reused {
                    locations: candidate.locations,
                    bases,
                    reindex: !kept.old_indexes.is_empty() || !kept.rebuild_indexes.is_empty(),
                });
            }
            Ok(None) => leave(Why::Gone),
            Err(error) if error.is::<super::in_place::SetupStateBusy>() => return Err(error),
            Err(error) if is_other_version(&error) => leave(Why::OtherVersion),
            Err(error) => {
                let message = format!("{error:#}");
                let coded = message.split_once(':').is_some_and(|(code, _)| {
                    code.contains('_')
                        && code
                            .bytes()
                            .all(|byte| byte == b'_' || byte.is_ascii_lowercase())
                });
                if coded && message.contains(START_SEPARATE) {
                    return Err(anyhow::anyhow!("{message}"));
                }
                return Err(stopped(if coded {
                    message
                } else {
                    format!("kept_data_unverified: {message}")
                }));
            }
        }
    }
    Ok(found)
}

/// A placement without an earlier installation creates storage under its own
/// install ID. Another ID in the path means that it uses kept storage, so a
/// resumed setup and its result need no saved choice.
pub(super) fn reuses_storage(operation: &SetupOperation, install_id: Incarnation) -> bool {
    operation.kind == OperationKind::Install
        && matches!(
            operation.requested_by.as_str(),
            "inno" | "install-sh" | "dmg"
        )
        && plan::managed_storage(&operation.locations).is_some_and(|(_, id)| id != install_id)
}

/// New storage must not begin inside a kept folder that this setup does not use,
/// nor around one. The kept folder itself may be unreadable: then its path
/// decides.
pub(super) fn require_apart(selected: &Locations, others: &[Locations]) -> Result<()> {
    for (role, path) in plan::roles(selected) {
        for kept in others
            .iter()
            .flat_map(Locations::retained_paths)
            .filter(|path| present(path))
        {
            if in_place::locations_overlap(&path, Path::new(kept))? {
                return Err(stopped(format!(
                    "location_refused: {role} location {} overlaps the kept folder {kept}",
                    display_path(&path)
                )));
            }
        }
    }
    Ok(())
}

fn folders<'a>(paths: impl IntoIterator<Item = &'a str>) -> String {
    paths
        .into_iter()
        .map(|path| format!("  - {}\r\n", display_path(Path::new(path))))
        .collect()
}

/// Lists the kept folders that Setup leaves alone. One text names at most
/// `MAX_NAMED` of them and counts the others.
#[derive(Default)]
struct Roster {
    named: usize,
    more: usize,
}

impl Roster {
    /// The folders of one section, or nothing when no more folders are named.
    fn list<'a>(&mut self, paths: impl IntoIterator<Item = &'a str>) -> Option<String> {
        let paths: Vec<_> = paths.into_iter().collect();
        let shown = paths.len().min(MAX_NAMED - self.named);
        self.named += shown;
        self.more += paths.len() - shown;
        (shown > 0).then(|| folders(paths[..shown].iter().copied()))
    }

    fn rest(&self) -> String {
        if self.more == 0 {
            String::new()
        } else {
            format!("  - and {} more\r\n", self.more)
        }
    }
}

fn names<'a>(indexes: impl IntoIterator<Item = &'a str>) -> String {
    let all: Vec<_> = indexes
        .into_iter()
        .map(|name| format!("\"{name}\""))
        .collect();
    let mut text = all[..all.len().min(MAX_NAMED)].join(", ");
    if all.len() > MAX_NAMED {
        text.push_str(&format!(" and {} more", all.len() - MAX_NAMED));
    }
    text
}

const ADD_AGAIN: &str =
    "Add your folders again in AIRK Management after Setup. AIRK then indexes them.\r\n";

/// What a review says about kept data.
#[derive(Clone, Copy, Default)]
pub(super) struct Review<'a> {
    /// The indexes in an older format and any missing/unreadable indexes, when
    /// this setup uses kept data.
    pub reused: Option<(&'a [String], &'a [String])>,
    pub left: &'a [Left],
}

impl Review<'_> {
    pub(super) fn text(self, locations: &Locations) -> String {
        review_text(
            self.reused.map(|(old, rebuild)| (locations, old, rebuild)),
            self.left,
        )
    }
}

/// The text before approval. `reused` holds the kept folders, the indexes in
/// an older format, and any missing/unreadable indexes to rebuild.
pub(super) fn review_text(
    reused: Option<(&Locations, &[String], &[String])>,
    left: &[Left],
) -> String {
    let mut text = String::new();
    if let Some((locations, old, rebuild)) = reused {
        if old.is_empty() && rebuild.is_empty() {
            text.push_str(
                "Setup will use the kept indexes and settings in these folders. \
                 Your saved service settings are kept:\r\n",
            );
            text.push_str(&folders(locations.retained_paths()));
            text.push_str("Nothing is indexed again.\r\n");
        } else {
            text.push_str(
                "Setup will use the kept settings and any healthy indexes in these folders. \
                 Your saved service settings are kept:\r\n",
            );
            text.push_str(&folders(locations.retained_paths()));
            text.push_str(&format!(
                "{REBUILD_REQUEST} Indexes: {}. Healthy indexes are kept untouched.\r\n",
                names(old.iter().chain(rebuild).map(String::as_str))
            ));
        }
        text.push_str(
            "To start with empty storage instead, choose other data folders: go back in Setup, \
             or pass /DATA and /CACHE. The kept folders then stay untouched.\r\n",
        );
    }
    let mut starts_new = reused.is_some();
    let mut roster = Roster::default();
    for item in left {
        let kept = roster.list(item.leftovers().map(|(path, _)| path));
        if item.why != Why::Gone && kept.is_none() {
            continue;
        }
        let kept = kept.unwrap_or_default();
        let new = if std::mem::replace(&mut starts_new, true) {
            ""
        } else {
            "This setup starts with new, empty storage. "
        };
        match item.why {
            Why::OtherVersion => text.push_str(&format!(
                "An earlier uninstall kept data that AIRK {} saved in a format this version does \
                 not use. {new}The old files stay in these folders and are not changed:\r\n{kept}",
                item.version
            )),
            Why::OtherFolders => text.push_str(&format!(
                "An earlier uninstall kept the indexes and settings of AIRK {} in other folders. \
                 {new}The kept files stay in these folders and are not changed:\r\n{kept}",
                item.version
            )),
            Why::Gone => text.push_str(&format!(
                "The indexes and settings that an earlier uninstall kept are no longer in {} and \
                 {}. {new}\r\n",
                display_path(Path::new(&item.locations.data)),
                display_path(Path::new(&item.locations.state))
            )),
        }
    }
    text.push_str(&roster.rest());
    if reused.is_none() && !left.is_empty() {
        text.push_str(ADD_AGAIN);
    }
    text
}

/// Canonical wording shared across Rust completion summaries, Unix direct
/// completion, and `installers/unix-finish.sh.in`.
pub(super) const KEPT_INDEXES_AND_SETTINGS: &str =
    "Your indexes and saved service settings were kept.";
pub(super) const KEPT_SETTINGS_AND_HEALTHY_INDEXES: &str =
    "Your saved service settings and any healthy indexes were kept.";
#[cfg(test)]
const KEPT_SETTINGS_CHECK_MANAGEMENT: &str =
    "Your saved service settings were kept. Open AIRK Management to see your indexes.";
#[cfg(test)]
const KEPT_REBUILD_REFUSED_GENERIC: &str =
    "AIRK could not queue a rebuild for every index. Try Rebuild index in AIRK Management.";

pub(super) fn kept_status_sentence(has_rebuilds_or_refusals: bool) -> &'static str {
    if has_rebuilds_or_refusals {
        KEPT_SETTINGS_AND_HEALTHY_INDEXES
    } else {
        KEPT_INDEXES_AND_SETTINGS
    }
}

/// What a completed setup did, for the installer result. It reads the settled
/// operation, the published pair and the receipt, not the review.
pub(super) fn completed_text(
    operation: &SetupOperation,
    prior: Option<&InstallationImage>,
    record: &InstallRecord,
    receipt: &SetupReceipt,
) -> String {
    let version = &record.version;
    if let Some(text) = settings_reset::completed_text(version, receipt, "\r\n") {
        return text;
    }
    if let Some(prior) = prior {
        let old = &prior.record;
        if !in_place::current_state(old) {
            return format!(
                "AIRK {version} replaced AIRK {} and uses new, empty storage. The files of AIRK {} \
                 stay in these folders:\r\n{}{ADD_AGAIN}",
                old.version,
                old.version,
                folders(old.locations.retained_paths())
            );
        }
        let (has_rebuilds, rebuilds) = repair_rebuild_completed_text(receipt, "\r\n");
        let kept_sentence = kept_status_sentence(has_rebuilds);
        let mut text = if operation.kind == OperationKind::Upgrade {
            format!(
                "AIRK {version} replaced AIRK {}. {kept_sentence}\r\n",
                old.version
            )
        } else {
            format!("AIRK {version} was repaired. {kept_sentence}\r\n")
        };
        text.push_str(&rebuilds);
        return text;
    }
    let left = |reason: &str| -> Vec<&str> {
        receipt
            .leftovers
            .iter()
            .filter(|item| item.reason == reason)
            .map(|item| item.item.as_str())
            .collect()
    };
    let reused = reuses_storage(operation, record.install_id);
    let mut text = if reused {
        let (has_rebuilds, mut indexed) = repair_rebuild_completed_text(receipt, "\r\n");
        let all_kept = !has_rebuilds;
        if all_kept {
            indexed.push_str("Nothing is indexed again.\r\n");
        }
        if all_kept {
            format!(
                "AIRK {version} is installed and uses the kept indexes and saved service settings in these \
                 folders:\r\n{}{indexed}",
                folders(operation.locations.retained_paths())
            )
        } else {
            format!(
                "AIRK {version} is installed and uses the saved service settings and any healthy indexes \
                 in these folders:\r\n{}{indexed}",
                folders(operation.locations.retained_paths())
            )
        }
    } else {
        format!("AIRK {version} is installed with new, empty storage.\r\n")
    };
    let mut roster = Roster::default();
    if let Some(folders) = roster.list(left(LEFT_OTHER_VERSION)) {
        text.push_str(&format!(
            "An earlier uninstall kept data in a format this version does not use. Its files were \
             not changed:\r\n{folders}"
        ));
    }
    if let Some(folders) = roster.list(left(LEFT_SEPARATE)) {
        text.push_str(&format!(
            "An earlier uninstall kept indexes and settings in other folders. They were not \
             changed:\r\n{folders}"
        ));
    }
    text.push_str(&roster.rest());
    if !reused && roster.named > 0 {
        text.push_str(ADD_AGAIN);
    }
    text
}

/// Use the current wording when a receipt from an earlier Setup is reopened.
pub(super) fn display_index_reason(reason: &str) -> &str {
    match reason {
        "index uses an older format; AIRK indexes it again" => INDEX_AGAIN,
        "index was unreadable; AIRK will rebuild it" => INDEX_UNREADABLE_AGAIN,
        "index storage was missing; AIRK will rebuild it" => INDEX_MISSING_AGAIN,
        _ if reason.starts_with(INDEX_REFUSED) => reason
            .strip_suffix(". Rebuild this index in AIRK Management")
            .unwrap_or(reason),
        _ => reason,
    }
}

/// A note about a kept/rebuilt index whose rebuild queue outcome is recorded.
pub(super) fn is_index_note(reason: &str) -> bool {
    [
        INDEX_OLD,
        INDEX_AGAIN,
        INDEX_UNREADABLE_AGAIN,
        INDEX_MISSING_AGAIN,
    ]
    .contains(&display_index_reason(reason))
        || reason.starts_with(INDEX_REFUSED)
}

fn is_provisional_index_notice(reason: &str) -> bool {
    reason.starts_with("index storage is unavailable at ")
        || (reason.starts_with("index at ") && reason.ends_with(" is unreadable"))
}

fn missing_index_sentence<'a>(indexes: impl IntoIterator<Item = &'a str>, newline: &str) -> String {
    let indexes: Vec<_> = indexes.into_iter().collect();
    let listed = match indexes.as_slice() {
        [] => return String::new(),
        [name] => {
            return format!(
                "AIRK cannot rebuild the index of \"{name}\" because its stored index folder is missing. After Setup, open AIRK Management, remove the folder, then add it again with a new name.{newline}"
            );
        }
        _ if indexes.len() > MAX_NAMED => names(indexes),
        [first @ .., last] => format!("{} and \"{last}\"", names(first.iter().copied())),
    };
    format!(
        "AIRK cannot rebuild the indexes of {listed} because their stored index folders are missing. After Setup, open AIRK Management, remove these folders, then add them again with new names.{newline}"
    )
}

pub(super) fn missing_index_advice(leftovers: &[Leftover], newline: &str) -> String {
    missing_index_sentence(
        leftovers
            .iter()
            .filter(|item| item.reason == INDEX_STORAGE_CANNOT_REBUILD)
            .map(|item| item.item.as_str()),
        newline,
    )
}

fn queued_indexes(leftovers: &[Leftover]) -> impl Iterator<Item = &str> {
    leftovers.iter().filter_map(|item| {
        matches!(
            display_index_reason(&item.reason),
            INDEX_AGAIN | INDEX_UNREADABLE_AGAIN | INDEX_MISSING_AGAIN
        )
        .then_some(item.item.as_str())
    })
}

/// The finish window reads these leading lines from the bounded setup summary.
pub(super) fn missing_index_finish_notice(leftovers: &[Leftover], newline: &str) -> String {
    let mut text = missing_index_advice(leftovers, newline);
    if !text.is_empty() {
        let queued = names(queued_indexes(leftovers));
        if !queued.is_empty() {
            text.push_str(&format!("{REBUILD_QUEUED} Indexes: {queued}.{newline}"));
        }
        text.push_str(&never_indexed_notice(leftovers, newline));
    }
    text
}

pub(super) fn repair_rebuild_completed_text(
    receipt: &SetupReceipt,
    newline: &str,
) -> (bool, String) {
    let queued: Vec<&str> = queued_indexes(&receipt.leftovers).collect();
    let refused = refused_indexes(receipt);
    let mut text = String::new();
    if !queued.is_empty() {
        text.push_str(&format!(
            "{REBUILD_QUEUED}{newline}Indexes: {}.{newline}",
            names(queued)
        ));
    }
    if !refused.is_empty() {
        text.push_str(&format!(
            "AIRK could not queue a rebuild for these indexes: {}. Try Rebuild index in AIRK Management.{newline}",
            names(refused)
        ));
    }
    let has_rebuilds = !text.is_empty();
    if has_rebuilds {
        text.push_str(REBUILD_RECOVERY);
        text.push_str(newline);
    }
    let missing = missing_index_advice(&receipt.leftovers, newline);
    text.push_str(&missing);
    text.push_str(&never_indexed_notice(&receipt.leftovers, newline));
    (has_rebuilds || !missing.is_empty(), text)
}

pub(super) fn never_indexed_notice(leftovers: &[Leftover], newline: &str) -> String {
    never_indexed_text(
        leftovers
            .iter()
            .filter(|item| item.reason == NEVER_INDEXED)
            .map(|item| item.item.as_str())
            .collect(),
        newline,
    )
}

fn never_indexed_text(mut folders: Vec<&str>, newline: &str) -> String {
    folders.sort_unstable();
    match folders.as_slice() {
        [] => String::new(),
        [_] => format!(
            "AIRK has not indexed this folder yet: {}. Open it in AIRK Management to see why.{newline}",
            names(folders)
        ),
        _ => format!(
            "AIRK has not indexed these folders yet: {}. Open them in AIRK Management to see why.{newline}",
            names(folders)
        ),
    }
}

fn refused_indexes(receipt: &SetupReceipt) -> Vec<&str> {
    receipt
        .leftovers
        .iter()
        .filter(|item| item.reason.starts_with(INDEX_REFUSED))
        .map(|item| item.item.as_str())
        .collect()
}

/// What this setup does with the indexes of the kept data that it uses, for the
/// `keeps-indexes` recovery field.
pub(super) fn index_outcome(receipt: &SetupReceipt) -> &'static str {
    if settings_reset::was_reset(receipt) {
        return "false";
    }
    if !refused_indexes(receipt).is_empty()
        || receipt
            .leftovers
            .iter()
            .any(|item| item.reason == INDEX_STORAGE_CANNOT_REBUILD)
    {
        "reindex_refused"
    } else if receipt
        .leftovers
        .iter()
        .any(|item| is_index_note(&item.reason) || is_provisional_index_notice(&item.reason))
    {
        "reindex"
    } else {
        "true"
    }
}

/// Review text and whether Setup will request a rebuild for any listed index.
pub(super) fn repair_index_plan_text(
    found: &airk_store::service::registry::checkpoint::RetainedPublications,
) -> (bool, String) {
    let mut names_list: Vec<&str> = Vec::new();
    for entry in found.unavailable.iter().filter(|entry| entry.can_rebuild) {
        if !names_list.contains(&entry.name.as_str()) {
            names_list.push(&entry.name);
        }
    }
    for entry in &found.unreadable {
        if !names_list.contains(&entry.name.as_str()) {
            names_list.push(&entry.name);
        }
    }
    for entry in &found.old_format {
        if !names_list.contains(&entry.name.as_str()) {
            names_list.push(&entry.name);
        }
    }
    let has_rebuilds = !names_list.is_empty();
    let mut text = String::new();
    if has_rebuilds {
        text.push_str(&format!(
            "{REBUILD_REQUEST} Indexes: {}. Healthy indexes are kept untouched.\r\n",
            names(names_list)
        ));
    }
    text.push_str(&missing_index_sentence(
        found
            .unavailable
            .iter()
            .filter(|entry| !entry.can_rebuild)
            .map(|entry| entry.name.as_str()),
        "\r\n",
    ));
    text.push_str(&never_indexed_text(
        found.never_indexed.iter().map(String::as_str).collect(),
        "\r\n",
    ));
    (has_rebuilds, text)
}

/// Queue one explicit rebuild for every missing, unreadable, or older-format
/// retained index. Setup calls it after admission and before the first service
/// start. The request key follows from the operation and the index, so a
/// resumed setup queues nothing twice.
pub(super) fn index_again(setup: &mut Setup) -> Result<()> {
    use airk_core::service::{JobKind, ProjectBinding, RequestKey};
    use airk_store::service::{
        ServiceLease,
        registry::{ServiceRegistry, retained_namespace},
    };
    let retains_storage = setup
        .existing
        .as_ref()
        .is_some_and(|installed| in_place::current_state(&installed.record))
        || (setup.existing.is_none()
            && (reuses_storage(&setup.operation, setup.install_id())
                || setup.owner.as_ref().is_some_and(|owner| {
                    matches!(
                        owner.active.selected_roots.state.initial,
                        airk_core::install_record::setup_recovery::RootObservation::Present { .. }
                    )
                })));
    if !retains_storage {
        return Ok(());
    }
    let state = setup.state();
    let found = in_place::recoverable_publications(
        &state,
        Some(Path::new(&setup.operation.locations.data)),
        false,
    )?;
    let refusal =
        |why: &str| format!("{INDEX_REFUSED}: {why}. Try Rebuild index in AIRK Management.");
    let mut targets: Vec<(ProjectBinding, String, &'static str)> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for index in &found.old_format {
        if seen.insert(index.binding) {
            targets.push((index.binding, index.name.clone(), INDEX_AGAIN));
        }
    }
    for index in &found.unreadable {
        if seen.insert(index.binding) {
            targets.push((index.binding, index.name.clone(), INDEX_UNREADABLE_AGAIN));
        }
    }
    let is_in_place = setup.existing.is_some();
    let mut cannot_rebuild = std::collections::BTreeSet::new();
    for index in &found.unavailable {
        if !index.can_rebuild {
            cannot_rebuild.insert(index.name.as_str());
            continue;
        }
        // On a resumed Keep-data install, an older-format index whose storage
        // disappeared between Prepare and Complete reports reindex_refused.
        let vanished_kept_old = !is_in_place
            && setup
                .receipt
                .leftovers
                .iter()
                .any(|item| item.item == index.name && item.reason == INDEX_OLD);
        if !vanished_kept_old && seen.insert(index.binding) {
            targets.push((index.binding, index.name.clone(), INDEX_MISSING_AGAIN));
        }
    }
    // The indexes can have changed since the review. A kept old-format index
    // whose storage vanished mid-resume reports reindex_refused. An index that
    // is already current by now was not enqueued by this call, so remove its
    // provisional INDEX_OLD notice rather than claiming a rebuild.
    setup.receipt.leftovers.retain_mut(|item| {
        if item.reason == INDEX_STORAGE_CANNOT_REBUILD
            || (cannot_rebuild.contains(item.item.as_str())
                && (is_index_note(&item.reason) || is_provisional_index_notice(&item.reason)))
        {
            return false;
        }
        if item.reason == NEVER_INDEXED {
            return found.never_indexed.contains(&item.item);
        }
        if found.never_indexed.contains(&item.item)
            && (is_index_note(&item.reason) || is_provisional_index_notice(&item.reason))
        {
            return false;
        }
        if !is_index_note(&item.reason) || targets.iter().any(|(_, name, _)| *name == item.item) {
            return true;
        }
        let gone = found
            .unavailable
            .iter()
            .find(|index| index.name == item.item);
        if let Some(index) = gone {
            item.reason = refusal(&format!(
                "its storage is unavailable at {}",
                index.storage.display()
            ));
            true
        } else {
            item.reason != INDEX_OLD
        }
    });
    for name in &found.never_indexed {
        setup.leave_once(name.clone(), NEVER_INDEXED);
    }
    for name in cannot_rebuild {
        setup.leave_once(name.to_owned(), INDEX_STORAGE_CANNOT_REBUILD);
    }
    if targets.is_empty() {
        return Ok(());
    }
    let nonce = |purpose: &[u8]| {
        let digest = airk_core::identity::framed_digest(
            b"airk/setup-kept-reindex/1",
            &[setup.operation.operation_id.as_bytes(), purpose],
        );
        let mut id = [0; 16];
        id.copy_from_slice(&digest.as_bytes()[..16]);
        Incarnation::from_bytes(id)
    };
    let caller = nonce(b"setup");
    let lease = ServiceLease::acquire(&state)
        .context("kept_data_in_use: AIRK Service still owns the kept registry")?;
    let namespace = retained_namespace(&state)?;
    let refused = ServiceRegistry::with_existing_maintenance(&lease, namespace, |registry| {
        let (namespace, epoch) = registry.saved_request_epoch()?;
        Ok(targets
            .iter()
            .map(|(binding, _, _)| {
                let key = RequestKey {
                    namespace,
                    epoch,
                    nonce: nonce(binding.to_string().as_bytes()),
                };
                registry
                    .enqueue(*binding, caller, &key, JobKind::Rebuild)
                    .err()
            })
            .collect::<Vec<_>>())
    })?;
    drop(lease);
    effects::checkpoint_stopped_registry(&state)?;
    // Only this answer decides what the texts say about an index.
    // Remove both earlier index notes and provisional Prepare notices so a
    // refused queue never leaves an earlier claim behind.
    setup.receipt.leftovers.retain(|item| {
        !((is_index_note(&item.reason) || is_provisional_index_notice(&item.reason))
            && targets.iter().any(|(_, name, _)| *name == item.item))
    });
    for ((_, name, queued_reason), refused) in targets.into_iter().zip(refused) {
        let reason = refused.map_or_else(
            || queued_reason.to_owned(),
            |error| refusal(&format!("{error:#}")),
        );
        setup.leave_once(name, reason);
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn missing_index_advice_names_every_refusal_together() {
    let item = |name: &str| Leftover {
        item: name.into(),
        reason: INDEX_STORAGE_CANNOT_REBUILD.into(),
        restarts_old_service: false,
    };
    assert_eq!(
        missing_index_advice(&[item("Alpha"), item("Beta"), item("Gamma")], "\n"),
        "AIRK cannot rebuild the indexes of \"Alpha\", \"Beta\" and \"Gamma\" because their stored index folders are missing. After Setup, open AIRK Management, remove these folders, then add them again with new names.\n"
    );
    let more: Vec<_> = (1..=22)
        .map(|index| item(&format!("Folder {index:02}")))
        .collect();
    let advice = missing_index_advice(&more, "\n");
    assert_eq!(advice.matches("\"Folder ").count(), 20);
    assert!(advice.contains("\"Folder 20\" and 2 more"));
    assert!(!advice.contains("Folder 21"));
    assert!(!advice.contains("Folder 22"));
}

#[cfg(test)]
#[test]
fn earlier_kept_index_receipts_display_queue_acceptance() {
    for (old, label) in [
        (
            "index uses an older format; AIRK indexes it again",
            "index uses an older format",
        ),
        (
            "index was unreadable; AIRK will rebuild it",
            "index was unreadable",
        ),
        (
            "index storage was missing; AIRK will rebuild it",
            "index storage was missing",
        ),
    ] {
        assert!(is_index_note(old));
        assert_eq!(
            display_index_reason(old),
            format!("{label}; AIRK queued it for rebuilding")
        );
    }
}

#[cfg(test)]
#[test]
fn never_indexed_is_reported_without_a_rebuild_in_setup_review() {
    let found = airk_store::service::registry::checkpoint::RetainedPublications {
        never_indexed: vec!["Reviewed index".into()],
        ..Default::default()
    };
    let (has_rebuilds, text) = repair_index_plan_text(&found);
    assert!(!has_rebuilds);
    assert!(text.contains("AIRK has not indexed this folder yet:"));
    assert!(text.contains("Reviewed index"));
    assert!(!text.contains(REBUILD_REQUEST));
}

#[cfg(test)]
#[test]
fn kept_wording_constants_match_installer_finish_scripts() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .context("repo root missing")?;
    let unix_finish = std::fs::read_to_string(root.join("installers/unix-finish.sh.in"))?;
    for phrase in [
        KEPT_INDEXES_AND_SETTINGS,
        KEPT_SETTINGS_AND_HEALTHY_INDEXES,
        KEPT_SETTINGS_CHECK_MANAGEMENT,
        REBUILD_QUEUED,
        KEPT_REBUILD_REFUSED_GENERIC,
        REBUILD_RECOVERY,
    ] {
        assert!(
            unix_finish.contains(phrase),
            "installers/unix-finish.sh.in drifted from kept.rs wording: missing {phrase:?}"
        );
    }
    let windows_iss = std::fs::read_to_string(root.join("installers/windows/airk-service.iss"))?;
    for phrase in [
        KEPT_INDEXES_AND_SETTINGS,
        KEPT_SETTINGS_AND_HEALTHY_INDEXES,
        REBUILD_QUEUED,
        KEPT_REBUILD_REFUSED_GENERIC,
        REBUILD_RECOVERY,
    ] {
        assert!(
            windows_iss.contains(phrase),
            "Windows FinishText is missing {phrase:?}"
        );
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod rebuild_tests;

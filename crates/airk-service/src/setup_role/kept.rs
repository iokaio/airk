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
const INDEX_AGAIN: &str = "index uses an older format; AIRK indexes it again";
const INDEX_REFUSED: &str = "AIRK could not queue the new index";

const START_SEPARATE: &str = "To start empty and leave the kept files untouched, choose other data folders: go back in Setup, or pass /DATA and /CACHE";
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
    let mut newest: BTreeMap<Storage, (ActiveSetup, bool)> = BTreeMap::new();
    for setup in install_reader::settled_setups(&pointer, active.as_ref())? {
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
        match transaction::Owner::kept_removal(&pointer, &candidate, now_unix_ms) {
            Ok(Some(kept)) => {
                found.others.pop();
                found.reused = Some(Reused {
                    locations: candidate.locations,
                    bases,
                    reindex: !kept.old_indexes.is_empty(),
                });
            }
            Ok(None) => leave(Why::Gone),
            Err(error) if is_other_version(&error) => leave(Why::OtherVersion),
            Err(error) => {
                let message = format!("{error:#}");
                let coded = message.split_once(':').is_some_and(|(code, _)| {
                    code.contains('_')
                        && code
                            .bytes()
                            .all(|byte| byte == b'_' || byte.is_ascii_lowercase())
                });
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
        && operation.requested_by == "inno"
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
    /// The indexes in an older format, when this setup uses kept data.
    pub reused: Option<&'a [String]>,
    pub left: &'a [Left],
}

impl Review<'_> {
    pub(super) fn text(self, locations: &Locations) -> String {
        review_text(self.reused.map(|old| (locations, old)), self.left)
    }
}

/// The text before approval. `reused` holds the kept folders and the
/// indexes in an older format.
pub(super) fn review_text(reused: Option<(&Locations, &[String])>, left: &[Left]) -> String {
    let mut text = String::new();
    if let Some((locations, old)) = reused {
        text.push_str(
            "Setup will use the kept indexes and settings in these folders. \
             Your folders, groups, settings and agent availability stay as they were:\r\n",
        );
        text.push_str(&folders(locations.retained_paths()));
        if old.is_empty() {
            text.push_str("Nothing is indexed again.\r\n");
        } else {
            text.push_str(&format!(
                "These indexes have an older format and will be indexed again: {}. \
                 That replaces their old index files. AIRK cannot search them until it is \
                 finished.\r\n",
                names(old.iter().map(String::as_str))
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

/// What a completed setup did, for the installer result. It reads the settled
/// operation, the published pair and the receipt, not the review.
pub(super) fn completed_text(
    operation: &SetupOperation,
    prior: Option<&InstallationImage>,
    record: &InstallRecord,
    receipt: &SetupReceipt,
) -> String {
    let version = &record.version;
    if let Some(prior) = prior {
        let old = &prior.record;
        return if !in_place::current_state(old) {
            format!(
                "AIRK {version} replaced AIRK {} and uses new, empty storage. The files of AIRK {} \
                 stay in these folders:\r\n{}{ADD_AGAIN}",
                old.version,
                old.version,
                folders(old.locations.retained_paths())
            )
        } else if operation.kind == OperationKind::Upgrade {
            format!(
                "AIRK {version} replaced AIRK {}. Your indexes and settings were kept.\r\n",
                old.version
            )
        } else {
            format!("AIRK {version} was repaired. Your indexes and settings were kept.\r\n")
        };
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
        let (again, refused) = (left(INDEX_AGAIN), refused_indexes(receipt));
        let mut indexed = String::new();
        if !again.is_empty() {
            indexed.push_str(&format!(
                "These indexes had an older format and are being indexed again: {}.\r\n",
                names(again)
            ));
        }
        if !refused.is_empty() {
            indexed.push_str(&format!(
                "These indexes have an older format, and AIRK could not queue a new index for \
                 them: {}. Rebuild them in AIRK Management. AIRK cannot search them until \
                 then.\r\n",
                names(refused)
            ));
        }
        if indexed.is_empty() {
            indexed.push_str("Nothing is indexed again.\r\n");
        }
        format!(
            "AIRK {version} is installed and uses the kept indexes and settings in these \
             folders:\r\n{}{indexed}",
            folders(operation.locations.retained_paths())
        )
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

/// A note about a kept index in an older format.
pub(super) fn is_index_note(reason: &str) -> bool {
    [INDEX_OLD, INDEX_AGAIN].contains(&reason) || reason.starts_with(INDEX_REFUSED)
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
    if !refused_indexes(receipt).is_empty() {
        "reindex_refused"
    } else if receipt
        .leftovers
        .iter()
        .any(|item| is_index_note(&item.reason))
    {
        "reindex"
    } else {
        "true"
    }
}

/// Queue one explicit rebuild for every kept index in an older format. Setup
/// calls it after admission and before the first service start. The request key
/// follows from the operation and the index, so a resumed setup queues nothing
/// twice.
pub(super) fn index_again(setup: &mut Setup) -> Result<()> {
    use airk_core::service::{JobKind, RequestKey};
    use airk_store::service::{
        ServiceLease,
        registry::{ServiceRegistry, retained_namespace},
    };
    if setup.existing.is_some() || !reuses_storage(&setup.operation, setup.install_id()) {
        return Ok(());
    }
    let state = setup.state();
    let found = in_place::kept_publications(&state)?;
    let old = found.old_format;
    let refusal =
        |why: &str| format!("{INDEX_REFUSED}: {why}. Rebuild this index in AIRK Management");
    // The indexes can have changed since the review. An index that is current
    // by now had its rebuild; one without its storage cannot get one.
    for item in &mut setup.receipt.leftovers {
        if !is_index_note(&item.reason) || old.iter().any(|index| index.name == item.item) {
            continue;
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
        } else if item.reason == INDEX_OLD {
            INDEX_AGAIN.clone_into(&mut item.reason);
        }
    }
    if old.is_empty() {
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
        Ok(old
            .iter()
            .map(|index| {
                let key = RequestKey {
                    namespace,
                    epoch,
                    nonce: nonce(index.binding.to_string().as_bytes()),
                };
                registry
                    .enqueue(index.binding, caller, &key, JobKind::Rebuild)
                    .err()
            })
            .collect::<Vec<_>>())
    })?;
    drop(lease);
    effects::checkpoint_stopped_registry(&state)?;
    // Only this answer decides what the texts say about an index.
    setup.receipt.leftovers.retain(|item| {
        !(is_index_note(&item.reason) && old.iter().any(|index| index.name == item.item))
    });
    for (index, refused) in old.into_iter().zip(refused) {
        let reason = refused.map_or_else(
            || INDEX_AGAIN.to_owned(),
            |error| refusal(&format!("{error:#}")),
        );
        setup.leave_once(index.name, reason);
    }
    Ok(())
}

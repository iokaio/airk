// SPDX-License-Identifier: Apache-2.0
//! What became of excluded folders (Decision 210). Their note shares its room and
//! its 128 entries with the missing paths. The folders that pause the updates come
//! before those, and all others after them.
use super::*;
use airk_core::missing_exclusions::{RenamedExclusions, RenamedFolder};
use airk_store::service::registry::catalog::remembered::Became;

const FIELD_BYTES: usize = ",\"renamed\":".len();
/// The names of all three lists count, whether they are used or not.
const NAMES: usize = ",\"folders\":[],\"untracked\":[],\"unplaced\":[]".len();

/// The paths that a note about renamed folders covers. They are no missing ones.
pub(super) fn accounted(found: &[(Location, Became)]) -> std::collections::BTreeSet<Location> {
    found
        .iter()
        .filter(|(_, became)| {
            matches!(
                became,
                Became::Renamed(_) | Became::MovedAlong | Became::Unplaced
            )
        })
        .map(|(at, _)| at.clone())
        .collect()
}

/// What the missing paths must leave of the entries and of the frame.
pub(super) struct Paused {
    pub(super) entries: usize,
    pub(super) bytes: usize,
}

/// Nothing else says why the updates are paused. So the folders that pause them
/// and all numbers are sure of their place, as is the number of the missing paths.
pub(super) fn paused(found: &[(Location, Became)], room: usize) -> Paused {
    let none = Paused {
        entries: 0,
        bytes: 0,
    };
    let number = MissingExclusions {
        total: usize::MAX,
        truncated: false,
        paths: Vec::new(),
    };
    let room = room.saturating_sub(serde_json::to_vec(&number).map_or(room, |bytes| bytes.len()));
    let Some(report) = report(found.to_vec(), false, MAX_MISSING_EXCLUSION_PATHS, room) else {
        return none;
    };
    let entries = report.unplaced.len();
    let report = RenamedExclusions {
        folders: Vec::new(),
        untracked: Vec::new(),
        ..report
    };
    serde_json::to_vec(&report).map_or(none, |bytes| Paused {
        entries,
        bytes: bytes.len() + NAMES + FIELD_BYTES,
    })
}

/// `room` is what is left of the frame. The numbers come first. Of the lists,
/// the one that says why updates are paused is cut last.
pub(super) fn report(
    mut found: Vec<(Location, Became)>,
    complete: bool,
    entries: usize,
    room: usize,
) -> Option<RenamedExclusions> {
    found.sort_by(|(one, _), (two, _)| one.cmp(two));
    let mut report = RenamedExclusions {
        // The longer spelling, so that room is left for it.
        truncated: false,
        ..RenamedExclusions::default()
    };
    let mut unplaced = Vec::new();
    let mut untracked = Vec::new();
    let mut folders = Vec::new();
    for (at, became) in found {
        match became {
            Became::Unplaced => unplaced.push(at),
            Became::Untracked => untracked.push(at),
            Became::Renamed(to) => folders.push(RenamedFolder { from: at, to }),
            Became::MovedAlong => (),
        }
    }
    let total = unplaced.len() + untracked.len() + folders.len();
    if total == 0 {
        return None;
    }
    report.renamed_total = folders.len();
    report.untracked_total = untracked.len();
    report.unplaced_total = unplaced.len();
    let base = serde_json::to_vec(&report).ok()?.len() + NAMES + FIELD_BYTES;
    let mut left = (entries, room.checked_sub(base)?);
    fill(&mut report.unplaced, unplaced, &mut left);
    fill(&mut report.untracked, untracked, &mut left);
    fill(&mut report.folders, folders, &mut left);
    let shown = report.unplaced.len() + report.untracked.len() + report.folders.len();
    report.truncated = !complete || shown < total;
    Some(report)
}

fn fill<T: serde::Serialize>(list: &mut Vec<T>, from: Vec<T>, left: &mut (usize, usize)) {
    for entry in from {
        let Ok(bytes) = serde_json::to_vec(&entry) else {
            return;
        };
        let (Some(entries), Some(room)) =
            (left.0.checked_sub(1), left.1.checked_sub(bytes.len() + 1))
        else {
            return;
        };
        *left = (entries, room);
        list.push(entry);
    }
}

#[cfg(test)]
mod tests;

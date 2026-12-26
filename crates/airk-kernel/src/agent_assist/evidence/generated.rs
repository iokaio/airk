// SPDX-License-Identifier: Apache-2.0
//! What a reader learns of the generated files that the last complete scan left
//! out (Decision 201). It judges whole folders, so this speaks for a folder that
//! the reader may read completely, and for a request inside of one.
use super::own_spelling;
use airk_core::{
    evidence_read::EvidenceMember, evidence_report::CoverageGap, generated_files::JudgedFiles,
    index_catalog::SourceRootId, location_selection::Location, read_scope::ReadAudience,
    scoped_reads::MemberSelection,
};
use airk_ingest::permanent_policy::beneath;
use anyhow::Result;
use std::collections::BTreeMap;

/// Which generated files an index leaves out, as far as a reader is told.
pub(super) struct LeftOut<'a> {
    /// The rule is on. The last complete scan can have run before that.
    pub on: bool,
    /// The list comes from a scan with other exclusions, so it proves no count.
    pub older: bool,
    /// What the last complete scan stored for each source folder.
    pub judged: &'a dyn Fn() -> Result<BTreeMap<SourceRootId, JudgedFiles>>,
}

/// The gap for the files that are missing in the selection. A suggestion gives
/// none, because its files are in the index.
///
/// The list is cut, and the rule judges whole folders, so what the list says of
/// a readable part also depends on the files that an agent may not read. An
/// agent therefore learns of the list only if its `base`, which is what it may
/// read at all, holds every selected source folder completely, and if the
/// source policy withholds nothing (`restricts`). For any other agent the list
/// is not opened: the gap is there whenever the rule is on, and it says only
/// that some files may be missing.
pub(super) fn gap(
    member: &EvidenceMember,
    base: &MemberSelection,
    restricts: bool,
    left_out: &LeftOut<'_>,
    admits: impl Fn(&str) -> bool,
) -> Result<Option<CoverageGap>> {
    let selection = &member.selection;
    let gap = |files| {
        Some(CoverageGap::GeneratedFiles {
            index_id: member.index_id,
            files,
        })
    };
    let limited = || {
        let mut roots = selection
            .arms
            .iter()
            .map(|arm| arm.include.at.source_root_id);
        restricts || !roots.all(|root| holds_all_of(base, root))
    };
    if member.audience == ReadAudience::Agent && limited() {
        let selects = !selection.arms.is_empty();
        return Ok(gap(None).filter(|_| left_out.on && selects));
    }
    let mut proved = Some(0u64);
    let mut missing = false;
    for (root, judged) in &(left_out.judged)()? {
        let arms = || {
            let own = |at: &Location| at.source_root_id == *root;
            selection
                .arms
                .iter()
                .filter(move |arm| own(&arm.include.at))
        };
        if judged.left_out_by.is_none() || arms().next().is_none() {
            continue;
        }
        let removed = || {
            let removed = selection.exclude.iter().chain(&selection.withheld);
            removed.filter(|at| at.source_root_id == *root)
        };
        let whole = removed().next().is_none()
            && arms().any(|arm| arm.include.at.path.is_empty() && arm.include.repository.is_none());
        if whole {
            missing = true;
            proved = proved.map(|sum| sum.saturating_add(judged.files));
            continue;
        }
        for folder in &judged.folders {
            let spelled = own_spelling(
                &member.roots,
                &Location {
                    index_id: member.index_id,
                    source_root_id: *root,
                    path: folder.path.clone(),
                },
            );
            // An arm of one repository leaves out the repositories inside it.
            let complete = arms().any(|arm| {
                arm.include.repository.is_none() && beneath(&folder.path, &arm.include.at.path)
            }) && spelled.is_some_and(|spelled| admits(&spelled))
                && !removed().any(|at| beneath(&at.path, &folder.path));
            if complete {
                missing = true;
                proved = proved.map(|sum| sum.saturating_add(folder.files));
            } else if reaches_into(member, *root, &folder.path) {
                missing = true;
                proved = None;
            }
        }
        if judged.is_truncated() {
            missing = true;
            proved = None;
        }
    }
    Ok(if missing {
        gap(proved.filter(|files| !left_out.older && *files > 0))
    } else {
        None
    })
}

/// Whether `base` holds the source folder `root` completely.
fn holds_all_of(base: &MemberSelection, root: SourceRootId) -> bool {
    let mut removed = base.exclude.iter().chain(&base.withheld);
    !removed.any(|at| at.source_root_id == root)
        && base.arms.iter().any(|arm| {
            let at = &arm.include.at;
            at.source_root_id == root && at.path.is_empty() && arm.include.repository.is_none()
        })
}

/// Whether the selection has a part of `folder`, but not all of it.
fn reaches_into(member: &EvidenceMember, root: SourceRootId, folder: &str) -> bool {
    let selection = &member.selection;
    let own = |at: &&Location| at.source_root_id == root;
    let gone = |path: &str| {
        let removed = selection.exclude.iter().chain(&selection.withheld);
        removed.filter(own).any(|at| beneath(path, &at.path))
    };
    selection
        .arms
        .iter()
        .map(|arm| &arm.include.at)
        .filter(own)
        .any(|at| {
            (beneath(&at.path, folder) && !gone(&at.path))
                || (beneath(folder, &at.path) && !gone(folder))
        })
}

#[cfg(test)]
mod tests;

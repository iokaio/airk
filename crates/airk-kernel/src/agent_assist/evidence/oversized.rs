// SPDX-License-Identifier: Apache-2.0
//! What a reader learns of the folders that AIRK left out of an index because
//! it was over a size limit (Decision 194). The policy that the read holds
//! lists them.
//!
//! Every fact here depends only on folders that the reader may read. An agent
//! from which something is withheld learns no name and no number. One that only
//! narrows its own request learns what lies in or around that request.
use super::own_spelling;
use airk_core::{
    evidence_read::{EvidenceMember, EvidenceRefused},
    evidence_report::{CoverageGap, MAX_LEFT_OUT_PATHS},
    index_catalog::SourceRootId,
    location_selection::Location,
    read_scope::ReadAudience,
    source_policy::{DenyRule, largest_first},
};
use airk_ingest::permanent_policy::beneath;
use airk_store::current::CurrentRead;
use anyhow::Result;

/// Whether this reader may learn which folders were left out.
fn names_them(member: &EvidenceMember) -> bool {
    member.audience != ReadAudience::Agent || member.selection.withheld.is_empty()
}

/// Whether the selection of an agent reaches `path`. A place outside of it looks
/// like one that is not there. A folder that the request itself excludes does
/// not hide its own name.
fn reaches(member: &EvidenceMember, root: SourceRootId, path: &str) -> bool {
    let holds = |at: &Location| at.source_root_id == root && beneath(path, &at.path);
    let selection = &member.selection;
    member.audience != ReadAudience::Agent
        || (selection
            .arms
            .iter()
            .any(|arm| arm.include.repository.is_none() && holds(&arm.include.at))
            && !selection
                .exclude
                .iter()
                .any(|at| holds(at) && !member.excluded.contains(at)))
}

/// The gap for the folders inside or around the selection. `admits` says
/// whether the selection reaches a path in the index's own spelling.
pub(super) fn gap(
    member: &EvidenceMember,
    rules: &[&DenyRule],
    admits: impl Fn(&str) -> bool,
) -> Option<CoverageGap> {
    let touched = largest_first(
        rules
            .iter()
            .copied()
            .filter(|rule| touches(member, rule, &admits)),
    );
    if touched.is_empty() {
        return None;
    }
    if !names_them(member) {
        return Some(CoverageGap::LeftOutForSize {
            index_id: member.index_id,
            folders: None,
            paths: Vec::new(),
        });
    }
    Some(CoverageGap::LeftOutForSize {
        index_id: member.index_id,
        folders: Some(touched.len() as u64),
        paths: touched
            .iter()
            .filter_map(|rule| own_spelling(&member.roots, &place(member, rule)))
            .take(MAX_LEFT_OUT_PATHS)
            .collect(),
    })
}

fn place(member: &EvidenceMember, rule: &DenyRule) -> Location {
    Location {
        index_id: member.index_id,
        source_root_id: rule.source_root_id,
        path: rule.path.clone(),
    }
}

fn touches(member: &EvidenceMember, rule: &DenyRule, admits: impl Fn(&str) -> bool) -> bool {
    let selection = &member.selection;
    let excluded = |path: &str| {
        selection
            .exclude
            .iter()
            .chain(&selection.withheld)
            .any(|at| at.source_root_id == rule.source_root_id && beneath(path, &at.path))
    };
    let around = selection.arms.iter().any(|arm| {
        let at = &arm.include.at;
        at.source_root_id == rule.source_root_id
            && beneath(&at.path, &rule.path)
            && !excluded(&at.path)
    });
    around
        || selection
            .arms
            .iter()
            .any(|arm| arm.include.at.source_root_id == rule.source_root_id)
            && own_spelling(&member.roots, &place(member, rule))
                .is_some_and(|spelled| admits(&spelled))
}

/// The refusal of a place that this read cannot reach: that AIRK left its
/// folder out for the size, if this reader may know it, or that nothing is
/// published there.
pub(super) fn refusal(
    read: &CurrentRead,
    member: &EvidenceMember,
    root: SourceRootId,
    path: &str,
) -> Result<EvidenceRefused> {
    let left_out = names_them(member)
        && reaches(member, root, path)
        && read
            .left_out_for_size()?
            .iter()
            .any(|rule| rule.source_root_id == root && beneath(path, &rule.path));
    Ok(if left_out {
        EvidenceRefused::LeftOutForSize
    } else {
        EvidenceRefused::LocationNotFound
    })
}

#[cfg(test)]
mod tests;

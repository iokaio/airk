// SPDX-License-Identifier: Apache-2.0
//! A map in words, for the text and the Markdown of `airk map`.
//!
//! Every row states its role, the evidence behind it, the original place and
//! whether the source still matches. A guess is called a guess, and a test is
//! never said to have run. Suggested checks are named and not carried out.
//!
//! Names, paths and conditions come from the sources. Each name and path is
//! printed by the shared literal rule, and a condition as it is written, so
//! none of them can add a line or hide a character.
use super::{
    overview::{basis_name, relation_name},
    view::{place, spelled, state_of},
};
use crate::contract::literal::{Style, hidden, literal, quoted};
use airk_core::{
    change_map::{
        ChangeMapReply, ChangeRole, MissingEvidence, MissingKind, Relationship, ResolvingCheck,
        Support,
    },
    evidence_report::{EvidenceCitation, ReadStatus},
    location_selection::Location,
    project_profile::{ClaimGap, RelationTarget, Subject},
};
use std::collections::BTreeSet;

/// The role and the basis, as the row's label shows them.
pub(super) fn label(row: &Relationship) -> String {
    format!("{}, {}", role(row.role), basis_name(row.basis))
}

/// The first place that a row cites, which is where it starts.
pub(super) fn near(
    status: &ReadStatus,
    row: &Relationship,
    style: Style,
) -> (String, Option<String>) {
    match row.citations.first() {
        Some(citation) => cited(status, citation, style),
        None => named(status, &row.subject, style),
    }
}

/// What the row says, one line each: its evidence, its condition, its other
/// end, the definitions it could mean and what it lacks.
pub(super) fn lines(
    status: &ReadStatus,
    output: &ChangeMapReply,
    row: &Relationship,
) -> Vec<String> {
    let far = match &row.target {
        RelationTarget::Resolved { subject } => literal(&subject.name),
        RelationTarget::Unresolved { written, .. } => literal(written),
        RelationTarget::OutsideSelection {} => "a definition outside the selection".to_owned(),
    };
    let mut lines = vec![format!(
        "{}: {} {} {far}",
        evidence(row.support),
        literal(&row.subject.name),
        relation_name(row.relation),
    )];
    if let Some(condition) = &row.condition {
        // A written condition often holds quotes, which are not worth an escape.
        lines.push(if condition.contains(hidden) {
            format!("When {}", quoted(condition))
        } else {
            format!("When {condition}")
        });
    }
    for guard in row.citations.iter().skip(1) {
        lines.push(format!("Guard {}", spot(cited(status, guard, Style::Text))));
    }
    for (index, citation) in row.target_citations.iter().enumerate() {
        let mut line = format!(
            "{} {}",
            if index == 0 { "To" } else { "Guard" },
            spot(cited(status, citation, Style::Text))
        );
        if let Some(state) = state_of(&output.verification, &citation.at) {
            line.push_str(&format!("  {state}"));
        }
        lines.push(line);
    }
    if let RelationTarget::Unresolved { candidates, .. } = &row.target {
        for candidate in candidates {
            lines.push(format!(
                "Could be {} at {}",
                literal(&candidate.name),
                spot(named(status, candidate, Style::Text))
            ));
        }
    }
    let several = match &row.target {
        RelationTarget::Unresolved { candidates, .. } => one_name_twice(candidates),
        _ => false,
    };
    lines.extend(
        row.missing
            .iter()
            .map(|entry| missing(status, entry, several)),
    );
    lines
}

/// The definitions the map started from.
pub(super) fn targets(status: &ReadStatus, output: &ChangeMapReply) -> Vec<String> {
    (output.targets.iter())
        .map(|target| {
            let at = spot(named(status, target, Style::Text));
            format!("{} at {at}", literal(&target.name))
        })
        .collect()
}

/// What the map as a whole lacks and what its filters left out.
pub(super) fn notes(status: &ReadStatus, output: &ChangeMapReply) -> Vec<String> {
    let several = one_name_twice(&output.targets);
    let mut notes: Vec<String> = (output.missing.iter())
        .map(|entry| missing(status, entry, several))
        .collect();
    if output.filtered.hidden > 0 {
        let roles: Vec<_> = output.filtered.roles.iter().copied().map(role).collect();
        notes.push(format!(
            "The filters hid {} of these: {}.",
            output.filtered.hidden,
            roles.join(", ")
        ));
    }
    if output.relationships.is_empty() {
        notes.push("An empty map does not show that a change is safe.".into());
    }
    notes
}

fn cited(
    status: &ReadStatus,
    citation: &EvidenceCitation,
    style: Style,
) -> (String, Option<String>) {
    (
        path(status, &citation.at, style),
        Some(place(&citation.location, citation.cells.as_deref(), style)),
    )
}

fn named(status: &ReadStatus, subject: &Subject, style: Style) -> (String, Option<String>) {
    (
        path(status, &subject.at, style),
        (subject.location.as_ref()).map(|location| place(location, None, style)),
    )
}

/// A file as the caller can name it again.
pub(super) fn path(status: &ReadStatus, at: &Location, style: Style) -> String {
    let path = spelled(status, at, &at.path);
    match style {
        Style::Text => literal(&path),
        Style::Markdown => style.name(&path),
    }
}

fn spot((path, place): (String, Option<String>)) -> String {
    match place {
        Some(place) => format!("{path}  {place}"),
        None => path,
    }
}

const fn role(role: ChangeRole) -> &'static str {
    match role {
        ChangeRole::EditSite => "edit site",
        ChangeRole::Requirement => "requirement",
        ChangeRole::Test => "test",
        ChangeRole::PossibleConsumer => "possible consumer",
        ChangeRole::Compatibility => "compatibility",
    }
}

const fn evidence(support: Support) -> &'static str {
    match support {
        Support::Definition => "Observed definition",
        Support::Assignment => "Observed assignment",
        Support::Call => "Observed call",
        Support::Read => "Observed read",
        Support::Import => "Observed import",
        Support::Reference => "Observed mention",
        Support::SourceCheck => "Source check, no test ran",
        Support::DocumentedDefinition => "Documented definition",
        Support::Candidate => "Inferred from the written name",
        Support::SharedField => "Inferred from a shared output field",
        Support::Missing => "Unknown",
    }
}

/// Whether two of the shown definitions have one name. Several targets of a
/// written change can each be the only one of their name.
fn one_name_twice(shown: &[Subject]) -> bool {
    let names: BTreeSet<&str> = shown.iter().map(|subject| subject.name.as_str()).collect();
    names.len() < shown.len()
}

/// One open point. `several` says that the reply itself shows more than one
/// definition of a name, which an open question alone does not prove.
fn missing(status: &ReadStatus, entry: &MissingEvidence, several: bool) -> String {
    if let (MissingKind::LineOutOfRange, Some(limit)) = (entry.evidence, &entry.line_limit) {
        let path = literal(&limit.path);
        return match limit.total_lines {
            0 => format!(
                "Open: The indexed copy of {path} has no lines. Choose another file or target, or refresh the index if the file changed."
            ),
            1 => format!(
                "Open: The indexed copy of {path} has only 1 line. Choose line 1, or refresh the index if the file changed."
            ),
            total => format!(
                "Open: The indexed copy of {path} has only {total} lines. Choose a line from 1 to {total}, or refresh the index if the file changed."
            ),
        };
    }
    if entry.evidence == MissingKind::RenamedImport {
        return match &entry.renamed_import {
            Some(site) => format!(
                "Open: A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. See {}, line {}.",
                path(status, &site.at, Style::Text),
                site.line
            ),
            None => "Open: A file imports this name, or may import it, under another name or with a require call. AIRK does not follow those uses. To settle it, read the cited source.".into(),
        };
    }
    let lacks = match entry.evidence {
        MissingKind::Definition => "no definition of the target was found",
        MissingKind::UniqueDefinition if several => "the name has more than one definition",
        MissingKind::UniqueDefinition => {
            "AIRK could not establish that there is only one definition or copy"
        }
        MissingKind::TargetEnd => "the other end could not be examined",
        MissingKind::Consumer => "no consumer beyond this output was found",
        MissingKind::EndToEndTest => "no test covers the producer and a consumer together",
        MissingKind::Test => "no test names the target",
        MissingKind::Assertion => "no assertion bound to the target was read",
        MissingKind::Requirement => "no document defines or names the target",
        MissingKind::Binding => "nothing binds the written name to one definition",
        MissingKind::Condition => "a condition could not be stated in full",
        MissingKind::TraceStep => "the trace stopped before the end of the path",
        MissingKind::Coverage => "not all evidence was read, so more can exist",
        MissingKind::LineOutOfRange => "the requested line is past the end of the file",
        MissingKind::RenamedImport => {
            "a file imports the target under another name or with a require call; AIRK does not follow those uses"
        }
    };
    let why = match entry.gap {
        ClaimGap::NoSupportingEvidence => "",
        ClaimGap::Conflicting => " (the evidence conflicts)",
        ClaimGap::Ambiguous => " (ambiguous)",
        ClaimGap::OutsideSelection => " (outside the selection)",
        ClaimGap::UnsupportedFormat => " (unsupported format)",
        ClaimGap::Budget => " (a limit was reached)",
    };
    let check = match entry.check {
        ResolvingCheck::QualifyTarget => "name the target by path, path:line or a qualified name",
        ResolvingCheck::WidenSelection => "read again with the missing location selected",
        ResolvingCheck::ConsumerCheck => "confirm each consumer of the changed output",
        ResolvingCheck::EndToEndTest => "feed the producer's output to the consumer in a test",
        ResolvingCheck::TestAssertion => "consider adding a test before you change this code",
        ResolvingCheck::RequirementReview => {
            "find the document that governs this code, or confirm there is none"
        }
        ResolvingCheck::ReadTest => "read the test to see what it checks",
        ResolvingCheck::ReadSource => "read the cited source",
        ResolvingCheck::NarrowRequest => "ask about fewer names, fewer places or one --focus",
        ResolvingCheck::FolderStatus => "see which folder gave no evidence",
        ResolvingCheck::ChooseValidLine => "choose a line within the file",
    };
    format!("Open: {lacks}{why}. To settle it, {check}.")
}

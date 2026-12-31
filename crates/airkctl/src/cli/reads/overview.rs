// SPDX-License-Identifier: Apache-2.0
//! `airk overview` as text and Markdown (read contract section 8, T09b).
//!
//! One page of the native `airk.profile/1` reply becomes terminal text or the
//! Markdown preview. [`super::view`] calls [`render`] for every overview, also
//! a briefing. JSON is not built here: it is `NativeData::project`, as for
//! each read.
//!
//! The rendering drops and invents nothing in the reply's output. Claims stand
//! below the section that each one names, in the reply's order and with their
//! position in it. Candidates, sections and source checks keep the reply's
//! order. Of the status, the dates, reason, job and failure behind each
//! folder's freshness are in the JSON only, as for a search. Identities
//! that would repeat on every line are listed once: each folder with its name,
//! index ID and revision, each source root, and each cited file with its
//! content hash. A location names its folder by a key that the folder list
//! resolves to exactly one index ID.
//!
//! Every value from the reply or the command line goes through one literal
//! path in both formats: it is printed bare only when that is unambiguous, and
//! otherwise as a quoted string whose escapes (`\\`, `\"`, `\u{…}`) make every
//! control, format and separator character visible. Markdown puts each such
//! value in a code span whose padding survives CommonMark's trimming.
//!
//! A printed follow-up (Next, Back, More) replays exactly the request it
//! names: the renderer parses its own argument list with the CLI parser and
//! prints a command only when the parsed request equals the intended one.
//! Otherwise it prints the complete request and says that no command can
//! replay it.
use super::super::printed::{Shell, command, option, unrepeatable, with_member};
use crate::contract::{
    literal::{Style, literal, printable, quoted},
    markdown::{freshness_text, generated_files, left_out_for_size},
    reads::{OverviewArgs, TypedOptions, location_selector},
};
use airk_core::{
    DocumentLocation,
    evidence_report::{
        CoverageGap, CoverageState, EvidenceCitation, ReadStatus, SelectedMember, UnavailableCause,
    },
    identity::{RevisionToken, Sha256Digest},
    index_catalog::{IndexId, SourceRootId},
    location::{ByteSpan, RegionLocation},
    location_selection::{Location, LocationMode, LocationSelector},
    project_profile::{
        Claim, ClaimBasis, ClaimGap, NextRead, PROFILE_PAGE, ProfileFocus, ProfileReply,
        ProfileRequest, Property, Relation, RelationTarget, Statement, Subject, SubjectKind,
    },
    result_page::ResultTotal,
    verification::SourceCheckState,
};
use serde_json::json;
use std::{collections::BTreeSet, ffi::OsString, fmt::Write, path::Path};

#[cfg(test)]
mod tests;

/// What the caller asked for, as a follow-up command must repeat it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Asked<'a> {
    pub args: &'a OverviewArgs,
    pub options: &'a TypedOptions,
    /// The explicit service of this command, when it named one.
    pub control: Option<&'a Path>,
}

/// One native overview page as the service delivered it.
#[derive(Clone, Copy, Debug)]
pub(super) struct OverviewPage<'a> {
    pub status: &'a ReadStatus,
    pub reply: &'a ProfileReply,
    /// The token of the next page, when there is one.
    pub continuation: Option<&'a str>,
}

/// Render one overview page for the command that asked for it. The output
/// ends with one line feed.
pub(super) fn render(
    asked: &Asked<'_>,
    page: &OverviewPage<'_>,
    style: Style,
    folder_names: &std::collections::BTreeMap<IndexId, String>,
) -> String {
    render_with_names(asked, page, style, Shell::host(), folder_names)
}

#[cfg(test)]
fn render_in(asked: &Asked<'_>, page: &OverviewPage<'_>, style: Style, shell: Shell) -> String {
    render_with_names(
        asked,
        page,
        style,
        shell,
        &std::collections::BTreeMap::new(),
    )
}

fn render_with_names(
    asked: &Asked<'_>,
    page: &OverviewPage<'_>,
    style: Style,
    shell: Shell,
    folder_names: &std::collections::BTreeMap<IndexId, String>,
) -> String {
    let mut view = View::new(asked, page, style, shell, folder_names);
    view.header();
    view.candidates();
    view.claims();
    view.sections();
    view.checks();
    view.files();
    view.reads();
    printable(&view.out).into_owned()
}

struct View<'a> {
    asked: &'a Asked<'a>,
    page: &'a OverviewPage<'a>,
    style: Style,
    shell: Shell,
    folder_names: &'a std::collections::BTreeMap<IndexId, String>,
    /// Every (folder, source root) the page names, in first-seen order.
    roots: Vec<(IndexId, SourceRootId)>,
    out: String,
}

impl<'a> View<'a> {
    fn new(
        asked: &'a Asked<'a>,
        page: &'a OverviewPage<'a>,
        style: Style,
        shell: Shell,
        folder_names: &'a std::collections::BTreeMap<IndexId, String>,
    ) -> Self {
        let mut roots = Vec::new();
        for at in page_locations(page) {
            let root = (at.index_id, at.source_root_id);
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        Self {
            asked,
            page,
            style,
            shell,
            folder_names,
            roots,
            out: String::new(),
        }
    }

    // --- Layout -----------------------------------------------------------

    fn title(&mut self, title: &str) {
        let _ = match self.style {
            Style::Text => writeln!(self.out, "{title}"),
            Style::Markdown => writeln!(self.out, "### {title}\n"),
        };
    }

    fn field(&mut self, label: &str, value: &str) {
        let _ = match self.style {
            Style::Text => writeln!(self.out, "{label:<12}{value}"),
            Style::Markdown => writeln!(self.out, "- {label}: {value}"),
        };
    }

    fn heading(&mut self, heading: &str) {
        self.blank();
        let _ = match self.style {
            Style::Text => writeln!(self.out, "{heading}"),
            Style::Markdown => writeln!(self.out, "#### {heading}\n"),
        };
    }

    /// The start of a numbered claim or candidate.
    fn entry(&mut self, kind: &str, number: usize, head: &str) {
        let _ = match self.style {
            Style::Text => writeln!(self.out, "  {number}. {head}"),
            Style::Markdown => {
                self.blank();
                writeln!(self.out, "**{kind} {number}.** {head}\n")
            }
        };
    }

    /// One line below an entry.
    fn detail(&mut self, line: &str) {
        let _ = match self.style {
            Style::Text => writeln!(self.out, "     {line}"),
            Style::Markdown => writeln!(self.out, "- {line}"),
        };
    }

    /// One row of a list under a heading.
    fn row(&mut self, label: &str, value: &str) {
        let _ = match self.style {
            Style::Text => writeln!(self.out, "  {label:<12}  {value}"),
            Style::Markdown => writeln!(self.out, "- {label}: {value}"),
        };
    }

    /// One empty line. Markdown never gets two in a row.
    fn blank(&mut self) {
        if self.style == Style::Text || !self.out.ends_with("\n\n") {
            self.out.push('\n');
        }
    }

    /// A value from the reply or the command line, on the literal path.
    fn value(&self, text: &str) -> String {
        self.code_text(&literal(text))
    }

    /// Written text that names something: always quoted in text output.
    fn quoted(&self, text: &str) -> String {
        match self.style {
            Style::Text => quoted(text),
            Style::Markdown => self.style.name(text),
        }
    }

    /// Text already on the literal path, in a code span for Markdown.
    fn code_text(&self, text: &str) -> String {
        self.style.exact(text)
    }

    // --- Folders and locations --------------------------------------------

    fn member(&self, index_id: IndexId) -> Option<&SelectedMember> {
        self.page
            .status
            .members
            .iter()
            .find(|member| member.index_id == index_id)
    }

    /// How a location names its folder: the folder's name when the folder
    /// list maps that name to this index ID alone and it cannot be misread
    /// inside a location or a list, otherwise the index ID itself.
    fn folder_key(&self, index_id: IndexId) -> String {
        let Some(member) = self.member(index_id) else {
            return index_id.to_string();
        };
        let name = &member.name;
        let unique = self
            .page
            .status
            .members
            .iter()
            .filter(|other| other.name == *name)
            .count()
            == 1;
        // `:` ends the key, `[` starts a source root, and `;` and `,`
        // separate list items.
        let plain = literal(name) == *name && !name.contains([':', '[', ']', ';', ',']);
        let looks_like_id = name.parse::<IndexId>().is_ok();
        if unique && plain && !looks_like_id {
            name.clone()
        } else {
            index_id.to_string()
        }
    }

    fn member_revision(&self, index_id: IndexId) -> Option<RevisionToken> {
        self.member(index_id).map(|member| member.revision)
    }

    /// `Folder:path`, with the source root when the folder has several here.
    fn location_text(&self, at: &Location) -> String {
        let mut text = self.folder_key(at.index_id);
        let roots = self
            .roots
            .iter()
            .filter(|(index_id, _)| *index_id == at.index_id)
            .count();
        if roots > 1 {
            let _ = write!(text, "[{}]", at.source_root_id);
        }
        text.push(':');
        if at.path.is_empty() {
            text.push('.');
        } else {
            text.push_str(&literal(&at.path));
        }
        text
    }

    fn location(&self, at: &Location) -> String {
        self.code_text(&self.location_text(at))
    }

    fn citation(&self, citation: &EvidenceCitation) -> String {
        let mut text = self.location_text(&citation.at);
        text.push_str(&locator(&citation.location, citation.cells.as_deref()));
        self.code_text(&text)
    }

    fn subject(&self, subject: &Subject) -> String {
        let mut at = self.location_text(&subject.at);
        if let Some(location) = &subject.location {
            at.push_str(&locator(location, None));
        }
        format!(
            "{} ({} at {})",
            self.value(&subject.name),
            subject_kind(subject.kind),
            self.code_text(&at)
        )
    }

    fn total(total: &ResultTotal) -> String {
        match total {
            ResultTotal::Exact { count } => format!("exactly {count}"),
            ResultTotal::AtLeast { count } => format!("at least {count}"),
            ResultTotal::Unknown {} => "an unknown total".into(),
        }
    }

    // --- Blocks -----------------------------------------------------------

    fn header(&mut self) {
        let args = self.asked.args;
        self.title(if args.brief {
            "AIRK briefing"
        } else {
            "AIRK overview"
        });
        let status = self.page.status;
        let reply = self.page.reply;
        let scope = self.value(&status.scope);
        self.field("Scope", &scope);
        let schema = self.value(&reply.schema);
        self.field("Schema", &schema);
        let folders: Vec<String> = status
            .members
            .iter()
            .map(|member| {
                // Quoted in text too, so a `;` or an ID-shaped run inside a
                // name can never form a record boundary.
                format!(
                    "{} {} {}",
                    self.quoted(&member.name),
                    self.code_text(&member.index_id.to_string()),
                    self.code_text(&member.revision.to_string())
                )
            })
            .collect();
        self.field("Folders", &list(folders));
        let members = format!(
            "{} on this page of {}",
            status.members.len(),
            Self::total(&reply.member_total)
        );
        self.field("Members", &members);
        let roots: Vec<String> = self
            .roots
            .iter()
            .map(|(index_id, root)| {
                format!(
                    "{} {}",
                    self.code_text(&self.folder_key(*index_id)),
                    self.code_text(&root.to_string())
                )
            })
            .collect();
        self.field("Roots", &list(roots));
        let mut selection: Vec<String> = status
            .selection
            .include
            .iter()
            .map(|arm| format!("{} ({})", self.location(&arm.at), mode(arm.mode)))
            .collect();
        if !status.selection.exclude.is_empty() {
            let excluded: Vec<String> = status
                .selection
                .exclude
                .iter()
                .map(|at| self.location(at))
                .collect();
            selection.push(format!("excluding {}", excluded.join(", ")));
        }
        self.field("Selection", &list(selection));
        let coverage = match status.coverage {
            CoverageState::Complete => "complete".to_owned(),
            CoverageState::Partial => {
                let gaps: Vec<String> = status
                    .coverage_gaps
                    .iter()
                    .map(|gap| self.gap(gap))
                    .collect();
                format!("partial: {}", gaps.join("; "))
            }
        };
        self.field("Coverage", &coverage);
        if let Some(text) = freshness_text(status, |index_id| {
            self.code_text(&self.folder_key(index_id))
        }) {
            self.field("Freshness", &text);
        }
        self.center();
        if let Some(focus) = args.focus {
            self.field("Focus", focus_name(focus));
        }
    }

    /// How many components the request could mean, when the reply counts them.
    fn components(&self) -> Option<&'a ResultTotal> {
        self.page
            .reply
            .sections
            .iter()
            .find(|total| total.section == ProfileFocus::Components)
            .map(|total| &total.total)
    }

    /// What the request centered on: a component, an active path or the whole
    /// selection.
    fn center(&mut self) {
        let args = self.asked.args;
        let reply = self.page.reply;
        let subject = reply.subject.as_ref().map(|subject| self.subject(subject));
        if let Some(at) = &args.at {
            let mut text = self.value(at);
            if let Some(subject) = subject {
                let _ = write!(text, ", centered on {subject}");
            } else if !reply.candidates.is_empty() {
                text.push_str(
                    ", not settled on one component; the candidates on this page are below",
                );
            }
            self.field("Active path", &text);
        } else if let Some(name) = &args.component {
            let name = self.quoted(name);
            let components = self.components();
            let named = match components {
                Some(ResultTotal::Exact { count } | ResultTotal::AtLeast { count }) => *count,
                Some(ResultTotal::Unknown {}) | None => 0,
            };
            let text = if !reply.candidates.is_empty() || (subject.is_none() && named > 0) {
                // The total counts every match; a page may show fewer or none.
                let total = match components {
                    Some(total @ (ResultTotal::Exact { .. } | ResultTotal::AtLeast { .. })) => {
                        Self::total(total)
                    }
                    Some(ResultTotal::Unknown {}) | None => "an unknown number of".into(),
                };
                let shown = if reply.candidates.is_empty() {
                    "this page shows none of them"
                } else {
                    "the candidates on this page are below"
                };
                if matches!(components, Some(ResultTotal::AtLeast { count: 1 })) {
                    // One match, and evidence that was not read may hold more.
                    format!(
                        "{name} is not settled: it names {total} authorized component, and others may have the same name; {shown}"
                    )
                } else {
                    format!("{name} is ambiguous: it names {total} authorized components; {shown}")
                }
            } else if let Some(subject) = subject {
                subject
            } else if missing(args, reply) {
                match components {
                    Some(ResultTotal::Exact { .. }) => {
                        format!("{name} names no authorized component")
                    }
                    // A lower bound: evidence that was not read may name it.
                    _ => format!("{name} names no component in the evidence read"),
                }
            } else {
                format!("{name}: the reply names no component and no candidate")
            };
            self.field("Component", &text);
        } else if let Some(subject) = subject {
            self.field("Subject", &subject);
        }
    }

    fn gap(&self, gap: &CoverageGap) -> String {
        let folder = |index_id: &IndexId| self.code_text(&self.folder_key(*index_id));
        match gap {
            CoverageGap::MemberUnavailable { index_id, cause } => match cause {
                Some(UnavailableCause::NotIndexed) => format!(
                    "{} not indexed yet (see {})",
                    folder(index_id),
                    self.code_text(&format!("airk index status --in {index_id}"))
                ),
                Some(UnavailableCause::PolicyApplying) => format!(
                    "{}: {}",
                    self.folder_names
                        .get(index_id)
                        .map_or_else(|| folder(index_id), |name| self.quoted(name)),
                    airk_core::catalog_management::POLICY_APPLYING_READ_MESSAGE
                ),
                None => format!("{} unavailable", folder(index_id)),
            },
            CoverageGap::RepositoryUncertain { at } => {
                format!("uncertain repository boundary at {}", self.location(at))
            }
            CoverageGap::ScanIncomplete { index_id } => {
                format!("scan incomplete in {}", folder(index_id))
            }
            CoverageGap::ExtractionFailed { index_id, files } => {
                format!("{} not extracted in {}", counted(*files), folder(index_id))
            }
            CoverageGap::UnsupportedFormat { index_id, files } => match files {
                Some(files) => format!(
                    "{} in unsupported formats in {}",
                    counted(*files),
                    folder(index_id)
                ),
                None => format!(
                    "an unknown number of files in unsupported formats in {}",
                    folder(index_id)
                ),
            },
            CoverageGap::GeneratedFiles { index_id, files } => {
                format!("{} in {}", generated_files(*files), folder(index_id))
            }
            CoverageGap::LeftOutForSize {
                index_id,
                folders,
                paths,
            } => {
                let names: Vec<_> = paths.iter().map(|path| self.code_text(path)).collect();
                format!(
                    "{} in {}",
                    left_out_for_size(*folders, &names),
                    folder(index_id)
                )
            }
            CoverageGap::FilesInUse {
                index_id,
                files,
                stale_files,
            } => match (files, stale_files) {
                (Some(1), Some(1)) => format!(
                    "1 file in use by another program (kept earlier content may be out of date) in {}",
                    folder(index_id)
                ),
                (Some(1), Some(0)) => format!(
                    "1 file in use by another program (not indexed yet) in {}",
                    folder(index_id)
                ),
                (Some(n), Some(0)) => format!(
                    "{} in use by another program (not indexed yet) in {}",
                    counted(*n),
                    folder(index_id)
                ),
                (Some(n), Some(s)) if n == s => format!(
                    "{} in use by another program (kept earlier content may be out of date) in {}",
                    counted(*n),
                    folder(index_id)
                ),
                (Some(n), Some(s)) => format!(
                    "{} in use by another program ({s} with kept earlier content that may be out of date) in {}",
                    counted(*n),
                    folder(index_id)
                ),
                (Some(n), None) => format!(
                    "{} in use by another program in {}",
                    counted(*n),
                    folder(index_id)
                ),
                (None, _) => format!("files in use by another program in {}", folder(index_id)),
            },
            CoverageGap::SkippedLinks {
                index_id,
                links,
                directories,
            } => match (links, directories) {
                (Some(1), Some(1)) => format!(
                    "AIRK does not follow links. 1 link to a folder in {} was skipped",
                    folder(index_id)
                ),
                (Some(1), Some(0) | None) => format!(
                    "AIRK does not follow links. 1 link in {} was skipped",
                    folder(index_id)
                ),
                (Some(n), Some(d)) if n == d => format!(
                    "AIRK does not follow links. {n} links to folders in {} were skipped",
                    folder(index_id)
                ),
                (Some(n), Some(1)) => format!(
                    "AIRK does not follow links. {n} links in {} were skipped, 1 of them to a folder",
                    folder(index_id)
                ),
                (Some(n), Some(d)) if *d > 0 => format!(
                    "AIRK does not follow links. {n} links in {} were skipped, {d} of them to folders",
                    folder(index_id)
                ),
                (Some(n), _) => format!(
                    "AIRK does not follow links. {n} links in {} were skipped",
                    folder(index_id)
                ),
                (None, _) => format!(
                    "AIRK does not follow links. Some links in {} were skipped",
                    folder(index_id)
                ),
            },
            CoverageGap::RenamedImport { index_id } => format!(
                "a file in {} imports this name, or may import it, under another name or with a require call; AIRK does not follow those uses",
                folder(index_id)
            ),
            CoverageGap::TimeBudget {} => "time limit reached".into(),
            CoverageGap::SizeBudget {} => "size limit reached".into(),
            CoverageGap::DepthLimit {} => "more results than the deepest page".into(),
            CoverageGap::Restricted {} => "restricted".into(),
        }
    }

    fn candidates(&mut self) {
        let reply = self.page.reply;
        if reply.candidates.is_empty() {
            return;
        }
        // The page holds as many as fit; the total counts all of them.
        let total = self
            .components()
            .map_or_else(|| "an unknown total".into(), Self::total);
        self.heading(&format!(
            "Candidates ({} of {total}, in the reply's order)",
            reply.candidates.len()
        ));
        for (index, candidate) in reply.candidates.iter().enumerate() {
            let head = self.subject(&candidate.subject);
            self.entry("Candidate", index + 1, &head);
            let declared = format!("declared at {}", self.citation(&candidate.citation));
            self.detail(&declared);
        }
        self.blank();
        let choose = format!(
            "run the overview again with {} inside the candidate you mean",
            self.code_text("--at FOLDER:PATH")
        );
        self.field("Choose", &choose);
    }

    fn claims(&mut self) {
        let reply = self.page.reply;
        if reply.claims.is_empty() {
            if reply.candidates.is_empty() {
                self.blank();
                self.field("Claims", "none on this page");
            }
            return;
        }
        let sections: BTreeSet<ProfileFocus> =
            reply.claims.iter().map(|claim| claim.section).collect();
        for section in sections {
            let (office, claims): (Vec<_>, Vec<_>) = reply
                .claims
                .iter()
                .enumerate()
                .filter(|(_, claim)| claim.section == section)
                .partition(|(_, claim)| unopened(claim));
            for (title, claims) in [
                (section_name(section), claims),
                ("Office files to check", office),
            ] {
                if claims.is_empty() {
                    continue;
                }
                self.heading(&format!("{title} ({} on this page)", claims.len()));
                for (index, claim) in claims {
                    self.claim(index + 1, claim);
                }
            }
        }
    }

    /// One claim under its position in the reply.
    fn claim(&mut self, number: usize, claim: &Claim) {
        let head = self.subject(&claim.subject);
        self.entry("Claim", number, &head);
        match &claim.statement {
            Statement::Property { property, value } => {
                let line = format!("{}: {}", property_name(*property), self.value(value));
                self.detail(&line);
            }
            Statement::Relation {
                relation,
                target,
                condition,
            } => {
                let line = format!("{} {}", relation_name(*relation), self.target(target));
                self.detail(&line);
                if let RelationTarget::Unresolved { candidates, .. } = target {
                    for candidate in candidates {
                        let line = format!("could be {}", self.subject(candidate));
                        self.detail(&line);
                    }
                }
                if let Some(condition) = condition {
                    let line = format!("condition: {}", self.value(condition));
                    self.detail(&line);
                }
            }
        }
        let mut basis = format!(
            "{}; rule {}",
            basis_name(claim.basis),
            self.code_text(&format!(
                "{}/{}",
                literal(&claim.rule.id),
                claim.rule.version
            ))
        );
        if !claim.gaps.is_empty() {
            let gaps: Vec<&str> = claim.gaps.iter().map(|gap| claim_gap(*gap)).collect();
            let _ = write!(basis, "; gaps: {}", gaps.join(", "));
        }
        self.detail(&basis);
        for citation in &claim.citations {
            let line = format!("cites {}", self.citation(citation));
            self.detail(&line);
        }
        for citation in &claim.counterevidence {
            let line = format!("disputed by {}", self.citation(citation));
            self.detail(&line);
        }
    }

    fn target(&self, target: &RelationTarget) -> String {
        match target {
            RelationTarget::Resolved { subject } => self.subject(subject),
            RelationTarget::Unresolved { written, .. } => {
                format!("{} (unresolved)", self.quoted(written))
            }
            RelationTarget::OutsideSelection {} => {
                "a target outside the selection (not named)".into()
            }
        }
    }

    fn sections(&mut self) {
        let reply = self.page.reply;
        self.heading("Sections");
        for section in &reply.sections {
            let shown = u64::from(section.shown);
            let mut text = format!("{} of {}", section.shown, Self::total(&section.total));
            match section.total {
                ResultTotal::Exact { count } if count > shown => {
                    let _ = write!(text, " ({} not shown)", count - shown);
                }
                ResultTotal::AtLeast { count } if count > shown => {
                    let _ = write!(text, " (at least {} not shown)", count - shown);
                }
                ResultTotal::AtLeast { .. } => text.push_str(" (more may exist)"),
                ResultTotal::Exact { .. } | ResultTotal::Unknown {} => {}
            }
            self.row(section_name(section.section), &text);
        }
    }

    fn checks(&mut self) {
        let reply = self.page.reply;
        if reply.verification.is_empty() {
            self.blank();
            self.field("Checks", "no source check ran at delivery");
            return;
        }
        self.heading("Source checks at delivery (separate from the claims)");
        for checked in &reply.verification {
            let at = self.location(&checked.at);
            self.row(&at, check_name(checked.check));
        }
    }

    /// Each cited file once, with its content hash, and its revision when it
    /// is not the folder's revision above.
    fn files(&mut self) {
        let reply = self.page.reply;
        let mut cited: Vec<&EvidenceCitation> = Vec::new();
        let citations = reply
            .candidates
            .iter()
            .map(|candidate| &candidate.citation)
            .chain(
                reply
                    .claims
                    .iter()
                    .flat_map(|claim| claim.citations.iter().chain(&claim.counterevidence)),
            );
        for citation in citations {
            if !cited.iter().any(|seen| {
                seen.at == citation.at
                    && seen.revision == citation.revision
                    && seen.content_hash == citation.content_hash
            }) {
                cited.push(citation);
            }
        }
        if cited.is_empty() {
            return;
        }
        self.heading("Cited files");
        for citation in cited {
            let mut text = format!("sha256 {}", self.hash(&citation.content_hash));
            if self.member_revision(citation.at.index_id) != Some(citation.revision) {
                let _ = write!(
                    text,
                    " revision {}",
                    self.code_text(&citation.revision.to_string())
                );
            }
            let at = self.location(&citation.at);
            self.row(&at, &text);
        }
    }

    fn hash(&self, hash: &Sha256Digest) -> String {
        self.code_text(&hash.to_string())
    }

    // --- Follow-up reads --------------------------------------------------

    /// The next focused read, the way back from a focus and the next page.
    fn reads(&mut self) {
        let args = self.asked.args;
        let reply = self.page.reply;
        let mut lines = Vec::new();
        if let Some(next) = &reply.next {
            lines.push(("Next", self.next_line(next)));
        }
        if args.focus.is_some() {
            let back = OverviewArgs {
                focus: None,
                continuation: None,
                ..args.clone()
            };
            lines.push(("Back", self.follow_up(&back, Ok(()), None)));
        }
        if let Some(token) = self.page.continuation {
            let more = OverviewArgs {
                continuation: Some(token.to_owned()),
                ..args.clone()
            };
            lines.push(("More", self.follow_up(&more, Ok(()), None)));
        }
        if lines.is_empty() {
            return;
        }
        self.blank();
        for (label, line) in lines {
            self.field(label, &line);
        }
    }

    /// The native next read, as a command only when one replays it.
    fn next_line(&self, next: &NextRead) -> String {
        let NextRead::Overview(request) = next;
        let at = request.active_path.as_ref().map(selector);
        let wanted = OverviewArgs {
            component: request.component.clone(),
            brief: request.brief,
            at: at.clone(),
            focus: request.focus,
            continuation: None,
            controls: self.asked.args.controls.clone(),
        };
        let expressible = if request.limit != PROFILE_PAGE {
            Err(format!(
                "the command line cannot set a limit of {} claims per section",
                request.limit
            ))
        } else if at.as_deref().map(location_selector).map(Result::ok)
            != request.active_path.clone().map(Some)
        {
            Err("the command line cannot spell its active path".to_owned())
        } else {
            Ok(())
        };
        self.follow_up(&wanted, expressible, Some(next))
    }

    /// A command that replays `wanted` with this read's service, scope, timeout
    /// and controls, or the complete request and the reason no command can.
    fn follow_up(
        &self,
        wanted: &OverviewArgs,
        expressible: Result<(), String>,
        native: Option<&NextRead>,
    ) -> String {
        let TypedOptions { scope, timeout } = self.asked.options;
        let words = arguments(wanted, self.asked);
        let printed = expressible
            .and_then(|()| {
                if replays(&words, wanted, self.asked) {
                    Ok(())
                } else {
                    Err("the command line cannot carry one of its values".to_owned())
                }
            })
            .and_then(|()| command(&words, self.shell).map_err(str::to_owned));
        match printed {
            Ok(line) => self.code_text(&line),
            Err(reason) => {
                let request = match native {
                    Some(native) => json!({
                        "next": native,
                        "controls": wanted.controls,
                        "in": scope.base,
                        "path": scope.paths,
                        "repo": scope.repos,
                        "exclude_path": scope.exclude_paths,
                        "timeout": timeout,
                    }),
                    None => json!({
                        "args": wanted,
                        "in": scope.base,
                        "path": scope.paths,
                        "repo": scope.repos,
                        "exclude_path": scope.exclude_paths,
                        "timeout": timeout,
                    }),
                };
                let request = with_member(
                    &request,
                    self.asked
                        .control
                        .map(|control| ("service_runtime_dir", control.as_os_str())),
                );
                unrepeatable(&reason, &self.code_text(&request))
            }
        }
    }
}

/// Whether the reply is the native missing-component outcome: no subject and
/// no candidate, a Components total of zero, and the native next read that
/// drops the component.
fn missing(args: &OverviewArgs, reply: &ProfileReply) -> bool {
    let zero = reply.sections.iter().any(|total| {
        total.section == ProfileFocus::Components
            && matches!(
                total.total,
                ResultTotal::Exact { count: 0 } | ResultTotal::AtLeast { count: 0 }
            )
    });
    let way_back = matches!(
        &reply.next,
        Some(NextRead::Overview(ProfileRequest {
            component: None,
            ..
        }))
    );
    args.component.is_some()
        && reply.subject.is_none()
        && reply.candidates.is_empty()
        && zero
        && way_back
}

/// The argument list after the program name that asks for `wanted`. A component
/// that begins with `-` follows `--`, so the parser never reads it as an option.
fn arguments(wanted: &OverviewArgs, asked: &Asked<'_>) -> Vec<OsString> {
    let TypedOptions { scope, timeout } = asked.options;
    let mut words = Vec::new();
    if let Some(control) = asked.control {
        words.extend(option("--service-runtime-dir", control));
    }
    words.push("overview".into());
    let trailing = wanted
        .component
        .as_deref()
        .filter(|component| component.starts_with('-'));
    if let Some(component) = wanted.component.as_deref()
        && trailing.is_none()
    {
        words.push(component.into());
    }
    if let Some(at) = &wanted.at {
        words.extend(option("--at", at));
    }
    if let Some(focus) = wanted.focus {
        words.extend(option("--focus", focus_name(focus)));
    }
    if wanted.brief {
        words.push("--brief".into());
    }
    if let Some(base) = &scope.base {
        words.extend(option("--in", base));
    }
    for (name, values) in [
        ("--path", &scope.paths),
        ("--repo", &scope.repos),
        ("--exclude-path", &scope.exclude_paths),
    ] {
        for value in values {
            words.extend(option(name, value));
        }
    }
    if wanted.controls.strict {
        words.push("--strict".into());
    }
    if wanted.controls.detail {
        words.push("--detail".into());
    }
    if let Some(bytes) = wanted.controls.max_bytes {
        words.extend(option("--max-bytes", bytes.to_string()));
    }
    if let Some(timeout) = timeout {
        words.extend(option("--timeout", timeout));
    }
    if let Some(token) = &wanted.continuation {
        words.extend(option("--continue", token));
    }
    if let Some(component) = trailing {
        words.extend(["--".into(), component.into()]);
    }
    words
}

/// Whether the CLI parser turns `words` back into exactly this request, and
/// accepts it.
fn replays(words: &[OsString], wanted: &OverviewArgs, asked: &Asked<'_>) -> bool {
    use clap::Parser;
    let line = std::iter::once(OsString::from(super::super::CLI_NAME)).chain(words.iter().cloned());
    let Ok(cli) = super::super::Cli::try_parse_from(line) else {
        return false;
    };
    if cli.service_runtime_dir.as_deref() != asked.control {
        return false;
    }
    let super::super::Command::Overview(parsed) = cli.command else {
        return false;
    };
    parsed.args == *wanted
        && parsed.scope == asked.options.scope
        && parsed.output.timeout == asked.options.timeout
        && !parsed.output.json
        && !parsed.output.markdown
        && parsed.check().is_ok()
}

/// Every location the page names, in output order.
fn page_locations<'p>(page: &'p OverviewPage<'_>) -> Vec<&'p Location> {
    let status = page.status;
    let reply = page.reply;
    let mut all: Vec<&Location> = status.selection.include.iter().map(|arm| &arm.at).collect();
    all.extend(&status.selection.exclude);
    all.extend(status.coverage_gaps.iter().filter_map(|gap| match gap {
        CoverageGap::RepositoryUncertain { at } => Some(at),
        _ => None,
    }));
    all.extend(reply.subject.iter().map(|subject| &subject.at));
    for candidate in &reply.candidates {
        all.push(&candidate.subject.at);
        all.push(&candidate.citation.at);
    }
    for claim in &reply.claims {
        all.push(&claim.subject.at);
        if let Statement::Relation { target, .. } = &claim.statement {
            match target {
                RelationTarget::Resolved { subject } => all.push(&subject.at),
                RelationTarget::Unresolved { candidates, .. } => {
                    all.extend(candidates.iter().map(|subject| &subject.at));
                }
                RelationTarget::OutsideSelection {} => {}
            }
        }
        all.extend(
            claim
                .citations
                .iter()
                .chain(&claim.counterevidence)
                .map(|citation| &citation.at),
        );
    }
    all.extend(reply.verification.iter().map(|checked| &checked.at));
    all
}

/// Whether a claim only names an Office file that nobody opened.
fn unopened(claim: &Claim) -> bool {
    matches!(
        &claim.statement,
        Statement::Property {
            property: Property::RequirementLocation,
            value,
        } if value == "uninspected"
    )
}

fn counted(files: u64) -> String {
    match files {
        1 => "1 file".to_owned(),
        files => format!("{files} files"),
    }
}

fn list(items: Vec<String>) -> String {
    if items.is_empty() {
        "none".into()
    } else {
        items.join("; ")
    }
}

/// The `--at` spelling of a native active path. A path never contains `:`,
/// so the parser's last `:` separates the folder again.
fn selector(at: &LocationSelector) -> String {
    match &at.folder {
        Some(folder) => format!("{folder}:{}", at.path),
        None => at.path.clone(),
    }
}

/// The original locator after a path: `:7-9` for lines, words otherwise.
fn locator(location: &DocumentLocation, cells: Option<&str>) -> String {
    let mut text = match location {
        DocumentLocation::Lines { start, end } if start == end => format!(":{start}"),
        DocumentLocation::Lines { start, end } => format!(":{start}-{end}"),
        DocumentLocation::Block { number } => format!(" block {number}"),
        DocumentLocation::Slide { number } => format!(" slide {number}"),
        DocumentLocation::TableRow { table, row } => format!(" table {table} row {row}"),
        DocumentLocation::WorksheetRow { sheet, row } => {
            format!(" sheet {} row {row}", quoted(sheet))
        }
        DocumentLocation::Mapped { region } => match region {
            RegionLocation::Embedded {
                region_id,
                local_span,
                original_spans,
            } => format!(
                " region {} bytes {}{}",
                quoted(region_id),
                span(local_span),
                original(original_spans)
            ),
            RegionLocation::NotebookCell {
                cell_id,
                position,
                local_start_line,
                local_end_line,
                original_spans,
            } => {
                let mut text = String::from(" notebook cell");
                if let Some(cell_id) = cell_id {
                    let _ = write!(text, " {}", quoted(cell_id));
                }
                let _ = write!(
                    text,
                    " at position {position} lines {local_start_line}-{local_end_line}{}",
                    original(original_spans)
                );
                text
            }
        },
    };
    if let Some(cells) = cells {
        let _ = write!(text, " cells {}", literal(cells));
    }
    text
}

fn span(span: &ByteSpan) -> String {
    format!("{}-{}", span.start, span.end)
}

fn original(spans: &[ByteSpan]) -> String {
    if spans.is_empty() {
        return String::new();
    }
    let spans: Vec<String> = spans.iter().map(span).collect();
    format!(" (original bytes {})", spans.join(", "))
}

fn mode(mode: LocationMode) -> &'static str {
    match mode {
        LocationMode::Subtree => "subtree",
        LocationMode::Repository => "repository",
    }
}

/// The `--focus` spelling.
fn focus_name(focus: ProfileFocus) -> &'static str {
    match focus {
        ProfileFocus::Locations => "locations",
        ProfileFocus::Stack => "stack",
        ProfileFocus::Components => "components",
        ProfileFocus::Interfaces => "interfaces",
        ProfileFocus::Dependencies => "dependencies",
        ProfileFocus::Deployment => "deployment",
        ProfileFocus::Tests => "tests",
        ProfileFocus::Guidance => "guidance",
        ProfileFocus::Requirements => "requirements",
    }
}

fn section_name(focus: ProfileFocus) -> &'static str {
    match focus {
        ProfileFocus::Locations => "Locations",
        ProfileFocus::Stack => "Stack",
        ProfileFocus::Components => "Components",
        ProfileFocus::Interfaces => "Interfaces",
        ProfileFocus::Dependencies => "Dependencies",
        ProfileFocus::Deployment => "Deployment",
        ProfileFocus::Tests => "Tests",
        ProfileFocus::Guidance => "Guidance",
        ProfileFocus::Requirements => "Requirements",
    }
}

fn subject_kind(kind: SubjectKind) -> &'static str {
    match kind {
        SubjectKind::Folder => "folder",
        SubjectKind::Repository => "repository",
        SubjectKind::Directory => "directory",
        SubjectKind::Component => "component",
        SubjectKind::File => "file",
        SubjectKind::Symbol => "symbol",
        SubjectKind::DocumentPart => "document part",
    }
}

fn property_name(property: Property) -> &'static str {
    match property {
        Property::Language => "language",
        Property::Framework => "framework",
        Property::Sdk => "SDK",
        Property::DeclaredVersion => "declared version",
        Property::ResolvedVersion => "resolved version",
        Property::EntryPoint => "entry point",
        Property::BuildTarget => "build target",
        Property::TestCommand => "test command",
        Property::TestFile => "test file",
        Property::Prerequisite => "prerequisite",
        Property::GuidanceStatus => "guidance status",
        Property::RequirementId => "requirement ID",
        Property::RequirementLocation => "requirement location",
    }
}

pub(super) fn relation_name(relation: Relation) -> &'static str {
    match relation {
        Relation::Contains => "contains",
        Relation::DependsOn => "depends on",
        Relation::References => "references",
        Relation::Imports => "imports",
        Relation::Calls => "calls",
        Relation::Declares => "declares",
        Relation::Produces => "produces",
        Relation::Consumes => "consumes",
        Relation::Mentions => "mentions",
        Relation::Tests => "tests",
        Relation::Documents => "documents",
        Relation::Supersedes => "supersedes",
    }
}

pub(super) fn basis_name(basis: ClaimBasis) -> &'static str {
    match basis {
        ClaimBasis::Observed => "observed",
        ClaimBasis::Documented => "documented",
        ClaimBasis::Inferred => "inferred",
        ClaimBasis::Unknown => "unknown",
    }
}

fn claim_gap(gap: ClaimGap) -> &'static str {
    match gap {
        ClaimGap::NoSupportingEvidence => "no supporting evidence",
        ClaimGap::Conflicting => "conflicting",
        ClaimGap::Ambiguous => "ambiguous",
        ClaimGap::OutsideSelection => "outside the selection",
        ClaimGap::UnsupportedFormat => "unsupported format",
        ClaimGap::Budget => "budget",
    }
}

fn check_name(check: SourceCheckState) -> &'static str {
    match check {
        SourceCheckState::Matched => "matched",
        SourceCheckState::Mismatch => "changed since indexing",
        SourceCheckState::Missing => "missing",
        SourceCheckState::Unreadable => "unreadable",
        SourceCheckState::FileInUse => {
            "another program is using this file; indexed content may be out of date"
        }
        SourceCheckState::OutOfScope => "out of scope",
        SourceCheckState::ChangedDuringCheck => "changed during the check",
        SourceCheckState::BudgetExhausted => "not checked: budget exhausted",
        SourceCheckState::PublicationExpired => "not checked: publication expired",
        SourceCheckState::Unsupported => "not checked: unsupported",
    }
}

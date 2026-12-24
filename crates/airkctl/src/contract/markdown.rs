// SPDX-License-Identifier: Apache-2.0
//! `--markdown`: the citation preview for a review or pull request.
//!
//! The preview always states the scope, the revision of every folder it read,
//! coverage and its gaps, and index freshness when the reply carries it. With
//! `--select` it says that it shows a subset of the page and which positions.
use super::literal::{Style, code, literal, printable};
use airk_core::{
    evidence_report::{CoverageGap, CoverageState, ReadStatus, UnavailableCause},
    index_catalog::IndexId,
    index_freshness::{FolderFreshness, FreshnessCoverage, IndexFreshness},
    result_page::ResultTotal,
};
use std::fmt::Write;

/// One result on the page, already reduced to display text by its adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkdownItem {
    /// One-based position on the current page.
    pub position: usize,
    /// The original locator, such as `src/csv.rs` lines 81 to 97.
    pub title: String,
    /// The citation reference, when the read issued one.
    pub reference: Option<String>,
    /// The cited text as it is. [`render`] shows its hidden characters.
    pub text: String,
}

/// One page of a read, as the preview needs it.
#[derive(Clone, Debug)]
pub struct MarkdownPage<'a> {
    pub command: &'a str,
    pub status: &'a ReadStatus,
    /// How many results the whole question has. A passage has no total.
    pub total: Option<ResultTotal>,
    pub items: &'a [MarkdownItem],
    /// Ascending positions chosen with `--select`.
    pub selected: Option<&'a [usize]>,
    /// Whether a further page exists.
    pub more: bool,
    /// What the reply left out or needs the reader to choose, one sentence
    /// each: hidden matches, withheld cells, unavailable content, candidates.
    pub notes: &'a [String],
}

/// Render the preview. The output ends with one line feed.
pub fn render(page: &MarkdownPage) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "### AIRK {}\n", page.command);
    let _ = writeln!(out, "- Scope: {}", Style::Markdown.name(&page.status.scope));
    let revisions: Vec<String> = page
        .status
        .members
        .iter()
        .map(|member| {
            format!(
                "{} {}",
                Style::Markdown.name(&member.name),
                code(&member.revision.to_string())
            )
        })
        .collect();
    let _ = writeln!(
        out,
        "- Revisions: {}",
        if revisions.is_empty() {
            "none".into()
        } else {
            revisions.join("; ")
        }
    );
    match page.status.coverage {
        CoverageState::Complete => {
            let _ = writeln!(out, "- Coverage: complete");
        }
        CoverageState::Partial => {
            let gaps: Vec<String> = page
                .status
                .coverage_gaps
                .iter()
                .map(|gap| gap_text(page.status, gap, Style::Markdown))
                .collect();
            let _ = writeln!(out, "- Coverage: partial; gaps: {}", gaps.join("; "));
        }
    }
    if let Some(freshness) = freshness_text(page.status, |index_id| {
        Style::Markdown.name(&member_name(page.status, index_id))
    }) {
        let _ = writeln!(out, "- Index freshness: {freshness}");
    }
    if let Some(total) = page.total {
        let _ = writeln!(out, "- Total: {}", total_text(total));
    }
    let shown: Vec<&MarkdownItem> = match page.selected {
        Some(selected) => page
            .items
            .iter()
            .filter(|item| selected.contains(&item.position))
            .collect(),
        None => page.items.iter().collect(),
    };
    if let Some(selected) = page.selected {
        let positions: Vec<String> = selected.iter().map(usize::to_string).collect();
        let _ = writeln!(
            out,
            "- Subset: positions {} of {} on this page",
            positions.join(", "),
            page.items.len()
        );
    }
    if page.more {
        let _ = writeln!(out, "- More results: a further page exists");
    }
    for note in page.notes {
        let _ = writeln!(out, "- Note: {note}");
    }
    if shown.is_empty() {
        let _ = writeln!(out, "\nNo results.");
    }
    // An explicit label, not an ordered list: Markdown would renumber
    // positions such as 4 and 12, and a fence must not depend on the width
    // of a list marker.
    for item in shown {
        let _ = write!(out, "\n**Position {}.** {}", item.position, item.title);
        if let Some(reference) = &item.reference {
            let _ = write!(out, " ({})", code(reference));
        }
        let fence = fence(&item.text);
        let _ = writeln!(out, "\n\n{fence}text");
        for line in item.text.lines() {
            let _ = writeln!(out, "{line}");
        }
        let _ = writeln!(out, "{fence}");
    }
    printable(&out).into_owned()
}

/// The name of a folder of this reply, or its ID.
pub fn member_name(status: &ReadStatus, index_id: IndexId) -> String {
    status
        .members
        .iter()
        .find(|member| member.index_id == index_id)
        .map_or_else(|| index_id.to_string(), |member| member.name.clone())
}

pub fn gap_text(status: &ReadStatus, gap: &CoverageGap, style: Style) -> String {
    let member = |index_id| style.name(&member_name(status, index_id));
    match gap {
        CoverageGap::MemberUnavailable { index_id, cause } => match cause {
            Some(UnavailableCause::NotIndexed) => format!(
                "{} is not indexed yet (see `airk index status --in {index_id}`)",
                member(*index_id)
            ),
            None => format!("{} could not be read", member(*index_id)),
        },
        CoverageGap::RepositoryUncertain { at } => {
            format!(
                "uncertain repository boundary at {} in {}",
                code(&literal(&at.path)),
                member(at.index_id)
            )
        }
        CoverageGap::ScanIncomplete { index_id } => {
            format!("scan incomplete in {}", member(*index_id))
        }
        CoverageGap::ExtractionFailed { index_id, files } => {
            format!("{files} files not extracted in {}", member(*index_id))
        }
        CoverageGap::UnsupportedFormat { index_id, files } => {
            let files = match files {
                Some(1) => "1 file".into(),
                Some(files) => format!("{files} files"),
                None => "files".into(),
            };
            format!("{files} in unsupported formats in {}", member(*index_id))
        }
        CoverageGap::TimeBudget {} => "time limit reached".into(),
        CoverageGap::SizeBudget {} => "size limit reached".into(),
        CoverageGap::DepthLimit {} => "more results than the deepest page".into(),
        CoverageGap::Restricted {} => "restricted".into(),
    }
}

/// The freshness line of every read: the least certain state and, when any
/// folder says more than that, each folder with its state. `name` shows a
/// folder on this page. The dates, the reason, the job and the failure behind
/// a state are in the JSON only.
pub fn freshness_text(status: &ReadStatus, name: impl Fn(IndexId) -> String) -> Option<String> {
    let least = status.index_freshness?;
    let folders: &[FolderFreshness] = &status.folders;
    if let [folder] = folders
        && folder.state == least
    {
        return Some(folder_freshness_text(folder));
    }
    let state = state_text(least);
    let plain = folders.iter().all(|folder| {
        folder.state == IndexFreshness::Current
            && folder.describes == FreshnessCoverage::Folder
            && folder.changes.is_none()
    });
    if plain {
        return Some(state.to_owned());
    }
    let folders: Vec<String> = folders
        .iter()
        .map(|folder| {
            let name = folder.index_id.map_or_else(|| "a folder".to_owned(), &name);
            format!("{name} {}", folder_freshness_text(folder))
        })
        .collect();
    Some(format!("{state} ({})", folders.join("; ")))
}

/// One folder's state, how many files changed when that was measured, and
/// whether it describes only the part of the folder that this read may see.
pub fn folder_freshness_text(folder: &FolderFreshness) -> String {
    let mut text = state_text(folder.state).to_owned();
    match folder.changes {
        Some(1) => text.push_str(", 1 changed file"),
        Some(files) => {
            let _ = write!(text, ", {files} changed files");
        }
        None => {}
    }
    if folder.describes == FreshnessCoverage::Selection {
        text.push_str(", for the selected part only");
    }
    text
}

const fn state_text(freshness: IndexFreshness) -> &'static str {
    match freshness {
        IndexFreshness::Unknown => "unknown",
        IndexFreshness::ChangesDetected => "changes detected",
        IndexFreshness::Refreshing => "refreshing",
        IndexFreshness::Current => "current",
    }
}

pub fn total_text(total: ResultTotal) -> String {
    match total {
        ResultTotal::Exact { count } => count.to_string(),
        ResultTotal::AtLeast { count } => format!("at least {count}"),
        ResultTotal::Unknown {} => "unknown".into(),
    }
}

/// A fence longer than any backtick run in the text, and at least three.
fn fence(text: &str) -> String {
    "`".repeat((longest_run(text) + 1).max(3))
}

fn longest_run(text: &str) -> usize {
    text.split(|character| character != '`')
        .map(str::len)
        .max()
        .unwrap_or(0)
}

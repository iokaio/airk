// SPDX-License-Identifier: Apache-2.0
//! `--markdown`: the citation preview for a review or pull request.
//!
//! The preview always states the scope, the revision of every folder it read,
//! coverage and its gaps, and index freshness when the reply carries it. With
//! `--select` it says that it shows a subset of the page and which positions.
use airk_core::{
    evidence_report::{CoverageGap, CoverageState, ReadStatus, UnavailableCause},
    index_freshness::IndexFreshness,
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
    /// The cited text.
    pub text: String,
}

/// One page of a read, as the preview needs it.
#[derive(Clone, Debug)]
pub struct MarkdownPage<'a> {
    pub command: &'a str,
    pub status: &'a ReadStatus,
    pub freshness: Option<IndexFreshness>,
    /// How many results the whole question has. A read has no total.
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
    let _ = writeln!(out, "- Scope: {}", code(&page.status.scope));
    let revisions: Vec<String> = page
        .status
        .members
        .iter()
        .map(|member| format!("{} {}", member.name, code(&member.revision.to_string())))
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
                .map(|gap| gap_text(page.status, gap))
                .collect();
            let _ = writeln!(out, "- Coverage: partial; gaps: {}", gaps.join("; "));
        }
    }
    if let Some(freshness) = page.freshness {
        let _ = writeln!(out, "- Index freshness: {}", freshness_text(freshness));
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
    out
}

pub fn gap_text(status: &ReadStatus, gap: &CoverageGap) -> String {
    let member = |index| {
        status
            .members
            .iter()
            .find(|member| member.index_id == index)
            .map_or_else(|| index.to_string(), |member| member.name.clone())
    };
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
                code(&at.path),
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

pub const fn freshness_text(freshness: IndexFreshness) -> &'static str {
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

/// Inline code that survives backticks in the value.
pub fn code(value: &str) -> String {
    let longest = longest_run(value);
    let ticks = "`".repeat(longest + 1);
    if longest == 0 {
        format!("{ticks}{value}{ticks}")
    } else {
        format!("{ticks} {value} {ticks}")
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

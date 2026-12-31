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
use std::{collections::BTreeMap, fmt::Write};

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
#[cfg(test)]
pub fn render(page: &MarkdownPage) -> String {
    render_with_names(page, &BTreeMap::new())
}

pub fn render_with_names(page: &MarkdownPage, folder_names: &BTreeMap<IndexId, String>) -> String {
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
                .map(|gap| gap_text_with_names(page.status, gap, Style::Markdown, folder_names))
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

#[cfg(test)]
pub fn gap_text(status: &ReadStatus, gap: &CoverageGap, style: Style) -> String {
    gap_text_with_names(status, gap, style, &BTreeMap::new())
}

pub fn gap_text_with_names(
    status: &ReadStatus,
    gap: &CoverageGap,
    style: Style,
    folder_names: &BTreeMap<IndexId, String>,
) -> String {
    let member = |index_id| style.name(&member_name(status, index_id));
    match gap {
        CoverageGap::MemberUnavailable { index_id, cause } => match cause {
            Some(UnavailableCause::NotIndexed) => format!(
                "{} is not indexed yet (see `airk index status --in {index_id}`)",
                member(*index_id)
            ),
            Some(UnavailableCause::PolicyApplying) => format!(
                "{}: {}",
                folder_names
                    .get(index_id)
                    .map_or_else(|| member(*index_id), |name| style.name(name)),
                airk_core::catalog_management::POLICY_APPLYING_READ_MESSAGE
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
        CoverageGap::GeneratedFiles { index_id, files } => {
            format!("{} in {}", generated_files(*files), member(*index_id))
        }
        CoverageGap::LeftOutForSize {
            index_id,
            folders,
            paths,
        } => {
            let names: Vec<_> = paths.iter().map(|path| code(&literal(path))).collect();
            format!(
                "{} in {}",
                left_out_for_size(*folders, &names),
                member(*index_id)
            )
        }
        CoverageGap::FilesInUse {
            index_id,
            files,
            stale_files,
        } => {
            let detail = match (files, stale_files) {
                (Some(1), Some(1)) => {
                    "1 file in use by another program (kept earlier content may be out of date)"
                        .into()
                }
                (Some(1), Some(0)) => "1 file in use by another program (not indexed yet)".into(),
                (Some(n), Some(0)) => {
                    format!("{n} files in use by another program (not indexed yet)")
                }
                (Some(n), Some(s)) if n == s => format!(
                    "{n} files in use by another program (kept earlier content may be out of date)"
                ),
                (Some(n), Some(s)) => format!(
                    "{n} files in use by another program ({s} with kept earlier content that may be out of date)"
                ),
                (Some(1), None) => "1 file in use by another program".into(),
                (Some(n), None) => format!("{n} files in use by another program"),
                (None, _) => "files in use by another program".into(),
            };
            format!("{detail} in {}", member(*index_id))
        }
        CoverageGap::SkippedLinks {
            index_id,
            links,
            directories,
        } => match (links, directories) {
            (Some(1), Some(1)) => format!(
                "AIRK does not follow links. 1 link to a folder in {} was skipped",
                member(*index_id)
            ),
            (Some(1), Some(0) | None) => format!(
                "AIRK does not follow links. 1 link in {} was skipped",
                member(*index_id)
            ),
            (Some(n), Some(d)) if n == d => format!(
                "AIRK does not follow links. {n} links to folders in {} were skipped",
                member(*index_id)
            ),
            (Some(n), Some(1)) => format!(
                "AIRK does not follow links. {n} links in {} were skipped, 1 of them to a folder",
                member(*index_id)
            ),
            (Some(n), Some(d)) if *d > 0 => format!(
                "AIRK does not follow links. {n} links in {} were skipped, {d} of them to folders",
                member(*index_id)
            ),
            (Some(n), _) => format!(
                "AIRK does not follow links. {n} links in {} were skipped",
                member(*index_id)
            ),
            (None, _) => format!(
                "AIRK does not follow links. Some links in {} were skipped",
                member(*index_id)
            ),
        },
        CoverageGap::RenamedImport { index_id } => format!(
            "a file in {} imports this name, or may import it, under another name or with a require call; AIRK does not follow those uses",
            member(*index_id)
        ),
        CoverageGap::TimeBudget {} => "time limit reached".into(),
        CoverageGap::SizeBudget {} => "size limit reached".into(),
        CoverageGap::DepthLimit {} => "more results than the deepest page".into(),
        CoverageGap::Restricted {} => "restricted".into(),
    }
}

/// The files that the last complete scan left out because a program wrote them.
pub fn generated_files(files: Option<u64>) -> String {
    let counted = match files {
        Some(1) => "1 file".into(),
        Some(files) => format!("{files} files"),
        None => "files".into(),
    };
    format!("{counted} that a program wrote, such as logs or installed packages, left out")
}

/// The folders that AIRK left out because the index was over a size limit.
/// `names` are the ones that the reply names, ready to print.
pub fn left_out_for_size(folders: Option<u64>, names: &[String]) -> String {
    let counted = match folders {
        Some(1) => "1 folder".into(),
        Some(folders) => format!("{folders} folders"),
        None => "some folders".into(),
    };
    let more = folders.unwrap_or(0).saturating_sub(names.len() as u64);
    let named = match (names, more) {
        ([], _) => String::new(),
        (names, 0) => format!(" ({})", names.join(", ")),
        (names, more) => format!(" ({} and {more} more)", names.join(", ")),
    };
    format!("{counted} left out because of the size limit{named}")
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
    // When every folder that limits the answer has a dated index, the summary
    // says so, and each folder then gives its own date: there is no single
    // check of the group. One folder that is unknown for another reason keeps
    // "unknown".
    let mut limiting = folders
        .iter()
        .filter(|folder| folder.state == least)
        .peekable();
    let state = if limiting.peek().is_some() && limiting.all(|folder| dated(folder).is_some()) {
        "as of the last checks"
    } else {
        state_text(least)
    };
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
    let mut text = dated(folder).unwrap_or_else(|| {
        let mut text = state_text(folder.state).to_owned();
        // Unknown for another reason, such as a first read that the service
        // had no sample for: the date of the last check is still a fact.
        if folder.state == IndexFreshness::Unknown
            && let Some(age) = check_age(folder)
        {
            let _ = write!(text, ", last checked {age}");
        }
        text
    });
    match folder.changes {
        Some(1) => text.push_str(", 1 changed file"),
        Some(files) => {
            let _ = write!(text, ", {files} changed files");
        }
        None => {}
    }
    if folder.reason == Some(airk_core::index_freshness::FreshnessReason::FilesInUse) {
        text.push_str(", files in use by another program");
    }
    if let Some(job) = folder.job
        && (job.work.is_some()
            || job.kind.is_some()
            || job.phase.is_some()
            || job.elapsed_ms.is_some())
    {
        let label = match (job.work, job.kind, job.activity, job.phase) {
            (Some(airk_core::service_progress::JobWork::ApplyingExclusion), _, _, _)
            | (_, _, Some(airk_core::service_progress::WorkActivity::ApplyingExclusion), _) => {
                "applying an exclusion"
            }
            (Some(airk_core::service_progress::JobWork::FolderSettings), _, _, _)
            | (None, Some(airk_core::service::JobKind::Configure), _, _) => {
                "updating folder settings"
            }
            (Some(airk_core::service_progress::JobWork::Checking), _, _, _)
            | (
                None,
                Some(
                    airk_core::service::JobKind::Verify
                    | airk_core::service::JobKind::Inspect
                    | airk_core::service::JobKind::PlanInspect,
                ),
                _,
                _,
            ) => "checking the index",
            (Some(airk_core::service_progress::JobWork::CleaningUp), _, _, _)
            | (None, Some(airk_core::service::JobKind::Maintain), _, _) => "cleaning up",
            (Some(airk_core::service_progress::JobWork::Recovering), _, _, _)
            | (None, Some(airk_core::service::JobKind::Recover), _, _) => "recovering the index",
            (None, Some(airk_core::service::JobKind::Repair), _, _) => "repairing the index",
            (_, _, _, Some(airk_core::service_progress::WorkPhase::Discovering)) => {
                "looking for files"
            }
            (_, _, _, Some(airk_core::service_progress::WorkPhase::Extracting)) => "reading files",
            (_, _, _, Some(airk_core::service_progress::WorkPhase::Preparing)) => {
                "preparing the index"
            }
            (_, _, _, Some(airk_core::service_progress::WorkPhase::Publishing)) => {
                "saving the index"
            }
            (_, _, _, Some(airk_core::service_progress::WorkPhase::Verifying)) => {
                "checking the index"
            }
            (_, _, _, Some(airk_core::service_progress::WorkPhase::Retiring)) => "cleaning up",
            _ => "indexing",
        };
        let _ = write!(text, ", {label}");
        if let Some(elapsed_ms) = job.elapsed_ms {
            let secs = elapsed_ms / 1_000;
            if secs < 60 {
                let _ = write!(text, " ({secs}s)");
            } else {
                let _ = write!(text, " ({}m {}s)", secs / 60, secs % 60);
            }
        }
        if job.stalled || job.unpaused_idle_ms.is_some_and(|ms| ms >= 30_000) {
            let idle = job.unpaused_idle_ms.unwrap_or(0) / 1_000;
            if idle < 60 {
                let _ = write!(text, ", no progress for {idle}s");
            } else {
                let _ = write!(text, ", no progress for {}m {}s", idle / 60, idle % 60);
            }
        }
    }
    if folder.describes == FreshnessCoverage::Selection {
        text.push_str(", for the selected part only");
    }
    text
}

/// The words for a folder whose last finished check is all that AIRK can vouch
/// for: watching is off, or the watcher cannot prove that it saw every later
/// save (`polled`, as for every watched folder on a Mac). The service calls
/// the state `unknown`, because nothing accounts for the time since that
/// check. For a reader that is a dated index and no fault: the words give the
/// age of the check. They never say that the index is current, and never that
/// later changes are ignored. Every other state, a folder without a finished
/// check and a restricted selection have `None` and keep their own word.
fn dated(folder: &FolderFreshness) -> Option<String> {
    use airk_core::index_freshness::FreshnessReason;
    let how = match (folder.state, folder.reason?) {
        (IndexFreshness::Unknown, FreshnessReason::Unwatched) => "watching off",
        (IndexFreshness::Unknown, FreshnessReason::Polled) => "later changes may be missing",
        _ => return None,
    };
    Some(format!("last checked {}, {how}", check_age(folder)?))
}

/// How long before this report the folder's last check finished. `None` when
/// no check finished, or when the report is about a part of the folder: the
/// date of the whole folder's check is not inferred for a selection.
fn check_age(folder: &FolderFreshness) -> Option<String> {
    if folder.describes != FreshnessCoverage::Folder {
        return None;
    }
    // For a state that is not current, `checked_unix_ms` is the time of this report.
    let seconds = folder
        .checked_unix_ms
        .saturating_sub(folder.last_reconciled_unix_ms?)
        / 1_000;
    Some(match seconds {
        0..60 => "just now".to_owned(),
        60..3_600 => format!("{} min ago", seconds / 60),
        3_600..7_200 => "1 hour ago".to_owned(),
        7_200..172_800 => format!("{} hours ago", seconds / 3_600),
        _ => format!("{} days ago", seconds / 86_400),
    })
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

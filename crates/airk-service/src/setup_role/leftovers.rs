// SPDX-License-Identifier: Apache-2.0
//! Human-facing setup disclosures. The receipt and setup JSON keep their full rows.

use super::{Leftover, display_path, files};
use anyhow::Result;
use std::{collections::BTreeMap, fmt::Write, path::Path};

pub(super) const EMPTY_DEFAULT_PARENT: &str =
    "empty parent folder kept because no record proves AIRK created it";
pub(super) const SETUP_AUTHORITY: &str =
    "kept for setup ownership, operation history and recovery locks";

const FULL_REPORT: &str = "leftovers.txt";
const SUMMARY: &str = "leftovers-summary.txt";
const REPORT_UNAVAILABLE: &str = "AIRK could not write leftovers.txt.";
const PROGRAM_LIMIT: usize = 5;
const RECOVERY_LIMIT: usize = 2;
const FOLDER_LIMIT: usize = 3;
const ITEM_CHARS: usize = 96;
const REASON_CHARS: usize = 110;
const FOLDER_CHARS: usize = 210;
const REPORT_PATH_CHARS: usize = 240;

fn is_recovery(leftover: &Leftover) -> bool {
    leftover.reason.starts_with("set_aside:") || leftover.reason.starts_with("superseded:")
}

fn is_program_or_registration(leftover: &Leftover) -> bool {
    // The restart bit describes automatic service startup. Manual CLI copies
    // and uninstall registrations also belong in the explicit list.
    let name = Path::new(&leftover.item)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    leftover.restarts_old_service
        || matches!(
            name.as_str(),
            "airk" | "airkctl" | "airksvc" | "rk" | "airk.app"
        )
        || [".exe", ".cmd", ".bat"]
            .iter()
            .any(|ext| name.ends_with(ext))
        || [
            "unproven_preserved: old editor CLI copy;",
            "unproven_preserved: uninstall registration;",
            "old payload retained:",
            "the program folder was preserved:",
        ]
        .iter()
        .any(|prefix| leftover.reason.starts_with(prefix))
}

fn one_line(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut line: String = chars
        .by_ref()
        .take(limit)
        .map(|ch| if is_layout_control(ch) { ' ' } else { ch })
        .collect();
    if chars.next().is_some() {
        line.pop();
        line.push('…');
    }
    line
}

pub(super) fn is_layout_control(ch: char) -> bool {
    ch.is_control()
        || matches!(ch, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn write_items(
    text: &mut String,
    heading: &str,
    items: &[&Leftover],
    limit: usize,
    path_chars: usize,
) {
    if items.is_empty() {
        return;
    }
    let _ = writeln!(text, "{heading}");
    for leftover in items.iter().take(limit) {
        let restart = if leftover.restarts_old_service {
            " (possible old-service restart)"
        } else {
            ""
        };
        let _ = writeln!(
            text,
            "  - {}{restart} — {}",
            one_line(&display_path(Path::new(&leftover.item)), path_chars),
            one_line(
                super::kept::display_index_reason(&leftover.reason),
                REASON_CHARS
            )
        );
    }
    if items.len() > limit {
        let _ = writeln!(text, "  - and {} more", items.len() - limit);
    }
}

/// A bounded human summary for both planning and completion.
pub(super) fn leftover_notice(leftovers: &[Leftover], report_path: &Path) -> Option<String> {
    if leftovers
        .iter()
        .all(|item| item.reason == super::kept::NEVER_INDEXED)
    {
        return None;
    }

    let mut programs = Vec::new();
    let mut recovered = Vec::new();
    let mut reset_folders = Vec::new();
    let mut earlier_settings_folders = Vec::new();
    let mut unavailable = Vec::new();
    let mut indexed_again = Vec::new();
    let mut changed_folders = Vec::new();
    let mut empty_parents = Vec::new();
    let mut setup_records = Vec::new();
    let mut folders = BTreeMap::new();
    let mut observations = 0;
    for leftover in leftovers
        .iter()
        .filter(|item| item.reason != super::kept::NEVER_INDEXED)
    {
        if leftover.reason == EMPTY_DEFAULT_PARENT {
            empty_parents.push(leftover);
        } else if leftover.reason == SETUP_AUTHORITY {
            setup_records.push(leftover);
        } else if super::settings_reset::saved_folder_label(&leftover.reason).is_some() {
            reset_folders.push(leftover);
        } else if leftover.reason == super::settings_reset::LEFT_REMOVAL {
            earlier_settings_folders.push(leftover);
        } else if leftover.reason == super::kept::INDEX_STORAGE_CANNOT_REBUILD {
            // Render these together with their complete recovery instruction.
        } else if leftover.reason.starts_with("index storage is unavailable") {
            unavailable.push(leftover);
        } else if super::kept::is_index_note(&leftover.reason) {
            indexed_again.push(leftover);
        } else if leftover
            .reason
            .starts_with("setup will recreate the missing")
            || leftover.reason.starts_with("AIRK is using the new private")
        {
            changed_folders.push(leftover);
        } else if is_recovery(leftover) {
            recovered.push(leftover);
        } else if is_program_or_registration(leftover) {
            programs.push(leftover);
        } else if let Some(folder) = Path::new(&leftover.item)
            .parent()
            .filter(|folder| folder.is_absolute())
        {
            *folders.entry(folder).or_insert(0) += 1;
        } else {
            observations += 1;
        }
    }
    // Keep known restart risks ahead of programs that can only be run manually.
    programs.sort_by_key(|item| !item.restarts_old_service);

    let mut text = super::kept::missing_index_finish_notice(leftovers, "\n");
    if let Some(folders) =
        super::settings_reset::saved_folders_text(reset_folders.into_iter(), "\n")
    {
        text.push_str("AIRK uses new settings.\n");
        text.push_str(&folders);
    }
    write_items(
        &mut text,
        "Earlier settings and indexes kept outside this removal:",
        &earlier_settings_folders,
        FOLDER_LIMIT,
        FOLDER_CHARS,
    );
    write_items(
        &mut text,
        "Earlier AIRK programs, registrations, or possible restart risks",
        &programs,
        PROGRAM_LIMIT,
        ITEM_CHARS,
    );
    write_items(
        &mut text,
        "Setup recovered from an earlier AIRK installation that could not finish",
        &recovered,
        RECOVERY_LIMIT,
        ITEM_CHARS,
    );
    write_items(
        &mut text,
        "Indexes with unavailable storage",
        &unavailable,
        3,
        ITEM_CHARS,
    );
    write_items(
        &mut text,
        "Kept indexes that need attention",
        &indexed_again,
        5,
        ITEM_CHARS,
    );
    write_items(
        &mut text,
        "Cache and log folders",
        &changed_folders,
        2,
        ITEM_CHARS,
    );
    write_items(
        &mut text,
        "Empty folders kept in place",
        &empty_parents,
        FOLDER_LIMIT,
        FOLDER_CHARS,
    );
    write_items(
        &mut text,
        "Setup records kept for recovery",
        &setup_records,
        1,
        FOLDER_CHARS,
    );
    if !folders.is_empty() || observations != 0 {
        text.push_str("Files kept in place and other setup observations\n");
        for (folder, count) in folders.iter().take(FOLDER_LIMIT) {
            let noun = if *count == 1 { "item" } else { "items" };
            let _ = writeln!(
                text,
                "  - {count} {noun} in {} — kept for their original owner and safe to leave.",
                one_line(&display_path(folder), FOLDER_CHARS)
            );
        }
        if folders.len() > FOLDER_LIMIT {
            let _ = writeln!(
                text,
                "  - and {} more folders",
                folders.len() - FOLDER_LIMIT
            );
        }
        if observations != 0 {
            let _ = writeln!(
                text,
                "  - Other setup observations in the report: {observations}."
            );
        }
    }

    let _ = writeln!(
        text,
        "Summary only. Full details: {}",
        report_location(report_path)
    );
    Some(text)
}

fn report_location(report_path: &Path) -> String {
    let path = display_path(report_path);
    if path.chars().count() <= REPORT_PATH_CHARS && !path.chars().any(is_layout_control) {
        path
    } else {
        let name = report_path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let folder = if name == FULL_REPORT || name == "plan.json" {
            "the retained setup operation folder"
        } else {
            "the setup folder inside the service state directory"
        };
        format!("{} in {folder}", one_line(&name, ITEM_CHARS))
    }
}

/// The exact files that a complete [`publish`] leaves in `folder`.
pub(super) fn published(folder: &Path, leftovers: &[Leftover]) -> Vec<(&'static str, String)> {
    if leftovers.is_empty() {
        return Vec::new();
    }
    let mut files = vec![(FULL_REPORT, full_report(leftovers))];
    if let Some(notice) = leftover_notice(leftovers, &folder.join(FULL_REPORT)) {
        files.push((SUMMARY, notice));
    }
    files
}

fn full_report(leftovers: &[Leftover]) -> String {
    let mut report = String::new();
    for item in leftovers {
        let _ = writeln!(
            report,
            "{}: {}",
            display_path(Path::new(&item.item)),
            super::kept::display_index_reason(&item.reason)
        );
        let _ = writeln!(
            report,
            "  restarts_old_service: {}",
            item.restarts_old_service
        );
    }
    report
}

pub(super) fn publish(folder: &Path, leftovers: &[Leftover], receipt_path: &Path) -> Result<()> {
    if leftovers.is_empty() {
        return Ok(());
    }
    let report = full_report(leftovers);
    let report_written = files::write_owner_file(folder, FULL_REPORT, report.as_bytes()).is_ok();
    let written_path = folder.join(FULL_REPORT);
    let report_path = if report_written {
        &written_path
    } else {
        receipt_path
    };
    let Some(mut notice) = leftover_notice(leftovers, report_path) else {
        return Ok(());
    };
    if !report_written {
        notice.insert_str(0, &format!("{REPORT_UNAVAILABLE}\n"));
    }
    // An unavailable diagnostic stream must not change the setup outcome.
    let _ = std::io::Write::write_all(&mut std::io::stderr().lock(), notice.as_bytes());
    if files::write_owner_file(folder, SUMMARY, notice.as_bytes()).is_err() {
        anyhow::bail!(
            "setup_leftover_notice_unavailable: AIRK could not write the leftover summary. Full details: {}",
            report_location(report_path)
        );
    }
    Ok(())
}

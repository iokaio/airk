// SPDX-License-Identifier: Apache-2.0
//! Sizes in words: what a size check found, and which folders AIRK left out
//! because an index was over a size limit.
use super::super::printed::{Shell, line, option};
use airk_core::{
    size_exclusions::{MeasuredFolder, SizeCheck, SizeLimit, SourceSize},
    source_policy::LeftOutFolder,
};
use std::collections::BTreeMap;

pub(super) fn bytes_text(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} bytes");
    }
    let mut size = bytes as f64 / 1024.0;
    let mut unit = "KiB";
    for larger in ["MiB", "GiB", "TiB"] {
        if size < 1024.0 {
            break;
        }
        (size, unit) = (size / 1024.0, larger);
    }
    format!("{size:.1} {unit}")
}

pub(super) fn files_text(files: u64) -> String {
    format!("{files} {}", if files == 1 { "file" } else { "files" })
}

/// One folder of a list, spelled as the index spells it.
struct Row {
    path: String,
    source_bytes: u64,
    files: u64,
}

/// The folder two levels above and the name of `path`. Folders that agree in
/// both, such as `runs/1/logs` and `runs/2/logs`, share one line.
fn kind_of(path: &str) -> Option<(&str, &str)> {
    let (parent, name) = path.rsplit_once('/')?;
    let (above, last) = parent.rsplit_once('/').unwrap_or(("", parent));
    // `@alias` is a source folder and not a folder in one.
    (!(above.is_empty() && last.starts_with('@'))).then_some((above, name))
}

/// The lines of a list, in its order. Folders of one kind stand together where
/// the first of them was.
fn rows_text(rows: &[Row], up_to: &str) -> String {
    let mut lines: Vec<Vec<&Row>> = Vec::new();
    let mut found = BTreeMap::new();
    for row in rows {
        let line = match kind_of(&row.path) {
            Some(kind) => *found.entry(kind).or_insert(lines.len()),
            None => lines.len(),
        };
        if line == lines.len() {
            lines.push(Vec::new());
        }
        lines[line].push(row);
    }
    lines
        .into_iter()
        .map(|rows| {
            let bytes = rows
                .iter()
                .fold(0, |sum: u64, row| sum.saturating_add(row.source_bytes));
            let files = rows
                .iter()
                .fold(0, |sum: u64, row| sum.saturating_add(row.files));
            let named = match (kind_of(&rows[0].path), rows.len()) {
                (Some((above, name)), 2..) => format!(
                    "{name}/ in {} subfolders{}",
                    rows.len(),
                    if above.is_empty() {
                        String::new()
                    } else {
                        format!(" of {above}/")
                    }
                ),
                _ => format!("{}/", rows[0].path),
            };
            format!(
                "    {named} ({up_to}{}, {up_to}{})\n",
                bytes_text(bytes),
                files_text(files),
            )
        })
        .collect()
}

/// The folders that AIRK left out, one line for each kind.
pub(super) fn left_out_rows<'a>(folders: impl IntoIterator<Item = &'a LeftOutFolder>) -> String {
    let rows: Vec<_> = folders
        .into_iter()
        .map(|folder| Row {
            path: folder.path.clone(),
            source_bytes: folder.source_bytes,
            files: folder.files,
        })
        .collect();
    rows_text(&rows, "")
}

/// What an index may hold at most against one limit.
pub(super) fn limit_text(limit: SizeLimit, allowed: u64) -> String {
    match limit {
        SizeLimit::SourceBytes => bytes_text(allowed),
        SizeLimit::ExtractedBytes => format!("{} of extracted text", bytes_text(allowed)),
        SizeLimit::Files => files_text(allowed),
    }
}

/// What a size check is asked about.
pub(super) enum Reviewed<'a> {
    /// A folder that is not indexed yet.
    NewFolder(Shell),
    /// An index with other exclusions than now. This spells its folders.
    Index(&'a dyn Fn(&MeasuredFolder) -> String),
}

/// What a size check found, and what follows from it.
pub(super) fn size_text(check: &SizeCheck, of: &Reviewed) -> String {
    let sized = |size: &SourceSize| {
        format!(
            "{} in {}",
            bytes_text(size.source_bytes),
            files_text(size.files)
        )
    };
    let allowed = |size: &SourceSize| {
        format!(
            "{} and {}",
            bytes_text(size.source_bytes),
            files_text(size.files)
        )
    };
    let rows = |folders: &[MeasuredFolder], up_to: &str| {
        let rows: Vec<_> = folders
            .iter()
            .map(|folder| Row {
                path: match of {
                    Reviewed::NewFolder(_) => folder.path.clone(),
                    Reviewed::Index(spell) => spell(folder),
                },
                source_bytes: folder.source_bytes,
                files: folder.files,
            })
            .collect();
        rows_text(&rows, up_to)
    };
    let largest_text = |largest: &[MeasuredFolder], up_to: &str| {
        if largest.is_empty() {
            return String::new();
        }
        format!("  Its largest subfolders are:\n{}", rows(largest, up_to))
    };
    match check {
        SizeCheck::Fits { limits, measured } => format!(
            "  Size{}: at most {}. The limits are {}.\n  A third limit, on the extracted text, is checked only while indexing.\n",
            match of {
                Reviewed::NewFolder(_) => "",
                Reviewed::Index(_) => " after this change",
            },
            sized(measured),
            allowed(limits),
        ),
        SizeCheck::Over {
            limits,
            measured,
            suggested,
            fits_after,
            largest,
        } => {
            let shell = match of {
                Reviewed::NewFolder(shell) => *shell,
                Reviewed::Index(_) => {
                    let text = format!(
                        "  Size after this change: {}. The limits are {}, so the next update would fail.\n",
                        sized(measured),
                        allowed(limits),
                    );
                    return text
                        + &if *fits_after {
                            format!("  AIRK would then leave out by itself:\n{}", rows(suggested, ""))
                        } else {
                            format!(
                                "  Leaving out more subfolders is not enough. Leave out more yourself with --exclude.\n{}",
                                largest_text(largest, "")
                            )
                        };
                }
            };
            let mut text = format!(
                "  Size: {}. The limits are {}, so indexing this folder would fail.\n",
                sized(measured),
                allowed(limits),
            );
            if *fits_after {
                text.push_str("  The rest is within these limits without:\n");
                text.push_str(&rows(suggested, ""));
                text.push_str("  If you leave out nothing, the first indexing stops, and AIRK then tries to leave out enough subfolders by itself.\n");
                // An option is printed only if this command takes it back.
                let (mut options, mut others) = (Vec::new(), String::new());
                for folder in suggested {
                    let path = format!("{}/", folder.path);
                    let own = option("--exclude", path.as_str());
                    if super::folder::setup_exclusion(&path).is_ok() && line(&own, shell).is_ok() {
                        options.extend(own);
                    } else {
                        others.push_str(&format!("    {path}\n"));
                    }
                }
                if !options.is_empty()
                    && let Ok(words) = line(&options, shell)
                {
                    text.push_str(&format!(
                        "  To leave that out now, run the command again and add:\n    {words}\n"
                    ));
                }
                if !others.is_empty() {
                    text.push_str(&format!(
                        "  --exclude does not take these names. Leave them out in Admin when you add the folder there:\n{others}"
                    ));
                }
            } else {
                text.push_str(
                    "  Leaving out subfolders is not enough here. A new folder can leave out at most 64 paths. Add a smaller folder instead, or leave out files with --exclude.\n",
                );
                text.push_str(&largest_text(largest, ""));
            }
            text
        }
        SizeCheck::Incomplete {
            limits,
            measured,
            largest,
        } => {
            let mut text = format!(
                "  Size: AIRK ran out of time, so it cannot say whether this folder is within the limits of {}{}.\n",
                allowed(limits),
                match of {
                    Reviewed::NewFolder(_) => "",
                    Reviewed::Index(_) => " after this change",
                },
            );
            if let Some(measured) = measured {
                text.push_str(&format!("  It holds up to {}.\n", sized(measured)));
            }
            text.push_str(&largest_text(largest, "up to "));
            text.push_str(match of {
                Reviewed::NewFolder(_) => {
                    "  If indexing fails because of the size, leave out subfolders with --exclude.\n"
                }
                Reviewed::Index(_) => {
                    "  If the next update fails because of the size, AIRK leaves out subfolders by itself if that is enough.\n"
                }
            });
            text
        }
        SizeCheck::Unavailable {} => {
            "  Size: AIRK could not measure this folder. If it is over a size limit, indexing fails.\n"
                .to_owned()
        }
    }
}

#[cfg(test)]
pub(super) mod tests;

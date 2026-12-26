// SPDX-License-Identifier: Apache-2.0
//! Generated files, which a program wrote by itself, such as logs: the options
//! that choose what AIRK does with them, and what it says about them.
use super::{
    super::printed::{Shell, line, option},
    Folder, Native,
    folder::{place, spelled},
    index, refused,
    sizes::{bytes_text, files_text, left_out_rows},
};
use crate::contract::reply::CliFailure;
use airk_core::{
    catalog_management::CatalogSource,
    catalog_setup::{SetupGeneratedFiles, SetupGeneratedFilesSelection, SetupKeptSelection},
    catalog_source_draft::SourceMutationSelection,
    generated_files::{
        FolderClass, FolderPlace, FolderReason, GeneratedFilesChoices, GeneratedFilesState,
        GeneratedFilesStatus, JudgedSummary, KeptFolders, OneFolder,
    },
    index_catalog::{IndexId, SourceRootId},
    service::{ControlMethod, ControlResponse},
    source_policy::{LeftOutFolder, PolicyChange, SourcePolicy},
};
use serde_json::{Value, json};

/// How the first line about these files explains them.
const WHAT: &str = "files that a program wrote by itself, such as logs";
const KEEP: &str = "--keep-generated";
const STOP_KEEPING: &str = "--stop-keeping-generated";

/// What `folder add` and `folder edit` both take.
#[derive(Clone, Debug, Default, clap::Args)]
pub(super) struct GeneratedOptions {
    /// Leave out generated files: files that a program wrote by itself, such as logs. A new folder starts with on.
    #[arg(long, value_parser = ["on", "off"])]
    leave_out_generated: Option<String>,
    /// Index the generated files of this directory (repeatable). 'runs/*/logs/' stands for every logs directory in a subfolder of runs.
    #[arg(long, value_name = "DIRECTORY")]
    keep_generated: Vec<String>,
}

impl GeneratedOptions {
    pub(super) fn given(&self) -> bool {
        self.leave_out_generated.is_some() || !self.keep_generated.is_empty()
    }

    fn on(&self) -> Option<bool> {
        self.leave_out_generated.as_ref().map(|on| on == "on")
    }

    /// The options as they were typed, for the digest of the change.
    pub(super) fn typed(&self) -> Value {
        json!({"leave_out": self.leave_out_generated, "keep": self.keep_generated})
    }

    /// The choice that a new folder starts with.
    pub(super) fn setup(&self) -> Result<Option<SetupGeneratedFilesSelection>, CliFailure> {
        if !self.given() {
            return Ok(None);
        }
        let kept = self.keep_generated.iter().map(|path| {
            Ok(SetupKeptSelection {
                root: None,
                place: parsed(KEEP, path)?,
            })
        });
        Ok(Some(SetupGeneratedFilesSelection {
            on: self.on().unwrap_or(true),
            kept: kept.collect::<Result<_, CliFailure>>()?,
        }))
    }

    /// The change of an existing folder. Every path is checked before AIRK is
    /// asked for anything.
    pub(super) fn edit(&self, stop: &[String]) -> Result<GeneratedEdit, CliFailure> {
        let checked = |name, paths: &[String]| {
            for path in paths {
                parsed(name, path)?;
            }
            Ok::<_, CliFailure>(paths.to_vec())
        };
        Ok(GeneratedEdit {
            on: self.on(),
            keep: checked(KEEP, &self.keep_generated)?,
            stop: checked(STOP_KEEPING, stop)?,
        })
    }
}

/// One change of the choice about generated files.
pub(super) struct GeneratedEdit {
    on: Option<bool>,
    keep: Vec<String>,
    stop: Vec<String>,
}

/// `path` as one directory, or as the directories of one name in the subfolders
/// of another. That is a `*` before the last name.
fn parsed(name: &str, path: &str) -> Result<FolderPlace, CliFailure> {
    let folder = path.strip_suffix('/').unwrap_or(path);
    let (above, last) = folder.rsplit_once('/').unwrap_or(("", folder));
    let parent = match above {
        "*" => Some(""),
        above => above.strip_suffix("/*"),
    };
    let literal = |text: &str| match spelled(name, text) {
        // `.` is the source folder, which is no place for one kind of files.
        Ok(literal) if literal != "." && !literal.contains(['*', '?']) => Ok(literal.to_owned()),
        _ => Err(CliFailure::usage(
            "invalid_location",
            &format!(
                "{name} takes one directory inside the folder, or one * before the last name, as in runs/*/logs/."
            ),
        )),
    };
    Ok(match parent {
        Some("") => FolderPlace::class("", literal(last)?),
        Some(parent) => FolderPlace::class(literal(parent)?, literal(last)?),
        None => FolderPlace::folder(literal(folder)?),
    })
}

fn kept_place(
    sources: &[CatalogSource],
    name: &str,
    path: &str,
) -> Result<KeptFolders, CliFailure> {
    let (root, place) = match parsed(name, path)? {
        FolderPlace::Folder(OneFolder { path }) => {
            let (root, path) = place(sources, &path)?;
            (root, FolderPlace::folder(path))
        }
        FolderPlace::Class(FolderClass { parent, name }) => {
            let above = if parent.is_empty() { "." } else { &parent };
            let (root, parent) = place(sources, above)?;
            (root, FolderPlace::class(parent, name))
        }
    };
    Ok(place.in_root(root))
}

impl GeneratedEdit {
    /// The whole choice after this change. It starts from the present one.
    pub(super) fn selection(
        &self,
        native: &dyn Native,
        folder: &Folder,
        sources: &[CatalogSource],
    ) -> Result<SourceMutationSelection, CliFailure> {
        let response = native.ask(ControlMethod::CatalogPolicyStatus {
            index_id: folder.id,
        })?;
        let ControlResponse::CatalogPolicyStatus { snapshot, .. } = response else {
            return Err(super::refusal(&response));
        };
        let saved = snapshot.and_then(|snapshot| snapshot.policy.generated_files);
        let on = match (self.on, &saved) {
            (Some(on), _) => on,
            (None, Some(saved)) => saved.on,
            // Without a choice, the index itself says whether it leaves them out.
            (None, None) => {
                if index::generated_files_state(native, folder)? == GeneratedFilesState::Suggested {
                    return Err(refused(
                        "generated_files_not_left_out",
                        "AIRK indexes all generated files of this folder, so there is nothing to keep. To leave them out except for this directory, add --leave-out-generated on.",
                    )
                    .with_hint(&format!("airk index status --in {}", folder.id)));
                }
                true
            }
        };
        let mut kept = saved
            .as_ref()
            .map_or_else(Vec::new, |saved| saved.kept.clone());
        for path in &self.stop {
            let gone = kept_place(sources, STOP_KEEPING, path)?;
            let before = kept.len();
            kept.retain(|kept| *kept != gone);
            if kept.len() == before {
                return Err(refused(
                    "location_not_found",
                    "A directory given with --stop-keeping-generated is not one whose generated files you keep. Write it as the index status shows it.",
                )
                .with_hint(&format!("airk index status --in {}", folder.id)));
            }
        }
        for path in &self.keep {
            kept.push(kept_place(sources, KEEP, path)?);
        }
        let choices = GeneratedFilesChoices::new(on, kept);
        let same = match &saved {
            Some(saved) => *saved == choices,
            // An index without a choice can leave them out by itself. If it does
            // not say so now, the change is reviewed like any other.
            None => {
                choices.on
                    && choices.kept.is_empty()
                    && index::generated_files_state(native, folder)
                        .is_ok_and(|state| state == GeneratedFilesState::On)
            }
        };
        if same {
            return Err(refused(
                "generated_files_unchanged",
                "AIRK already does this with the generated files of this folder. Nothing was changed.",
            )
            .with_hint(&format!("airk index status --in {}", folder.id)));
        }
        Ok(SourceMutationSelection::ChooseGeneratedFiles {
            on: choices.on,
            kept: choices.kept,
        })
    }
}

/// A path of a source folder as the index spells it.
fn indexed(alias: Option<&str>, path: &str) -> String {
    match alias {
        Some(alias) if path.is_empty() => format!("@{alias}"),
        Some(alias) => format!("@{alias}/{path}"),
        None => path.to_owned(),
    }
}

/// A place as `--keep-generated` takes it.
fn as_option(alias: Option<&str>, place: &FolderPlace) -> String {
    let path = match place {
        FolderPlace::Folder(OneFolder { path }) => format!("{path}/"),
        FolderPlace::Class(FolderClass { parent, name }) if parent.is_empty() => {
            format!("*/{name}/")
        }
        FolderPlace::Class(FolderClass { parent, name }) => format!("{parent}/*/{name}/"),
    };
    indexed(alias, &path)
}

/// A place in words. `subfolders` says how many of them, or that it is all.
fn place_text(alias: Option<&str>, place: &FolderPlace, subfolders: &str) -> String {
    match place {
        FolderPlace::Folder(OneFolder { path }) => format!("{}/", indexed(alias, path)),
        FolderPlace::Class(FolderClass { parent, name }) => {
            let parent = indexed(alias, parent);
            if parent.is_empty() {
                format!("{name}/ in {subfolders}")
            } else {
                format!("{name}/ in {subfolders} of {parent}/")
            }
        }
    }
}

fn total_text(found: &JudgedSummary) -> String {
    format!(
        "{} ({}) in {} {}",
        files_text(found.files),
        bytes_text(found.source_bytes),
        found.total_folders,
        if found.total_folders == 1 {
            "folder"
        } else {
            "folders"
        }
    )
}

fn found_rows(found: &JudgedSummary) -> String {
    let mut text = String::new();
    for row in &found.places {
        text.push_str(&format!(
            "    {} ({}, {}{})\n",
            place_text(
                row.alias.as_deref(),
                &row.place,
                &format!("{} subfolders", row.folders)
            ),
            bytes_text(row.source_bytes),
            files_text(row.files),
            match row.reason {
                FolderReason::GeneratedFiles => "",
                FolderReason::PythonPackages => ", installed Python packages",
            }
        ));
    }
    if found.truncated {
        text.push_str("    and other folders that are not listed here\n");
    }
    text
}

/// What the review of a new folder says about its generated files.
pub(super) fn setup_text(status: &GeneratedFilesStatus, shell: Shell) -> String {
    if status.state == GeneratedFilesState::Off {
        return format!("  Generated files: indexed. These are {WHAT}.\n");
    }
    let mut text = String::new();
    if !status.kept.is_empty() {
        text.push_str("  Generated files kept in the index:\n");
        text.push_str(&kept_rows(status));
    }
    let Some(found) = &status.left_out else {
        return text;
    };
    text.push_str(&format!(
        "  Generated files left out: {}\n    These are {WHAT}.\n{}",
        total_text(found),
        found_rows(found)
    ));
    // The option is printed only if this command takes it back.
    let keep = found.places.iter().find_map(|row| {
        let path = as_option(row.alias.as_deref(), &row.place);
        parsed(KEEP, &path).ok()?;
        line(&option(KEEP, path), shell).ok()
    });
    if let Some(keep) = keep {
        text.push_str(&format!(
            "    To keep some of them, run the command again and add, for example: {keep}\n"
        ));
    }
    text.push_str("    To index them all, add: --leave-out-generated off\n");
    text
}

/// The choice in the review of a new folder that AIRK could not look through.
pub(super) fn unmeasured_text(chosen: &SetupGeneratedFiles) -> String {
    if !chosen.on {
        return format!("  Generated files: indexed. These are {WHAT}.\n");
    }
    let rows = chosen
        .kept
        .iter()
        .map(|kept| format!("    {}\n", place_text(None, &kept.place, "every subfolder")))
        .collect::<String>();
    format!("  Generated files kept in the index:\n{rows}")
}

fn kept_rows(status: &GeneratedFilesStatus) -> String {
    status
        .kept
        .iter()
        .map(|kept| {
            let place = place_text(kept.alias.as_deref(), &kept.place, "every subfolder");
            format!("    {place}\n")
        })
        .collect()
}

/// What an index status says about generated files, and what the user can do.
pub(super) fn status_text(id: IndexId, status: &GeneratedFilesStatus) -> String {
    let mut text = String::new();
    match status.state {
        GeneratedFilesState::Suggested => {
            let Some(found) = &status.suggested else {
                return text;
            };
            text.push_str(&format!(
                "  Suggestion: leave out {} with {WHAT}\n{}    To leave them out: airk folder edit {id} --leave-out-generated on --preview\n    To index them and end this suggestion: airk folder edit {id} --leave-out-generated off --preview\n",
                total_text(found),
                found_rows(found),
            ));
            return text;
        }
        GeneratedFilesState::Off => text.push_str(&format!(
            "  Generated files: indexed, as you chose\n    To leave them out: airk folder edit {id} --leave-out-generated on --preview\n"
        )),
        GeneratedFilesState::On if status.pending => text.push_str(
            "  Generated files: AIRK shows what it leaves out after the next complete check of the folder\n",
        ),
        GeneratedFilesState::On => {}
    }
    if let Some(found) = &status.left_out {
        text.push_str(&format!(
            "  Generated files left out: {}\n    These are {WHAT}.\n{}    To keep some of them: airk folder edit {id} --keep-generated <directory> --preview\n",
            total_text(found),
            found_rows(found),
        ));
    }
    if !status.kept.is_empty() {
        text.push_str(&format!(
            "  {}:\n{}    To take one back: airk folder edit {id} --stop-keeping-generated <directory> --preview\n",
            if status.state == GeneratedFilesState::Off {
                "Kept when you leave out generated files again"
            } else {
                "Generated files kept in the index"
            },
            kept_rows(status),
        ));
    }
    text
}

/// The reviewed choice for the folder `name`. `spell` names a path of a source
/// folder, and `found` is what the measurement of this choice found.
pub(super) fn choice_text(
    name: &str,
    before: Option<&SourcePolicy>,
    choices: &GeneratedFilesChoices,
    found: Option<&GeneratedFilesStatus>,
    spell: &dyn Fn(SourceRootId, &str) -> String,
) -> String {
    let mut text = format!(
        "Choose what AIRK does with the generated files of folder {name}. These are {WHAT}. Your files stay.\n  Generated files: {}\n",
        if choices.on { "left out" } else { "indexed" }
    );
    let saved = before
        .and_then(|policy| policy.generated_files.as_ref())
        .map_or(&[][..], |saved| &saved.kept);
    let rows = |title: &str, places: Vec<&KeptFolders>| {
        if places.is_empty() {
            return String::new();
        }
        let rows = places.into_iter().map(|kept| {
            let place = match kept.place() {
                FolderPlace::Folder(OneFolder { path }) => {
                    format!("{}/", spell(kept.root(), &path))
                }
                FolderPlace::Class(FolderClass { parent, name }) if parent.is_empty() => {
                    match spell(kept.root(), "").as_str() {
                        "." => format!("{name}/ in every subfolder"),
                        root => format!("{name}/ in every subfolder of {root}/"),
                    }
                }
                FolderPlace::Class(FolderClass { parent, name }) => {
                    format!(
                        "{name}/ in every subfolder of {}/",
                        spell(kept.root(), &parent)
                    )
                }
            };
            format!("    {place}\n")
        });
        format!("  {title}:\n{}", rows.collect::<String>())
    };
    let is = |list: &[KeptFolders], kept: &KeptFolders| list.contains(kept);
    let excluded = before.map_or_else(Vec::new, |before| still_excluded(before, choices));
    let (still, new): (Vec<_>, Vec<_>) = choices.kept.iter().partition(|kept| is(saved, kept));
    let gone = saved.iter().filter(|kept| !is(&choices.kept, kept));
    let when_on = |on: &'static str, off: &'static str| if choices.on { on } else { off };
    text.push_str(&rows(
        when_on(
            "Kept in the index from now on",
            "Kept when you leave out generated files again",
        ),
        new,
    ));
    text.push_str(&rows("Kept as before", still));
    text.push_str(&rows("Not kept any more", gone.collect()));
    for (root, path, rule) in excluded {
        text.push_str(&format!(
            "  Note: {}/ stays out of the index, because you excluded {}\n",
            spell(root, &path),
            spell(root, &rule)
        ));
    }
    let taken = before.map_or_else(Vec::new, |before| taken_back(before, choices));
    if !taken.is_empty() {
        text.push_str(&format!(
            "  Indexed again, although AIRK left this out because of the size of the folder:\n{}",
            left_out_rows(&taken)
        ));
    }
    if let Some(found) = found.and_then(|status| status.left_out.as_ref()) {
        text.push_str(&format!(
            "  Left out then: {}\n{}",
            total_text(found),
            found_rows(found)
        ));
    }
    text.push_str("  AIRK then updates the index.\n");
    text
}

/// Every kept folder with the exclusion of the user that holds it. That exclusion
/// wins.
fn still_excluded(
    before: &SourcePolicy,
    choices: &GeneratedFilesChoices,
) -> Vec<(SourceRootId, String, String)> {
    let folders = choices.kept.iter().filter_map(|kept| match kept.place() {
        FolderPlace::Folder(OneFolder { path }) => Some((kept.root(), path)),
        FolderPlace::Class(_) => None,
    });
    folders
        .filter_map(|(root, path)| {
            let rule = before.denies.iter().find(|rule| {
                rule.size.is_none()
                    && rule.source_root_id == root
                    && FolderPlace::folder(rule.path.as_str())
                        .in_root(root)
                        .covers(&path)
            })?;
            Some((root, path, rule.path.clone()))
        })
        .collect()
}

/// The size exclusions that this choice takes back, because a kept folder meets
/// them.
fn taken_back(before: &SourcePolicy, choices: &GeneratedFilesChoices) -> Vec<LeftOutFolder> {
    let change = PolicyChange::ChooseGeneratedFiles {
        choices: choices.clone(),
    };
    let after = (before.identity())
        .and_then(|digest| before.preview_change(digest, change))
        .map(|preview| preview.after);
    let Ok(after) = after else {
        return Vec::new();
    };
    before
        .denies
        .iter()
        .filter(|rule| !after.denies.iter().any(|kept| kept.rule_id == rule.rule_id))
        .filter_map(|rule| LeftOutFolder::of(before, rule))
        .collect()
}

#[cfg(test)]
mod tests;

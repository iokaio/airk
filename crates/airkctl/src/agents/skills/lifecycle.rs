// SPDX-License-Identifier: Apache-2.0
//! Review and publish one installed release stub under a pinned physical skill home.
use super::{
    catalog::{Activity, RELEASE},
    journal::{self, Image, Journal, Receipt},
};
use airk_core::workbench_skills::{SkillAction, SkillChange, SkillFailure, SkillRow, SkillStatus};
use airk_ipc::endpoint;
use airk_process::directory::OpenedDirectory;
use anyhow::{Context, Result, ensure};
use std::{ffi::OsStr, io::Write, path::Path};

const STUB: &str = "SKILL.md";

struct View {
    row: SkillRow,
    live: Option<Image>,
    restore: Option<Image>,
}

fn matches_entry(dir: &OpenedDirectory, name: &OsStr, expected: &Image) -> bool {
    let verify = || -> Result<bool> {
        let file = dir.open_regular_file(name)?;
        endpoint::require_private_metadata_handle(&file)?;
        #[cfg(windows)]
        dir.require_default_stream(name, &file)?;
        expected.same(&file, &journal::read_text(&file, 8192)?)
    };
    verify().unwrap_or(false)
}

fn displaced(home: &Path, record: &Receipt) -> Result<bool> {
    let Some(previous) = &record.previous else {
        return Ok(true);
    };
    let stage = home.join(format!(".airk-stage-{}", record.transaction));
    let Some(dir) = journal::folder(&stage, false)? else {
        return Ok(false);
    };
    endpoint::require_private_directory_handle(dir.as_file())?;
    let name = OsStr::new(if cfg!(windows) { "before" } else { "prepared" });
    Ok(matches_entry(&dir, name, previous))
}

fn observe(home: &Path, activity: &Activity, journal: &Journal) -> Result<View> {
    let path = home.join(&activity.id);
    let dir = journal::folder(&path, false)?;
    let last = journal.records.last();
    let mut live = None;
    let mut restore = None;
    let mut detail = None;
    let mut stamp = String::new();
    let status = match (&dir, last) {
        (None, None) => SkillStatus::Absent,
        (None, Some(record)) if record.previous.is_none() && journal.records.len() == 1 => {
            SkillStatus::Absent
        }
        (None, Some(_)) => SkillStatus::LocallyModified,
        (Some(_), None) => SkillStatus::Unmanaged,
        (Some(dir), Some(record)) => {
            let object = journal::object(dir.as_file())?;
            stamp.push_str(&object);
            if object != record.directory {
                SkillStatus::Unmanaged
            } else {
                endpoint::require_private_directory_handle(dir.as_file())?;
                let extra =
                    std::fs::read_dir(&path)?.try_fold(false, |found, entry| -> Result<bool> {
                        let name = entry?.file_name();
                        Ok(found
                            || (name != STUB
                                && !journal.records.iter().any(|r| {
                                    r.retained.as_deref().map(OsStr::new) == Some(name.as_os_str())
                                })))
                    })?;
                let observed = journal::folder(&path, false)?
                    .context("Skill directory moved during inspection")?;
                ensure!(
                    observed.identity()? == dir.identity()?,
                    "Skill directory changed during inspection"
                );
                let unsafe_file = |error: anyhow::Error| {
                    SkillFailure::refused(
                        "workbench_skill_unsafe_target",
                        format!("Cannot verify the skill file's identity and access: {error:#}"),
                    )
                };
                let file = journal::optional(dir.open_regular_file(OsStr::new(STUB)))
                    .map_err(unsafe_file)?;
                if extra {
                    detail = Some(
                        "This directory contains additional files. AIRK preserved them.".into(),
                    );
                    SkillStatus::LocallyModified
                } else if let Some(file) = file {
                    endpoint::require_private_metadata_handle(&file).map_err(unsafe_file)?;
                    #[cfg(windows)]
                    dir.require_default_stream(OsStr::new(STUB), &file)
                        .map_err(|error| unsafe_file(error.into()))?;
                    let bytes = journal::read_text(&file, 8192)?;
                    stamp.push_str(&journal::digest(bytes.as_bytes()));
                    let mut status = SkillStatus::LocallyModified;
                    for image in record.installed.iter().chain(record.previous.iter()) {
                        if image.same(&file, &bytes)? {
                            let installed = record.installed.as_ref() == Some(image);
                            if installed && !displaced(home, record).unwrap_or(false) {
                                detail = Some(format!(
                                    "The displaced version could not be verified. Inspect {} before making further changes.",
                                    home.join(format!(".airk-stage-{}", record.transaction))
                                        .display()
                                ));
                                break;
                            }
                            live = Some(image.clone());
                            if installed {
                                restore = record.previous.clone();
                            }
                            status = if bytes == activity.stub() && image.release == RELEASE {
                                SkillStatus::Current
                            } else {
                                SkillStatus::Outdated
                            };
                            break;
                        }
                    }
                    status
                } else if record.installed.is_none() {
                    let retained = record
                        .retained
                        .as_deref()
                        .context("Missing removal record")?;
                    let file = dir.open_regular_file(OsStr::new(retained))?;
                    let previous = record.previous.as_ref().context("Missing removal image")?;
                    if previous.same(&file, &journal::read_text(&file, 8192)?)? {
                        restore = Some(previous.clone());
                        SkillStatus::Removed
                    } else {
                        SkillStatus::LocallyModified
                    }
                } else {
                    SkillStatus::LocallyModified
                }
            }
        }
    };
    let mut actions = match status {
        SkillStatus::Absent | SkillStatus::Removed => vec![SkillAction::Install],
        SkillStatus::Current => vec![SkillAction::Remove],
        SkillStatus::Outdated => vec![SkillAction::Update, SkillAction::Remove],
        _ => Vec::new(),
    };
    if restore.is_some() {
        actions.push(SkillAction::Restore);
    }
    let revision = journal::digest(&serde_json::to_vec(&(
        path.to_str(),
        journal::anchor(home)?,
        last,
        status,
        stamp,
        RELEASE,
        activity.stub(),
    ))?);
    Ok(View {
        row: SkillRow {
            skill: activity.id.clone(),
            activity: activity.name.clone(),
            topic: activity.topic.clone(),
            release: RELEASE.into(),
            installed_release: live.as_ref().map(|image| image.release.clone()),
            status,
            revision,
            actions,
            detail,
        },
        live,
        restore,
    })
}

pub(super) fn inspect(state: &Path, home: &Path, activity: &Activity) -> Result<SkillRow> {
    let journal = Journal::open(state, &home.join(&activity.id), false)?;
    Ok(observe(home, activity, &journal)?.row)
}

fn stage(dir: &OpenedDirectory, name: &str, bytes: String, release: String) -> Result<Image> {
    let mut file = endpoint::create_private_file_at(dir, OsStr::new(name))?;
    file.write_all(bytes.as_bytes())?;
    file.sync_all()?;
    let image = Image::capture(&file, bytes, release)?;
    drop(file);
    dir.sync_all()?;
    Ok(image)
}

pub(super) fn apply(
    state: &Path,
    home: &Path,
    activity: &Activity,
    change: &SkillChange,
) -> Result<()> {
    apply_with(state, home, activity, change, || Ok(()))
}

fn validate_change(row: &SkillRow, change: &SkillChange) -> Result<()> {
    if row.revision != change.expected_revision {
        return Err(SkillFailure::refused(
            "workbench_skill_revision_changed",
            "Skill revision changed. Review the target again.",
        )
        .into());
    }
    if !row.actions.contains(&change.action) {
        let code = match row.status {
            SkillStatus::Unmanaged => "workbench_skill_unmanaged",
            SkillStatus::LocallyModified => "workbench_skill_modified",
            SkillStatus::Unavailable => "workbench_skill_unavailable",
            _ => "workbench_skill_action_unavailable",
        };
        return Err(SkillFailure::refused(
            code,
            row.detail
                .clone()
                .unwrap_or_else(|| format!("The {:?} skill refuses this action.", row.status)),
        )
        .into());
    }
    Ok(())
}

pub(super) fn apply_with(
    state: &Path,
    home: &Path,
    activity: &Activity,
    change: &SkillChange,
    before_publication: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let path = home.join(&activity.id);
    let reviewed = inspect(state, home, activity)?;
    validate_change(&reviewed, change)?;
    let journal = Journal::open(state, &path, true)?;
    let before = observe(home, activity, &journal)?;
    validate_change(&before.row, change)?;
    let home_dir = journal::folder(home, true)?.context("Skill home is unavailable")?;
    let tx = journal::nonce()?;
    let hidden = format!(".airk-stage-{tx}");
    let present = journal::optional(home_dir.open_child(OsStr::new(&activity.id)))?;
    let absent = before.row.status == SkillStatus::Absent;
    ensure!(
        present.is_none() == absent,
        "Skill directory changed while preparing the operation"
    );
    let dir = match present {
        Some(dir) => dir,
        None => endpoint::create_root_at(&home_dir, OsStr::new(&hidden))?,
    };
    endpoint::require_private_directory_handle(dir.as_file())?;
    let key = journal::object(dir.as_file())?;
    if !absent {
        ensure!(
            journal.records.last().is_some_and(|r| r.directory == key),
            "Skill directory identity changed"
        );
    }
    let retained = (change.action == SkillAction::Remove).then(|| format!(".airk-removed-{tx}"));
    let destination = match change.action {
        SkillAction::Remove => None,
        SkillAction::Restore => {
            let previous = before.restore.context("No verified previous version")?;
            Some((previous.bytes, previous.release))
        }
        SkillAction::Install | SkillAction::Update => Some((activity.stub(), RELEASE.into())),
    };
    let transaction = if before.live.is_some() && destination.is_some() {
        Some(endpoint::create_root_at(&home_dir, OsStr::new(&hidden))?)
    } else {
        None
    };
    let fresh = if let Some((bytes, release)) = destination {
        let (parent, name) = if let Some(tx_dir) = &transaction {
            (tx_dir, "prepared")
        } else if absent {
            (&dir, STUB)
        } else {
            (&dir, hidden.as_str())
        };
        Some(stage(parent, name, bytes, release)?)
    } else {
        None
    };
    let receipt = Receipt {
        schema: "airk.agent-skill-receipt/1".into(),
        sequence: journal.records.len() as u32 + 1,
        target: path.to_str().context("Non-UTF-8 target")?.into(),
        directory: key,
        transaction: tx,
        previous: before.live,
        installed: fresh,
        retained,
    };
    let recovery_path = if let Some(name) = &receipt.retained {
        path.join(name)
    } else if absent || transaction.is_some() {
        home.join(&hidden)
    } else {
        path.join(&hidden)
    };
    let publish = || -> Result<()> {
        journal.append(&receipt)?;
        if let Some(previous) = &receipt.previous {
            let original = dir.open_regular_file(OsStr::new(STUB))?;
            ensure!(
                previous.same(&original, &journal::read_text(&original, 8192)?)?,
                "The skill changed before publication"
            );
            drop(original);
        }
        before_publication()?;
        if absent {
            drop(dir);
            home_dir.publish_file(OsStr::new(&hidden), OsStr::new(&activity.id), false)?;
        } else if let Some(retained) = &receipt.retained {
            dir.publish_file(OsStr::new(STUB), OsStr::new(retained), false)?;
            if !matches_entry(
                &dir,
                OsStr::new(retained),
                receipt.previous.as_ref().context("Missing original")?,
            ) {
                dir.publish_file(OsStr::new(retained), OsStr::new(STUB), false)?;
                anyhow::bail!("Concurrent skill edit preserved. Review the target again.");
            }
            dir.sync_all()?;
        } else if let Some(tx_dir) = &transaction {
            let transaction_path = home.join(&hidden);
            super::super::config::exchange_retaining_original(
                &dir,
                tx_dir,
                OsStr::new(STUB),
                &path.join(STUB),
                &transaction_path.join("prepared"),
                &transaction_path.join("before"),
            )?;
            let backup = if cfg!(windows) { "before" } else { "prepared" };
            let expected = receipt.previous.as_ref().context("Missing original")?;
            if !matches_entry(tx_dir, OsStr::new(backup), expected) {
                // Return the displaced user's object only to an empty name. If an
                // editor supplied yet another version, preserve every object.
                let held = OsStr::new("candidate");
                dir.publish_new_to(OsStr::new(STUB), tx_dir, held)?;
                let ours = receipt
                    .installed
                    .as_ref()
                    .is_some_and(|image| matches_entry(tx_dir, held, image));
                let from = if ours { OsStr::new(backup) } else { held };
                tx_dir.publish_new_to(from, &dir, OsStr::new(STUB))?;
                tx_dir.sync_all()?;
                dir.sync_all()?;
                anyhow::bail!(
                    "Concurrent edit preserved. Review {} and {}.",
                    path.display(),
                    transaction_path.display()
                );
            }
            tx_dir.sync_all()?;
            dir.sync_all()?;
        } else {
            dir.publish_file(OsStr::new(&hidden), OsStr::new(STUB), false)?;
            dir.sync_all()?;
        }
        home_dir.sync_all()?;
        let reopened = Journal::open(state, &path, false)?;
        let result = observe(home, activity, &reopened)?;
        ensure!(
            result.live == receipt.installed
                && (receipt.installed.is_some() || result.row.status == SkillStatus::Removed),
            "Skill publication could not be confirmed. Inspect {} and {}.",
            path.display(),
            journal.path.display()
        );
        Ok(())
    };
    publish().map_err(|error| {
        SkillFailure {
            code: "workbench_skill_publication_unconfirmed".into(),
            detail: format!("{error:#}"),
            uncertain: true,
            recovery_locations: vec![
                path.display().to_string(),
                recovery_path.display().to_string(),
                journal.path.display().to_string(),
            ],
        }
        .into()
    })
}

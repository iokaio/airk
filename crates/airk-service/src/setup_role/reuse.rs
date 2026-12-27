// SPDX-License-Identifier: Apache-2.0
//! What a managed installer offers for this machine, whether the installed pair
//! can be reused as it is, and the installer result a caller reads.
use super::*;
use airk_core::install_record::{
    OperationKind,
    setup_recovery::{
        InstallationImage,
        active::{Stage, Target},
    },
};

pub(super) const RESULT_FILE: &str = "installer-result.json";
const RESULT_SCHEMA: &str = "airk-installer-result/1";
/// The wrapper's own words for a step that native setup did not run.
const FAILURE_FILE: &str = "failure.txt";
const MAX_FAILURE_BYTES: usize = 16 * 1024;
/// The bound of `airk service repair` for the same file.
const MAX_RESULT_BYTES: usize = 256 * 1024;
/// Another installer finished this release while this one waited for the lock.
pub(super) const ALREADY_CURRENT: &str = "setup_already_current";

/// The one action a reviewed installer takes. Wrappers and the editor compare
/// these names with what the user approved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Offer {
    Install,
    /// The same release is installed and healthy: change nothing.
    Reuse,
    /// The same release is installed but does not match its verified payload.
    Repair,
    Upgrade,
    /// Start with new settings after a specific approval of a damaged database.
    NewSettings,
    /// Replace the program and start with fresh storage.
    Replace,
}

impl Offer {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Reuse => "reuse",
            Self::Repair => "repair",
            Self::Upgrade => "upgrade",
            Self::NewSettings => "new-settings",
            Self::Replace => "replace",
        }
    }

    /// `healthy` is read only for the installed release itself. An older pair
    /// is upgraded whatever its health; placement does its own verification.
    pub(super) fn choose(transition: Transition, kind: OperationKind, healthy: bool) -> Self {
        match (transition, kind) {
            (Transition::Fresh, _) => Self::Install,
            (Transition::Replace, _) => Self::Replace,
            (Transition::Retain, OperationKind::Upgrade) => Self::Upgrade,
            (Transition::Retain, _) if healthy => Self::Reuse,
            (Transition::Retain, _) => Self::Repair,
        }
    }
}

/// Prove that the installed pair is exactly this package: the settled setup
/// approved this inventory, and every placed file still matches it. The error
/// names the first difference. Nothing is written.
pub(super) fn verify_healthy(
    host: Host,
    operation: &SetupOperation,
    inventory: &PayloadInventory,
    installed: &Installed,
) -> Result<()> {
    let record = &installed.record;
    ensure!(
        transaction::read_active(&files::pointer_path()?)?
            .is_none_or(|(active, _)| active.stage == Stage::Settled),
        "an earlier setup did not finish"
    );
    ensure!(
        in_place::same_package(host, operation, record)
            && in_place::current_state(record)
            && record.target == inventory.target
            && record.version == inventory.version,
        "the installed AIRK {} is a different release",
        record.version
    );
    let image = InstallationImage {
        pointer: installed.pointer.clone(),
        record: record.clone(),
    };
    let approved = airk_ipc::install_reader::setup_inventory(&files::pointer_path()?, &image)?
        .context("the installation has no completed setup proof")?;
    ensure!(
        approved == operation.payload_inventory_sha256,
        "this package holds a different build of AIRK {}",
        record.version
    );
    inno::require_start_custody(&image)?;
    let data = Path::new(&record.locations.data);
    files::owned_folder(data).context("the data folder is missing or unreadable")?;
    let publications =
        in_place::recoverable_publications(Path::new(&record.locations.state), Some(data), true)?;
    ensure!(
        publications.unavailable.is_empty()
            && publications.unreadable.is_empty()
            && publications.old_format.is_empty(),
        "one or more retained indexes are missing, unreadable or in an older format"
    );
    let program = Path::new(&record.locations.program);
    files::read_inventory(&program.join(INVENTORY_FILE), approved)?;
    for (relative, entry) in &inventory.files {
        let path = plan::program_file(program, relative);
        let observed = in_place::require_replacement_payload(&path)
            .and_then(|()| files::digest_file(&path))
            .with_context(|| format!("{relative} is missing or could not be read"))?;
        ensure!(
            observed == (entry.sha256, entry.bytes),
            "{relative} changed since installation"
        );
    }
    let pair = [&record.executables.airk, &record.executables.airkctl]
        .map(|executable| plan::program_file(program, &executable.path));
    verify_signature(&record.signing, &[&pair[0], &pair[1]])
        .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
    Ok(())
}

/// The one decision after another installer may have run. The caller holds the
/// wrapper lease or the installation lock. An unchanged installation keeps the
/// reviewed action. Otherwise the other installer's settled, healthy copy of
/// this release is used, at the locations it chose. Everything else is refused.
#[allow(clippy::too_many_arguments)]
pub(super) fn settle_review(
    host: Host,
    request: &Path,
    operation: &SetupOperation,
    inventory: &PayloadInventory,
    installed: Option<&Installed>,
    orphaned: Option<&in_place::OrphanedStorage>,
    reviewed: &ReviewedPlacement,
    now_unix_ms: u64,
) -> Result<Vec<kept::Left>> {
    let folder = request.parent().context("operation folder")?;
    if let Some(installed) = installed
        && reviewed.prior_digest != Some(installed.pointer.record_sha256)
    {
        let pointer = files::pointer_path()?;
        if let Some((active, _)) = transaction::read_active(&pointer)?
            && active.stage != Stage::Settled
        {
            // The other setup is unfinished, or it was given up. Neither is a
            // finished installation, however healthy its files look.
            let owner = transaction::Owner::observe(&pointer)?.context("setup owner missing")?;
            return Err(owner.unfinished_refusal());
        }
        match verify_healthy(host, operation, inventory, installed) {
            Ok(()) => {
                publish_review(
                    folder,
                    operation,
                    inventory,
                    Some(installed),
                    &Review {
                        offer: Offer::Reuse,
                        damage: None,
                        settings_review_sha256: None,
                        blockers: &[],
                        needs_acknowledgement: false,
                        summary: "",
                    },
                )?;
                bail!(
                    "{ALREADY_CURRENT}: another installer already set up AIRK Service {} in {}. Nothing was changed.",
                    installed.record.version,
                    display_path(Path::new(&installed.record.locations.program))
                );
            }
            Err(error) if error.is::<in_place::SetupStateBusy>() => return Err(error),
            Err(_) => {}
        }
    }
    in_place::validate_review(
        host,
        folder,
        operation,
        inventory,
        installed,
        orphaned,
        reviewed,
        now_unix_ms,
    )
}

/// A stable refusal code: the leading `code:` of a message, or the bare code on
/// its last line, where the Unix refusals put it.
fn refusal_code(message: &str) -> &str {
    let is_code = |code: &str| {
        code.contains('_')
            && code
                .bytes()
                .all(|byte| byte == b'_' || byte.is_ascii_lowercase() || byte.is_ascii_digit())
    };
    message
        .split_once(':')
        .map(|(code, _)| code)
        .into_iter()
        .chain(message.trim_end().lines().last())
        .find(|code| is_code(code))
        .unwrap_or("setup_failed")
}

fn installation(record: &InstallRecord) -> Value {
    let program = Path::new(&record.locations.program);
    let client = |path: &str| display_path(&plan::program_file(program, path));
    json!({
        "version": record.version,
        "program": record.locations.program,
        "service": client(&record.executables.airk.path),
        "cli": client(&record.executables.airkctl.path),
        "shortcut": shortcut(program, record),
    })
}

/// The recorded shortcut, for display. Its owner verifies it before every use.
fn shortcut(program: &Path, record: &InstallRecord) -> Value {
    use airk_ipc::install_shortcut::{LIMIT, RECEIPT, Receipt};
    files::read_bounded(&program.join(RECEIPT), LIMIT, true)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Receipt>(&bytes).ok())
        .filter(|receipt| receipt.install_id == record.install_id)
        .map_or(
            Value::Null,
            |receipt| json!({"name": receipt.alias, "path": display_path(&receipt.launcher_path)}),
        )
}

fn publish(folder: &Path, mut result: Value) -> Result<()> {
    result["schema"] = RESULT_SCHEMA.into();
    files::write_owner_file(folder, RESULT_FILE, format!("{result}\n").as_bytes())
}

/// What a review found, in the words the caller shows before asking for approval.
pub(super) struct Review<'a> {
    pub offer: Offer,
    /// Why the installed copy of this release needs repair.
    pub damage: Option<&'a str>,
    pub settings_review_sha256: Option<Sha256Digest>,
    pub blockers: &'a [String],
    /// The approval must also accept the removal of an earlier installation.
    pub needs_acknowledgement: bool,
    /// The same text the installer shows on its own review page.
    pub summary: &'a str,
}

/// The review: what this package would do, and nothing has been done.
pub(super) fn publish_review(
    folder: &Path,
    operation: &SetupOperation,
    inventory: &PayloadInventory,
    installed: Option<&Installed>,
    review: &Review,
) -> Result<()> {
    in_place::write_scalar(folder, "plan-action.txt", review.offer.as_str())?;
    let mut result = json!({
        "state": "reviewed",
        "action": review.offer.as_str(),
        "placement_kind": match operation.kind {
            OperationKind::Repair => "repair",
            OperationKind::Upgrade => "upgrade",
            _ => "install",
        },
        "package_version": inventory.version,
        // A reused installation stays where it is, whatever this run proposed.
        "locations": installed
            .filter(|_| review.offer == Offer::Reuse)
            .map_or(&operation.locations, |installed| &installed.record.locations),
        "installed": installed.map(|installed| installation(&installed.record)),
        "damage": review.damage,
        "blockers": review.blockers,
        "needs_acknowledgement": review.needs_acknowledgement,
        "summary": review.summary,
    });
    let settings_digest = review
        .settings_review_sha256
        .map_or_else(|| "none".into(), |digest| digest.to_string());
    in_place::write_scalar(folder, "plan-settings-review-sha256.txt", &settings_digest)?;
    if let Some(digest) = review.settings_review_sha256 {
        result["settings_review_sha256"] = json!(digest);
    }
    publish(folder, result)
}

/// The Windows review found this package's own unfinished setup. The next run
/// continues that saved request, so nothing new is offered.
pub(super) fn publish_resume(folder: &Path, original: &SetupOperation) -> Result<()> {
    publish(
        folder,
        json!({
            "state": "reviewed",
            "action": "resume",
            "package_version": setup_version(),
            "locations": original.locations,
            "installed": Value::Null,
            "damage": Value::Null,
            "blockers": [],
            "needs_acknowledgement": false,
            "summary": "An earlier run of this setup did not finish. Setup will continue it with its original choices.\r\n",
        }),
    )
}

/// The wrapper has finished its last platform step, or it could not. Only then
/// is a placing run's result known, so nothing earlier publishes `complete`.
pub(super) fn report(request: &Path, failed: bool) -> Result<()> {
    let folder = request.parent().context("operation folder")?;
    if failed {
        let text = files::read_bounded(&folder.join(FAILURE_FILE), MAX_FAILURE_BYTES, true)?;
        publish_failure(folder, request, String::from_utf8(text)?.trim());
        return Ok(());
    }
    let _lock = files::lock()?;
    let raw = files::read_operation(request)?;
    let preview: SetupOperation = serde_json::from_slice(&raw)?;
    let pointer = files::pointer_path()?;
    let at = transaction::admission_time(&pointer, &preview, files::digest_bytes(&raw))?
        .context("setup_result_refused: this setup does not own the installation")?;
    let operation = SetupOperation::decode(&raw, at)
        .map_err(|error| anyhow::anyhow!("setup_result_refused: {}", error.code()))?;
    let Target::Place { publication } = transaction::completed_for(&pointer, &operation)?.target
    else {
        bail!("setup_result_refused: a removal has no setup result")
    };
    let installed = files::read_installation()?.context("completed installation missing")?;
    ensure!(
        installed.pointer == publication.candidate.pointer
            && installed.record == publication.candidate.record,
        "setup_result_refused: the installation changed after this setup finished"
    );
    let receipt = files::read_receipt(
        Path::new(&operation.locations.state),
        &operation.operation_id,
    )?
    .context("setup_result_refused: the setup receipt is missing")?;
    let summary = kept::completed_text(
        &operation,
        publication.prior.as_ref(),
        &installed.record,
        &receipt,
    );
    #[cfg(target_os = "macos")]
    let summary = if operation.requested_by == "dmg" {
        let prior = publication.prior.as_ref().map(|image| &image.record);
        let cli = Path::new(&installed.record.locations.program)
            .join(&installed.record.executables.airkctl.path);
        if let Some(notice) = mac_terminal::apply(
            operation.kind == OperationKind::Install
                || prior.is_some_and(in_place::replaces_storage),
            prior.map(|record| record.version.as_str()),
            &cli,
            None,
        ) {
            println!("{notice}");
            format!(
                "{}\r\n\r\n{}\r\n",
                summary.trim_end(),
                notice.replace('\n', "\r\n")
            )
        } else {
            summary
        }
    } else {
        summary
    };
    publish(
        folder,
        json!({
            "state": "complete",
            "action": match operation.kind {
                OperationKind::Install => "install",
                OperationKind::Upgrade => "upgrade",
                _ => "repair",
            },
            "package_version": installed.record.version,
            "locations": operation.locations,
            "installed": installation(&installed.record),
            "summary": summary,
        }),
    )
}

/// This exact request owns setup now, so an earlier review no longer describes
/// it. Until something new is known there is no result. Only this user's own
/// result file beside the request is removed, through the held folder.
pub(super) fn withdraw_review(request: &Path) -> Result<()> {
    let folder = request.parent().context("operation folder")?;
    in_place::remove_private_review_file(folder, in_place::PROGRAM_REVIEW_FILE)?;
    in_place::remove_private_review_file(folder, in_place::ORPHANED_POINTER_FILE)?;
    let result = folder.join(RESULT_FILE);
    if matches!(std::fs::symlink_metadata(&result),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(());
    }
    let earlier = files::read_bounded(&result, MAX_RESULT_BYTES, true)?;
    let folder = airk_process::directory::OpenedDirectory::open(folder)?;
    airk_ipc::private_record::remove_private_at(&folder, RESULT_FILE, &earlier)
        .context("the earlier setup review could not be removed")?;
    Ok(())
}

/// Best effort: a refused or interrupted placing operation. The review that
/// found another installer's finished work is already published and is kept.
pub(super) fn publish_failure(folder: &Path, operation: &Path, message: &str) {
    if message.starts_with(ALREADY_CURRENT) {
        return;
    }
    let managed = files::read_operation(operation)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SetupOperation>(&bytes).ok())
        .is_some_and(|operation| {
            in_place::managed_request(Host::current(), &operation) && !plan::removes(operation.kind)
        });
    if managed {
        let _ = publish(
            folder,
            json!({
                "state": "failed",
                "package_version": setup_version(),
                "code": refusal_code(message),
                "message": bounded(message.to_owned()),
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_healthy_copy_of_the_same_release_is_reused() {
        use OperationKind::{Install, Repair, Upgrade};
        for (transition, kind, healthy, expected) in [
            (Transition::Fresh, Install, false, "install"),
            (Transition::Retain, Repair, true, "reuse"),
            (Transition::Retain, Repair, false, "repair"),
            (Transition::Retain, Upgrade, true, "upgrade"),
            (Transition::Replace, Upgrade, true, "replace"),
        ] {
            assert_eq!(
                Offer::choose(transition, kind, healthy).as_str(),
                expected,
                "{transition:?} {kind:?} healthy={healthy}"
            );
        }
    }

    #[test]
    fn a_refusal_keeps_its_code_from_either_position() {
        for (message, code) in [
            (
                "in_place_downgrade_refused: AIRK 1.10.0 is older than the installed AIRK 1.10.1",
                "in_place_downgrade_refused",
            ),
            (
                "AIRK Service 1.10.1 is installed.\nYour indexes are unchanged.\nclean_break_uninstall_required",
                "clean_break_uninstall_required",
            ),
            ("Access is denied. (os error 5)", "setup_failed"),
            ("C: drive is full", "setup_failed"),
        ] {
            assert_eq!(refusal_code(message), code, "{message}");
        }
    }
}

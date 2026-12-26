// SPDX-License-Identifier: Apache-2.0
//! Free the setup slot of a settled schema-1 Windows Inno uninstall. Its proven
//! uninstall record moves to the setup history. Its data stays where it is.
use super::*;
use airk_core::install_record::{
    MAX_RECORD_BYTES, Refusal,
    inno_handoff::{HANDOFF_FILE, InnoHandoff, MAX_HANDOFF_BYTES},
    setup_recovery::{
        InstallationImage, MAX_RECOVERY_BYTES, RootObservation,
        active::{ActiveSetup, Target},
    },
};
use airk_ipc::private_record;
use airk_process::directory::OpenedDirectory;

/// The reviewed uninstall, by the digest of its installation record.
pub(super) const TOKEN_FILE: &str = "settled-predecessor.txt";

pub(super) struct Predecessor {
    image: InstallationImage,
    settled: Settlement,
}

struct Settlement {
    active: ActiveSetup,
    bytes: Vec<u8>,
    authority: OpenedDirectory,
    /// The program folder of the uninstall, while it still exists.
    program: Option<OpenedDirectory>,
}

fn unverified(error: Refusal) -> anyhow::Error {
    anyhow::anyhow!(
        "setup_owner_refused: {}. Use the original AIRK uninstaller or preserve the installation files for support.",
        error.code()
    )
}

pub(super) fn validate_legacy_bytes(active: &ActiveSetup, bytes: &[u8]) -> Result<(), Refusal> {
    active.validate_inno_predecessor()?;
    if canonical(active) == bytes {
        Ok(())
    } else {
        Err(Refusal::NonCanonical)
    }
}

pub(super) fn inspect(pointer: &Path) -> Result<Option<Predecessor>> {
    let active_path = pointer.with_file_name(transaction::ACTIVE_FILE);
    let active = transaction::optional(&active_path, MAX_RECOVERY_BYTES)?;
    let mut settled = None;
    if let Some(bytes) = active {
        let active: ActiveSetup =
            serde_json::from_slice(&bytes).map_err(|_| unverified(Refusal::Malformed))?;
        match active.validate() {
            Ok(()) => return Ok(None),
            Err(Refusal::UnknownSchema) => {
                validate_legacy_bytes(&active, &bytes).map_err(unverified)?;
            }
            Err(error) => return Err(unverified(error)),
        }
        let authority = OpenedDirectory::open(pointer.parent().context("install pointer parent")?)?;
        airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
        ensure!(
            transaction::native(&authority)? == active.authority_root,
            "settled_predecessor_refused: setup authority changed"
        );
        let mut roots = Vec::new();
        let selected = transaction::snapshot(&active.operation.locations, &mut roots)?;
        let prior = match &active.target {
            Target::Place { publication } => publication
                .prior
                .as_ref()
                .map(|image| transaction::snapshot(&image.record.locations, &mut roots))
                .transpose()?,
            Target::Remove { .. } => None,
        };
        let retired_offline = matches!(active.target, Target::Remove { .. })
            && [
                &selected.program,
                &selected.retained.data,
                &selected.retained.state,
                &selected.retained.cache,
                &selected.retained.logs,
            ]
            .into_iter()
            .all(|root| *root == RootObservation::Absent);
        if !retired_offline {
            active
                .validate_inno_predecessor_roots(
                    &transaction::native(&authority)?,
                    &selected,
                    prior.as_ref(),
                )
                .map_err(unverified)?;
            let receipt = files::read_receipt(
                Path::new(&active.operation.locations.state),
                &active.operation.operation_id,
            )?
            .context("settled_predecessor_refused: the original setup receipt is missing")?;
            active
                .validate_inno_predecessor_settlement(&receipt)
                .map_err(unverified)?;
            require_finished_cleanup(&receipt)?;
        }
        // `snapshot` opens the program folder first.
        let program = (selected.program != RootObservation::Absent).then(|| roots.swap_remove(0));
        settled = Some(Settlement {
            active,
            bytes,
            authority,
            program,
        });
    }

    if let transaction::PlacementRead::Installed(installed) =
        transaction::read_placement_at_pointer(pointer)?
    {
        if installed.record.schema == RECORD_SCHEMA {
            ensure!(
                settled.is_none(),
                "settled_predecessor_refused: the active installation changed"
            );
            return Ok(None);
        }
        let image = InstallationImage {
            pointer: installed.pointer,
            record: installed.record,
        };
        if let Some(settled) = &settled {
            ensure!(
                matches!(&settled.active.target, Target::Place { publication } if publication.candidate == image),
                "settled_predecessor_refused: the live pointer or record differs from the settled installation"
            );
        }
        bail!(
            "predecessor_uninstall_required: AIRK Service {} is still installed in {}. Uninstall it in Windows Settings or with its original uninstaller, then run AIRK Setup again.",
            image.record.version,
            image.pointer.program,
        );
    }
    let Some(settled) = settled else {
        return Ok(None);
    };
    let Target::Remove { installation } = &settled.active.target else {
        bail!("settled_predecessor_refused: the original placement is missing its live pointer");
    };
    ensure!(
        transaction::optional(
            &Path::new(&installation.pointer.program).join(RECORD_FILE),
            MAX_RECORD_BYTES
        )?
        .is_none(),
        "settled_predecessor_refused: the original uninstall has not removed its record"
    );
    Ok(Some(Predecessor {
        image: (**installation).clone(),
        settled,
    }))
}

fn require_finished_cleanup(receipt: &SetupReceipt) -> Result<()> {
    ensure!(
        !receipt
            .leftovers
            .iter()
            .any(|item| item.restarts_old_service || item.item == "user certificate trust"),
        "settled_predecessor_refused: original login or trust cleanup needs review. Preserve the original uninstall receipt for support."
    );
    Ok(())
}

impl Predecessor {
    pub(super) fn program(&self) -> &Path {
        Path::new(&self.image.record.locations.program)
    }

    pub(super) fn token(&self) -> String {
        self.image.pointer.record_sha256.to_string()
    }

    /// `kept` names the data that this uninstall left behind.
    pub(super) fn disclosure(&self) -> String {
        format!(
            "AIRK Service {} was uninstalled from {}. Setup moves its uninstall record to the setup history and deletes none of its data.",
            self.image.record.version,
            display_path(self.program()),
        )
    }

    fn handoff(&self, program: &OpenedDirectory) -> Result<Option<(InnoHandoff, Vec<u8>)>> {
        let Some(bytes) =
            private_record::read_private_at(program, HANDOFF_FILE, MAX_HANDOFF_BYTES)?
        else {
            return Ok(None);
        };
        let handoff = InnoHandoff::decode_predecessor(&bytes, &self.image).map_err(unverified)?;
        Ok(Some((handoff, bytes)))
    }

    pub(super) fn require_token(&self, expected: &str) -> Result<()> {
        ensure!(
            self.token() == expected,
            "settled_predecessor_refused: the original uninstall changed after the review. Run Setup again."
        );
        Ok(())
    }

    /// Remove the bound Inno handoff from the empty program folder and archive
    /// the settled uninstall. No other file of the old installation changes.
    pub(super) fn archive(self) -> Result<()> {
        let settled = &self.settled;
        if let Some(program) = &settled.program {
            let path = self.program();
            let handoff = self.handoff(program)?;
            let names: Vec<_> = std::fs::read_dir(path)?
                .map(|entry| Ok(entry?.file_name()))
                .collect::<Result<_>>()?;
            if let Some((handoff, _)) = &handoff {
                ensure!(
                    !names
                        .iter()
                        .any(|name| *name == *inno::messages_name(handoff)
                            || *name == *handoff.uninstaller.path
                            || *name == *handoff.data.path),
                    "settled_predecessor_refused: the original Inno cleanup is incomplete"
                );
            }
            ensure!(
                names
                    .iter()
                    .all(|name| handoff.is_some() && name == HANDOFF_FILE),
                "settled_predecessor_refused: unrecognized program files were preserved in {}",
                display_path(path)
            );
            if let Some((_, bytes)) = handoff {
                private_record::remove_private_at(program, HANDOFF_FILE, &bytes)?;
                program.sync_all()?;
            }
        }
        transaction::archive_settled(&settled.authority, &settled.active, &settled.bytes)
    }
}

// SPDX-License-Identifier: Apache-2.0
//! The schema-1 Windows Inno clean break. The old wrapper owns its uninstall;
//! this setup owns verification, consent, and the remaining rooted reset.
use super::*;
use airk_core::install_record::{
    Locations, MAX_RECORD_BYTES, Refusal,
    inno_handoff::{HANDOFF_FILE, InnoHandoff, MAX_HANDOFF_BYTES},
    setup_recovery::{
        InstallationImage, MAX_RECOVERY_BYTES, RootObservation,
        active::{ActiveSetup, RootSnapshot, Target},
    },
};
use airk_ipc::private_record;
use airk_process::directory::OpenedDirectory;

pub(super) const RESET_FILE: &str = "predecessor-reset.txt";

pub(super) struct Predecessor {
    image: InstallationImage,
    live: bool,
    settled: Option<Settlement>,
}

struct Settlement {
    active: ActiveSetup,
    bytes: Vec<u8>,
    authority: OpenedDirectory,
    roots: Vec<OpenedDirectory>,
    selected: RootSnapshot,
}

fn unverified(error: Refusal) -> anyhow::Error {
    anyhow::anyhow!(
        "setup_owner_refused: {}. Use the original AIRK uninstaller or preserve the installation files for support.",
        error.code()
    )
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
                active.validate_inno_predecessor().map_err(unverified)?;
            }
            Err(error) => return Err(unverified(error)),
        }
        ensure!(
            canonical(&active) == bytes,
            "{}",
            unverified(Refusal::NonCanonical)
        );
        let authority = OpenedDirectory::open(pointer.parent().context("install pointer parent")?)?;
        airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
        ensure!(
            transaction::native(&authority)? == active.authority_root,
            "predecessor_reset_refused: setup authority changed"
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
            .context("predecessor_reset_refused: the original setup receipt is missing")?;
            active
                .validate_inno_predecessor_settlement(&receipt)
                .map_err(unverified)?;
            require_purge_safe_receipt(&receipt)?;
        }
        settled = Some(Settlement {
            active,
            bytes,
            authority,
            roots,
            selected,
        });
    }

    if let Some(installed) = files::read_installation_at_pointer(pointer, true)? {
        if installed.record.schema == RECORD_SCHEMA {
            ensure!(
                settled.is_none(),
                "predecessor_reset_refused: the active installation changed"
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
                "predecessor_reset_refused: the live pointer or record differs from the settled installation"
            );
        }
        return Ok(Some(Predecessor {
            image,
            live: true,
            settled,
        }));
    }
    let Some(settled) = settled else {
        return Ok(None);
    };
    let Target::Remove { installation } = &settled.active.target else {
        bail!("predecessor_reset_refused: the original placement is missing its live pointer");
    };
    ensure!(
        transaction::optional(
            &Path::new(&installation.pointer.program).join(RECORD_FILE),
            MAX_RECORD_BYTES
        )?
        .is_none(),
        "predecessor_reset_refused: the original uninstall has not removed its record"
    );
    Ok(Some(Predecessor {
        image: (**installation).clone(),
        live: false,
        settled: Some(settled),
    }))
}

fn require_purge_safe_receipt(receipt: &SetupReceipt) -> Result<()> {
    ensure!(
        !receipt
            .leftovers
            .iter()
            .any(|item| item.restarts_old_service || item.item == "user certificate trust"),
        "predecessor_reset_refused: original login or trust cleanup needs review. Preserve the original uninstall receipt for support."
    );
    Ok(())
}

impl Predecessor {
    pub(super) fn locations(&self) -> &Locations {
        &self.image.record.locations
    }

    pub(super) fn token(&self) -> String {
        self.image.pointer.record_sha256.to_string()
    }

    pub(super) fn disclosure(&self) -> String {
        format!(
            "AIRK Service {} was found in {}. Setup will complete its owned uninstall and reset its index data ({}), service state ({}), cache ({}) and logs ({}). Source folders are preserved. Indexes must be created again.",
            self.image.record.version,
            self.locations().program,
            self.locations().data,
            self.locations().state,
            self.locations().cache,
            self.locations().logs,
        )
    }

    pub(super) fn require_consent(&self, operation: &SetupOperation) -> Result<()> {
        plan::acknowledged(operation, 1).map_err(|code| anyhow::anyhow!(
            "{code}: earlier AIRK Service {} occupies {}. Use its original uninstaller or confirm the reset in Setup. For silent Setup, pass /ACKNOWLEDGE-RESET=1.",
            self.image.record.version, self.locations().program,
        ))
    }

    pub(super) fn verify(&self, pointer: &Path) -> Result<()> {
        let protected = vec![
            pointer
                .parent()
                .context("install pointer parent")?
                .to_path_buf(),
        ];
        ensure!(
            plan::location_conflicts(self.locations(), &protected, cfg!(windows)).is_empty(),
            "predecessor_reset_refused: original locations overlap or are unsafe"
        );
        let state = Path::new(&self.locations().state);
        let control = state.try_exists()?.then_some(state);
        Setup::validate_purge_locations(self.locations(), control)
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

    fn uninstaller(&self) -> Result<PathBuf> {
        let path = Path::new(&self.locations().program);
        let root = OpenedDirectory::open(path)?;
        airk_ipc::endpoint::require_private_directory_handle(root.as_file())?;
        let (handoff, _) = self.handoff(&root)?
            .context("predecessor_reset_refused: verified Inno handoff is missing. Run the original uninstaller.")?;
        let executable = path.join(&handoff.uninstaller.path);
        for file in [
            &handoff.uninstaller,
            &handoff.data,
            &self.image.record.executables.airk,
            &self.image.record.executables.airkctl,
        ] {
            let actual = files::digest_file(&path.join(&file.path))?;
            ensure!(
                actual == (file.sha256, file.bytes),
                "predecessor_reset_refused: the original {} has changed. Preserve the files for support.",
                file.path,
            );
        }
        airk_process::signature::verify(
            signature_claim(&self.image.record.signing),
            &[&executable],
        )
        .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
        Ok(executable)
    }

    pub(super) fn uninstall_command(&self) -> Result<Option<PathBuf>> {
        self.live.then(|| self.uninstaller()).transpose()
    }

    pub(super) fn require_token(&self, expected: &str) -> Result<()> {
        ensure!(
            self.token() == expected,
            "predecessor_reset_refused: the predecessor changed after the reset review. Run Setup again."
        );
        Ok(())
    }

    pub(super) fn reset(self, pointer: &Path, operation: &SetupOperation) -> Result<()> {
        self.require_consent(operation)?;
        ensure!(
            !self.live,
            "predecessor_reset_refused: the original uninstall is incomplete"
        );
        self.verify(pointer)?;
        let settled = self
            .settled
            .as_ref()
            .context("predecessor_reset_refused: removal custody is missing")?;
        // Reset only the roots still holding the exact directory objects from
        // the old removal. The original owner has already drained the service.
        let protected = vec![
            PathBuf::from(&self.locations().program),
            pointer.parent().context("install pointer parent")?.into(),
        ];
        let selected = &settled.selected;
        let observations = [
            &selected.program,
            &selected.retained.data,
            &selected.retained.state,
            &selected.retained.cache,
            &selected.retained.logs,
        ];
        let mut pins = settled.roots.iter();
        for ((role, path), observed) in plan::roles(self.locations()).into_iter().zip(observations)
        {
            if *observed == RootObservation::Absent {
                continue;
            }
            let pin = pins
                .next()
                .context("predecessor reset lost an owned root")?;
            if role == "program" {
                if let Some((handoff, bytes)) = self.handoff(pin)? {
                    ensure!(
                        !path.join(handoff.uninstaller.path).try_exists()?
                            && !path.join(handoff.data.path).try_exists()?,
                        "predecessor_reset_refused: the original Inno cleanup is incomplete"
                    );
                    private_record::remove_private_at(pin, HANDOFF_FILE, &bytes)?;
                    pin.sync_all()?;
                }
                ensure!(
                    files::absent_or_empty(&path)?,
                    "predecessor_reset_refused: unrecognized program files were preserved in {}",
                    path.display()
                );
            } else {
                let keep = if role == "state" { &["setup"][..] } else { &[] };
                effects::purge_held(pin, &path, &protected, keep)?;
            }
        }
        transaction::archive_settled(&settled.authority, &settled.active, &settled.bytes)
    }
}

#[cfg(windows)]
pub(super) fn launch_uninstaller(path: &Path, cwd: &Path) -> Result<()> {
    use airk_process::child_job::ChildJob;
    use std::time::{Duration, Instant};
    let job = ChildJob::unassigned()?;
    let settlement = job.watch_settlement()?;
    let deadline = Instant::now() + Duration::from_secs(180);
    // The old wrapper's own silent path keeps data. The successor validates
    // and resets the remaining roots after the exact native removal settles.
    let args = [
        "/VERYSILENT".into(),
        "/SUPPRESSMSGBOXES".into(),
        "/NORESTART".into(),
    ];
    let child = job.spawn_guarded_command(path, &args, cwd, &std::env::vars().collect())?;
    let status = child.wait_until(deadline)?;
    settlement.wait_empty(deadline)?;
    ensure!(
        status.success(),
        "predecessor_reset_refused: the original AIRK uninstaller returned {status}"
    );
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn launch_uninstaller(_path: &Path, _cwd: &Path) -> Result<()> {
    bail!("predecessor_reset_refused: the original Inno uninstaller requires Windows")
}

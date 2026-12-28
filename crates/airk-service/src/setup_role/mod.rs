// SPDX-License-Identifier: Apache-2.0
//! The private `setup` and `service-login` roles of `airk` (split plan §9,
//! Phase 7; U13–U16, U20, U30–U33, U39, U50; `docs/split/contracts.md`
//! §5.5–§5.7). See `CONTRACT.md`.
//!
//! `setup` consumes one owner-private `airk-setup-operation/1` file and runs
//! the §5.6 transaction, recording every phase in the setup receipt
//! `<state>/setup/<operation_id>.json`. Decisions are pure (`plan`); file
//! adapters are in `files`; side effects call their existing owners
//! (`effects`). `service-login` is the login registration's entry: it serves
//! like `service-detached` in automatic mode after its authority check.
mod arguments;
pub use arguments::parse_arguments;
pub(crate) mod effects;
#[cfg(feature = "test-support")]
pub use effects::automatic_start_command;
mod files;
mod in_place;
#[cfg(all(test, windows))]
mod in_place_journey;
mod inno;
mod kept;
mod leftovers;
mod mac_login;
#[cfg(all(test, target_os = "macos"))]
mod mac_settings_journey;
#[cfg(any(target_os = "macos", test))]
mod mac_terminal;
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub mod portable_fixture;
mod predecessor_roster;
mod recovery;
mod recovery_cleanup;
mod removal_copies;
mod reuse;
mod settings_reset;
mod settled_predecessor;
mod shortcuts;
mod transaction;
#[cfg(all(test, unix))]
mod unix_removal_journey;
#[cfg(all(test, target_os = "linux"))]
mod unix_repair_journey;
mod unix_replacement;
mod wrapper_lease;
pub use recovery::RecoveryField;
#[cfg(all(test, windows))]
mod login_console_tests;
pub(crate) mod plan;
#[cfg(test)]
mod purge_tests;
#[cfg(test)]
mod tests;

use crate::service_runtime::display_path;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    install_record::{
        Contracts, Executable, Executables, InstallPointer, InstallRecord, InstalledBy, Installer,
        Leftover, MAX_REPLACEMENT_NOTICE_LIFETIME_MS, POINTER_SCHEMA, RECORD_FILE, RECORD_SCHEMA,
        REPLACEMENT_NOTICE_SCHEMA, ReplacementNotice, SETUP_RECEIPT_SCHEMA, STAYS_STOPPED,
        SetupFailure, SetupOperation, SetupPhase, SetupReceipt, SetupStep, Signing, canonical,
    },
};
use anyhow::{Context, Result, bail, ensure};
use files::{Installed, PayloadInventory};
use plan::{Action, Host, INVENTORY_FILE, Mode};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The `airk` I2 contract this `airk` pairs with (`airkctl::contract::I2_CONTRACT`).
const I2_CONTRACT: u32 = 1;
/// The I4 record version this writer emits.
const I4_RECORD: u32 = 2;
/// The persisted state contract the service keeps (U26).
const STATE_CONTRACT: &str = airk_installer::runtime_install::state_contract::MANAGED_I4_CONTRACT;
const LEGACY_STATE_CONTRACT: &str = airk_installer::runtime_install::state_contract::CONTRACT;
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn state_contract_for(installer: Installer) -> &'static str {
    if in_place::managed(installer) {
        STATE_CONTRACT
    } else {
        LEGACY_STATE_CONTRACT
    }
}

fn setup_version() -> &'static str {
    #[cfg(all(test, windows))]
    if let Some(version) = in_place_journey::build_version() {
        return version;
    }
    VERSION
}

/// The control protocol this build speaks and records.
fn setup_protocol() -> u32 {
    #[cfg(all(test, windows))]
    if let Some(protocol) = in_place_journey::build_protocol() {
        return protocol;
    }
    airk_core::service::PROTOCOL_VERSION
}

/// What the `setup` role was asked to do with its operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupMode {
    /// Read-only: report predecessors, location problems and the existing
    /// installation (`<operation folder>/plan.json` and `plan.txt`). Takes no
    /// lock, writes no receipt and does not consume the operation.
    Plan,
    /// The steps before file placement (lock, retirement, drain).
    Prepare,
    /// Every remaining step.
    Complete,
    /// Seal finalized Inno EXE/DAT custody for this successful original setup.
    SealInno,
    /// Clear the proven payload before Inno commits its outer uninstall.
    FinishInnoRemoval,
    /// Capture exact original removal ownership before a detached wrapper handoff.
    AdmitRemoval,
    /// Reset settled Windows schema-1 uninstall leftovers before placement.
    RetirePredecessor,
    /// Retire verified finished wrapper files after delivering the result.
    RetireFinishedSetup,
    RecoveryField(RecoveryField),
    WrapperLease,
    AliasProbe,
    /// Repeat the review's decision under the wrapper lease, before any
    /// platform step that would refuse another installer's finished work.
    ConfirmReview,
    /// Restore a proved, pre-admission settings transaction after a stop.
    RestoreSettings,
    /// Publish the installer result after the wrapper's last platform step.
    /// `failed`: the wrapper could not finish; its text is in `failure.txt`.
    Report {
        failed: bool,
    },
}

/// An admitted `setup` request (role admission checked its syntax).
#[derive(Debug, PartialEq, Eq)]
pub struct SetupRequest {
    pub operation: PathBuf,
    pub mode: SetupMode,
    pub wrapper_script: Option<PathBuf>,
    pub wrapper_silent: bool,
    pub confirm_settings_reset: bool,
    pub cli_alias: Option<CliAliasSelection>,
    pub cli_alias_search_path: Option<String>,
    pub managed_placement: Option<ManagedPlacement>,
    /// When the outer installer's one wait for another setup ends, in Unix
    /// milliseconds. Without it this step has a whole budget of its own.
    pub wait_until: Option<u64>,
}

/// What a managed placement does with storage. The wrappers carry these names
/// between review and placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    /// Nothing is installed: new storage.
    Fresh,
    /// The installed record names another storage generation: new storage, and
    /// the old folders stay untouched.
    Replace,
    /// The installed record names this generation: the same folders.
    Retain,
}

impl Transition {
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Fresh, Self::Replace, Self::Retain]
            .into_iter()
            .find(|transition| transition.as_str() == name)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Replace => "predecessor_replacement",
            Self::Retain => "retain_trim",
        }
    }
}

/// Transient placement choices passed by an authenticated installer wrapper.
#[derive(Debug, PartialEq, Eq)]
pub struct ReviewedPlacement {
    pub transition: Transition,
    pub prior_digest: Option<Sha256Digest>,
    pub bases: [Option<PathBuf>; 4],
    /// The bases that the review showed and nobody chose.
    pub unchosen: [bool; 4],
    pub operation_digest: Option<Sha256Digest>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ManagedPlacement {
    Review {
        bases: [Option<PathBuf>; 4],
        /// The bases that the installer page shows and nobody chose.
        unchosen: [bool; 4],
        program_explicit: bool,
    },
    Initial(ReviewedPlacement),
    CleanupNotice(PathBuf),
    InstalledLocations {
        program: PathBuf,
        directory: PathBuf,
    },
}

/// Explicit shortcut choice; absence preserves legacy no-alias behavior.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliAliasSelection {
    Named(String),
    None,
    Auto,
}

/// The injected clock (Unix milliseconds).
pub(crate) type Clock = fn() -> u64;

fn system_clock() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or_default()
}

/// The canonical image path of this process.
fn own_path() -> Result<PathBuf> {
    let path = std::env::current_exe()?;
    #[cfg(all(test, windows))]
    let path = in_place_journey::own_image().unwrap_or(path);
    #[cfg(all(test, target_os = "macos"))]
    let path = mac_settings_journey::own_image().unwrap_or(path);
    Ok(path.canonicalize()?)
}

/// The canonical image of this process and its SHA-256.
fn own_image() -> Result<(PathBuf, Sha256Digest)> {
    let path = own_path()?;
    let (digest, _) = files::digest_file(&path)?;
    Ok((path, digest))
}

#[cfg(all(windows, not(test)))]
fn retire_old_editor_shim() -> Result<()> {
    use airk_host::native_command::{Invocation, execute, windows_tool};
    let mut request = Invocation::new(
        windows_tool("WindowsPowerShell/v1.0/powershell.exe")?,
        &[
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"$ErrorActionPreference="Stop"; & ([ScriptBlock]::Create([Console]::In.ReadToEnd()))"#,
        ],
    );
    request.input = Some(
        concat!(
            include_str!("predecessor_roster/legacy_shim.ps1"),
            "\nInvoke-AirkLegacyShimSetup"
        )
        .as_bytes()
        .to_vec(),
    );
    ensure!(
        execute(&request)?.success,
        "Old AIRK editor command cleanup did not complete"
    );
    Ok(())
}

fn canonical_or_same(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// Run the `setup` role. A failure is also written to `error.txt` beside the
/// operation file (best effort), where a platform installer that cannot read
/// the role's standard error shows it.
pub async fn run(mut request: SetupRequest) -> Result<()> {
    let placement = request.managed_placement.take();
    let folder = request.operation.parent().map(Path::to_path_buf);
    let operation_path = request.operation.clone();
    let complete = request.mode == SetupMode::Complete;
    let places = complete || request.mode == SetupMode::Prepare;
    let reviews = matches!(
        request.mode,
        SetupMode::Plan | SetupMode::ConfirmReview | SetupMode::WrapperLease
    );
    let result = run_with_placement(request, system_clock, placement, true).await;
    if let (Err(error), Some(folder)) = (&result, folder) {
        let message = format!("{error:#}\n");
        let _ = files::write_owner_file(&folder, "error.txt", message.as_bytes());
        if places || reviews {
            reuse::publish_failure(&folder, &operation_path, message.trim_end());
        }
        if complete && unix_replacement::is_direct_request(&operation_path) {
            eprintln!(
                "Fix the issue shown by setup, then run the same installer again and follow its recovery command."
            );
        } else if places
            && let Some(notice) =
                unix_replacement::unfinished_notice(&operation_path, Host::current())
        {
            eprintln!("{notice}");
        }
    }
    result
}

#[cfg(all(test, any(windows, target_os = "macos")))]
async fn run_with(request: SetupRequest, clock: Clock) -> Result<()> {
    // Retained setup journeys begin with an already assembled fixture request.
    run_with_placement(request, clock, None, false).await
}

fn fixture_placement(operation: &SetupOperation) -> bool {
    operation.requested_by == "airkctl-portable" && portable_fixture_selected()
}

fn portable_fixture_selected() -> bool {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    {
        airk_ipc::portable_fixture::selected().is_some()
    }
    #[cfg(not(all(windows, debug_assertions, feature = "test-i4-fixture")))]
    {
        false
    }
}

fn require_current_setup_request(operation: &SetupOperation) -> Result<()> {
    ensure!(
        operation.requested_by != "airkctl-portable" || fixture_placement(operation),
        "portable_registration_retired: Extract the portable ZIP and start it with rk. Use a current managed AIRK installer if you want a registered installation."
    );
    Ok(())
}

fn refuse_retired_portable(pointer: &Path) -> Result<()> {
    check_retired_portable(pointer, true)
}

fn check_retired_portable(pointer: &Path, check_current: bool) -> Result<()> {
    use airk_ipc::install_reader::retired_portable_refusal;

    if portable_fixture_selected() {
        return Ok(());
    }
    let active =
        airk_ipc::install_reader::active_owner_for_setup_review(pointer).with_context(|| {
            format!(
                "setup_owner_refused: could not verify {}",
                pointer.with_file_name(transaction::ACTIVE_FILE).display()
            )
        })?;
    if let Some(message) = retired_portable_refusal(pointer, active.as_ref(), None) {
        bail!("{message}");
    }
    // A managed transaction can temporarily have an incomplete pair. The
    // normal custody paths still classify and validate those bytes.
    if check_current
        && let Ok(Some(installed)) = files::read_installation_at_pointer(pointer, false)
        && let Some(message) = retired_portable_refusal(pointer, None, Some(&installed.record))
    {
        bail!("{message}");
    }
    Ok(())
}

async fn run_with_placement(
    request: SetupRequest,
    clock: Clock,
    placement: Option<ManagedPlacement>,
    require_managed_review: bool,
) -> Result<()> {
    let host = Host::current();
    #[cfg(all(test, windows))]
    let host = in_place_journey::host().unwrap_or(host);
    wrapper_lease::protect_inherited()?;
    if let Some(ManagedPlacement::InstalledLocations { program, directory }) = &placement {
        ensure!(
            request.operation.parent() == Some(directory.as_path()),
            "setup_review_refused: projection must use the wrapper's private request directory"
        );
        return inno::project_installed_locations(program, directory);
    }
    if let SetupMode::RecoveryField(field) = request.mode {
        return recovery::emit(&request, field, clock);
    }
    if request.mode == SetupMode::WrapperLease {
        let reviewed = match &placement {
            Some(ManagedPlacement::Initial(reviewed)) => Some(reviewed),
            None => None,
            _ => bail!("setup_review_refused: wrapper lease requires initial placement arguments"),
        };
        return wrapper_lease::exec_script(&request, clock, reviewed);
    }
    if request.mode == SetupMode::RetireFinishedSetup {
        let notice = match &placement {
            Some(ManagedPlacement::CleanupNotice(path)) => Some(path.as_path()),
            None => None,
            _ => bail!("setup_review_refused: unexpected cleanup arguments"),
        };
        if let Err(error) = recovery_cleanup::run(&request.operation, notice) {
            recovery_cleanup::warn(format_args!(
                "AIRK kept its setup recovery files at {}. {error:#}\n",
                display_path(&request.operation)
            ));
        }
        return Ok(());
    }
    if let SetupMode::Report { failed } = request.mode {
        ensure!(
            placement.is_none(),
            "setup_review_refused: a setup result takes no placement arguments"
        );
        return reuse::report(&request.operation, failed);
    }
    ensure!(
        match &placement {
            Some(ManagedPlacement::Review { .. }) => request.mode == SetupMode::Plan,
            Some(
                ManagedPlacement::InstalledLocations { .. } | ManagedPlacement::CleanupNotice(..),
            ) => false,
            Some(ManagedPlacement::Initial(_)) => {
                matches!(request.mode, SetupMode::Prepare | SetupMode::ConfirmReview)
            }
            None => request.mode != SetupMode::ConfirmReview,
        },
        "setup_review_refused: invalid setup mode for placement arguments"
    );
    if request.mode == SetupMode::SealInno {
        return inno::seal(&request);
    }
    if request.mode == SetupMode::FinishInnoRemoval {
        return inno::finish_removal(&request);
    }
    let read_only = matches!(request.mode, SetupMode::Plan | SetupMode::AliasProbe);
    let bytes = files::read_operation(&request.operation)?;
    let operation_sha256 = files::digest_bytes(&bytes);
    // The receipt is found through the operation's own state location; the
    // operation is fully decoded (schema, lifetime, locations) right after.
    let preview: SetupOperation = serde_json::from_slice(&bytes)
        .context("setup_operation_refused: install_file_malformed")?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        fixture.require_operation(&request.operation, &preview)?;
    }
    let pointer_path = files::pointer_path()?;
    refuse_retired_portable(&pointer_path)?;
    require_current_setup_request(&preview)?;
    if request.mode == SetupMode::RestoreSettings {
        return settings_reset::restore(&pointer_path, &request.operation, &preview, host, clock);
    }
    if let Some(pending) = settings_reset::Pending::load(&pointer_path)? {
        let active = transaction::read_active(&pointer_path)?;
        let active = active.as_ref().map(|(active, _)| active);
        if !read_only
            && plan::removes(preview.kind)
            && !active.is_some_and(|a| pending.selected_by(a))
        {
            settings_reset::restore(&pointer_path, &request.operation, &preview, host, clock)?;
        } else {
            pending.require_admitted(active)?;
        }
    }
    let state = PathBuf::from(&preview.locations.state);
    ensure!(
        state.is_absolute(),
        "setup_operation_refused: install_location_relative"
    );
    if request.mode == SetupMode::RetirePredecessor {
        return retire_inno_predecessor(&request, &bytes, &pointer_path, clock);
    }
    let predecessor = if cfg!(windows)
        && preview.requested_by == "inno"
        && preview.kind == airk_core::install_record::OperationKind::Install
        && matches!(
            request.mode,
            SetupMode::Plan | SetupMode::AliasProbe | SetupMode::ConfirmReview | SetupMode::Prepare
        ) {
        settled_predecessor::inspect(&pointer_path)?
    } else {
        None
    };
    ensure!(
        request.mode != SetupMode::Prepare || predecessor.is_none(),
        "settled_predecessor_pending: archive the disclosed settled uninstall before placement"
    );
    let reviewing = matches!(&placement, Some(ManagedPlacement::Review { .. }));
    let receipt = if reviewing {
        None
    } else {
        files::read_receipt(&state, &preview.operation_id)?
    };
    let active_admission = if predecessor.is_some() {
        None
    } else {
        transaction::admission_time(&pointer_path, &preview, operation_sha256)?
    };
    // First admission is checked against the clock; a resume against the
    // admission time its receipt recorded (the bytes are bound by digest).
    let admitted_at = active_admission
        .or_else(|| {
            receipt
                .as_ref()
                .and_then(|receipt| receipt.steps.first())
                .map(|step| step.at_unix_ms)
        })
        .unwrap_or_else(clock);
    let mut operation = SetupOperation::decode(&bytes, admitted_at)
        .map_err(|refusal| anyhow::anyhow!("setup_operation_refused: {}", refusal.code()))?;
    let managed_installer = in_place::managed_request(host, &operation);
    ensure!(
        !require_managed_review
            || read_only
            || !managed_installer
            || plan::removes(operation.kind)
            || active_admission.is_some()
            || placement.is_some(),
        "setup_review_refused: initial managed placement requires reviewed locations"
    );
    let unix_placement = matches!(request.mode, SetupMode::Prepare | SetupMode::Complete)
        && !plan::removes(operation.kind)
        && in_place::is_unix_installer_request(host, &operation);
    let inherited = unix_placement && wrapper_lease::inherited()?;
    let unix_outer = unix_placement && in_place::is_replacement_request(&operation);
    // A fresh Unix payload is placed by the wrapper itself. It holds the
    // lease through preparation, placement and completion, including resume.
    ensure!(
        !require_managed_review || !unix_placement || unix_outer || inherited,
        "setup_review_refused: fresh Unix placement requires the original installer wrapper lease"
    );
    let deadline = files::remaining_deadline(request.wait_until, system_clock());
    let _outer_lock = if unix_outer && !inherited {
        Some(wrapper_lease::acquire(deadline)?)
    } else {
        None
    };
    // Local trust plan C: the trust option is decoded only so an HTTPS build's
    // persisted records verify; this build never runs an operation naming it.
    ensure!(
        operation.options.trust.is_none(),
        "setup_operation_refused: install_file_malformed"
    );
    if let Some(receipt) = &receipt {
        let mut observation = receipt.clone();
        if active_admission.is_some()
            && (observation.failure.is_some()
                || transaction::read_active(&pointer_path)?.is_some_and(|(active, _)| {
                    matches!(active.stage,
                    airk_core::install_record::setup_recovery::active::Stage::PairPublished
                    | airk_core::install_record::setup_recovery::active::Stage::RemovalApplied)
                }))
        {
            // A closed receipt can be ahead of the active owner. The locked
            // path verifies the receipt, roots and actual publication first.
            observation.closed = false;
        }
        plan::admit_resume(&observation, &operation, operation_sha256)
            .map_err(|code| anyhow::anyhow!("{code}: operation {}", operation.operation_id))?;
    }
    let mode = match request.mode {
        SetupMode::Plan
        | SetupMode::AliasProbe
        | SetupMode::ConfirmReview
        | SetupMode::Prepare
        | SetupMode::SealInno => Mode::Prepare,
        SetupMode::RecoveryField(_)
        | SetupMode::Report { .. }
        | SetupMode::WrapperLease
        | SetupMode::RetirePredecessor
        | SetupMode::RetireFinishedSetup
        | SetupMode::RestoreSettings
        | SetupMode::FinishInnoRemoval => {
            unreachable!("recovery dispatched before setup")
        }
        SetupMode::Complete | SetupMode::AdmitRemoval => Mode::Complete,
    };
    if plan::removes(operation.kind)
        && !matches!(request.mode, SetupMode::Complete | SetupMode::AdmitRemoval)
    {
        bail!(
            "setup_prepare_not_applicable: {:?} runs as one step",
            operation.kind
        );
    }
    ensure!(
        request.mode != SetupMode::AdmitRemoval || plan::removes(operation.kind),
        "setup_admission_not_applicable: admission-only is for removal"
    );
    let program = PathBuf::from(&operation.locations.program);
    let inventory_path = match request.mode {
        SetupMode::Complete | SetupMode::AdmitRemoval => program.join(INVENTORY_FILE),
        SetupMode::RecoveryField(_)
        | SetupMode::Report { .. }
        | SetupMode::WrapperLease
        | SetupMode::RetirePredecessor
        | SetupMode::RetireFinishedSetup
        | SetupMode::RestoreSettings
        | SetupMode::FinishInnoRemoval => {
            unreachable!("recovery dispatched before setup")
        }
        SetupMode::Plan
        | SetupMode::AliasProbe
        | SetupMode::ConfirmReview
        | SetupMode::Prepare
        | SetupMode::SealInno => request
            .operation
            .parent()
            .context("operation folder")?
            .join(INVENTORY_FILE),
    };
    let external_inventory = request
        .operation
        .parent()
        .context("operation folder")?
        .join(INVENTORY_FILE);
    let inventory_path = if external_inventory.try_exists()? {
        external_inventory
    } else {
        inventory_path
    };
    let inventory = files::read_inventory(&inventory_path, operation.payload_inventory_sha256)?;
    let unix_plan =
        request.mode == SetupMode::Plan && in_place::is_unix_installer_request(host, &operation);
    if unix_plan {
        let (image, digest) = own_image()?;
        authorize_image(
            &operation,
            &inventory,
            None,
            request.mode,
            &image,
            digest,
            false,
        )?;
        if let Some(pending) = unix_replacement::pending(
            &pointer_path,
            host,
            &operation,
            &inventory,
            &request.operation,
            &image,
            clock(),
        )? {
            let command = unix_replacement::recovery_command(&pending);
            let guidance = pending
                .recovery_note
                .as_deref()
                .unwrap_or("To finish it, run:");
            bail!(
                "An unfinished AIRK {} replacement still owns setup. {guidance}\n\
                 {command}\n\
                 installation_in_progress",
                pending.version
            );
        }
    }
    let _lock = if read_only {
        None
    } else {
        Some(files::lock_until(deadline)?)
    };
    if let Some(lock) = &_lock {
        refuse_retired_portable(&pointer_path)?;
        settings_reset::archive_settled(&pointer_path, lock)?;
    }
    let mut managed_plan = None;
    let mut left = Vec::new();
    let mut orphaned = None;
    if let Some(placement) = placement {
        if matches!(&placement, ManagedPlacement::Initial(_)) {
            ensure!(
                transaction::admission_time(&pointer_path, &operation, operation_sha256)?.is_none()
                    && files::read_receipt(&state, &operation.operation_id)?.is_none(),
                "setup_review_refused: resume the original admitted operation without placement review arguments"
            );
        }
        let (installed, orphaned_read) = if predecessor.is_some() {
            (None, None)
        } else {
            match transaction::read_placement_installation()? {
                transaction::PlacementRead::None => (None, None),
                transaction::PlacementRead::Installed(installed) => (Some(*installed), None),
                other @ (transaction::PlacementRead::Orphaned(_)
                | transaction::PlacementRead::UnsettledKeepStorage(_)) => (None, Some(other)),
            }
        };
        let inspect_orphan =
            |bases: &[Option<PathBuf>; 4]| -> Result<Option<in_place::OrphanedStorage>> {
                match orphaned_read.as_ref() {
                    Some(transaction::PlacementRead::Orphaned(pointer)) => Ok(Some(
                        in_place::inspect_orphaned_pointer(host, pointer, bases, true)?,
                    )),
                    Some(transaction::PlacementRead::UnsettledKeepStorage(locations)) => Ok(Some(
                        in_place::inspect_unsettled_keep_storage(host, locations)?,
                    )),
                    _ => Ok(None),
                }
            };
        match placement {
            ManagedPlacement::Review {
                bases,
                unchosen,
                program_explicit,
            } => {
                orphaned = inspect_orphan(&bases)?;
                let selected = in_place::placement(
                    host,
                    &operation,
                    &inventory,
                    installed.as_ref(),
                    orphaned.as_ref(),
                    in_place::ReviewBases {
                        given: bases,
                        unchosen,
                    },
                    program_explicit,
                    clock(),
                )?;
                operation.locations.clone_from(&selected.locations);
                operation.kind = selected.kind;
                left.clone_from(&selected.left);
                managed_plan = Some(selected);
            }
            ManagedPlacement::Initial(reviewed) => {
                ensure!(
                    !unix_placement && reviewed.operation_digest.is_none()
                        || unix_placement
                            && inherited
                            && reviewed.operation_digest == Some(operation_sha256),
                    "setup_review_refused: original request is not bound to the inherited wrapper lease"
                );
                orphaned = inspect_orphan(&reviewed.bases)?;
                left = reuse::settle_review(
                    host,
                    &request.operation,
                    &operation,
                    &inventory,
                    installed.as_ref(),
                    orphaned.as_ref(),
                    &reviewed,
                    clock(),
                )?;
                if request.mode == SetupMode::ConfirmReview {
                    let reset = settings_reset::review(host, &operation, installed.as_ref())?;
                    settings_reset::require_review(
                        request
                            .operation
                            .parent()
                            .context("operation folder missing")?,
                        reset.as_ref(),
                        &request,
                    )?;
                    return Ok(());
                }
            }
            ManagedPlacement::InstalledLocations { .. } | ManagedPlacement::CleanupNotice(_) => {
                unreachable!("dispatched before setup")
            }
        }
    }
    let removal = (!read_only && plan::removes(operation.kind)).then(|| operation.clone());
    let mut removal_was_pristine = false;
    let cli_admission = request.mode == SetupMode::AdmitRemoval;
    let outcome = run_locked(
        LockedSetup {
            request,
            managed_plan,
            orphaned,
            left,
            operation,
            operation_sha256,
            bytes,
            mode,
            unix_plan,
            receipt,
            inventory,
            pointer_path: pointer_path.clone(),
            predecessor,
            admitted_at,
            read_only,
            unix_outer,
            inherited,
            host,
            clock,
        },
        &mut removal_was_pristine,
    )
    .await;
    match (outcome, removal) {
        (Err(error), Some(operation)) => {
            // Still under the installation lock. Withdraw even an Admitted
            // removal's notice without touching another operation's notice.
            let error = match files::withdraw_replacement_notice(operation.operation_id) {
                Ok(()) => error,
                Err(notice) => {
                    error.context(format!("could not withdraw the removal notice: {notice:#}"))
                }
            };
            // An older Admitted receipt
            // with Locked may already have attempted drain. Only this run can
            // identify a Locked step it wrote from a pristine owner.
            match transaction::release_refused_removal(
                &pointer_path,
                &operation,
                removal_was_pristine,
            ) {
                // The CLI can retire its rejected copy after this child exits.
                // Reporting a failed unlink of the executing image here would
                // describe a transient lock, not the final cleanup result.
                Ok(true) if cli_admission => Err(error.context("removal_not_started")),
                Ok(true) => {
                    let error = match removal_copies::prune(&pointer_path, &operation) {
                        Ok(Some(notice)) => error.context(format!("{}: {}", notice.item, notice.reason)),
                        Ok(None) => error,
                        Err(cleanup) => error.context(format!("could not prune the refused recovery copy: {cleanup:#}")),
                    };
                    Err(error.context("removal_not_started"))
                }
                Ok(false) => Err(error),
                Err(proof) => Err(error.context(format!(
                    "removal_ownership_unproven: AIRK could not release the earlier removal. {proof:#}"
                ))),
            }
        }
        (outcome, _) => outcome,
    }
}

struct LockedSetup {
    request: SetupRequest,
    managed_plan: Option<in_place::Placement>,
    orphaned: Option<in_place::OrphanedStorage>,
    left: Vec<kept::Left>,
    operation: SetupOperation,
    operation_sha256: Sha256Digest,
    bytes: Vec<u8>,
    mode: Mode,
    unix_plan: bool,
    receipt: Option<SetupReceipt>,
    inventory: PayloadInventory,
    pointer_path: PathBuf,
    predecessor: Option<settled_predecessor::Predecessor>,
    admitted_at: u64,
    read_only: bool,
    unix_outer: bool,
    inherited: bool,
    host: Host,
    clock: Clock,
}

async fn run_locked(setup: LockedSetup, removal_was_pristine: &mut bool) -> Result<()> {
    let LockedSetup {
        request,
        managed_plan,
        mut orphaned,
        left,
        operation,
        operation_sha256,
        bytes,
        mode,
        unix_plan,
        receipt,
        inventory,
        pointer_path,
        predecessor,
        admitted_at,
        read_only,
        unix_outer,
        inherited,
        host,
        clock,
    } = setup;
    let state = PathBuf::from(&operation.locations.state);
    let removing = plan::removes(operation.kind);
    // A verified unstarted removal can be superseded by any incoming
    // wrapper. The existing placement takeover keeps its narrower scope.
    let abandoned = if predecessor.is_some() {
        None
    } else {
        transaction::abandoned_owner(&pointer_path, &operation, clock())?.filter(|(found, _)| {
            found.removal || found.published() || !unix_outer && !unix_plan && !removing
        })
    };
    let takeover = match abandoned {
        // Another setup keeps the installation it was replacing until this one
        // has passed every check and is admitted in its place.
        Some((found, _)) if read_only || found.keeps_installation() => Some(found),
        Some(_) => transaction::supersede_abandoned(&pointer_path, &operation, clock())?,
        None => None,
    };
    let detached = if predecessor.is_none() {
        transaction::DetachedRemoval::find(&pointer_path, &operation)?
    } else {
        None
    };
    if let Some(removal) = &detached {
        removal.protect_kept_roots(&operation.locations)?;
    }
    #[cfg(windows)]
    let retired_removal = if predecessor.is_none()
        && detached.is_none()
        && operation.requested_by == "inno"
        && operation.kind == airk_core::install_record::OperationKind::Install
        && matches!(request.mode, SetupMode::Plan | SetupMode::Prepare)
    {
        let owner =
            transaction::Owner::settled_inno_removal(&pointer_path, &operation.locations.program)?;
        if let Some(owner) = &owner {
            owner.verify_settled_for_setup(&pointer_path)?;
        }
        owner
    } else {
        None
    };
    let kept = if predecessor.is_none() {
        transaction::Owner::kept_removal(&pointer_path, &operation, clock(), read_only)?
    } else {
        None
    };
    let purged_data_root = if predecessor.is_none() {
        transaction::purged_data_root(&pointer_path, &operation)?
    } else {
        None
    };
    let adopting_active = kept
        .as_ref()
        .is_some_and(transaction::KeptRemoval::is_active);
    #[cfg(windows)]
    let retired_owner = retired_removal
        .as_ref()
        .or_else(|| {
            kept.as_ref().filter(|kept| {
                !kept.is_active()
                    && operation.requested_by == "inno"
                    && matches!(request.mode, SetupMode::Plan | SetupMode::Prepare)
                    && kept.owner.active.operation.locations.program == operation.locations.program
                    && matches!(&kept.owner.active.target,
                        airk_core::install_record::setup_recovery::active::Target::Remove { installation }
                            if installation.record.installed_by.installer == Installer::Inno)
            }).map(|kept| &kept.owner)
        });
    #[cfg(windows)]
    let retired_program = retired_owner
        .map(|owner| inno::reusable_program(&pointer_path, owner))
        .transpose()?
        .flatten();
    #[cfg(windows)]
    let (has_retired_removal, reusable_program) =
        (retired_removal.is_some(), retired_program.is_some());
    #[cfg(not(windows))]
    let (has_retired_removal, reusable_program) = (false, false);
    #[cfg(windows)]
    let retired_uninstaller = retired_program
        .as_ref()
        .and_then(inno::RetiredProgram::uninstaller)
        .map(str::to_owned);
    let folder_notices = if !removing && predecessor.is_none() {
        transaction::expendable_folder_notices(&pointer_path, false)?
    } else {
        Vec::new()
    };
    let op_folder = request
        .operation
        .parent()
        .context("operation folder missing")?;
    if !read_only
        && request.mode == SetupMode::Prepare
        && !removing
        && predecessor.is_none()
        && transaction::read_active(&pointer_path)?.is_none_or(|(active, _)| {
            active.stage == airk_core::install_record::setup_recovery::active::Stage::Settled
        })
        && let transaction::PlacementRead::Installed(installed) =
            transaction::read_placement_installation()?
    {
        in_place::verify_program_review(host, op_folder, &operation, &installed)?;
    }
    let owner = if read_only
        || has_retired_removal
        || adopting_active
        || detached.is_some()
        || takeover
            .as_ref()
            .is_some_and(transaction::Abandoned::keeps_installation)
    {
        None
    } else if unix_outer || removing {
        // Leave a prior settlement current until this removal passes preflight.
        transaction::Owner::observe_replacement(&pointer_path, &operation)?
    } else {
        transaction::Owner::load(&pointer_path, &operation)?
    };
    if removing {
        *removal_was_pristine =
            owner.as_ref().is_none_or(|owner| {
                owner.active.stage
                    == airk_core::install_record::setup_recovery::active::Stage::Admitted
            }) && transaction::removal_receipt_before_effects(&operation, receipt.as_ref(), false);
    }
    let expected_orphan = if owner.is_some() {
        in_place::read_orphaned_pointer(op_folder)?
    } else {
        None
    };
    let existing = match &owner {
        Some(owner) => owner.existing_with_orphan(&pointer_path, expected_orphan.as_ref())?,
        None if predecessor.is_some() => None,
        None if !plan::removes(operation.kind) => match transaction::read_placement_installation()?
        {
            transaction::PlacementRead::Installed(installed) => Some(*installed),
            transaction::PlacementRead::Orphaned(pointer) => {
                if orphaned.is_none() {
                    let bases = in_place::infer_storage_bases(&operation, pointer.install_id);
                    orphaned = Some(in_place::inspect_orphaned_pointer(
                        host, &pointer, &bases, read_only,
                    )?);
                }
                None
            }
            transaction::PlacementRead::UnsettledKeepStorage(locations) => {
                if orphaned.is_none() {
                    orphaned = Some(in_place::inspect_unsettled_keep_storage(host, &locations)?);
                }
                None
            }
            transaction::PlacementRead::None => None,
        },
        None => files::read_installation()?,
    };
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let (Some(fixture), Some(installed)) = (airk_ipc::portable_fixture::selected(), &existing) {
        fixture.require_record(&installed.record)?;
    }
    if !unix_plan {
        let (own_path, own_digest) = own_image()?;
        if !recovery::authorize_newer_macos_removal(
            &request.operation,
            request.mode,
            existing.as_ref(),
            owner.as_ref(),
            &own_path,
        )? {
            authorize_image(
                &operation,
                &inventory,
                existing.as_ref(),
                request.mode,
                &own_path,
                own_digest,
                owner.is_some(),
            )?;
        }
        if unix_outer && !inherited && request.mode == SetupMode::Complete {
            let owner = owner.as_ref().context(
                "role_admission_refused: no exact original replacement owns this operation",
            )?;
            unix_replacement::require_direct_image(owner, host, &inventory, &own_path)?;
        }
    }
    let mut setup = Setup {
        receipt: receipt.unwrap_or_else(|| SetupReceipt {
            schema: SETUP_RECEIPT_SCHEMA.into(),
            operation_id: operation.operation_id,
            operation_sha256,
            kind: operation.kind,
            expires_unix_ms: operation.expires_unix_ms,
            steps: Vec::new(),
            retired: Vec::new(),
            leftovers: Vec::new(),
            failure: None,
            closed: false,
        }),
        operation,
        operation_path: request.operation.clone(),
        mode,
        inventory,
        existing,
        clock,
        host,
        readiness: None,
        owner,
        purge_control: None,
        purged_data_root,
        takeover,
    };
    if matches!(
        request.mode,
        SetupMode::Prepare | SetupMode::Complete | SetupMode::AdmitRemoval
    ) && !read_only
    {
        match removal_copies::sweep(&pointer_path, setup.operation.operation_id) {
            Ok(notices) => {
                for notice in notices {
                    setup.leave(notice.item, notice.reason, false);
                }
            }
            Err(error) => setup.leave(
                pointer_path
                    .with_file_name("removal-operations")
                    .display()
                    .to_string(),
                format!("could not inspect settled CLI recovery copies: {error:#}"),
                false,
            ),
        }
    }
    if let Some(found) = setup.takeover.as_ref().filter(|_| !read_only) {
        setup.receipt.leftovers.push(Leftover {
            item: format!("setup operation {}", found.operation_id),
            reason: format!(
                "superseded: the {}; it was archived under setup-history/superseded and this setup took over",
                found.describe()
            ),
            restarts_old_service: false,
        });
    }
    if request.mode == SetupMode::AliasProbe {
        ensure!(
            !setup.operation.options.skip_path_alias_check,
            "CLI alias PATH check skipped by original setup operation"
        );
        let context = setup.alias_context()?;
        let choice = request
            .cli_alias
            .as_ref()
            .context("alias probe requires a choice")?;
        let search = request
            .cli_alias_search_path
            .as_deref()
            .context("alias probe requires original PATH")?;
        let scalar = match choice {
            CliAliasSelection::Named(name) => {
                // Named collision is data for the installer choice, not a setup failure.
                let extensions = shortcuts::executable_extensions()?;
                shortcuts::probe(
                    &context,
                    name,
                    search,
                    &extensions,
                    &mut shortcuts::PathSkips::new(),
                )?
                .to_owned()
            }
            CliAliasSelection::Auto => shortcuts::select(&context, choice, search)?
                .alias
                .context("auto selection missing")?,
            CliAliasSelection::None => bail!("no-alias does not need a probe"),
        };
        files::write_owner_file(
            request.operation.parent().context("operation parent")?,
            "cli-alias-probe.txt",
            format!("{scalar}\n").as_bytes(),
        )?;
        println!("{scalar}");
        return Ok(());
    }
    setup.operation_preflight()?;
    #[cfg(windows)]
    if request.mode == SetupMode::Prepare
        && setup.operation.requested_by == "inno"
        && setup.owner.is_some()
        && !setup.receipt.reached(SetupPhase::Placed)
    {
        in_place::verify_interrupted_inno_destinations(&setup)?;
    }
    if !read_only
        && request.mode == SetupMode::Complete
        && setup.receipt.closed
        && setup.receipt.failure.is_none()
        && let Some(owner) = &setup.owner
        && let Some(mut receipt) = owner.unsettled_completion_receipt(&pointer_path)?
    {
        if !removing {
            setup.verify_payload()?;
        }
        if setup.clear_settled_login()? {
            receipt.clone_from(&setup.receipt);
        }
        setup
            .owner
            .as_mut()
            .context("setup owner missing")?
            .settle(&receipt)?;
        if let Some(record) = settings_reset::Pending::load(&pointer_path)? {
            record.require_admitted(setup.owner.as_ref().map(|owner| &owner.active))?;
            record.archive()?;
        }
        files::remove_replacement_notice()?;
        leftovers::publish(
            request
                .operation
                .parent()
                .context("operation folder missing")?,
            &receipt.leftovers,
            Path::new(&files_receipt_path(&state, receipt.operation_id)),
        )?;
        #[cfg(target_os = "macos")]
        if unix_outer
            && !inherited
            && let Some(notice) = setup.finish_mac_terminal(None)
        {
            // Standard output holds only the JSON result here.
            eprintln!("{notice}");
        }
        print_setup_result(&state, &receipt);
        return Ok(());
    }
    let mut retained_notices = kept
        .as_ref()
        .map_or_else(Vec::new, |kept| kept.notices.clone());
    retained_notices.extend(folder_notices);
    #[cfg(windows)]
    let registration_outcome = if predecessor.is_none()
        && retired_owner.is_none()
        && detached.is_none()
        && setup.existing.is_none()
        && setup.owner.is_none()
        && setup.operation.requested_by == "inno"
        && setup.operation.kind == airk_core::install_record::OperationKind::Install
        && matches!(request.mode, SetupMode::Plan | SetupMode::Prepare)
        && transaction::read_active(&pointer_path)?.is_none_or(|(active, _)| {
            active.stage == airk_core::install_record::setup_recovery::active::Stage::Settled
        }) {
        Some(inno::registration::inspect_current())
    } else {
        None
    };
    if read_only {
        #[cfg(windows)]
        if let Some(owner) = retired_owner {
            files::write_owner_file(
                setup
                    .operation_path
                    .parent()
                    .context("operation folder missing")?,
                "retired-registration-program.txt",
                owner.active.operation.locations.program.as_bytes(),
            )?;
        }
        #[cfg(windows)]
        if let Some(path) = retired_uninstaller.as_ref() {
            files::write_owner_file(
                setup
                    .operation_path
                    .parent()
                    .context("operation folder missing")?,
                "retired-uninstaller.txt",
                path.as_bytes(),
            )?;
            retained_notices.push(Leftover {
                item: path.clone(),
                reason: "setup will remove the verified retired uninstaller".into(),
                restarts_old_service: false,
            });
        }
        if fixture_placement(&setup.operation) {
            setup.verify_payload()?;
        }
        return setup.plan_report(
            managed_plan.as_ref(),
            orphaned.as_ref(),
            predecessor.as_ref(),
            reusable_program,
            kept::Review {
                reused: kept
                    .as_ref()
                    .map(|kept| (kept.old_indexes.as_slice(), kept.rebuild_indexes.as_slice())),
                left: &left,
            },
            detached.is_some(),
            retained_notices,
            #[cfg(windows)]
            registration_outcome.as_ref(),
            #[cfg(windows)]
            retired_owner.is_some(),
        );
    }
    #[cfg(windows)]
    if let Some(inno::registration::RegistrationOutcome::Refused { message, .. }) =
        &registration_outcome
    {
        bail!("{message}");
    }
    let mut reset = None;
    if setup.owner.is_none() && !plan::removes(setup.operation.kind) {
        if kept.is_some() {
            effects::lifecycle::require_no_service(&setup.state()).await?;
        }
        reset = settings_reset::review(setup.host, &setup.operation, setup.existing.as_ref())?;
        settings_reset::require_review(op_folder, reset.as_ref(), &request)?;
        let placement = setup.placement_kind(&mut retained_notices, false, reset.is_some())?;
        if in_place::is_replacement_request(&setup.operation) || setup.existing.is_some() {
            ensure!(
                placement == setup.operation.kind && request.mode == SetupMode::Prepare,
                "in_place_prepare_required: prepare the verified {placement:?} before replacing installed files"
            );
        }
    }
    for notice in retained_notices {
        setup.leave(notice.item, notice.reason, notice.restarts_old_service);
    }
    if removing && let Some(installed) = &setup.existing {
        // Archived names are report hints. The checked pending archive above
        // is still required before removal can change the installation.
        for folder in
            settings_reset::previous_settings_folders(&pointer_path, installed.record.install_id)
                .unwrap_or_default()
        {
            setup.leave_once(display_path(&folder), settings_reset::LEFT_REMOVAL);
        }
    }
    let mut pending = settings_reset::Pending::load(&pointer_path)?;
    if let Some(record) = &pending {
        record.require_admitted(setup.owner.as_ref().map(|owner| &owner.active))?;
        for (path, reason) in record.leftovers() {
            setup.leave_once(display_path(path), reason);
        }
    }
    setup.bind_alias_intent(&request)?;
    if request.mode == SetupMode::AdmitRemoval {
        use airk_core::install_record::setup_recovery::active::{
            EXPECTED_POINTER_FILE, EXPECTED_RECORD_FILE,
        };
        let folder = setup.operation_path.parent().context("operation folder")?;
        let pointer = InstallPointer::decode(&files::read_bounded(
            &folder.join(EXPECTED_POINTER_FILE),
            airk_core::install_record::MAX_POINTER_BYTES,
            true,
        )?)
        .map_err(|error| anyhow::anyhow!("removal_ownership_unproven: {}", error.code()))?;
        let record = InstallRecord::decode(
            &files::read_bounded(
                &folder.join(EXPECTED_RECORD_FILE),
                airk_core::install_record::MAX_RECORD_BYTES,
                true,
            )?,
            &pointer,
        )
        .map_err(|error| anyhow::anyhow!("removal_ownership_unproven: {}", error.code()))?;
        let actual = setup
            .existing
            .as_ref()
            .context("removal_ownership_unproven: original installation missing")?;
        ensure!(
            actual.pointer == pointer && actual.record == record,
            "removal_ownership_unproven: the verified original I4 image changed before admission"
        );
    }
    if setup.receipt.closed && setup.receipt.failure.is_some() {
        setup
            .owner
            .as_mut()
            .context("failed_setup_ownership_unproven: active owner missing")?
            .reopen_failed(&mut setup.receipt)?;
    }
    if let Some(owner) = &setup.owner
        && !plan::removes(setup.operation.kind)
    {
        let saved = &owner.candidate()?.record;
        let mut expected = setup.candidate_record()?;
        expected.installed_by.installed_unix_ms = saved.installed_by.installed_unix_ms;
        ensure!(
            &expected == saved,
            "setup_owner_refused: candidate differs from the actual approved inventory"
        );
    }
    if !plan::removes(setup.operation.kind) && setup.receipt.reached(SetupPhase::Placed) {
        setup.verify_payload()?;
    }
    let mut admitted_at = admitted_at;
    let mut recovery = None;
    if setup.owner.is_none() {
        let adopting_storage = kept.is_some()
            || orphaned
                .as_ref()
                .is_some_and(in_place::OrphanedStorage::keeps_storage);
        let (problems, set_aside) =
            setup.review_locations(None, reusable_program, adopting_storage)?;
        ensure!(
            problems.is_empty(),
            "location_refused: {}",
            problems.join("; ")
        );
        #[cfg(windows)]
        if let Some(program) = retired_program {
            program
                .clear()
                .context("location_refused: the retired program folder could not be cleared")?;
            if let Some(path) = retired_uninstaller {
                setup.leave(
                    path,
                    "setup removed the verified retired uninstaller",
                    false,
                );
            }
        }
        #[cfg(windows)]
        if let Some(retired) = retired_removal {
            drop(retired);
            if !adopting_active {
                transaction::Owner::load(&pointer_path, &setup.operation)?;
            }
        }
        if !setup.unix_replacement()
            && request.mode == SetupMode::Prepare
            && !plan::removes(setup.operation.kind)
        {
            // Unowned AIRK folders disclosed on the review page are renamed
            // aside before the admission snapshot; nothing is deleted.
            for (role, path) in set_aside {
                let moved = files::set_aside(&path, clock())?;
                setup.receipt.leftovers.push(Leftover {
                    item: moved.display().to_string(),
                    reason: format!(
                        "set_aside: the earlier AIRK {role} folder {} belonged to no installation and was renamed here; delete it when it is no longer needed",
                        display_path(&path)
                    ),
                    restarts_old_service: false,
                });
            }
        }
        let mut admission_roots = transaction::admission_roots(&setup.operation.locations)?;
        let problems = setup.review_locations(None, false, adopting_storage)?.0;
        ensure!(
            problems.is_empty(),
            "location_refused: {}",
            problems.join("; ")
        );
        if let Some(installed) = &setup.existing
            && plan::removes(setup.operation.kind)
            && let Some(approved) = transaction::approved_inventory(&pointer_path, installed)?
        {
            ensure!(
                approved == setup.operation.payload_inventory_sha256,
                "payload_inventory_mismatch: removal inventory differs from the original completed setup"
            );
        }
        if removing {
            setup.preflight_removal()?;
        }
        // The earlier setup this one takes over from stays the owner until the
        // admission below replaces it in one write.
        let replacing = setup
            .takeover
            .as_ref()
            .is_some_and(transaction::Abandoned::keeps_installation);
        let candidate = if removing {
            ensure!(
                replacing || transaction::Owner::load(&pointer_path, &setup.operation)?.is_none(),
                "setup_owner_refused: removal owner changed during preflight"
            );
            None
        } else {
            Some(setup.candidate_image()?)
        };
        for (path, reason) in left.iter().flat_map(kept::Left::leftovers) {
            setup.leave_once(path, reason);
        }
        if let Some(locations) = detached
            .as_ref()
            .and_then(transaction::DetachedRemoval::kept_locations)
            .filter(|locations| {
                !left.iter().any(|known| {
                    airk_ipc::install_reader::same_retained_locations(&known.locations, locations)
                })
            })
        {
            for path in locations.retained_paths() {
                setup.leave_once(path, kept::LEFT_SEPARATE);
            }
        }
        if let Some(kept) = &kept {
            for name in &kept.old_indexes {
                setup.leave_once(name, kept::INDEX_OLD);
            }
            for notice in &kept.notices {
                setup.leave_once(notice.item.clone(), notice.reason.clone());
            }
        } else if orphaned
            .as_ref()
            .is_some_and(in_place::OrphanedStorage::keeps_storage)
        {
            for notice in in_place::verify_state(
                &setup.state(),
                Some(Path::new(&setup.operation.locations.data)),
                false,
            )? {
                setup.leave_once(notice.item, notice.reason);
            }
        }
        if setup.unix_replacement() {
            if !setup.program().try_exists()? {
                airk_ipc::endpoint::prepare_root(&setup.program())?;
            }
            let program = airk_process::directory::OpenedDirectory::open(&setup.program())?;
            unix_replacement::clean_unadmitted_stages(&mut setup, &pointer_path, &program)?;
            unix_replacement::check_staging_space(&setup)?;
            unix_replacement::preflight_swap(&setup)?;
            unix_replacement::stage_package(&setup, &program)?;

            let installed = transaction::read_installation_for_placement()?
                .context("the original installation disappeared during staging")?;
            let before = setup
                .existing
                .as_ref()
                .context("original installation missing")?;
            ensure!(
                installed.pointer == before.pointer && installed.record == before.record,
                "the installed AIRK record changed during staging"
            );
            let _ = in_place::verify_installation(&setup, &installed)?;
            if reset.is_none() && !in_place::replaces_storage(&installed.record) {
                in_place::verify_state(
                    &setup.state(),
                    Some(Path::new(&setup.operation.locations.data)),
                    false,
                )?;
            }
            let candidate = &candidate
                .as_ref()
                .context("replacement candidate missing")?
                .record;
            recovery = Some(unix_replacement::preadmission_stage(
                &setup, &program, candidate,
            )?);
            admitted_at = clock();
            SetupOperation::decode(&bytes, admitted_at)
                .map_err(|error| anyhow::anyhow!("setup_operation_refused: {}", error.code()))?;
            // Archive the previous settled owner only at the drain fence, after
            // verifying both pairs. Before this the stock service stays startable.
            ensure!(
                replacing || transaction::Owner::load(&pointer_path, &setup.operation)?.is_none(),
                "another setup owns this installation"
            );
        }
        let superseded = if replacing {
            let archived =
                transaction::archive_abandoned(&pointer_path, &setup.operation, clock())?
                    .context("the earlier setup changed before this one could take over")?
                    .1;
            #[cfg(all(test, windows))]
            in_place_journey::interrupt_after("archived")?;
            Some(archived)
        } else {
            None
        };
        let earlier = transaction::EarlierOwner {
            kept: kept.as_ref(),
            detached: detached.as_ref(),
            superseded: superseded.as_deref(),
        };
        if let Some(orphan_ptr) = orphaned
            .as_ref()
            .and_then(in_place::OrphanedStorage::pointer)
        {
            let deleted_program = Path::new(&orphan_ptr.program);
            ensure!(
                files::probe_installation_path(deleted_program)?
                    == airk_installer::path_absence::PathProbe::DefinitelyMissing,
                "setup_review_changed: the deleted AIRK program folder at {} reappeared; run Setup again",
                display_path(deleted_program)
            );
            // Persist the reviewed leftover pointer beside the operation BEFORE
            // saving `active-setup.json`. `current.json` stays on disk until
            // `Owner::admit` has durably saved and synced `active-setup.json`.
            in_place::write_orphaned_pointer(op_folder, orphan_ptr)?;
        }
        #[cfg(all(test, windows))]
        in_place_journey::interrupt_after("before_admit")?;
        if let Some(reset) = &reset {
            let prior = setup
                .existing
                .as_ref()
                .context("settings reset requires the installed AIRK")?;
            let existing_program = Path::new(&prior.record.locations.program);
            let images = [
                &prior.record.executables.airk,
                &prior.record.executables.airkctl,
            ]
            .map(|image| plan::program_file(existing_program, &image.path));
            effects::await_sessions(&images)?;
            unix_replacement::check_staging_space(&setup)?;
            effects::lifecycle::require_no_service(&setup.state()).await?;
            #[cfg(all(test, windows))]
            in_place_journey::settings_checkpoint("settings-recheck")?;
            ensure!(
                settings_reset::review(setup.host, &setup.operation, Some(prior))?.as_ref()
                    == Some(reset),
                "setup_review_changed: settings_offer_changed: The settings changed while Setup was preparing. Run Setup again."
            );
            pending =
                settings_reset::Pending::write(&pointer_path, &setup.operation, prior, reset)?;
            if let Some(record) = &pending {
                let changed = record
                    .advance()
                    .and_then(|()| transaction::admission_roots(&setup.operation.locations));
                match changed {
                    Ok(roots) => admission_roots = roots,
                    Err(error) => {
                        return Err(match record.rollback() {
                            Ok(()) => error.context("Setup could not move the earlier folders. The original folders were restored."),
                            Err(recovery) => settings_reset::with_recovery_error(error, Err(recovery)),
                        });
                    }
                }
                for (path, reason) in record.leftovers() {
                    setup.leave_once(display_path(path), reason);
                }
            }
        }
        let admission = transaction::Owner::admit(
            &pointer_path,
            &setup.operation,
            admitted_at,
            setup.existing.as_ref(),
            candidate,
            Some(&admission_roots),
            Some(earlier),
        );
        setup.owner = Some(match (admission, &pending) {
            (Ok(owner), _) => owner,
            (Err(error), None) => return Err(error),
            (Err(error), Some(record)) => {
                let rollback = transaction::read_active(&pointer_path).and_then(|active| {
                    if active.is_some_and(|(active, _)| record.selected_by(&active)) {
                        // Admission is durable. The original request now owns recovery.
                        return Ok(());
                    }
                    record.rollback()
                });
                return Err(settings_reset::with_recovery_error(error, rollback));
            }
        });
        #[cfg(all(test, windows))]
        in_place_journey::interrupt_after("admitted")?;
    }
    // Remove a reviewed leftover `current.json` only AFTER `active-setup.json`
    // is durably saved (both on first admission and on resume if interrupted
    // between `Owner::admit` and pointer deletion), re-verifying exact pointer
    // bytes and that its deleted program folder is still definitely missing.
    if let Some(owner) = setup.owner.as_ref()
        && owner.active.stage == airk_core::install_record::setup_recovery::active::Stage::Admitted
        && matches!(
            &owner.active.target,
            airk_core::install_record::setup_recovery::active::Target::Place { publication }
                if publication.prior.is_none()
        )
        && pointer_path.try_exists()?
    {
        let expected_ptr = orphaned
            .as_ref()
            .and_then(in_place::OrphanedStorage::pointer)
            .cloned()
            .or(expected_orphan)
            .context(
                "setup_review_changed: leftover install pointer record is missing; run Setup again",
            )?;
        let live_bytes = files::read_bounded(
            &pointer_path,
            airk_core::install_record::MAX_POINTER_BYTES,
            true,
        )?;
        ensure!(
            live_bytes == canonical(&expected_ptr),
            "setup_review_changed: the leftover install pointer changed before removal; run Setup again"
        );
        let deleted_program = Path::new(&expected_ptr.program);
        ensure!(
            files::probe_installation_path(deleted_program)?
                == airk_installer::path_absence::PathProbe::DefinitelyMissing,
            "setup_review_changed: the deleted AIRK program folder at {} reappeared; run Setup again",
            display_path(deleted_program)
        );
        let authority = airk_process::directory::OpenedDirectory::open(
            pointer_path.parent().context("install pointer parent")?,
        )?;
        airk_ipc::endpoint::require_private_directory_handle(authority.as_file())?;
        let _ = files::remove_pointer(&authority, &expected_ptr)?;
        authority.sync_all()?;
        in_place::remove_private_review_file(op_folder, in_place::ORPHANED_POINTER_FILE)?;
        #[cfg(all(test, windows))]
        in_place_journey::interrupt_after("orphan_pointer_removed")?;
    }
    drop(detached);
    drop(kept);
    if setup.unix_replacement() {
        let command = match recovery {
            Some(prepared) => prepared,
            None => unix_replacement::resume_stage(&setup)?,
        };
        eprintln!(
            "If setup is interrupted, run the same installer again or finish the original operation with:\n{}",
            unix_replacement::recovery_command(&command)
        );
    }
    setup
        .owner
        .as_mut()
        .context("setup owner missing")?
        .ensure_roots()?;
    if request.mode == SetupMode::AdmitRemoval {
        println!(
            "{}",
            json!({"schema":"airk-setup-result/1", "operation_id": setup.operation.operation_id,
            "kind":setup.operation.kind, "status":"admitted", "receipt":files_receipt_path(&state, setup.operation.operation_id),
            "retired":0,"leftovers":[]})
        );
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    let startup_file = (unix_outer && !inherited && request.mode == SetupMode::Complete)
        .then(mac_terminal::observe)
        .flatten();
    if !removing {
        reuse::withdraw_review(&request.operation)?;
    }
    if let Err(error) = setup.bind_purge_control() {
        return setup.fail(error);
    }
    if let Err(error) = setup.observe_login() {
        return setup.fail(error);
    }
    // Whoever finishes an installation settles the sign-in choice recorded for
    // it, which the wrapper cannot see, whatever the wrapper asked for.
    let mut options = setup.operation.options.clone();
    options.login_startup |= setup.storage_predecessor().is_some() || setup.login_choice_pending();
    let actions = plan::remaining(setup.operation.kind, &options, mode, &setup.recorded())
        .map_err(|code| anyhow::anyhow!("{code}"))?;
    for action in actions {
        setup
            .owner
            .as_mut()
            .context("setup owner missing")?
            .revalidate()?;
        if let Err(error) = setup.perform(action).await {
            if !removing {
                let _ = files::remove_replacement_notice();
            }
            return setup.fail(error);
        }
        #[cfg(all(test, windows))]
        match action {
            Action::Drain => in_place_journey::interrupt_after("drain")?,
            Action::VerifyPlacement => in_place_journey::interrupt_after("placed")?,
            Action::WriteRecord => in_place_journey::interrupt_after("record")?,
            Action::WritePointer => in_place_journey::interrupt_after("pointer")?,
            Action::RegisterLogin => in_place_journey::interrupt_after("login")?,
            Action::Start => in_place_journey::interrupt_after("started")?,
            _ => {}
        }
        if action == Action::Drain
            && setup.owner.as_ref().is_some_and(|owner| {
                owner.active.stage
                    == airk_core::install_record::setup_recovery::active::Stage::Admitted
            })
        {
            setup
                .owner
                .as_mut()
                .context("setup owner missing")?
                .advance(airk_core::install_record::setup_recovery::active::Stage::Prepared)?;
            #[cfg(all(test, windows))]
            in_place_journey::interrupt_after("prepared")?;
        }
    }
    if setup.receipt.closed {
        // Kept through placement (`awaiting_placement`); withdrawn once the
        // operation is closed. A failed removal expires on its own.
        let _ = files::remove_replacement_notice();
        // Report publication follows settlement so a diagnostic failure cannot
        // rewrite the completed native transaction as a failed one.
        if setup.receipt.failure.is_none() {
            if removing && plan::purges(setup.operation.kind, &setup.operation.options) {
                setup.retire_empty_purge_roots()?;
            }
            if removing
                && !cfg!(unix)
                && setup
                    .owner
                    .as_ref()
                    .is_some_and(|owner| !removal_copies::requires_inno_finish(&owner.active))
                && let Some(notice) = removal_copies::prune(&pointer_path, &setup.operation)?
            {
                setup.leave(notice.item, notice.reason, false);
                setup.save_receipt()?;
            }
            let folder = setup
                .operation_path
                .parent()
                .context("operation parent missing")?;
            if setup.receipt.stays_stopped() {
                eprintln!("{STAYS_STOPPED_TEXT}");
            }
            if let Some(record) = &pending {
                record.archive()?;
            }
            leftovers::publish(
                folder,
                &setup.receipt.leftovers,
                Path::new(&files_receipt_path(&state, setup.operation.operation_id)),
            )?;
            if setup.unix_replacement()
                && let Err(error) = unix_replacement::discard_stage(&setup)
            {
                eprintln!(
                    "AIRK kept the setup files at {}. {error:#}",
                    display_path(
                        &setup
                            .program()
                            .join(unix_replacement::stage_name(&setup.operation))
                    )
                );
            }
        }
    }
    if unix_outer
        && !inherited
        && request.mode == SetupMode::Complete
        && setup.receipt.closed
        && setup.receipt.failure.is_none()
        && setup.readiness.is_none()
    {
        unix_replacement::show_completion(&setup);
        #[cfg(target_os = "macos")]
        if let Some(notice) = setup.finish_mac_terminal(startup_file) {
            println!("{notice}");
        }
        return Ok(());
    }
    print_setup_result(&state, &setup.receipt);
    match setup.readiness.take() {
        Some((code, message)) => {
            if code == "login_startup_failed"
                && setup.host == Host::Linux
                && let Ok((airk, id)) = setup.installed_airk()
                && let Ok(manager) =
                    airk_installer::service_manager::ServiceManager::for_installation(
                        &state,
                        &airk,
                        &id.to_string(),
                    )
                && manager.owned_registration_exists().is_ok_and(|owned| owned)
                && let Ok(plan) = manager.plan()
            {
                eprintln!(
                    "To enable login startup once systemd is available, run: systemctl --user enable {}.service",
                    plan.id
                );
            }
            bail!("{code}: {message}")
        }
        None => Ok(()),
    }
}

/// Report a saved Stop to the terminal and share the same outcome marker
/// with the installer finish paths.
const STAYS_STOPPED_TEXT: &str = "AIRK Service stays stopped, as you chose.";
const STAYS_STOPPED_FILE: &str = "stays-stopped.txt";

fn print_setup_result(state: &Path, receipt: &SetupReceipt) {
    let status = if receipt.closed {
        "complete"
    } else {
        "awaiting_placement"
    };
    println!(
        "{}",
        json!({
            "schema": "airk-setup-result/1",
            "operation_id": receipt.operation_id,
            "kind": receipt.kind,
            "status": status,
            "receipt": files_receipt_path(state, receipt.operation_id),
            "retired": receipt.retired.len(),
            "leftovers": receipt.leftovers,
        })
    );
}

fn files_receipt_path(state: &Path, operation_id: Incarnation) -> String {
    state
        .join("setup")
        .join(format!("{operation_id}.json"))
        .display()
        .to_string()
}

/// The role's own image must be the payload's `airk` (§5.7 "own signature or
/// pinned digest verified"): its digest equals the inventory the operation
/// pins; once placed, it also runs from the program folder; and when an
/// installation record exists for these locations, it is that record's `airk`.
fn authorize_image(
    operation: &SetupOperation,
    inventory: &PayloadInventory,
    existing: Option<&Installed>,
    mode: SetupMode,
    own_path: &Path,
    own_digest: Sha256Digest,
    prepared_custody: bool,
) -> Result<()> {
    let listed = &inventory.files[&inventory.executables.airk];
    ensure!(
        listed.sha256 == own_digest,
        "role_admission_refused: this airk image is not the payload's airk"
    );
    let signing = inventory
        .signing
        .as_ref()
        .context("payload_unsigned: missing signing identity")?;
    verify_signature(signing, &[own_path])
        .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
    if matches!(mode, SetupMode::Complete | SetupMode::AdmitRemoval) {
        let program = PathBuf::from(&operation.locations.program);
        let placed = canonical_or_same(&plan::program_file(&program, &inventory.executables.airk));
        if plan::removes(operation.kind) {
            let installed = existing
                .filter(|installed| installed.record.locations == operation.locations)
                .context("removal_ownership_unproven: no exact original installation")?;
            ensure!(
                installed.record.executables.airk.sha256 == own_digest,
                "role_admission_refused: this airk image is not the installed airk"
            );
            verify_signature(&installed.record.signing, &[own_path])
                .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
        } else {
            ensure!(
                placed == own_path || prepared_custody,
                "role_admission_refused: setup must run from {} or its exact prepared owner",
                display_path(&placed)
            );
        }
    }
    Ok(())
}

/// A record's signing as the shared signature check reads it.
fn signature_claim(signing: &Signing) -> airk_process::signature::Claim<'_> {
    use airk_process::signature::Claim;
    match signing {
        Signing::Windows {
            publisher,
            identity_eku,
        } => Claim::Windows {
            publisher,
            identity_eku,
        },
        Signing::Macos { team_id } => Claim::Macos { team_id },
        Signing::Linux { signed, integrity } => Claim::Linux {
            signed: *signed,
            integrity,
        },
    }
}

fn verify_signature(
    signing: &Signing,
    images: &[&Path],
) -> std::result::Result<airk_process::signature::Verdict, airk_process::signature::Refusal> {
    #[cfg(all(test, windows))]
    if let Some(result) = in_place_journey::verify_signed_fixture(signing, images) {
        return result;
    }
    #[cfg(all(test, target_os = "macos"))]
    if let Some(result) = unix_removal_journey::verify_signature(images) {
        return result;
    }
    airk_process::signature::verify(signature_claim(signing), images)
}

fn verify_existing(pointer: &Path) -> Result<()> {
    let discovery = airk_ipc::install_reader::read(pointer, |signing, images| {
        verify_signature(signing, images)
            .map(|_| ())
            .map_err(|error| (error.code.into(), error.message))
    });
    match discovery {
        airk_ipc::install_reader::Discovery::Verified(_) => Ok(()),
        airk_ipc::install_reader::Discovery::NotFound => {
            bail!("removal_ownership_unproven: installation disappeared")
        }
        airk_ipc::install_reader::Discovery::Unverified { code, message } => {
            bail!("{code}: {message}")
        }
    }
}

/// Location problems, and unowned AIRK folders to set aside (role, path).
type LocationReview = (Vec<String>, Vec<(&'static str, PathBuf)>);

/// One running setup operation.
struct Setup {
    operation: SetupOperation,
    operation_path: PathBuf,
    mode: Mode,
    inventory: PayloadInventory,
    existing: Option<Installed>,
    receipt: SetupReceipt,
    clock: Clock,
    host: Host,
    /// A start/health failure: reported at the end, after the remaining
    /// independent steps, never hidden (§9.6.4).
    readiness: Option<(String, String)>,
    owner: Option<transaction::Owner>,
    /// Canonical state directory bound to the admitted purge operation's pinned root.
    purge_control: Option<PathBuf>,
    /// Prior purge authority for reusing this exact data-directory object.
    purged_data_root: Option<airk_core::install_record::setup_recovery::RootIdentity>,
    /// An abandoned owner of another operation this setup takes over (Plan:
    /// what would be taken over).
    takeover: Option<transaction::Abandoned>,
}

fn bounded(text: String) -> String {
    let limit = airk_core::install_record::MAX_SETUP_TEXT;
    if text.len() <= limit {
        return text;
    }
    let mut end = limit - 3;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &text[..end])
}

impl Setup {
    /// The Terminal step of a direct continuation. It compares with the
    /// installed client, so it runs after placement.
    #[cfg(target_os = "macos")]
    fn finish_mac_terminal(&self, startup_file: Option<String>) -> Option<String> {
        use airk_core::install_record::{OperationKind, setup_recovery::active::Target};
        let Target::Place { publication } = &self.owner.as_ref()?.active.target else {
            return None;
        };
        if self.operation.requested_by != "dmg" {
            return None;
        }
        let prior = publication.prior.as_ref().map(|image| &image.record);
        mac_terminal::apply(
            self.operation.kind == OperationKind::Install
                || prior.is_some_and(in_place::replaces_storage),
            prior.map(|record| record.version.as_str()),
            &self.program().join(&self.inventory.executables.airkctl),
            startup_file,
        )
    }

    fn recorded(&self) -> Vec<SetupPhase> {
        self.receipt.steps.iter().map(|step| step.phase).collect()
    }

    fn state(&self) -> PathBuf {
        PathBuf::from(&self.operation.locations.state)
    }

    fn preflight_removal(&mut self) -> Result<()> {
        #[cfg(windows)]
        if let Some(installed) = &self.existing
            && installed.record.installed_by.installer == Installer::Inno
        {
            inno::preflight_removal(
                installed,
                &self.inventory,
                self.operation.payload_inventory_sha256,
            )?;
        }
        if !plan::purges(self.operation.kind, &self.operation.options) {
            return Ok(());
        }
        let state = self.state();
        let pin = if state.try_exists()? {
            let pin = airk_process::directory::OpenedDirectory::open(&state)?;
            airk_ipc::endpoint::require_private_directory_handle(pin.as_file())?;
            self.purge_control = Some(state.canonicalize()?);
            let canonical = airk_process::directory::OpenedDirectory::open(
                self.purge_control
                    .as_deref()
                    .context("purge control missing")?,
            )?;
            ensure!(
                canonical.identity()? == pin.identity()?,
                "setup_owner_refused: purge control changed before admission"
            );
            Some(pin)
        } else {
            None
        };
        let result = self.validate_removal_purge_scope();
        self.purge_control = None;
        drop(pin);
        result
    }

    fn bind_purge_control(&mut self) -> Result<()> {
        if !plan::removes(self.operation.kind)
            || !plan::purges(self.operation.kind, &self.operation.options)
            || self.receipt.reached(SetupPhase::DataPurged)
        {
            return Ok(());
        }
        // An interrupted purge can already have removed the install pointer.
        // Its admitted state root still owns the index catalog.
        let Some(pinned) = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .pinned_root("state")?
        else {
            return Ok(());
        };
        let canonical = self.state().canonicalize()?;
        let resolved = airk_process::directory::OpenedDirectory::open(&canonical)?;
        ensure!(
            resolved.identity()? == pinned.identity()?,
            "setup_owner_refused: canonical purge control differs from the admitted state"
        );
        self.purge_control = Some(canonical);
        Ok(())
    }

    fn program(&self) -> PathBuf {
        PathBuf::from(&self.operation.locations.program)
    }

    /// Append one step and make the receipt durable.
    fn record(
        &mut self,
        phase: SetupPhase,
        outcome: &str,
        detail: impl Into<String>,
    ) -> Result<()> {
        ensure!(
            !phase.is_legacy_trust(),
            "setup receipt phase belongs to legacy trust history"
        );
        if self.unix_replacement()
            && matches!(
                phase,
                SetupPhase::Locked | SetupPhase::ServiceDrained | SetupPhase::Started
            )
        {
            self.receipt.steps.retain(|step| step.phase != phase);
        }
        ensure!(
            self.receipt.steps.len() < airk_core::install_record::MAX_SETUP_STEPS,
            "setup receipt step budget exhausted"
        );
        self.receipt.steps.push(SetupStep {
            phase,
            at_unix_ms: (self.clock)(),
            outcome: bounded(outcome.to_owned()),
            detail: bounded(detail.into()),
        });
        self.save_receipt()
    }

    fn save_receipt(&self) -> Result<()> {
        let state = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .pinned_root("state")?
            .context("setup state missing")?;
        files::write_receipt(&state, &self.receipt)
    }

    fn leave(&mut self, item: impl Into<String>, reason: impl Into<String>, restarts: bool) {
        let context = self
            .state()
            .join("setup")
            .join(format!("{}.json", self.operation.operation_id));
        predecessor_roster::retain_bounded(
            &mut self.receipt.leftovers,
            Leftover {
                item: item.into(),
                reason: reason.into(),
                restarts_old_service: restarts,
            },
            &context,
        );
    }

    /// A resumed setup finds the same facts again and names them once.
    fn leave_once(&mut self, item: impl Into<String>, reason: impl Into<String>) {
        let (item, reason) = (item.into(), reason.into());
        if !self
            .receipt
            .leftovers
            .iter()
            .any(|known| known.item == item && known.reason == reason)
        {
            self.leave(item, reason, false);
        }
    }

    /// Close the receipt with the failure and return it.
    fn fail(&mut self, error: anyhow::Error) -> Result<()> {
        let message = format!("{error:#}");
        let code = message
            .split(':')
            .next()
            .filter(|code| {
                !code.is_empty()
                    && code
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase() || byte == b'_')
            })
            .unwrap_or("setup_failed")
            .to_owned();
        self.receipt.failure = Some(SetupFailure {
            code: bounded(code),
            message: bounded(message),
            at_unix_ms: (self.clock)(),
        });
        self.receipt.closed = true;
        // A receipt that cannot be written leaves the original error to report.
        if !self.receipt.steps.is_empty() || std::fs::symlink_metadata(self.state()).is_ok() {
            let _ = self.save_receipt();
        }
        Err(error)
    }

    async fn perform(&mut self, action: Action) -> Result<()> {
        if inno::resume_seal_required(self.receipt.reached(SetupPhase::PointerWritten), action) {
            inno::seal_published(self)?;
        }
        match action {
            Action::Lock => self.lock(),
            Action::RetirePredecessors => self.retire(),
            Action::Drain => self.drain().await,
            Action::VerifyPlacement => self.verify_placement(),
            Action::WriteRecord => self.write_record(),
            Action::WritePointer => self.write_pointer(),
            Action::RegisterLogin => self.sign_in_startup(),
            Action::Start => self.start(),
            Action::RetireLegacyTrust => self.retire_legacy_trust(),
            Action::UnregisterLogin => self.unregister_login(),
            Action::RemovePointer => self.remove_pointer(),
            Action::RemoveRecord => self.remove_record(),
            Action::PurgeData => self.purge_data(),
            Action::Close => self.close(),
        }
    }

    /// U39/U50 location checks (placing kinds) or the installation match
    /// (removing kinds); problems are returned, not raised.
    fn location_problems(&self) -> Result<Vec<String>> {
        Ok(self.review_locations(None, false, false)?.0)
    }

    fn review_locations(
        &self,
        settled_program: Option<&Path>,
        reusable_program: bool,
        adopting_kept_data: bool,
    ) -> Result<LocationReview> {
        let mut set_aside = Vec::new();
        let locations = &self.operation.locations;
        if plan::removes(self.operation.kind) {
            return Ok((
                match &self.existing {
                    Some(installed) if installed.record.locations != *locations => vec![format!(
                        "operation_installation_mismatch: the operation names other locations than the installation at {}",
                        display_path(Path::new(&installed.pointer.program))
                    )],
                    _ => Vec::new(),
                },
                set_aside,
            ));
        }
        let mut problems =
            plan::location_conflicts(locations, &effects::reserved_roots()?, cfg!(windows));
        let replaces_predecessor = self.replaces_predecessor();

        let fresh_namespace = replaces_predecessor
            || (self.existing.is_none()
                && in_place::managed_request(self.host, &self.operation)
                && plan::roles(locations).into_iter().skip(1).enumerate().all(
                    |(index, (_, path))| {
                        path.ends_with(plan::managed_storage_suffix(self.install_id(), index))
                    },
                ));
        if fresh_namespace {
            let prior = self
                .existing
                .as_ref()
                .map(|installed| &installed.record.locations);
            problems.extend(in_place::managed_location_problems(locations, prior)?);
        }
        let listed: std::collections::BTreeSet<String> =
            self.inventory.files.keys().cloned().collect();
        for (role, path) in plan::roles(locations) {
            let owner = match files::existing_ancestor(&path) {
                Some(owner) => owner,
                None => {
                    problems.push(format!(
                        "{role} location {} has no existing folder",
                        display_path(&path)
                    ));
                    continue;
                }
            };
            let checked = if owner == path {
                files::owned_folder(&owner)
            } else {
                in_place::require_parent(&owner, &path)
            };
            if let Err(error) = checked {
                problems.push(format!("{role} location: {error:#}"));
                continue;
            }
            if owner != path {
                continue;
            }
            // `settled_predecessor` checks and empties this folder.
            if role == "program" && settled_program == Some(path.as_path()) {
                continue;
            }
            if self.owner.is_some()
                || self.owns_in_place_locations()
                || (role == "program" && replaces_predecessor)
            {
                continue;
            }
            if fresh_namespace && role != "program" {
                if !self.abandoned_root(role, &path)? {
                    problems.push(format!(
                        "fresh_location_occupied: {role} location {} already exists, and AIRK cannot prove that an unfinished setup created it. Nothing was replaced. Move this folder away, or delete it if you do not need it, and run setup again",
                        display_path(&path)
                    ));
                }
                continue;
            }
            let acceptable = match role {
                "data" | "state" | "cache" | "logs" if adopting_kept_data => true,
                "data" if self.purged_data_root.is_some() => {
                    let live = airk_process::directory::OpenedDirectory::open(&path)?;
                    self.purged_data_root.as_ref().is_some_and(|original| {
                        transaction::native(&live)
                            .is_ok_and(|identity| original.matches_live(&identity))
                    })
                }
                "program" if reusable_program => true,
                // Placed files are this payload's; nothing else may be there.
                "program" if self.mode == Mode::Complete || fixture_placement(&self.operation) => {
                    let entries = files::list_files(&path)?;
                    let exact = entries
                        .iter()
                        .all(|name| listed.contains(name) || name == INVENTORY_FILE);
                    if exact {
                        if entries.iter().any(|name| name == INVENTORY_FILE) {
                            let inventory = files::read_bounded(
                                &path.join(INVENTORY_FILE),
                                airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
                                false,
                            )?;
                            ensure!(
                                files::digest_bytes(&inventory)
                                    == self.operation.payload_inventory_sha256,
                                "candidate_payload_unverified: existing inventory differs from the approved operation"
                            );
                        }
                        for (relative, expected) in &self.inventory.files {
                            let (digest, bytes) = files::digest_file(&path.join(relative))?;
                            ensure!(
                                digest == expected.sha256 && bytes == expected.bytes,
                                "candidate_payload_unverified: {relative} differs from the approved inventory"
                            );
                        }
                    }
                    exact
                }
                #[cfg(unix)]
                "program"
                    if self.operation.kind == airk_core::install_record::OperationKind::Install
                        && self.existing.is_none()
                        && in_place::is_unix_installer_request(self.host, &self.operation) =>
                {
                    files::reusable_unix_program(&path, &self.inventory)
                }
                // Full removal leaves the original setup receipts in the otherwise empty state root.
                "state" => files::setup_receipts_only(&path)?,
                _ => files::absent_or_empty(&path)?,
            };
            if acceptable {
                continue;
            }
            if self.owner.is_none()
                && self.mode == Mode::Prepare
                && self.operation.kind != airk_core::install_record::OperationKind::Install
                && files::recognizably_airk(role, &path)?
            {
                set_aside.push((role, path));
                continue;
            }
            problems.push(format!(
                "{role} location {} is not empty and is not this installation's; choose an empty folder",
                display_path(&path)
            ));
        }
        Ok((problems, set_aside))
    }

    /// Whether the setup this one takes over from created this storage folder
    /// and never published it. It then holds nothing but setup's own records.
    fn abandoned_root(&self, role: &str, path: &Path) -> Result<bool> {
        if !self
            .takeover
            .as_ref()
            .is_some_and(|found| found.keeps_installation() && !found.published())
        {
            return Ok(false);
        }
        Ok(
            transaction::unpublished_root(&files::pointer_path()?, role, path)?
                && if role == "state" {
                    transaction::holds_only_setup_records(&files::pointer_path()?, path)?
                } else {
                    files::absent_or_empty(path)?
                },
        )
    }

    fn lock(&mut self) -> Result<()> {
        if plan::removes(self.operation.kind)
            && plan::purges(self.operation.kind, &self.operation.options)
            && !self.receipt.reached(SetupPhase::PointerRemoved)
        {
            self.validate_removal_purge_scope()?;
        }
        let problems = self.location_problems()?;
        ensure!(
            problems.is_empty(),
            "location_refused: {}",
            problems.join("; ")
        );
        if self.mode == Mode::Prepare
            && !plan::removes(self.operation.kind)
            && let Some(blocker) = effects::old_extension_blocker(VERSION)
        {
            bail!("{blocker}");
        }
        // The I4 readers require the program folder itself to be private;
        // Inno would create it with the parent's inherited ACL, so setup
        // creates it owner-only before placement (Windows).
        #[cfg(windows)]
        if self.mode == Mode::Prepare && !plan::removes(self.operation.kind) {
            let program = self.program();
            if !program.try_exists()? {
                airk_ipc::endpoint::prepare_root(&program).with_context(|| {
                    format!(
                        "location_refused: AIRK could not create its program folder {}",
                        display_path(&program)
                    )
                })?;
            }
        }
        if !self.receipt.reached(SetupPhase::Locked) {
            self.record(SetupPhase::Locked, "locked", format!("{:?}", self.mode))?;
        }
        Ok(())
    }

    fn unix_setup_refusal(
        &self,
        installed: &Installed,
        reason: &str,
        next: Option<&str>,
        code: Option<&str>,
        verified_open: bool,
    ) -> String {
        let record = &installed.record;
        let installed_as = match record.installed_by.installer {
            Installer::Portable => "through the retired portable registration",
            Installer::AppFirstLaunch => "by opening the AIRK app",
            Installer::InstallSh => "with install.sh",
            Installer::Dmg => "from an AIRK disk image",
            Installer::Inno => "with Windows Setup",
        };
        let relative = record.executables.airkctl.path.replace('\\', "/");
        let client = if record.locations.program.ends_with('/') {
            format!("{}{relative}", record.locations.program)
        } else {
            format!("{}/{relative}", record.locations.program)
        };
        let quoted = Self::posix_quote(&client);
        let mut text = if record.installed_by.installer == Installer::AppFirstLaunch {
            format!(
                "AIRK Service {} was installed {} in {}. {reason} Your indexes and settings are unchanged.",
                record.version,
                installed_as,
                display_path(Path::new(&record.locations.program)),
            )
        } else {
            format!(
                "AIRK Service {} is installed {} in {}. {reason} Your indexes and settings are unchanged.",
                record.version,
                installed_as,
                display_path(Path::new(&record.locations.program)),
            )
        };
        if verified_open {
            text.push_str("\nTo keep using the installed version, run:");
            text.push_str(&format!("\n{quoted} open"));
        }
        if let Some(next) = next {
            text.push('\n');
            text.push_str(next);
        }
        if let Some(code) = code {
            text.push('\n');
            text.push_str(code);
        }
        text
    }

    fn posix_quote(text: &str) -> String {
        let text = {
            #[cfg(windows)]
            {
                text.strip_prefix(r"\\?\").unwrap_or(text)
            }
            #[cfg(not(windows))]
            {
                text
            }
        };
        format!("'{}'", text.replace('\'', "'\"'\"'"))
    }

    fn unix_package_reason(&self) -> &'static str {
        match self.host {
            Host::Linux => "This Linux installer can only replace AIRK installed with install.sh.",
            Host::Macos => {
                "This disk image can only replace AIRK installed from an AIRK disk image."
            }
            Host::Windows => "This installer can only replace its matching AIRK package.",
        }
    }

    fn unix_error_code(error: &anyhow::Error) -> Option<String> {
        let text = error.to_string();
        let code = text.split_once(':')?.0;
        (!code.is_empty()
            && code
                .bytes()
                .all(|byte| byte == b'_' || byte.is_ascii_lowercase() || byte.is_ascii_digit()))
        .then(|| code.to_owned())
    }

    fn unix_error_detail<'a>(text: &'a str, code: &str) -> &'a str {
        text.strip_prefix(code)
            .and_then(|detail| detail.strip_prefix(':'))
            .map_or(text, str::trim_start)
    }

    fn unix_proof_recovery(installed: &Installed, code: &str, detail: &str) -> Option<String> {
        let version = &installed.record.version;
        if code == "in_place_payload_unverified" {
            if let Some(relative) = detail.strip_suffix(" belongs to no verified payload") {
                return Some(format!(
                    "AIRK will not replace {relative} because it cannot recognize the file. Restore it from the AIRK {version} package for this platform if that package contains it. Otherwise move the unrecognized file out of the AIRK program folder to keep it. Then run this installer again."
                ));
            }
            let relative = detail
                .strip_suffix(" changed since installation")
                .or_else(|| detail.strip_suffix(" could not be verified"))?;
            return Some(format!(
                "AIRK will not replace {relative} because it cannot recognize the file. Restore it from the AIRK {version} package for this platform, then run this installer again."
            ));
        }
        if code == "installation_unverified" {
            let program = Path::new(&installed.record.locations.program);
            for executable in [
                &installed.record.executables.airk,
                &installed.record.executables.airkctl,
            ] {
                let path = plan::program_file(program, &executable.path);
                if detail.strip_prefix(path.to_str()?).is_some_and(|rest| {
                    matches!(
                        rest,
                        " changed content" | " changed size" | " is not a regular file"
                    )
                }) {
                    return Some(format!(
                        "AIRK will not replace {} because it cannot recognize the file. Restore it from the AIRK {version} package for this platform, then run this installer again.",
                        executable.path
                    ));
                }
            }
        }
        None
    }

    fn clean_break_blocker(&self) -> Option<String> {
        self.existing.as_ref().map(|installed| format!(
            "clean_break_uninstall_required: complete the installed AIRK Service's owned uninstall before installing again. Review its index and local state removal. For AIRK Service {} in {} the state is {}, the default index storage is {}, the cache is {}, and the logs are {}. A new catalog starts empty and needs explicit indexing.",
            installed.record.version,
            display_path(Path::new(&installed.record.locations.program)),
            display_path(Path::new(&installed.record.locations.state)),
            display_path(Path::new(&installed.record.locations.data)),
            display_path(Path::new(&installed.record.locations.cache)),
            display_path(Path::new(&installed.record.locations.logs)),
        ))
    }

    fn replaces_predecessor(&self) -> bool {
        self.existing.as_ref().is_some_and(|installed| {
            !plan::removes(self.operation.kind)
                && in_place::same_package(self.host, &self.operation, &installed.record)
                && in_place::replaces_storage(&installed.record)
        })
    }

    /// The record this operation replaces with fresh storage. It stays the same
    /// after the new record is published, unlike `existing`.
    fn storage_predecessor(&self) -> Option<&InstallRecord> {
        use airk_core::install_record::setup_recovery::active::Target;
        let Target::Place { publication } = &self.owner.as_ref()?.active.target else {
            return None;
        };
        publication
            .prior
            .as_ref()
            .map(|prior| &prior.record)
            .filter(|prior| in_place::replaces_storage(prior))
    }

    fn owns_in_place_locations(&self) -> bool {
        self.existing.as_ref().is_some_and(|installed| {
            in_place::same_package(self.host, &self.operation, &installed.record)
                && in_place::current_state(&installed.record)
                && installed.record.locations == self.operation.locations
        })
    }

    fn placement_kind(
        &self,
        notices: &mut Vec<Leftover>,
        before_changes: bool,
        resets_settings: bool,
    ) -> Result<airk_core::install_record::OperationKind> {
        let Some(installed) = &self.existing else {
            ensure!(
                !in_place::is_replacement_request(&self.operation),
                "in_place_installation_missing: no current AIRK Service to upgrade or repair"
            );
            return Ok(self.operation.kind);
        };

        let unix_installer_request =
            in_place::is_unix_installer_request(self.host, &self.operation);
        if !in_place::same_package(self.host, &self.operation, &installed.record) {
            if unix_installer_request {
                bail!(
                    "{}",
                    self.unix_setup_refusal(
                        installed,
                        self.unix_package_reason(),
                        None,
                        Some("clean_break_uninstall_required"),
                        true,
                    )
                );
            }
            if let Some(blocker) = self.clean_break_blocker() {
                bail!("{blocker}");
            }
        }
        if installed.record.schema != RECORD_SCHEMA {
            if unix_installer_request {
                bail!(
                    "{}",
                    self.unix_setup_refusal(
                        installed,
                        "This version cannot update this installation.",
                        None,
                        Some("clean_break_uninstall_required"),
                        false,
                    )
                );
            }
            if let Some(blocker) = self.clean_break_blocker() {
                bail!("{blocker}");
            }
        }
        let kind = match in_place::replacement_kind(
            self.host,
            &installed.record,
            &self.operation,
            &self.inventory.version,
        ) {
            Ok(kind) => kind,
            Err(error) if in_place::is_unix_installer_request(self.host, &self.operation) => {
                let Some(code) = Self::unix_error_code(&error) else {
                    return Err(error);
                };
                let reason = match code.as_str() {
                    "in_place_downgrade_refused" => format!(
                        "This package contains {}, which is older than the installed version.",
                        self.inventory.version
                    ),
                    "in_place_locations_mismatch" => {
                        "An in-place setup must use the five installed folders.".into()
                    }
                    "in_place_reset_refused" => {
                        "An in-place upgrade or repair must keep the installed data.".into()
                    }
                    "in_place_state_incompatible" => {
                        let detail = error
                            .chain()
                            .skip(1)
                            .map(ToString::to_string)
                            .filter(|reason| !reason.is_empty())
                            .collect::<Vec<_>>()
                            .join(": ");
                        if detail.is_empty() {
                            "The retained AIRK state cannot be read by this version.".into()
                        } else {
                            detail
                        }
                    }
                    "in_place_version_unverified" => {
                        "The installed AIRK version cannot be verified.".into()
                    }
                    _ => Self::unix_error_detail(&error.to_string(), &code).to_owned(),
                };
                let next = match code.as_str() {
                    "in_place_downgrade_refused" => Some(format!(
                        "Use a matching installer for {} or newer to update.",
                        installed.record.version
                    )),
                    "in_place_locations_mismatch" => {
                        let locations = &installed.record.locations;
                        let installer = match self.host {
                            Host::Linux => "./install.sh",
                            Host::Macos => "./Install\\ AIRK.command",
                            Host::Windows => return Err(error),
                        };
                        Some(format!(
                            "To use the installed folders, run:\n{installer} --program-dir {} --data-dir {} --state-dir {} --cache-dir {} --logs-dir {}",
                            Self::posix_quote(&locations.program),
                            Self::posix_quote(&locations.data),
                            Self::posix_quote(&locations.state),
                            Self::posix_quote(&locations.cache),
                            Self::posix_quote(&locations.logs),
                        ))
                    }
                    _ => None,
                };
                let recovery = Self::unix_proof_recovery(installed, &code, &reason);
                let next = next.or(recovery);
                let verified_open = matches!(
                    code.as_str(),
                    "in_place_downgrade_refused"
                        | "in_place_locations_mismatch"
                        | "in_place_reset_refused"
                );
                bail!(
                    "{}",
                    self.unix_setup_refusal(
                        installed,
                        &reason,
                        next.as_deref(),
                        Some(&code),
                        verified_open,
                    )
                );
            }
            Err(error) => return Err(error),
        };
        let verified = in_place::verify_installation(self, installed).and_then(|mut stray| {
            if !resets_settings && !in_place::replaces_storage(&installed.record) {
                stray.extend(in_place::verify_state(
                    Path::new(&installed.record.locations.state),
                    Some(Path::new(&installed.record.locations.data)),
                    before_changes,
                )?);
            }
            Ok(stray)
        });
        match verified {
            Ok(observed) => notices.extend(observed),
            Err(error) if error.is::<in_place::SetupStateBusy>() => return Err(error),
            Err(error) => {
                if in_place::is_unix_installer_request(self.host, &self.operation) {
                    let Some(code) = Self::unix_error_code(&error) else {
                        return Err(error);
                    };
                    let detail = if code == "in_place_state_incompatible" {
                        format!("{error:#}")
                    } else {
                        error.to_string()
                    };
                    let reason = Self::unix_error_detail(&detail, &code);
                    let recovery = Self::unix_proof_recovery(installed, &code, reason);
                    bail!(
                        "{}",
                        self.unix_setup_refusal(
                            installed,
                            reason,
                            recovery.as_deref(),
                            Some(&code),
                            false,
                        )
                    );
                }
                if self.operation.requested_by == "inno"
                    && self
                        .takeover
                        .as_ref()
                        .is_some_and(|found| !found.removal && !found.published())
                    && format!("{error:#}").contains("in_place_payload_unverified")
                {
                    let started = transaction::unfinished_version(&files::pointer_path()?)?
                        .map_or_else(String::new, |version| format!(" (AIRK {version})"));
                    return Err(error.context(format!(
                        "Run the installer you started with{started} to continue the interrupted placement. Its files are partly in place, so no other version can take over. If you no longer have it, download that version again"
                    )));
                }
                return Err(error);
            }
        }
        Ok(kind)
    }

    fn operation_preflight(&self) -> Result<()> {
        if !plan::removes(self.operation.kind) {
            ensure!(
                self.inventory.version == setup_version(),
                "candidate_build_mismatch: inventory {} differs from setup {}",
                self.inventory.version,
                setup_version()
            );
        }
        plan::reset_admission(
            self.operation.kind,
            &self.operation.options,
            self.operation.acknowledgements.index_reset,
            self.owner.is_some(),
            self.existing.as_ref().is_some_and(|installed| {
                let installer = installed.record.installed_by.installer;
                (self.operation.requested_by == "airkctl" && installer == Installer::Portable)
                    || (self.host == Host::Windows
                        && matches!(self.operation.requested_by.as_str(), "inno" | "airkctl")
                        && installer == Installer::Inno)
            }),
        )
        .map_err(|reason| anyhow::anyhow!("state_reset_required: {reason}"))
    }

    fn retire(&mut self) -> Result<()> {
        if in_place::is_replacement_request(&self.operation) {
            return self.record(
                SetupPhase::PredecessorsRetired,
                "skipped",
                "in-place replacement",
            );
        }
        let candidate = self.operation.payload_inventory_sha256.to_string();
        let operation = effects::retirement_operation(self.operation.operation_id);
        let found = effects::predecessors(&candidate, &operation)?;
        let required = found
            .iter()
            .filter(|found| !matches!(found.plan, Ok((false, _))))
            .count();
        plan::acknowledged(&self.operation, required).map_err(|code| {
            anyhow::anyhow!(
                "{code}: {required} earlier AIRK installation(s) will be stopped and removed with their indexes; acknowledge predecessor removal and the index reset"
            )
        })?;
        let (mut removed, mut left) = (0, 0);
        for predecessor in found {
            let install = predecessor.install.display().to_string();
            if matches!(predecessor.plan, Ok((false, _))) {
                continue;
            }
            match effects::retire(&predecessor.install, &candidate, &operation) {
                Ok(_) => {
                    removed += 1;
                    if self.receipt.retired.len() < airk_core::install_record::MAX_SETUP_LEFTOVERS {
                        self.receipt.retired.push(bounded(install));
                    }
                }
                Err(error) => {
                    left += 1;
                    let reason = format!("{error:#}");
                    let restarts = reason.contains("login startup");
                    self.leave(install, reason, restarts);
                }
            }
        }
        for item in effects::unretired_items()? {
            left += 1;
            self.leave(item.item, item.reason, item.restarts_old_service);
        }
        // Report a leftover that can restart an old service first (§9.3).
        self.receipt
            .leftovers
            .sort_by_key(|leftover| !leftover.restarts_old_service);
        let outcome = if removed + left == 0 {
            "none_found"
        } else if left > 0 {
            "leftovers_preserved"
        } else {
            "retired"
        };
        self.record(
            SetupPhase::PredecessorsRetired,
            outcome,
            format!("{removed} owned roots retired; {left} leftover observations made (not an exact artifact count); inspect the bounded list and any uncertainty/omission markers"),
        )
    }

    fn check_removal_before_stop(&self) -> Result<()> {
        let installed = self
            .existing
            .as_ref()
            .context("original installation is missing")?;
        if installed.record.installed_by.installer != Installer::Portable {
            let (airk, install_id) = self.removal_target().context("sign-in owner missing")?;
            if self.host == Host::Macos {
                #[cfg(target_os = "macos")]
                if self
                    .owner
                    .as_ref()
                    .is_some_and(|owner| removal_copies::newer_macos_removal(&owner.active))
                {
                    mac_login::review_older_removal(installed, &airk, &self.operation_path)?;
                    return Ok(());
                }
                mac_login::apply(&airk, install_id, "status", Some(&self.operation_path))
                    .with_context(|| {
                        format!(
                            "login_startup_removal_failed: AIRK sign-in entry for {}",
                            airk.display()
                        )
                    })?;
            } else {
                airk_installer::service_manager::ServiceManager::for_installation(
                    &self.state(),
                    &airk,
                    &install_id.to_string(),
                )?
                .preflight_uninstall()
                .context("login_startup_removal_failed")?;
            }
        }
        #[cfg(windows)]
        if installed.record.installed_by.installer == Installer::Inno {
            inno::preflight_removal(
                installed,
                &self.inventory,
                self.operation.payload_inventory_sha256,
            )?;
        }
        Ok(())
    }

    async fn drain(&mut self) -> Result<()> {
        let unix = self.unix_replacement();
        // Each control root is asked in the protocol of the service that owns
        // it: the installed record's for the installed service, this build's
        // for one this operation already placed and started.
        let mut controls = vec![(self.state(), setup_protocol())];
        let mut images = vec![self.inventory.files[&self.inventory.executables.airk].sha256];
        let mut paths = vec![
            plan::program_file(&self.program(), &self.inventory.executables.airk),
            plan::program_file(&self.program(), &self.inventory.executables.airkctl),
        ];
        if let Some(installed) = &self.existing {
            let record = &installed.record;
            let installed_state = PathBuf::from(&record.locations.state);
            let protocol = effects::lifecycle::recorded_protocol(record, setup_protocol())?;
            controls.retain(|(control, _)| *control != installed_state);
            controls.push((installed_state, protocol));
            images.push(record.executables.airk.sha256);
            let program = PathBuf::from(&record.locations.program);
            paths.push(plan::program_file(&program, &record.executables.airk.path));
            paths.push(plan::program_file(
                &program,
                &record.executables.airkctl.path,
            ));
        }
        controls.sort();
        paths.sort();
        paths.dedup();
        let removing = plan::removes(self.operation.kind);
        let replacing = self.mode == Mode::Prepare || unix || removing;
        // `airk service repair` waits above the installer script it started.
        let repair =
            unix && self.operation.kind == airk_core::install_record::OperationKind::Repair;
        let waiting_cli = self
            .existing
            .as_ref()
            .filter(|_| {
                cfg!(unix) && (repair || removing && self.operation.requested_by == "airkctl")
            })
            .map(|installed| {
                let record = &installed.record;
                effects::WaitingClient {
                    image: plan::program_file(
                        Path::new(&record.locations.program),
                        &record.executables.airkctl.path,
                    ),
                    through_installer: repair,
                }
            });
        use airk_core::install_record::setup_recovery::active::Stage;
        let unstarted_removal = removing
            && self
                .owner
                .as_ref()
                .context("setup owner missing")?
                .active
                .stage
                == Stage::Admitted;
        if unstarted_removal {
            self.check_removal_before_stop()?;
        }
        if replacing && paths.iter().any(|path| path.is_file()) {
            // Before the service stops: editor windows end their sessions on
            // the installed images instead of waiting to reconnect (§9.6.2).
            let now = (self.clock)();
            let program = self
                .existing
                .as_ref()
                .map(|installed| installed.record.locations.program.clone())
                .unwrap_or_else(|| self.program().display().to_string());
            files::write_replacement_notice(&ReplacementNotice {
                schema: REPLACEMENT_NOTICE_SCHEMA.into(),
                operation_id: self.operation.operation_id,
                program,
                created_unix_ms: now,
                expires_unix_ms: now + MAX_REPLACEMENT_NOTICE_LIFETIME_MS,
            })
            .context("replacement_notice_unwritten: open editor windows could not be told to release AIRK")?;
        }
        if unstarted_removal {
            let record = &self
                .existing
                .as_ref()
                .context("original installation is missing")?
                .record;
            let cli = plan::program_file(
                Path::new(&record.locations.program),
                &record.executables.airkctl.path,
            );
            effects::await_sessions_with_waiting_cli(&[cli], waiting_cli.as_ref())?;
            // Only now can drain or the registry checkpoint affect the service.
            self.owner
                .as_mut()
                .context("setup owner missing")?
                .advance(Stage::Prepared)?;
        }
        let mut details = Vec::new();
        let mut outcome = "not_running";
        for (control, protocol) in &controls {
            let (observed, detail) =
                effects::lifecycle::drain_service(control, *protocol, &images).await?;
            if observed == "stopped" {
                outcome = "stopped";
            }
            details.push(detail);
        }
        // The verified macOS login job can keep opening the service image
        // during a resumed removal. Unregister it after Prepared and before
        // waiting for the installed images. Still wait for other processes.
        let mut early_login_removal = None;
        if replacing {
            let observe = || effects::await_sessions_with_waiting_cli(&paths, waiting_cli.as_ref());
            if removing
                && self.host == Host::Macos
                && self.existing.as_ref().is_some_and(|installed| {
                    installed.record.installed_by.installer != Installer::Portable
                })
            {
                let (login, observation) =
                    effects::finish_removal_drain(|| self.remove_login_registration(), observe)?;
                early_login_removal = Some(login);
                details.push(observation);
            } else {
                details.push(observe()?);
            }
            // The admitted setup operation fences compliant starts until the
            // replacement or removal has settled. Certify the stopped registry
            // before any directory or program file can be moved or removed.
            if !self.replaces_predecessor() && !settings_reset::was_reset(&self.receipt) {
                for (control, _) in &controls {
                    effects::checkpoint_stopped_registry(control)?;
                }
            }
        }
        if (self.mode == Mode::Prepare || unix) && in_place::is_replacement_request(&self.operation)
        {
            if !self.replaces_predecessor() && !settings_reset::was_reset(&self.receipt) {
                for notice in in_place::verify_state(
                    &self.state(),
                    Some(Path::new(&self.operation.locations.data)),
                    false,
                )? {
                    self.leave(notice.item, notice.reason, notice.restarts_old_service);
                }
            }
            // Retain the ownership proof before replacing the program inventory.
            in_place::retain_prior_inventory(self)?;
        }
        if self.mode != Mode::Prepare
            && !plan::removes(self.operation.kind)
            && let Some((prior, _)) = self
                .owner
                .as_ref()
                .context("setup owner missing")?
                .moved_prior()?
        {
            let program = Path::new(&prior.record.locations.program);
            details.push(effects::await_sessions(&[
                program.join(&prior.record.executables.airk.path),
                program.join(&prior.record.executables.airkctl.path),
            ])?);
        }
        if let Some((prior, _)) = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .moved_prior()?
            && prior.record.installed_by.installer != Installer::Portable
        {
            let airk = Path::new(&prior.record.locations.program)
                .join(&prior.record.executables.airk.path);
            effects::unregister_login(
                self.host,
                Path::new(&prior.record.locations.state),
                &airk,
                prior.record.install_id,
                Some(&self.operation_path),
            )
            .context(
                "old_login_startup_removal_failed: old program must not restart after relocation",
            )?;
        }
        self.record(SetupPhase::ServiceDrained, outcome, details.join("; "))?;
        if let Some((outcome, detail)) = early_login_removal {
            self.record(SetupPhase::LoginUnregistered, outcome, detail)?;
        }
        Ok(())
    }

    fn verify_payload(&self) -> Result<&'static str> {
        self.candidate_image()?;
        let program = self.program();
        files::no_links(&program)?;
        for (relative, listed) in &self.inventory.files {
            let path = plan::program_file(&program, relative);
            let (digest, bytes) = files::digest_file(&path)
                .with_context(|| format!("installation_incomplete: {relative}"))?;
            ensure!(
                digest == listed.sha256 && bytes == listed.bytes,
                "installation_incomplete: {relative} differs from the payload inventory"
            );
        }
        let version = setup_version();
        ensure!(
            self.inventory.version == version,
            "pair_mismatch: the payload is version {}, this airk is {version}",
            self.inventory.version
        );
        let airkctl = plan::program_file(&program, &self.inventory.executables.airkctl);
        let (inventory_sha256, bundle_sha256) = airk_https::admin_plane::embedded_asset_digests();
        ensure!(
            self.inventory.admin_assets.inventory_sha256 == inventory_sha256
                && self.inventory.admin_assets.bundle_sha256 == bundle_sha256,
            "admin_assets_mismatch: the payload inventory names other admin assets than this airk embeds"
        );
        let signing = self.inventory.signing.as_ref().context(
            "payload_unsigned: this payload carries no signing identity; install a signed build",
        )?;
        // The I4 readers' own check (contracts §5.4.3), so the record is
        // written only for a pair they will accept (plan §9.6.3).
        let airk = plan::program_file(&program, &self.inventory.executables.airk);
        let verdict = verify_signature(signing, &[airkctl.as_path(), airk.as_path()])
            .map_err(|refusal| anyhow::anyhow!("{}: {}", refusal.code, refusal.message))?;
        let signatures = match verdict {
            airk_process::signature::Verdict::Signed => "the pair's signatures verify against C10",
            airk_process::signature::Verdict::DigestOnly => {
                "the pair is unsigned (Linux: integrity rests on the record digest)"
            }
        };
        #[cfg(not(all(test, windows)))]
        let check_cli = airk_installer::service_manager::check_executable_identity;
        #[cfg(all(test, windows))]
        let check_cli = in_place_journey::check_cli;
        check_cli(&airkctl, &format!("airk {version}"))
            .context("pair_mismatch: the placed airk reports another version")?;
        Ok(signatures)
    }

    fn unix_replacement(&self) -> bool {
        in_place::is_unix_installer_request(self.host, &self.operation)
            && self.existing.as_ref().is_some_and(|installed| {
                in_place::is_unix_replacement(&self.operation, &installed.record)
            })
    }

    fn verify_placement(&mut self) -> Result<()> {
        let unix = self.unix_replacement();
        let placement = if unix {
            unix_replacement::install(self)?
        } else {
            (0, 0)
        };
        let signatures = self.verify_payload()?;
        let (files, folders) = if !unix && in_place::is_replacement_request(&self.operation) {
            in_place::retire_prior_payload(self)?
        } else {
            placement
        };
        let retired = if files > 0 || folders > 0 {
            format!(
                "; retired {files} files and {folders} empty directories from the original payload"
            )
        } else {
            String::new()
        };
        kept::index_again(self)?;
        self.record(
            SetupPhase::Placed, "verified", format!(
                "{} files match the payload inventory; the pair reports version {}; {signatures}{retired}",
                self.inventory.files.len(),
                setup_version()
            ),
        )
    }

    /// Keep the original identity for in-place placement and its login integration.
    fn install_id(&self) -> Incarnation {
        if in_place::is_replacement_request(&self.operation)
            && let Some(installed) = &self.existing
        {
            return installed.record.install_id;
        }
        plan::fresh_install_id(self.operation.operation_id)
    }

    fn candidate_record(&self) -> Result<InstallRecord> {
        let executable = |relative: &str| {
            let listed = &self.inventory.files[relative];
            Executable {
                path: relative.to_owned(),
                sha256: listed.sha256,
                bytes: listed.bytes,
            }
        };
        let installer = match self.operation.requested_by.as_str() {
            "inno" => Installer::Inno,
            "dmg" => Installer::Dmg,
            "app-first-launch" => Installer::AppFirstLaunch,
            "install-sh" => Installer::InstallSh,
            _ if fixture_placement(&self.operation) => Installer::Portable,
            other => bail!("setup_operation_refused: unknown installer {other:?}"),
        };
        let record = InstallRecord {
            schema: RECORD_SCHEMA.into(),
            install_id: self.install_id(),
            version: self.inventory.version.clone(),
            channel: self.inventory.channel.clone(),
            target: self.inventory.target.clone(),
            contracts: Contracts {
                i1_protocol: setup_protocol(),
                i2_contract: I2_CONTRACT,
                i3_admin: airk_endpoint::admin_contract::I3_CONTRACT,
                i4_record: I4_RECORD,
                state: state_contract_for(installer).into(),
            },
            executables: Executables {
                airkctl: executable(&self.inventory.executables.airkctl),
                airk: executable(&self.inventory.executables.airk),
            },
            admin_assets: self.inventory.admin_assets.clone(),
            locations: self.operation.locations.clone(),
            signing: self
                .inventory
                .signing
                .clone()
                .context("payload_unsigned: no signing identity")?,
            installed_by: InstalledBy {
                operation_id: self.operation.operation_id,
                installer,
                installed_unix_ms: (self.clock)(),
            },
        };
        Ok(record)
    }

    fn candidate_image(
        &self,
    ) -> Result<airk_core::install_record::setup_recovery::InstallationImage> {
        let record = self.candidate_record()?;
        let pointer = InstallPointer {
            schema: POINTER_SCHEMA.into(),
            install_id: record.install_id,
            program: record.locations.program.clone(),
            record: RECORD_FILE.into(),
            record_sha256: files::digest_bytes(&airk_core::install_record::canonical(&record)),
            version: record.version.clone(),
            written_unix_ms: record.installed_by.installed_unix_ms,
        };
        let image =
            airk_core::install_record::setup_recovery::InstallationImage { pointer, record };
        image
            .validate()
            .map_err(|error| anyhow::anyhow!("installation_unverified: {}", error.code()))?;
        Ok(image)
    }

    fn write_record(&mut self) -> Result<()> {
        if self.unix_replacement() {
            unix_replacement::verify_inventory_destination(self)?;
        }
        let record = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .candidate()?
            .record
            .clone();
        let external = self
            .operation_path
            .parent()
            .context("operation folder")?
            .join(INVENTORY_FILE);
        if external.try_exists()? {
            let bytes = files::read_bounded(
                &external,
                airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
                false,
            )?;
            ensure!(
                files::digest_bytes(&bytes) == self.operation.payload_inventory_sha256,
                "payload_inventory_mismatch: original operation inventory changed"
            );
            let program = self
                .owner
                .as_ref()
                .context("setup owner missing")?
                .pinned_root("program")?
                .context("program root missing")?;
            airk_ipc::private_record::write_owner_at(
                &program,
                INVENTORY_FILE,
                &bytes,
                airk_core::install_record::payload_inventory::MAX_INVENTORY_BYTES,
                true,
            )?;
        }
        // The service keeps index storage under `locations.data` and its cache
        // under `locations.cache`; an index setup review needs the data folder
        // to exist. Setup creates these private folders when needed.
        files::prepare_locations(&self.operation.locations)?;
        let program = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .pinned_root("program")?
            .context("program root missing")?;
        files::write_record(&program, &record)?;
        self.record(
            SetupPhase::RecordWritten,
            "written",
            format!(
                "install {} in {}",
                record.install_id, self.operation.locations.program
            ),
        )
    }

    fn write_pointer(&mut self) -> Result<()> {
        let pointer = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .candidate()?
            .pointer
            .clone();
        let bytes = files::record_bytes(&self.program())?;
        InstallRecord::decode(&bytes, &pointer)
            .map_err(|error| anyhow::anyhow!("installation_unverified: {}", error.code()))?;
        let authority = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .authority();
        files::write_pointer(authority, &pointer)?;
        self.owner
            .as_mut()
            .context("setup owner missing")?
            .advance(airk_core::install_record::setup_recovery::active::Stage::PairPublished)?;
        inno::seal_published(self)?;
        self.cleanup_moved_program()?;
        self.existing = files::read_installation()?;
        self.record(
            SetupPhase::PointerWritten,
            "written",
            files::pointer_path()?.display().to_string(),
        )
    }

    fn cleanup_moved_program(&mut self) -> Result<()> {
        let Some((prior, root)) = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .moved_prior()?
        else {
            return Ok(());
        };
        let program = PathBuf::from(&prior.record.locations.program);
        let prior_image = airk_core::install_record::setup_recovery::InstallationImage {
            pointer: prior.pointer.clone(),
            record: prior.record.clone(),
        };
        let Some(expected) =
            transaction::replacement_inventory(&files::pointer_path()?, &prior_image)?
        else {
            self.leave(program.display().to_string(),"old payload retained: no settled original inventory proof; remove only through its original installer/recovery",false);
            return Ok(());
        };
        let inventory = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .prior_inventory(&root, expected)?;
        let old_cli = plan::program_file(&program, &prior.record.executables.airkctl.path);
        let _ = self.remove_link(&program, &old_cli);
        self.remove_rk(&root, &program, &old_cli, prior.record.install_id);
        let listed = inventory.files.keys().cloned().collect();
        for relative in plan::program_removal(&listed, &inventory.executables.airk) {
            let file = inventory.files.get(&relative);
            match effects::program_files::remove(
                &root,
                &relative,
                file.map_or(expected, |file| file.sha256),
                file.map(|file| file.bytes),
            ) {
                Ok(
                    effects::program_files::Removal::Removed
                    | effects::program_files::Removal::Absent,
                ) => {}
                Ok(effects::program_files::Removal::Changed) => self.leave(
                    program.join(&relative).display().to_string(),
                    "old payload changed; preserved",
                    false,
                ),
                Err(error) => self.leave(
                    program.join(&relative).display().to_string(),
                    format!("old payload preserved: {error:#}"),
                    false,
                ),
            }
        }
        self.leave(program.display().to_string(),"old exact I4 record and directory retained for publication recovery; listed matching payload files retired, other files preserved",false);
        Ok(())
    }

    /// This operation's installation as the pointer now names it.
    fn installed(&self) -> Result<&Installed> {
        self.existing
            .as_ref()
            .filter(|installed| installed.record.locations == self.operation.locations)
            .context("installation_incomplete: the install pointer does not name this installation")
    }

    fn installed_airk(&self) -> Result<(PathBuf, Incarnation)> {
        let installed = self.installed()?;
        Ok((
            plan::program_file(&self.program(), &installed.record.executables.airk.path),
            installed.record.install_id,
        ))
    }

    fn register_login(&mut self) -> Result<()> {
        let (airk, install_id) = self.installed_airk()?;
        let (phase, outcome, detail) = effects::register_login(
            self.host,
            &self.state(),
            &airk,
            install_id,
            Some(&self.operation_path),
        );
        if phase == SetupPhase::LoginFailed {
            self.readiness = Some(("login_startup_failed".into(), detail.clone()));
        }
        self.record(phase, outcome, detail)
    }

    /// macOS starts a changed sign-in entry only after it was registered again.
    /// Without this, AIRK could stay off after the next sign-in, or keep
    /// running at the low speed of the earlier entry. A setup that failed, or
    /// whose service did not start, leaves the entry to the setup that repairs
    /// it. The receipt keeps a finished renewal, so a resumed setup does not
    /// ask macOS a second time.
    fn renew_mac_login(
        &mut self,
        renew: impl FnOnce(&Path, Incarnation, &Path) -> Result<bool>,
    ) -> Result<()> {
        const ITEM: &str = "AIRK sign-in startup";
        const REFUSED: &str = "AIRK may not start when you sign in. To update the sign-in setting, run `airk service settings --login off` and then `airk service settings --login on`.";
        // New storage makes a new installation; its report names the entry.
        if self.host != Host::Macos
            || self.storage_predecessor().is_some()
            || self.readiness.is_some()
            || self.receipt.failure.is_some()
            || self.receipt.reached(SetupPhase::LoginRegistered)
            || !self
                .owner
                .as_ref()
                .is_some_and(transaction::Owner::renews_login)
        {
            return Ok(());
        }
        let renewed = self
            .installed_airk()
            .and_then(|(airk, install_id)| renew(&airk, install_id, &self.operation_path));
        match renewed {
            Ok(false) => Ok(()),
            Ok(true) => {
                self.receipt
                    .leftovers
                    .retain(|left| left.item != ITEM || left.reason != REFUSED);
                self.record(SetupPhase::LoginRegistered, "renewed", "")
            }
            Err(error) => {
                self.leave_once(ITEM, REFUSED);
                if self.receipt.reached(SetupPhase::LoginFailed) {
                    return Ok(());
                }
                // The report has no room for the cause; the receipt keeps it.
                self.record(
                    SetupPhase::LoginFailed,
                    "login_failed",
                    format!("{error:#}"),
                )
            }
        }
    }

    /// Record the sign-in startup of the installation this one replaces, while
    /// nothing is published. A resumed Prepare looks again.
    fn observe_login(&self) -> Result<()> {
        use airk_core::install_record::setup_recovery::active::Stage;
        let (Some(owner), Some(prior)) = (&self.owner, self.storage_predecessor()) else {
            return Ok(());
        };
        if self.host == Host::Macos || owner.active.stage != Stage::Admitted {
            return Ok(());
        }
        effects::observe_login(&owner.candidate()?.record, prior)
            .context("sign_in_startup_unrecorded: setup could not record whether AIRK starts at sign-in; nothing was replaced")
    }

    /// Whether this or an earlier setup left a sign-in choice to finish.
    fn login_choice_pending(&self) -> bool {
        self.host != Host::Macos
            && airk_installer::service_manager::login_choice_pending(&self.state())
    }

    /// Finish the recorded sign-in choice, then register startup if this
    /// operation itself asks for it.
    fn sign_in_startup(&mut self) -> Result<()> {
        let moved = self.storage_predecessor().is_some();
        if moved && self.host == Host::Macos {
            // The registration belongs to the application, not to a state folder.
            self.leave(
                "AIRK sign-in startup",
                "not verified: setup replaced the AIRK app and did not check its sign-in registration. If AIRK should start at sign-in, check it in System Settings > General > Login Items & Extensions",
                false,
            );
            return self.save_receipt();
        }
        if self.login_choice_pending() {
            return self.settle_login();
        }
        if moved
            || self.unix_replacement()
            || !self.operation.options.login_startup
            || self.receipt.reached(SetupPhase::LoginRegistered)
        {
            return Ok(());
        }
        self.clean_orphaned_split_logins();
        self.register_login()
    }

    fn clean_orphaned_split_logins(&mut self) {
        let Ok((airk, install_id)) = self.installed_airk() else {
            return;
        };
        match effects::clean_orphaned_split_logins(self.host, &self.state(), &airk, install_id) {
            Ok(cleanup) => {
                for kept in cleanup.kept {
                    self.leave(
                        format!("sign-in entry {}", kept.entry),
                        format!(
                            "left in place because {} could not be confirmed deleted ({})",
                            kept.executable, kept.reason
                        ),
                        false,
                    );
                }
            }
            Err(error) => {
                self.leave(
                    "AIRK sign-in startup",
                    format!("could not check for leftover AIRK sign-in entries: {error:#}"),
                    false,
                );
            }
        }
    }

    /// Settle the recorded choice. Its outcome decides sign-in startup for this
    /// operation, whatever the wrapper asked for: it is saved in the receipt,
    /// where a resume finds it, before the record is cleared.
    fn settle_login(&mut self) -> Result<()> {
        use airk_installer::service_manager::CarriedLogin;
        let (airk, install_id) = self.installed_airk()?;
        let settled = match effects::settle_login(&self.state(), &airk, install_id, true) {
            Ok(settled) => settled,
            Err(error) => {
                let detail = format!("{error:#}. Run this installer again to finish");
                self.readiness = Some(("login_startup_failed".into(), detail.clone()));
                return self.record(SetupPhase::LoginFailed, "login_failed", detail);
            }
        };
        let (outcome, detail) = match settled {
            None => return Ok(()),
            Some(CarriedLogin::On { previous }) => (
                "carried_over",
                format!("{}; in place of sign-in entry {previous}", airk.display()),
            ),
            Some(CarriedLogin::Off) => ("not_registered", "sign-in startup was off".into()),
            Some(CarriedLogin::Left { entry, reason }) => {
                self.leave(
                    format!("sign-in entry {entry}"),
                    login_left(self.host, &reason),
                    false,
                );
                ("not_registered", format!("{entry}: {reason}"))
            }
            Some(CarriedLogin::Unreadable { reason }) => {
                let file = self.leave_login_record(&reason);
                ("not_registered", format!("{file}: {reason}"))
            }
        };
        self.record(SetupPhase::LoginRegistered, outcome, detail)?;
        // Any other record stays until this operation closes, so that a package
        // that takes over before then settles it the same way.
        if outcome == "carried_over" {
            self.clear_settled_login()?;
        }
        Ok(())
    }

    /// Clear the recorded choice once the receipt holds its outcome. Returns
    /// whether the receipt changed: a file that could not be cleared, or that
    /// is not the record, stays where it is and is reported.
    fn clear_settled_login(&mut self) -> Result<bool> {
        if !self.receipt.reached(SetupPhase::LoginRegistered) || !self.login_choice_pending() {
            return Ok(false);
        }
        let (_, install_id) = self.installed_airk()?;
        match effects::forget_login(&self.state(), install_id) {
            Ok(()) => Ok(false),
            Err(error) => {
                self.leave_login_record(&format!("{error:#}"));
                self.save_receipt()?;
                Ok(true)
            }
        }
    }

    /// Report the file in the startup record's place, and return its path.
    fn leave_login_record(&mut self, reason: &str) -> String {
        let file = display_path(&airk_installer::service_manager::login_choice_file(
            &self.state(),
        ));
        self.leave(
            file.clone(),
            login_record_left(self.host, plan::removes(self.operation.kind), reason),
            plan::removes(self.operation.kind),
        );
        file
    }

    fn start(&mut self) -> Result<()> {
        if effects::saved_stop(&self.state()) {
            return self.record(
                SetupPhase::Started,
                STAYS_STOPPED,
                "the user stopped AIRK before this setup",
            );
        }
        let installed = self.installed()?;
        let airkctl =
            plan::program_file(&self.program(), &installed.record.executables.airkctl.path);
        match effects::start(&airkctl) {
            Ok(health) => {
                self.record(SetupPhase::Started, "started", "airk service start")?;
                self.record(SetupPhase::Healthy, "healthy", health)
            }
            Err(error) => {
                let message = format!("{error:#}");
                self.readiness = Some(("service_not_healthy".into(), message.clone()));
                self.record(SetupPhase::Started, "failed", message)
            }
        }
    }

    /// The installation identity a removal acts on (`None`: nothing installed).
    fn removal_target(&self) -> Option<(PathBuf, Incarnation)> {
        self.existing.as_ref().map(|installed| {
            (
                plan::program_file(&self.program(), &installed.record.executables.airk.path),
                installed.record.install_id,
            )
        })
    }

    fn unregister_login(&mut self) -> Result<()> {
        // The Mac drain can already have recorded this step before the
        // precomputed removal plan reaches its regular unregister action.
        if self.receipt.reached(SetupPhase::LoginUnregistered) {
            return Ok(());
        }
        let (outcome, detail) = self.remove_login_registration()?;
        self.record(SetupPhase::LoginUnregistered, outcome, detail)
    }

    fn remove_login_registration(&mut self) -> Result<(&'static str, &'static str)> {
        if self
            .existing
            .as_ref()
            .is_some_and(|installed| installed.record.installed_by.installer == Installer::Portable)
        {
            return Ok(("absent", "portable installation owns no login integration"));
        }
        let Some((airk, install_id)) = self.removal_target() else {
            return Ok(("absent", "no installation"));
        };
        #[cfg(target_os = "macos")]
        if self
            .owner
            .as_ref()
            .is_some_and(|owner| removal_copies::newer_macos_removal(&owner.active))
            && let Some(installed) = &self.existing
            && mac_login::review_older_removal(installed, &airk, &self.operation_path)?
        {
            return Ok((
                "absent",
                "original placement opted out of login startup and its job is absent",
            ));
        }
        // An unfinished replacement may still have the earlier entry.
        if self.login_choice_pending() {
            use airk_installer::service_manager::CarriedLogin;
            let state = self.state();
            match effects::settle_login(&state, &airk, install_id, false) {
                Ok(Some(CarriedLogin::Unreadable { reason })) => {
                    self.leave_login_record(&reason);
                }
                Ok(settled) => {
                    if let Some(CarriedLogin::Left { entry, reason }) = settled {
                        self.leave(
                            format!("sign-in entry {entry}"),
                            format!("left as it was found: {reason}. Remove it in the OS sign-in settings if you do not need it"),
                            true,
                        );
                    }
                    self.save_receipt()?;
                    if let Err(error) = effects::forget_login(&state, install_id) {
                        self.leave_login_record(&format!("{error:#}"));
                    }
                }
                Err(error) => self.leave(
                    "earlier AIRK sign-in entry",
                    format!("could not be removed: {error:#}"),
                    true,
                ),
            }
        }
        match effects::unregister_login(
            self.host,
            &self.state(),
            &airk,
            install_id,
            Some(&self.operation_path),
        ) {
            Ok(outcome) => Ok((outcome, "")),
            Err(error) => {
                #[cfg(target_os = "macos")]
                let error = if self
                    .owner
                    .as_ref()
                    .is_some_and(|owner| removal_copies::newer_macos_removal(&owner.active))
                {
                    let resume = mac_login::resume_step(&self.operation_path)?;
                    anyhow::anyhow!(
                        "The installed bundle could not verify or remove its sign-in entry for {}. In System Settings > General > Login Items & Extensions, verify the AIRK entry for this installation is off. If it is off and the refusal continues, keep the diagnostic files and contact AIRK support. {error:#}\n{resume}",
                        airk.display()
                    )
                } else {
                    error
                };
                let reason = format!("{error:#}");
                self.leave("login startup registration", reason.clone(), true);
                Err(anyhow::anyhow!("login_startup_removal_failed: {reason}"))
            }
        }
    }

    /// Local trust plan C: retire an HTTPS build's owned CA and TLS files
    /// (`http_endpoint::legacy_trust`). A portable installation owned no OS
    /// trust; without an installation or a state root there is nothing to
    /// retire. A failure leaves the CA and its receipt for review and is
    /// recorded, never fatal.
    fn retire_legacy_trust(&mut self) -> Result<()> {
        if in_place::is_replacement_request(&self.operation) {
            return self.record(
                SetupPhase::LegacyTrustRetired,
                "skipped",
                "in-place replacement",
            );
        }
        if self
            .existing
            .as_ref()
            .is_some_and(|installed| installed.record.installed_by.installer == Installer::Portable)
        {
            return self.record(
                SetupPhase::LegacyTrustRetired,
                "absent",
                "portable installation owns no OS trust integration",
            );
        }
        if self.existing.is_none() {
            return self.record(SetupPhase::LegacyTrustRetired, "absent", "no installation");
        }
        match effects::retire_legacy_trust(&self.state()) {
            Ok((detail, residue)) => {
                for item in residue {
                    self.leave("user certificate trust", item, false);
                }
                self.record(SetupPhase::LegacyTrustRetired, "retired", detail)
            }
            Err(error) => {
                let reason = format!("{error:#}");
                self.leave("user certificate trust", reason.clone(), false);
                self.record(SetupPhase::LegacyTrustRetired, "left", reason)
            }
        }
    }

    fn remove_pointer(&mut self) -> Result<()> {
        if plan::purges(self.operation.kind, &self.operation.options) {
            self.validate_removal_purge_scope()?;
        }
        let outcome = match &self.existing {
            Some(installed) if installed.record.locations == self.operation.locations => {
                if files::remove_pointer(
                    self.owner
                        .as_ref()
                        .context("setup owner missing")?
                        .authority(),
                    &self
                        .existing
                        .as_ref()
                        .context("original installation missing")?
                        .pointer,
                )? {
                    "removed"
                } else {
                    "absent"
                }
            }
            Some(_) => "names_other_installation",
            None => "absent",
        };
        self.record(SetupPhase::PointerRemoved, outcome, "")
    }

    /// The record, then (macOS, Linux) the placed files and the owned
    /// `airk` link: there `airk service uninstall` is the uninstaller.
    fn remove_record(&mut self) -> Result<()> {
        let program = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .pinned_root("program")?;
        if let Some(program_pin) = &program
            && let Some(installed) = &self.existing
            && plan::removes_owned_shortcuts(installed.record.installed_by.installer)
        {
            let id = installed.record.install_id;
            let root = PathBuf::from(&installed.record.locations.program);
            let target = plan::program_file(&root, &installed.record.executables.airkctl.path);
            self.remove_rk(program_pin, &root, &target, id);
        }
        let removed = if let Some(program) = program {
            files::remove_record(
                &program,
                &self
                    .existing
                    .as_ref()
                    .context("original installation missing")?
                    .record,
            )?
        } else {
            false
        };
        let outcome = if removed { "removed" } else { "absent" };
        self.owner
            .as_mut()
            .context("setup owner missing")?
            .advance(airk_core::install_record::setup_recovery::active::Stage::RemovalApplied)?;
        let detail = if self.existing.as_ref().is_some_and(|installed| {
            plan::removes_owned_program(self.host, installed.record.installed_by.installer)
        }) {
            self.remove_program()?
        } else {
            String::new()
        };
        self.record(SetupPhase::RecordRemoved, outcome, detail)
    }

    /// Delete exactly the files the payload inventory lists while they still
    /// match it (receipts only, §9.3), the inventory and the owned link, then
    /// the folders they leave empty. Anything else is left and reported.
    fn remove_program(&mut self) -> Result<String> {
        let program = self.program();
        match std::fs::symlink_metadata(&program) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok("the program folder is absent".into());
            }
            Err(error) => return Err(error).context("program location could not be verified"),
        }
        files::no_links(&program)?;
        let program_pin = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .pinned_root("program")?
            .context("original program root not pinned")?;
        let airkctl = plan::program_file(&program, &self.inventory.executables.airkctl);
        let portable = self.existing.as_ref().is_some_and(|installed| {
            installed.record.installed_by.installer == Installer::Portable
        });
        let link = if portable {
            "portable installation owns no PATH link".into()
        } else {
            self.remove_link(&program, &airkctl)
        };
        let installed = self
            .existing
            .as_ref()
            .context("original installation missing")?;
        let approved = transaction::approved_inventory(&files::pointer_path()?, installed)?;
        let full_proof = approved == Some(self.operation.payload_inventory_sha256);
        ensure!(
            approved.is_none() || full_proof,
            "original removal inventory proof changed"
        );
        let keep_portable = portable && !plan::purges(self.operation.kind, &self.operation.options);
        ensure!(
            !keep_portable || full_proof,
            "program_cleanup_incomplete: portable keep-data removal requires the original approved payload inventory"
        );
        let entries = plan::cleanup_candidates(
            &self.inventory,
            &installed.record,
            self.operation.payload_inventory_sha256,
            full_proof,
        );
        if !full_proof {
            self.leave(program.display().to_string(),"unproven legacy inventory: only exact I4 executables retired; support files/inventory preserved for original-installer recovery",false);
        }
        let order = entries
            .iter()
            .map(|(name, _, _)| name.clone())
            .collect::<Vec<_>>();
        let mut removed = 0;
        for (relative, digest, bytes) in entries {
            let path = plan::program_file(&program, &relative);
            match effects::program_files::remove(&program_pin, &relative, digest, bytes) {
                Ok(effects::program_files::Removal::Removed) => removed += 1,
                Ok(effects::program_files::Removal::Absent) => {}
                Ok(effects::program_files::Removal::Changed) if keep_portable => bail!(
                    "program_cleanup_incomplete: {} differs from the approved payload and was preserved",
                    display_path(&path)
                ),
                Ok(effects::program_files::Removal::Changed) => self.leave(
                    path.display().to_string(),
                    "it differs from the payload inventory, so it was not removed",
                    false,
                ),
                Err(error) if portable => {
                    return Err(error).with_context(|| {
                        format!(
                            "program_cleanup_incomplete: could not remove {}",
                            display_path(&path)
                        )
                    });
                }
                Err(error) => self.leave(
                    path.display().to_string(),
                    format!("it could not be removed: {error}"),
                    false,
                ),
            }
        }
        if cfg!(windows) || plan::purges(self.operation.kind, &self.operation.options) {
            for folder in plan::program_folders(&order) {
                let _ = effects::program_files::empty_folder(&program_pin, &folder);
            }
        }
        let kept_stages = unix_replacement::retire_settled_stages(
            self.owner.as_ref().context("setup owner missing")?,
            &program_pin,
            self.host,
        );
        for (path, reason) in kept_stages {
            self.leave_once(path.display().to_string(), reason);
        }
        drop(program_pin);
        if let Err(error) = self
            .owner
            .as_mut()
            .context("setup owner missing")?
            .remove_program_root(&program)
        {
            self.leave(
                program.display().to_string(),
                format!("the program folder was preserved: {error:#}"),
                false,
            );
        }
        Ok(format!("{removed} program files removed; {link}"))
    }

    /// Remove the `airk` link named by the installer's link receipt when
    /// it still points at this installation's `airk`, then the receipt.
    fn remove_link(&mut self, program: &Path, airkctl: &Path) -> String {
        let receipt = program.join(plan::LINK_RECEIPT);
        if std::fs::symlink_metadata(&receipt).is_err() {
            return "no airk link was owned".into();
        }
        let link = files::read_bounded(&receipt, 4096, false)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|text| plan::owned_link(&text, airkctl));
        let Some(Ok(link)) = link else {
            self.leave(
                receipt.display().to_string(),
                "the airk link receipt does not name this installation's airk, so it and its link were left",
                false,
            );
            return "the airk link receipt was left".into();
        };
        let observed = match std::fs::symlink_metadata(&link) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                plan::LinkObservation::Absent
            }
            Ok(metadata) if metadata.file_type().is_symlink() => std::fs::read_link(&link)
                .map(plan::LinkObservation::Link)
                .unwrap_or(plan::LinkObservation::Other),
            _ => plan::LinkObservation::Other,
        };
        let outcome = match plan::link_action(&observed, airkctl) {
            plan::LinkAction::Remove => match std::fs::remove_file(&link) {
                Ok(()) => "the airk link was removed",
                Err(error) => {
                    self.leave(
                        link.display().to_string(),
                        format!("the airk link could not be removed: {error}"),
                        false,
                    );
                    return "the airk link was left".into();
                }
            },
            plan::LinkAction::AlreadyGone => "the airk link was already absent",
            plan::LinkAction::Leave(reason) => {
                self.leave(link.display().to_string(), reason, false);
                "the airk link was left"
            }
        };
        let _ = std::fs::remove_file(&receipt);
        outcome.into()
    }

    fn validate_removal_purge_scope(&self) -> Result<()> {
        ensure!(
            self.operation.acknowledgements.index_reset,
            "state_reset_required: purge requires explicit reset acknowledgement"
        );
        ensure!(
            !self
                .receipt
                .leftovers
                .iter()
                .any(|item| item.item == "user certificate trust"),
            "purge_refused: legacy TLS retirement is incomplete; its state was preserved"
        );
        Self::validate_purge_locations(&self.operation.locations, self.purge_control.as_deref())
    }

    fn validate_purge_locations(
        install_locations: &airk_core::install_record::Locations,
        control: Option<&Path>,
    ) -> Result<()> {
        use airk_host::user_paths::canonical_location;
        use airk_store::service::registry::ServiceRegistry;

        let data = Path::new(&install_locations.data);
        let state = match control {
            Some(state) if state.join("service-1.4.sqlite3").try_exists()? => state,
            _ => return Ok(()),
        };
        let registry = ServiceRegistry::open_saved(state)?;
        let registrations = registry
            .bindings()?
            .into_iter()
            .map(|binding| {
                registry
                    .retained_project(binding)
                    .map(|project| project.registration)
            })
            .collect::<Result<Vec<_>>>()?;
        let locations = plan::roles(install_locations)
            .into_iter()
            .map(|(role, path)| {
                if role == "state" {
                    Ok(state.to_path_buf())
                } else {
                    canonical_location(&path)
                }
            })
            .collect::<Result<Vec<_>>>()?;
        let data = canonical_location(data)?;
        for registration in &registrations {
            let storage = canonical_location(Path::new(&registration.data_root))?;
            let external = !storage.starts_with(&data);
            if external && !registry.project_removal_complete(registration.binding)? {
                if !registry.is_registered(registration.binding)? {
                    if let Some(index) =
                        registry.retained_index_for_binding(registration.binding)?
                    {
                        bail!(
                            "purge_refused: The folder {} was removed from AIRK, but its index is still stored in {}. Your source files stay in place.\nTo delete that index, open AIRK Admin, find the folder under Removed folders, and choose Review and delete.\nYou can also run this command.\nairk index purge --in {}\nLet AIRK finish deleting the index before trying again.",
                            display_path(Path::new(&registration.root)),
                            display_path(&storage),
                            index.id
                        );
                    }
                    bail!(
                        "purge_refused: AIRK is still cleaning up the index for the project at {}. Its storage is at {}. Wait for cleanup to finish, then try again.",
                        display_path(Path::new(&registration.root)),
                        display_path(&storage)
                    );
                }
                let index = registry
                    .catalog_index_for_binding(registration.binding)
                    .ok()
                    .flatten();
                let (id, name) = index.map_or_else(
                    || ("<index-id>".into(), "'<index name>'".into()),
                    |index| {
                        let name = if cfg!(windows) {
                            format!("'{}'", index.name.replace('\'', "''"))
                        } else {
                            Self::posix_quote(&index.name)
                        };
                        (index.id.to_string(), name)
                    },
                );
                let shell = if cfg!(windows) { " in PowerShell" } else { "" };
                bail!(
                    "purge_refused: The project at {} has an index stored in {}.\nRemove the folder from AIRK, then delete its stored index. Your source files stay in place.\nIn AIRK Admin, open Folders, choose the folder and open Storage and removal. Choose Review removal, then Review and delete.\nYou can also run these commands{shell}. The first shows what will change and prints the request_id for the second.\nairk folder remove {id} --preview --json\nairk folder remove {id} --apply <request_id> --confirm={name}\nairk index purge --in {id}\nLet AIRK finish deleting the index before trying again.",
                    display_path(Path::new(&registration.root)),
                    display_path(&storage)
                );
            }
            for source in registry.retained_source_roots(registration.binding)? {
                let source = canonical_location(Path::new(&source))?;
                ensure!(
                    locations
                        .iter()
                        .all(|location| !source.starts_with(location)
                            && !location.starts_with(&source)),
                    "purge_refused: a registered source overlaps an installation location: {}",
                    display_path(&source)
                );
            }
        }
        Ok(())
    }

    fn purge_data(&mut self) -> Result<()> {
        // The trust owner reports unproved or incomplete TLS retirement as a
        // leftover. The bulk state purge must not erase its recovery evidence.
        ensure!(
            !self
                .receipt
                .leftovers
                .iter()
                .any(|item| item.item == "user certificate trust"),
            "purge_refused: legacy TLS retirement is incomplete; its state was preserved"
        );
        let locations = self.operation.locations.clone();
        let pointer = files::pointer_path()?;
        let owner = self.owner.as_ref().context("setup owner missing")?;
        let airk_core::install_record::setup_recovery::active::Target::Remove { installation } =
            &owner.active.target
        else {
            bail!("purge lacks its original installation");
        };
        let placement = airk_ipc::install_reader::setup_placement(&pointer, installation)?;
        let protected = vec![
            self.program(),
            pointer
                .parent()
                .context("install pointer folder")?
                .to_path_buf(),
        ];
        let mut removed = 0;
        for (role, location) in [
            ("data", &locations.data),
            ("cache", &locations.cache),
            ("logs", &locations.logs),
            ("state", &locations.state),
        ] {
            if let Some(held) = self
                .owner
                .as_ref()
                .context("setup owner missing")?
                .pinned_root(role)?
            {
                if let Some(roots) = placement.as_ref().map(|original| &original.selected_roots) {
                    let original = match role {
                        "cache" => Some(&roots.cache),
                        "logs" => Some(&roots.logs),
                        _ => None,
                    };
                    if let Some(binding) = original {
                        use airk_core::install_record::setup_recovery::RootObservation;
                        let expected = match &binding.initial {
                            RootObservation::Present { identity } => Some(identity),
                            RootObservation::Absent => {
                                binding.created.as_ref().map(|created| &created.identity)
                            }
                        };
                        let actual = transaction::native(&held)?;
                        if !expected.is_some_and(|original| original.matches_live(&actual)) {
                            self.leave(location.clone(), format!("preserved the changed {role} folder and its contents during removal"), false);
                            continue;
                        }
                    }
                }
                if role == "data" {
                    let data = airk_host::user_paths::canonical_location(Path::new(location))?;
                    for path in &protected {
                        let path = airk_host::user_paths::canonical_location(path)?;
                        ensure!(
                            !path.starts_with(&data),
                            "purge_refused: {} contains {}",
                            display_path(&data),
                            display_path(&path)
                        );
                    }
                    let control = match self.purge_control.as_deref() {
                        Some(control) if control.join("service-1.4.sqlite3").try_exists()? => {
                            Some(control)
                        }
                        _ => None,
                    };
                    let report = airk_store::service::data_scope::purge_installation_storage(
                        held.as_file(),
                        &data,
                        control,
                    )?;
                    removed += report.removed;
                    let reason = if control.is_some() {
                        "AIRK kept this path because it could not verify index storage or file ownership"
                    } else {
                        "AIRK kept this path because the original index catalog is unavailable"
                    };
                    for path in report.preserved {
                        let printable = path
                            .to_str()
                            .is_some_and(|text| !text.chars().any(char::is_control));
                        let (item, reason) = if printable {
                            (display_path(&path), reason)
                        } else {
                            (
                                format!("{path:?}"),
                                "AIRK kept this path because its name could not be verified",
                            )
                        };
                        self.leave(item, reason, false);
                    }
                } else {
                    let keep = if role == "state" {
                        &["setup"][..]
                    } else {
                        &[][..]
                    };
                    removed += effects::purge_held(&held, Path::new(location), &protected, keep)?;
                }
            }
        }
        self.owner
            .as_mut()
            .context("setup owner missing")?
            .revalidate()?;
        self.leave(
            display_path(&self.state().join("setup")),
            "AIRK kept the receipts and retained inventories used to verify setup and removal",
            false,
        );
        self.record(
            SetupPhase::DataPurged,
            "purged",
            format!("{removed} entries removed from the data, state, cache and log locations"),
        )
    }

    fn alias_home() -> Result<PathBuf> {
        #[cfg(all(test, windows))]
        if let Some(home) = in_place_journey::home() {
            return Ok(home);
        }
        airk_host::user_paths::home()
    }

    fn remove_rk(
        &mut self,
        program_pin: &airk_process::directory::OpenedDirectory,
        program: &Path,
        airkctl: &Path,
        install_id: Incarnation,
    ) {
        let result = Self::alias_home()
            .and_then(|home| shortcuts::remove(program_pin, &home, airkctl, install_id));
        if let Err(error) = result {
            self.leave(
                program.join(shortcuts::RECEIPT).display().to_string(),
                format!("CLI shortcut and ownership evidence preserved: {error:#}"),
                false,
            );
        }
        if let Err(error) = Self::alias_home()
            .and_then(|home| shortcuts::remove_note(program_pin, &home, airkctl, install_id))
        {
            self.leave(
                program.join("airkctl-aliases.txt").display().to_string(),
                format!("alias note preserved: {error:#}"),
                false,
            );
        }
    }

    fn alias_context(&self) -> Result<shortcuts::AliasContext> {
        let program = self.program();
        Ok(shortcuts::AliasContext {
            target: plan::program_file(&program, &self.inventory.executables.airkctl),
            allow_owned: self.existing.as_ref().is_some_and(|old| {
                old.record.locations.program == self.operation.locations.program
            }) || self.owner.is_some()
                && self.receipt.reached(SetupPhase::PointerWritten),
            program,
            home: Self::alias_home()?,
            install_id: self.install_id(),
            lookup_directory: std::env::current_dir()?,
        })
    }

    fn bind_alias_intent(&mut self, request: &SetupRequest) -> Result<()> {
        if self.unix_replacement() {
            return Ok(());
        }
        if self.operation.options.skip_path_alias_check {
            ensure!(
                request.cli_alias.is_none() && request.cli_alias_search_path.is_none(),
                "CLI alias selection conflicts with the original PATH check opt-out"
            );
            let option = if self.operation.requested_by == "inno" {
                "/SKIPPATHALIASCHECK"
            } else {
                "--skip-path-alias-check"
            };
            self.leave(
                "CLI alias PATH check",
                format!("cli_alias_path_check_skipped: requested by {option}"),
                false,
            );
            return Ok(());
        }
        if plan::removes(self.operation.kind) || fixture_placement(&self.operation) {
            ensure!(
                request.cli_alias.is_none() && request.cli_alias_search_path.is_none(),
                "CLI alias selection is unavailable during removal or private fixture setup"
            );
            return Ok(());
        }
        if let Some(intent) = shortcuts::bind(
            &self.operation_path,
            self.receipt.operation_sha256,
            &self.alias_context()?,
            request.cli_alias.as_ref(),
            request.cli_alias_search_path.as_deref(),
            self.owner.is_some() || !self.receipt.steps.is_empty(),
        )? {
            self.record_alias_path_skips(&intent.search_path, &intent.skipped_paths);
        }
        Ok(())
    }

    fn record_alias_path_skips(&mut self, search: &str, skipped: &shortcuts::PathSkips) {
        for (index, entry) in std::env::split_paths(search).enumerate() {
            if let Some(reason) = skipped.get(&index) {
                let item = if entry.as_os_str().is_empty() {
                    "empty CLI alias PATH entry (original lookup directory)".to_owned()
                } else {
                    entry.display().to_string()
                };
                self.leave(item, reason.receipt_reason(), false);
            }
        }
    }

    fn complete_alias(&mut self) -> Result<()> {
        if self.unix_replacement() {
            return Ok(());
        }
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        if airk_ipc::portable_fixture::selected().is_some() {
            return Ok(());
        }
        #[cfg(windows)]
        if self.operation.requested_by == "inno" {
            #[cfg(test)]
            ensure!(
                in_place_journey::pointer().is_some(),
                "editor shim cleanup requires a private setup test scope"
            );
            #[cfg(not(test))]
            retire_old_editor_shim()?;
        }
        if self.operation.options.skip_path_alias_check {
            return Ok(());
        }
        let Some(intent) =
            shortcuts::load_intent(&self.operation_path, self.receipt.operation_sha256)?
        else {
            return Ok(());
        };
        let mut context = self.alias_context()?;
        context.lookup_directory = intent.lookup_directory.clone();
        let program = self
            .owner
            .as_ref()
            .context("setup owner missing")?
            .pinned_root("program")?
            .context("program root missing")?;
        if let Some(alias) = &intent.alias {
            let mut skipped = shortcuts::PathSkips::new();
            let result = shortcuts::probe(
                &context,
                alias,
                &intent.search_path,
                &intent.path_extensions,
                &mut skipped,
            );
            self.record_alias_path_skips(&intent.search_path, &skipped);
            ensure!(
                result? != "collision",
                "cli_alias_collision: chosen alias became occupied after admission"
            );
        }
        if let Some(old) =
            shortcuts::previous_alias(&program, &context.home, &context.target, context.install_id)?
            && Some(old.as_str()) != intent.alias.as_deref()
        {
            shortcuts::remove(&program, &context.home, &context.target, context.install_id)?;
        }
        if let Some(alias) = &intent.alias {
            shortcuts::install(
                &program,
                &context.home,
                &context.target,
                context.install_id,
                alias,
                |_| Ok(()),
            )?;
        }
        #[cfg(unix)]
        self.record_preserved_unverified_aliases(&context, intent.alias.as_deref());
        shortcuts::write_note(
            &program,
            &context.home,
            &context.target,
            context.install_id,
            intent.alias.as_deref(),
        )
    }

    #[cfg(unix)]
    fn record_preserved_unverified_aliases(
        &mut self,
        context: &shortcuts::AliasContext,
        chosen: Option<&str>,
    ) {
        let mut candidates = Vec::new();
        match chosen {
            None => candidates.push("rk".to_owned()),
            Some("rk") => {}
            Some(name) => {
                candidates.push("rk".to_owned());
                if let Some(rest) = name.strip_prefix("rk")
                    && let Ok(limit) = rest.parse::<u32>()
                {
                    for idx in 1..limit.min(32) {
                        candidates.push(format!("rk{idx}"));
                    }
                }
            }
        }
        for candidate in candidates {
            if let Some((launcher, old_target, reason)) =
                shortcuts::unverified_orphaned_launcher(&context.home, &context.target, &candidate)
            {
                self.leave(
                    launcher.display().to_string(),
                    format!(
                        "left in place because {} could not be confirmed deleted ({reason})",
                        old_target.display()
                    ),
                    false,
                );
            }
        }
    }

    fn retire_empty_purge_roots(&mut self) -> Result<()> {
        let retained = self.operation.locations.clone();
        let mut report_changed = false;
        for (role, location) in [
            ("data", &retained.data),
            ("cache", &retained.cache),
            ("logs", &retained.logs),
        ] {
            let path = Path::new(location);
            if self
                .receipt
                .leftovers
                .iter()
                .any(|item| item.item == *location)
            {
                continue;
            }
            if let Err(error) = self
                .owner
                .as_mut()
                .context("purge owner missing")?
                .remove_empty_purged_root(role, path)
            {
                report_changed = true;
                self.leave(
                    display_path(path),
                    format!("could not remove the empty {role} folder: {error:#}"),
                    false,
                );
            }
        }
        #[cfg(unix)]
        let empty_parents = effects::rooted_purge::empty_default_parents(&retained);
        #[cfg(windows)]
        let empty_parents = effects::empty_default_parents(&retained);
        for parent in empty_parents {
            report_changed = true;
            self.leave(
                display_path(&parent),
                leftovers::EMPTY_DEFAULT_PARENT,
                false,
            );
        }
        if report_changed {
            self.save_receipt()?;
        }
        Ok(())
    }

    fn close(&mut self) -> Result<()> {
        if self.unix_replacement() {
            unix_replacement::finish_app(self);
            self.renew_mac_login(effects::renew_mac_login)?;
        }
        if !plan::removes(self.operation.kind)
            && !self.operation.options.login_startup
            && !self.unix_replacement()
            && self.storage_predecessor().is_none()
            && self.readiness.is_none()
            && self.receipt.failure.is_none()
        {
            self.clean_orphaned_split_logins();
        }
        if !plan::removes(self.operation.kind)
            && self.readiness.is_none()
            && self.receipt.failure.is_none()
            && let Err(error) = self.complete_alias()
        {
            self.leave(
                "CLI alias".to_owned(),
                format!("shortcut unavailable; ownership evidence retained: {error:#}"),
                false,
            );
            return Err(error.context("cli_alias_unavailable"));
        }
        let custody = airk_process::directory::OpenedDirectory::open(
            self.operation_path
                .parent()
                .context("operation parent missing")?,
        )?;
        // Publish the Stop result before closing the receipt, so resuming
        // an already completed operation can still report it.
        if self.receipt.stays_stopped() {
            airk_ipc::private_record::write_private_at(
                &custody,
                STAYS_STOPPED_FILE,
                STAYS_STOPPED_TEXT.as_bytes(),
                512,
                true,
            )?;
        } else if airk_ipc::private_record::remove_private_at(
            &custody,
            STAYS_STOPPED_FILE,
            STAYS_STOPPED_TEXT.as_bytes(),
        )? {
            custody.sync_all()?;
        }
        let original = canonical(&self.operation);
        ensure!(
            files::digest_bytes(&original) == self.receipt.operation_sha256,
            "original operation bytes changed before custody retention"
        );
        if let Some(saved) = airk_ipc::private_record::read_private_at(
            &custody,
            "operation-request.json",
            airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
        )? {
            ensure!(
                saved == original,
                "original recovery backup conflicts with admitted request"
            );
        } else {
            airk_ipc::private_record::write_private_at(
                &custody,
                "operation-request.json",
                &original,
                airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
                false,
            )?;
        }
        if let Some((code, message)) = &self.readiness {
            self.receipt.failure = Some(SetupFailure {
                code: code.clone(),
                message: bounded(message.clone()),
                at_unix_ms: (self.clock)(),
            });
        }
        if plan::removes(self.operation.kind)
            && plan::purges(self.operation.kind, &self.operation.options)
            && self.receipt.failure.is_none()
        {
            let pointer = files::pointer_path()?;
            let authority = pointer
                .parent()
                .context("installation authority parent missing")?;
            self.leave(display_path(authority), leftovers::SETUP_AUTHORITY, false);
        }
        self.receipt.closed = true;
        self.record(SetupPhase::Complete, "closed", "")?;
        if self.receipt.failure.is_some() {
            return Ok(());
        }
        self.clear_settled_login()?;
        #[cfg(all(test, target_os = "macos"))]
        mac_settings_journey::interrupt_at("before-settle");
        self.owner
            .as_mut()
            .context("setup owner missing")?
            .settle(&self.receipt)?;

        // Consume the ordinary admission filename. Retain the exact backup and
        // raw inventory for outer cleanup reconciliation under the same key.
        if self.operation_path.file_name() != Some(std::ffi::OsStr::new("operation-request.json")) {
            let _ = std::fs::remove_file(&self.operation_path);
        }
        if let Some(folder) = self.operation_path.parent() {
            let _ = std::fs::remove_file(folder.join("plan.json"));
            let _ = std::fs::remove_file(folder.join("plan.txt"));
            let _ = std::fs::remove_file(folder.join(in_place::PROGRAM_REVIEW_FILE));
            let _ = std::fs::remove_file(folder.join(in_place::ORPHANED_POINTER_FILE));
            let _ = std::fs::remove_file(folder.join("error.txt"));
            let _ = std::fs::remove_dir(folder);
        }
        Ok(())
    }

    /// `--plan`: the disclosure an installer shows before any change (U13).
    #[allow(clippy::too_many_arguments)]
    fn plan_report(
        &self,
        managed_plan: Option<&in_place::Placement>,
        orphaned: Option<&in_place::OrphanedStorage>,
        settled: Option<&settled_predecessor::Predecessor>,
        reusable_program: bool,
        kept: kept::Review,
        separate_from_removal: bool,
        mut retained_notices: Vec<Leftover>,
        #[cfg(windows)] registration_outcome: Option<&inno::registration::RegistrationOutcome>,
        #[cfg(windows)] has_retired_owner: bool,
    ) -> Result<()> {
        let candidate = self.operation.payload_inventory_sha256.to_string();
        let operation = effects::retirement_operation(self.operation.operation_id);
        let removal = plan::removes(self.operation.kind);
        let review = settings_reset::review(self.host, &self.operation, self.existing.as_ref());
        let (reset, mut placement) = match review {
            Err(error) => (None, Err(error)),
            Ok(reset) if removal => (reset, Ok(self.operation.kind)),
            Ok(reset) => {
                let placement = self.placement_kind(&mut retained_notices, true, reset.is_some());
                (reset, placement)
            }
        };
        let health = if removal
            || reset.is_some()
            || placement
                .as_ref()
                .is_err_and(|error| error.is::<in_place::SetupStateBusy>())
        {
            None
        } else {
            self.existing.as_ref().map(|installed| {
                reuse::verify_healthy(self.host, &self.operation, &self.inventory, installed)
            })
        };
        let health = match health {
            Some(Err(error))
                if !removal && placement.is_ok() && error.is::<in_place::SetupStateBusy>() =>
            {
                placement = Err(error);
                None
            }
            health => health,
        };
        let healthy = matches!(health, Some(Ok(())));
        let kind = placement.as_ref().copied().unwrap_or(self.operation.kind);
        let refused_unix_installer =
            placement.is_err() && in_place::is_unix_installer_request(self.host, &self.operation);
        let replacing = self.owns_in_place_locations() || self.replaces_predecessor();
        let offer = managed_plan.map(|selected| {
            if reset.as_ref().is_some_and(|reset| reset.damaged) {
                reuse::Offer::NewSettings
            } else {
                reuse::Offer::choose(selected.transition, selected.kind, healthy)
            }
        });
        if let Some(selected) = managed_plan {
            ensure!(
                selected.prior_digest
                    == self
                        .existing
                        .as_ref()
                        .map(|installed| installed.pointer.record_sha256),
                "setup_review_changed: installation changed during review"
            );
        }
        let (predecessors, mut unretired) = if replacing || refused_unix_installer {
            (Vec::new(), Vec::new())
        } else {
            (
                effects::predecessors(&candidate, &operation)?,
                effects::unretired_items()?,
            )
        };
        #[cfg(windows)]
        if has_retired_owner
            || matches!(
                registration_outcome,
                Some(inno::registration::RegistrationOutcome::Orphaned { .. })
            )
        {
            unretired.retain(|item| {
                !item
                    .item
                    .eq_ignore_ascii_case(inno::registration::APP_KEY_FULL)
            });
        }
        for notice in retained_notices {
            predecessor_roster::retain_bounded(&mut unretired, notice, &self.operation_path);
        }
        let (problems, set_aside) = if refused_unix_installer {
            (Vec::new(), Vec::new())
        } else {
            self.review_locations(
                settled.map(settled_predecessor::Predecessor::program),
                reusable_program,
                kept.reused.is_some()
                    || orphaned.is_some_and(in_place::OrphanedStorage::keeps_storage),
            )?
        };
        let mut blockers: Vec<String> = if plan::removes(self.operation.kind) {
            Vec::new()
        } else {
            effects::old_extension_blocker(VERSION)
                .into_iter()
                .collect()
        };
        if !plan::removes(self.operation.kind) && settled.is_none() {
            if !separate_from_removal
                && !self.takeover.as_ref().is_some_and(|found| found.removal)
                && let Some(removal) = transaction::pending_removal(&files::pointer_path()?)?
            {
                let guidance = transaction::read_active(&files::pointer_path()?)?
                    .filter(|(active, _)| active.operation.operation_id == removal)
                    .map_or_else(
                        || "Run the AIRK uninstaller again.".into(),
                        |(active, _)| active.unfinished_guidance(),
                    );
                let guidance = match transaction::Owner::observe(&files::pointer_path()?)? {
                    Some(owner) if owner.active.operation.operation_id == removal => {
                        #[cfg(windows)]
                        let guidance = owner.unfinished_refusal().to_string();
                        #[cfg(unix)]
                        let guidance = owner.unfinished_guidance();
                        guidance
                    }
                    _ => guidance,
                };
                blockers.push(format!("clean_break_removal_incomplete: original removal {removal} is still pending. {guidance}"));
            } else if self.takeover.is_none()
                && let Some((active, _)) = transaction::read_active(&files::pointer_path()?)?
                && active.stage != airk_core::install_record::setup_recovery::active::Stage::Settled
                && !plan::removes(active.operation.kind)
                && active.operation != self.operation
            {
                let message = match transaction::Owner::observe(&files::pointer_path()?) {
                    Ok(Some(owner)) => owner.unfinished_refusal().to_string(),
                    _ => format!(
                        "installation_in_progress: operation {} still owns setup. {}",
                        active.operation.operation_id,
                        active.unfinished_guidance()
                    ),
                };
                blockers.push(message);
            } else if let Err(ref problem) = placement {
                blockers.push(format!("{problem:#}"));
            }
            #[cfg(windows)]
            if let Some(inno::registration::RegistrationOutcome::Refused { message, .. }) =
                registration_outcome
            {
                blockers.push(message.clone());
            }
        }
        let mut text = String::new();
        if let Some((first, rest)) = problems.split_first() {
            text.push_str(&format!("The chosen locations cannot be used. {first}\r\n"));
            for problem in rest {
                text.push_str(&format!("  - {problem}\r\n"));
            }
        }
        let found: Vec<Value> = predecessors
            .iter()
            .map(|found| match &found.plan {
                Ok((required, plan)) => json!({
                    "install": found.install, "removed": required, "plan": plan,
                }),
                Err(error) => json!({"install": found.install, "removed": false, "refused": error}),
            })
            .collect();
        let removed: Vec<&effects::Predecessor> = predecessors
            .iter()
            .filter(|found| !matches!(found.plan, Ok((false, _))))
            .collect();
        let (has_rebuilds, index_plan_text) = if !removal
            && reset.is_none()
            && !refused_unix_installer
            && blockers.is_empty()
            && (self
                .existing
                .as_ref()
                .is_some_and(|installed| in_place::current_state(&installed.record))
                || orphaned.is_some_and(in_place::OrphanedStorage::keeps_storage))
        {
            let state_dir = Path::new(&self.operation.locations.state);
            let data_dir = Path::new(&self.operation.locations.data);
            if state_dir.try_exists().unwrap_or(false) {
                match in_place::recoverable_publications(state_dir, Some(data_dir), true) {
                    Ok(found) => kept::repair_index_plan_text(&found),
                    Err(error) if error.is::<in_place::SetupStateBusy>() => {
                        blockers.push(error.to_string());
                        (false, String::new())
                    }
                    Err(_) => (false, String::new()),
                }
            } else {
                (false, String::new())
            }
        } else {
            (false, String::new())
        };
        if let Some(installed) = &self.existing {
            use airk_core::install_record::OperationKind;
            let action = match kind {
                _ if offer == Some(reuse::Offer::Reuse) => {
                    "contains the same release and found no damage, so nothing needs to change. Choose repair only to place its files again"
                }
                OperationKind::Upgrade if self.replaces_predecessor() => {
                    "replaces the program and creates fresh storage in the folders shown. Earlier data, state, cache and logs stay in their original folders. Setup does not open the earlier registry or indexes; it reads only the records that prove the installation and its sign-in entry. Afterwards, review your source folders and agent availability again in AIRK Management; indexes are then rebuilt"
                }
                OperationKind::Upgrade if reset.is_some() => "updates the AIRK program",
                OperationKind::Repair if reset.is_some() => "repairs the AIRK program",
                OperationKind::Upgrade if has_rebuilds => {
                    "upgrades it in place and keeps the saved service settings, healthy indexes, cache and logs"
                }
                OperationKind::Upgrade => {
                    "upgrades it in place and keeps its indexes, state, cache and logs"
                }
                OperationKind::Repair if has_rebuilds => {
                    "repairs it in place and keeps the saved service settings, healthy indexes, cache and logs"
                }
                OperationKind::Repair => {
                    "repairs it in place and keeps its indexes, state, cache and logs"
                }
                kind if plan::removes(kind) && plan::purges(kind, &self.operation.options) => {
                    "removes it and deletes its owned local data"
                }
                kind if plan::removes(kind) => "removes it and keeps its owned local data",
                _ => "requires its owned uninstall before a fresh installation",
            };
            if placement.is_err() {
                text.push_str(&format!(
                    "AIRK Service {} is installed in {}. The existing installation and its data remain unchanged.\r\n",
                    installed.record.version, display_path(Path::new(&installed.record.locations.program)),
                ));
            } else {
                text.push_str(&format!(
                    "AIRK Service {} is installed in {}. This setup {action}.\r\n",
                    installed.record.version,
                    display_path(Path::new(&installed.record.locations.program)),
                ));
            }
        }
        let mut program_review_snapshot = None;
        if let Some(installed) = &self.existing
            && !refused_unix_installer
            && blockers.is_empty()
            && placement.is_ok()
            && !plan::removes(self.operation.kind)
        {
            let snapshot = in_place::observe_program_review(self.host, &self.operation, installed)?;
            if snapshot.recreated {
                text.push_str(&format!(
                    "The program folder {} was created again after AIRK was installed. Setup installs AIRK's files into it.\r\n",
                    display_path(Path::new(&installed.record.locations.program)),
                ));
            }
            program_review_snapshot = Some(snapshot);
        }
        if let Some(orphaned_storage) = orphaned {
            text.push_str(&orphaned_storage.disclosure());
        }
        if !refused_unix_installer && blockers.is_empty() {
            let stray_items: Vec<&str> = unretired
                .iter()
                .filter(|item| item.reason == in_place::STRAY_PROGRAM_FILE_REASON)
                .map(|item| item.item.as_str())
                .collect();
            if !stray_items.is_empty() {
                let shown: Vec<String> = stray_items
                    .iter()
                    .take(20)
                    .map(|p| display_path(Path::new(p)))
                    .collect();
                let suffix = if stray_items.len() > 20 {
                    format!(" and {} more", stray_items.len() - 20)
                } else {
                    String::new()
                };
                text.push_str(&format!(
                    "Setup will leave these unlisted files in the program folder untouched: {}{suffix}.\r\n",
                    shown.join(", ")
                ));
            }
        }
        if let Some(reset) = &reset {
            text.push_str(&reset.text());
        }
        text.push_str(&index_plan_text);
        if kept.reused.is_some() && !removal && blockers.is_empty() && index_plan_text.is_empty() {
            text.push_str(&kept::never_indexed_notice(&unretired, "\r\n"));
        }
        if let Some(settled) = settled {
            text.push_str(&settled.disclosure());
            text.push_str("\r\n");
        }
        #[cfg(windows)]
        let orphaned_registration = matches!(
            registration_outcome,
            Some(inno::registration::RegistrationOutcome::Orphaned { .. })
        );
        #[cfg(not(windows))]
        let orphaned_registration = false;
        #[cfg(windows)]
        if let Some(inno::registration::RegistrationOutcome::Orphaned { program, .. }) =
            registration_outcome
        {
            text.push_str(&inno::registration::disclosure_sentence(program));
        }
        text.push_str(&kept.text(&self.operation.locations));
        if removed.is_empty() {
            if self.existing.is_none()
                && orphaned.is_none()
                && settled.is_none()
                && !orphaned_registration
                && problems.is_empty()
                && kept.reused.is_none()
                && kept.left.is_empty()
            {
                text.push_str("No earlier AIRK installation was found.\r\n");
            }
        } else {
            text.push_str("Setup will stop and remove these earlier AIRK installations, including their indexes. Indexes must be rebuilt afterwards; no source file is read, changed or deleted; coding agents must be reconnected:\r\n");
            for found in &removed {
                text.push_str(&format!("  - {}", display_path(&found.install)));
                if let Err(error) = &found.plan {
                    text.push_str(&format!(" (cannot be removed automatically: {error})"));
                }
                text.push_str("\r\n");
            }
        }
        for item in predecessors
            .iter()
            .filter_map(|found| found.plan.as_ref().err().map(|error| (found, error)))
        {
            unretired.push(Leftover {
                item: item.0.install.display().to_string(),
                reason: item.1.clone(),
                restarts_old_service: item.1.contains("login startup"),
            });
        }
        let folder = self.operation_path.parent().context("operation folder")?;
        if let Some(notice) = leftovers::leftover_notice(&unretired, &folder.join("plan.json")) {
            text.push_str(&notice.replace('\n', "\r\n"));
        }
        if !refused_unix_installer
            && blockers.is_empty()
            && problems.is_empty()
            && let Some(found) = &self.takeover
        {
            text.push_str(&format!(
                "The {}. This setup can take over and will keep the earlier record in the setup history.\r\n",
                found.describe()
            ));
        }
        if !set_aside.is_empty() {
            text.push_str("These earlier AIRK folders belong to no installation. They will be renamed to <folder>.previous-<date> and kept; this installation starts with new, empty folders (indexes must be added again):\r\n");
            for (role, path) in &set_aside {
                text.push_str(&format!("  - {role}: {}\r\n", display_path(path)));
            }
        }
        if !blockers.is_empty() {
            text.push_str("Setup cannot continue yet:\r\n");
            for blocker in &blockers {
                text.push_str(&format!("  - {blocker}\r\n"));
            }
        }
        #[cfg(target_os = "macos")]
        if self.operation.requested_by == "dmg"
            && !removal
            && blockers.is_empty()
            && problems.is_empty()
            && let Some(terminal) = match (offer, &self.existing) {
                (Some(reuse::Offer::Reuse), Some(installed)) => mac_terminal::reused(
                    &Path::new(&installed.record.locations.program)
                        .join(&installed.record.executables.airkctl.path),
                ),
                (None | Some(reuse::Offer::Reuse), _) => None,
                (Some(_), installed) => mac_terminal::review(
                    managed_plan.is_some_and(|plan| plan.transition != Transition::Retain),
                    installed
                        .as_ref()
                        .map(|installed| installed.record.version.as_str()),
                    &self.program().join(&self.inventory.executables.airkctl),
                ),
            }
        {
            text.push_str(&terminal.replace('\n', "\r\n"));
            text.push_str("\r\n");
        }
        let report = json!({
            "schema": "airk-setup-plan/1",
            "operation_id": self.operation.operation_id,
            "kind": kind,
            "predecessors": found,
            "leftovers": unretired,
            "location_problems": problems,
            "set_aside": set_aside.iter().map(|(role, path)| json!({"role": role, "path": path.display().to_string()})).collect::<Vec<_>>(),
            "takeover": self.takeover.as_ref().map(transaction::Abandoned::describe),
            "blockers": blockers,
            "existing_installation": self.existing.as_ref().map(|installed| json!({
                "install_id": installed.record.install_id,
                "version": installed.record.version,
                "program": installed.record.locations.program,
            })),
        });
        if let Some(settled) = settled {
            files::write_owner_file(
                folder,
                settled_predecessor::TOKEN_FILE,
                settled.token().as_bytes(),
            )?;
        }
        files::write_owner_file(folder, "plan.json", format!("{report}\n").as_bytes())?;
        files::write_owner_file(folder, "plan.txt", text.as_bytes())?;
        if let Some(snapshot) = &program_review_snapshot {
            in_place::write_program_review(folder, snapshot)?;
        }
        if let Some(selected) = managed_plan {
            settings_reset::save_review(folder, reset.as_ref())?;
            let needs_acknowledgement = !removed.is_empty();
            selected.write_scalars(
                folder,
                !problems.is_empty(),
                !blockers.is_empty(),
                needs_acknowledgement,
                self.operation.operation_id,
            )?;
            let offer = offer.context("setup review has no action")?;
            let damage = health
                .and_then(Result::err)
                .filter(|_| offer == reuse::Offer::Repair)
                .map(|error| format!("{error:#}"));
            let stopped: Vec<String> = problems.iter().chain(&blockers).cloned().collect();
            reuse::publish_review(
                folder,
                &self.operation,
                &self.inventory,
                self.existing.as_ref(),
                &reuse::Review {
                    offer,
                    damage: damage.as_deref(),
                    settings_review_sha256: reset.as_ref().map(|review| {
                        review.digest(
                            &self.operation.locations,
                            self.operation.kind,
                            selected.prior_digest,
                        )
                    }),
                    blockers: &stopped,
                    needs_acknowledgement,
                    summary: &text,
                },
            )?;
        }
        println!("{report}");
        Ok(())
    }
}

fn retire_inno_predecessor(
    request: &SetupRequest,
    bytes: &[u8],
    pointer: &Path,
    clock: Clock,
) -> Result<()> {
    use airk_core::install_record::OperationKind;
    let operation = SetupOperation::decode(bytes, clock())
        .map_err(|error| anyhow::anyhow!("setup_operation_refused: {}", error.code()))?;
    ensure!(
        cfg!(windows)
            && operation.requested_by == "inno"
            && operation.kind == OperationKind::Install,
        "settled_predecessor_unsupported: only the Windows Inno install can retire this predecessor"
    );
    let folder = request.operation.parent().context("operation folder")?;
    let inventory = files::read_inventory(
        &folder.join(INVENTORY_FILE),
        operation.payload_inventory_sha256,
    )?;
    ensure!(
        inventory.version == VERSION,
        "candidate_build_mismatch: predecessor retirement requires the candidate setup image"
    );
    let (own_path, own_digest) = own_image()?;
    authorize_image(
        &operation,
        &inventory,
        None,
        SetupMode::Prepare,
        &own_path,
        own_digest,
        false,
    )?;
    if let Some(blocker) = effects::old_extension_blocker(VERSION) {
        bail!("{blocker}");
    }
    let _lock = files::lock_until(files::remaining_deadline(
        request.wait_until,
        system_clock(),
    ))?;
    let predecessor = settled_predecessor::inspect(pointer)?.context(
        "settled_predecessor_refused: the disclosed uninstall changed. Run Setup again.",
    )?;
    let token = files::read_bounded(&folder.join(settled_predecessor::TOKEN_FILE), 64, true)?;
    let token = std::str::from_utf8(&token)?;
    predecessor.require_token(token)?;
    predecessor.archive()
}

/// The locations of this user's installation as its pointer and record name
/// them (`None` without a pointer); used by `service_locations` (U89).
pub fn installed_locations() -> Result<Option<airk_core::install_record::Locations>> {
    Ok(files::read_installation()?.map(|installed| installed.record.locations))
}

/// Shared by every foreground/detached/login/OS-manager service entry before
/// opening control state. The exact published setup candidate may start under
/// its completing owner's lock; normal starts hold exclusion until ready.
pub(crate) fn start_gate(control: &Path) -> Result<Option<airk_ipc::private_record::PrivateLock>> {
    start_gate_at(&files::pointer_path()?, control, false)
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(crate) fn start_gate_for_i4_fixture(
    control: &Path,
) -> Result<Option<airk_ipc::private_record::PrivateLock>> {
    // Foreground admission still pins the exact pointer and record. The
    // runtime-only fixture selector does not qualify for this entry point.
    let root = airk_process::user_folders::i4_fixture_root().context("I4 fixture not admitted")?;
    let pointer = files::pointer_path()?;
    ensure!(
        pointer == root.join("install-pointer/current.json")
            && canonical_or_same(control) == canonical_or_same(&root.join("state")),
        "I4 fixture startup must use its admitted pointer and control"
    );
    start_gate_at(&pointer, control, true)
}

fn start_gate_at(
    pointer: &Path,
    control: &Path,
    admitted_i4_fixture: bool,
) -> Result<Option<airk_ipc::private_record::PrivateLock>> {
    check_retired_portable(pointer, !admitted_i4_fixture)?;
    match transaction::owns_control(pointer, control)? {
        Some(false) => return Ok(None),
        None => {
            let installed = files::read_installation_at_pointer(pointer, false)?;
            if installed.as_ref().is_none_or(|installed| {
                canonical_or_same(Path::new(&installed.record.locations.state))
                    != canonical_or_same(control)
            }) {
                return Ok(None);
            }
        }
        Some(true) => {}
    }
    match files::lock() {
        Ok(lock) => {
            transaction::startup_allowed(pointer, control)?;
            let installed = files::read_installation_at_pointer(pointer, false)?;
            if let Some(installed) = &installed {
                ensure!(
                    canonical_or_same(Path::new(&installed.record.locations.state))
                        == canonical_or_same(control),
                    "installation_unverified: the requested control is not the current installed state"
                );
                if !admitted_i4_fixture
                    || installed.record.installed_by.installer != Installer::Portable
                {
                    in_place::require_start_state(&installed.record)?;
                }
            }
            if let Some(installed) = installed {
                inno::require_start_custody(
                    &airk_core::install_record::setup_recovery::InstallationImage {
                        pointer: installed.pointer,
                        record: installed.record,
                    },
                )?;
            }
            for notice in transaction::expendable_folder_notices(pointer, true)? {
                eprintln!("{}: {}", notice.reason, notice.item);
            }
            Ok(Some(lock))
        }
        Err(error) => {
            if transaction::startup_allowed(pointer, control)? {
                Ok(None)
            } else {
                Err(error)
            }
        }
    }
}

/// U101: the login registration of this user's installation, as the service
/// manages it for the admin Service page and `airk service settings`. The
/// identity (`ServiceManager::for_installation`) and the register/unregister
/// effects are the ones the setup transaction uses; changes hold the setup
/// lock, so they never interleave with a setup or removal.
pub(crate) struct LoginTarget {
    state: PathBuf,
    airk: PathBuf,
    install_id: Incarnation,
}

impl LoginTarget {
    /// What the registration starts (`service-login` role).
    pub(crate) fn command(&self) -> String {
        if cfg!(target_os = "macos") {
            return format!(
                "\"{}\" __airk_role service-login-current",
                self.airk.display()
            );
        }
        format!(
            "\"{}\" __airk_role service-login --install-id {}",
            self.airk.display(),
            self.install_id
        )
    }

    fn manager(&self) -> Result<airk_installer::service_manager::ServiceManager> {
        airk_installer::service_manager::ServiceManager::for_installation(
            &self.state,
            &self.airk,
            &self.install_id.to_string(),
        )
    }
}

/// The installation whose `locations.state` is `control` (the serving
/// service's control root), or `None` (no installation, or another one).
pub(crate) fn login_target(control: &Path) -> Result<Option<LoginTarget>> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    ensure!(
        airk_ipc::portable_fixture::selected().is_none(),
        "portable I4 fixture refuses login startup"
    );
    let Some(installed) = files::read_installation()? else {
        return Ok(None);
    };
    let record = installed.record;
    let normal = |path: &Path| -> Result<PathBuf> {
        airk_host::user_paths::canonical_location(&std::path::absolute(path)?)
    };
    let state = PathBuf::from(&record.locations.state);
    if normal(control)? != normal(&state)? {
        return Ok(None);
    }
    Ok(Some(LoginTarget {
        airk: plan::program_file(
            Path::new(&record.locations.program),
            &record.executables.airk.path,
        ),
        install_id: record.install_id,
        state,
    }))
}

/// Whether the installation's own login registration exists (read-only).
pub(crate) fn login_registered(target: &LoginTarget) -> Result<bool> {
    #[cfg(all(test, windows))]
    if let Some(registered) = in_place_journey::registered_fixture(target) {
        return Ok(registered);
    }
    if cfg!(target_os = "macos") {
        return Ok(mac_login::status(target.install_id)?
            == airk_installer::service_manager::MacLoginState::Enabled);
    }
    target.manager()?.owned_registration_exists()
}

fn require_current_login_target(target: &LoginTarget) -> Result<()> {
    verify_existing(&files::pointer_path()?)?;
    let current = login_target(&target.state)?
        .context("login_startup_identity_mismatch: installation changed")?;
    ensure!(
        current.install_id == target.install_id
            && canonical_or_same(&current.airk) == canonical_or_same(&target.airk)
            && canonical_or_same(&current.state) == canonical_or_same(&target.state),
        "login_startup_identity_mismatch: installation changed before OS action"
    );
    Ok(())
}

/// What a user reads about an entry that setup did not move.
fn login_left(host: Host, reason: &str) -> String {
    format!(
        "left as it was found: {reason}. Setup did not turn on sign-in startup for this version. If this is an old AIRK entry, remove it in the OS sign-in settings.{}",
        // Linux offers sign-in startup only during setup.
        if host == Host::Windows {
            " To turn on sign-in startup after that, run: airk service settings --login off, then: airk service settings --login on"
        } else {
            ""
        }
    )
}

/// What a user reads about a file that holds the startup record's place.
fn login_record_left(host: Host, removing: bool, reason: &str) -> String {
    format!(
        "left as it was found, because it could not be confirmed and cleared as this installation's sign-in startup record: {reason}. Move this file to another folder, and check the AIRK entries in the OS sign-in settings.{}",
        if host == Host::Windows && !removing {
            " Until it is moved, airk service settings --login refuses to run"
        } else {
            ""
        }
    )
}

/// Finish what a replacement recorded before the user's own request. An entry
/// it has to leave is reported once; the next request goes ahead without it. A
/// file that is not the record stays, and refuses every request until the user
/// moves it.
fn settle_pending_login(target: &LoginTarget, keep: bool) -> Result<()> {
    use airk_installer::service_manager::{CarriedLogin, login_choice_file, login_choice_pending};
    if cfg!(target_os = "macos") || !login_choice_pending(&target.state) {
        return Ok(());
    }
    let settled = effects::settle_login(&target.state, &target.airk, target.install_id, keep)
        .context("login_startup_failed")?;
    let not_the_record = |reason: String| {
        anyhow::anyhow!(
            "login_startup_failed: {} could not be confirmed and cleared as this installation's sign-in startup record: {reason}. Move that file to another folder and run this command again",
            display_path(&login_choice_file(&target.state))
        )
    };
    if let Some(CarriedLogin::Unreadable { reason }) = settled {
        return Err(not_the_record(reason));
    }
    effects::forget_login(&target.state, target.install_id)
        .map_err(|error| not_the_record(format!("{error:#}")))?;
    if let Some(CarriedLogin::Left { entry, reason }) = settled {
        bail!(
            "login_startup_failed: sign-in entry {entry} was left as it was found: {reason}. Run this command again to continue without it"
        );
    }
    Ok(())
}

/// Register login startup (idempotent: `already_registered`).
pub(crate) fn login_install(
    target: &LoginTarget,
    check: &dyn Fn() -> Result<()>,
) -> Result<&'static str> {
    let _lock = files::lock()?;
    transaction::ordinary_management_allowed(&files::pointer_path()?)?;
    require_current_login_target(target)?;
    check()?;
    settle_pending_login(target, true)?;
    check()?;
    let (phase, outcome, detail) = effects::register_login(
        Host::current(),
        &target.state,
        &target.airk,
        target.install_id,
        None,
    );
    ensure!(
        phase == SetupPhase::LoginRegistered,
        "login_startup_failed: {detail}"
    );
    Ok(outcome)
}

pub(crate) fn started_by_login(mut arguments: impl Iterator<Item = std::ffi::OsString>) -> bool {
    arguments
        .next()
        .is_some_and(|selector| selector == "__airk_role")
        && arguments
            .next()
            .is_some_and(|role| role == "service-login" || role == "service-login-current")
}

/// Remove the login registration (idempotent: `absent`). Removing it stops
/// the instance the registration started (`ServiceManager::stop`), which is
/// the serving service itself, so that case is refused: the reply could
/// never be delivered.
pub(crate) fn login_uninstall(
    target: &LoginTarget,
    check: &dyn Fn() -> Result<()>,
) -> Result<&'static str> {
    let _lock = files::lock()?;
    transaction::ordinary_management_allowed(&files::pointer_path()?)?;
    // A refusal changes nothing, so it does not wait for the full check.
    ensure!(
        !cfg!(target_os = "macos")
            || !started_by_login(std::env::args_os().skip(1))
            || !login_registered(target)?,
        "login_startup_in_use: the sign-in entry started this service, and removing the entry ends it"
    );
    require_current_login_target(target)?;
    if cfg!(target_os = "macos") {
        check()?;
        return effects::unregister_login(
            Host::current(),
            &target.state,
            &target.airk,
            target.install_id,
            None,
        );
    }
    check()?;
    settle_pending_login(target, false)?;
    let manager = target.manager()?;
    if manager.owned_registration_exists()? {
        ensure!(
            login_uninstall_allowed(manager.status()?.running),
            "login_startup_in_use: removing login startup ends the instance it started, which is this service"
        );
    }
    check()?;
    effects::unregister_login(
        Host::current(),
        &target.state,
        &target.airk,
        target.install_id,
        None,
    )
}

/// Pure: the registration's own instance must not be running (it is the
/// serving service); an unknown state is left to `ServiceManager::stop`.
pub(crate) fn login_uninstall_allowed(running: Option<bool>) -> bool {
    running != Some(true)
}

#[cfg(windows)]
fn release_login_console() -> std::io::Result<()> {
    // A console host or launcher can share the login task's console. Detach
    // regardless of the client count so a later console close cannot stop AIRK.
    airk_process::detached::release_console()
}

/// The `service-login` role (§5.7): the pointer's installation must be
/// `install_id`, this image must be its record's `airk` (path and digest),
/// and the login receipt must name this registration. Then the service runs
/// as `service-detached` does, in automatic mode (a saved Stop is honored).
pub async fn serve_login(install_id: Incarnation) -> Result<()> {
    #[cfg(windows)]
    // Console release is best effort. The service log opens after admission.
    let _ = release_login_console();
    verify_existing(&files::pointer_path()?)?;
    let installed = files::read_installation()
        .context("role_admission_refused: the installation could not be verified")?
        .context("role_admission_refused: no AIRK Service installation")?;
    ensure!(
        installed.pointer.install_id == install_id,
        "role_admission_refused: the installation is not {install_id}"
    );
    let record = &installed.record;
    in_place::require_start_state(record)?;
    let (own_path, own_digest) = own_image()?;
    let airk = plan::program_file(
        Path::new(&record.locations.program),
        &record.executables.airk.path,
    );
    ensure!(
        canonical_or_same(&airk) == own_path && record.executables.airk.sha256 == own_digest,
        "role_admission_refused: this airk image is not the installation's airk"
    );
    let state = PathBuf::from(&record.locations.state);
    // U89: this service writes its logs to the record's `locations.logs`.
    airk_host::service_locations::adopt(airk_host::service_locations::installed(
        &record.locations,
    )?)?;
    let manager = airk_installer::service_manager::ServiceManager::for_installation(
        &state,
        &airk,
        &install_id.to_string(),
    )?;
    ensure!(
        if cfg!(target_os = "macos") {
            mac_login::direct(install_id, "status")?
                == airk_installer::service_manager::MacLoginState::Enabled
        } else {
            manager.owned_registration_exists()?
        },
        "role_admission_refused: no owned enabled login registration"
    );
    crate::service_runtime::serve_login_admitted(&state).await
}

pub async fn serve_login_current() -> Result<()> {
    ensure!(
        cfg!(target_os = "macos"),
        "role_admission_refused: static current login is macOS-only"
    );
    let installed =
        files::read_installation()?.context("role_admission_refused: no current installation")?;
    serve_login(installed.record.install_id).await
}

pub fn control_login(install_id: Incarnation, action: &str, operation: &Path) -> Result<()> {
    mac_login::control(install_id, action, operation)
}

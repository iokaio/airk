// SPDX-License-Identifier: Apache-2.0
//! Native-owned scalar projection for original-operation wrapper recovery.
use super::*;
use airk_core::install_record::setup_recovery::active::Stage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryField {
    RequestedBy,
    Kind,
    OperationId,
    InventorySha256,
    Program,
    Data,
    State,
    Cache,
    Logs,
    LoginStartup,
    KeepsIndexes,
    Start,
    PlacementRequired,
    CompletionRequired,
    MatchingInnoRequest,
    MatchingInnoRemoval,
    InnoRemovalRequest,
    DeleteIndexes,
    RemovalPristine,
    WrapperLockName,
    WrapperLockHandle,
    WrapperLeaseHeld,
}
impl std::str::FromStr for RecoveryField {
    type Err = anyhow::Error;
    fn from_str(value: &str) -> Result<Self> {
        Ok(match value {
            "requested-by" => Self::RequestedBy,
            "kind" => Self::Kind,
            "operation-id" => Self::OperationId,
            "inventory-sha256" => Self::InventorySha256,
            "program" => Self::Program,
            "data" => Self::Data,
            "state" => Self::State,
            "cache" => Self::Cache,
            "logs" => Self::Logs,
            "login-startup" => Self::LoginStartup,
            "keeps-indexes" => Self::KeepsIndexes,
            "start" => Self::Start,
            "placement-required" => Self::PlacementRequired,
            "completion-required" => Self::CompletionRequired,
            "matching-inno-request" => Self::MatchingInnoRequest,
            "matching-inno-removal" => Self::MatchingInnoRemoval,
            "delete-indexes" => Self::DeleteIndexes,
            "inno-removal-request" => Self::InnoRemovalRequest,
            "removal-pristine" => Self::RemovalPristine,
            "wrapper-lock-name" => Self::WrapperLockName,
            "wrapper-lock-handle" => Self::WrapperLockHandle,
            "wrapper-lease-held" => Self::WrapperLeaseHeld,
            _ => bail!("role_admission_refused: unknown recovery field"),
        })
    }
}
impl RecoveryField {
    pub fn name(self) -> &'static str {
        match self {
            Self::RequestedBy => "requested-by",
            Self::Kind => "kind",
            Self::OperationId => "operation-id",
            Self::InventorySha256 => "inventory-sha256",
            Self::Program => "program",
            Self::Data => "data",
            Self::State => "state",
            Self::Cache => "cache",
            Self::Logs => "logs",
            Self::LoginStartup => "login-startup",
            Self::KeepsIndexes => "keeps-indexes",
            Self::Start => "start",
            Self::PlacementRequired => "placement-required",
            Self::CompletionRequired => "completion-required",
            Self::MatchingInnoRequest => "matching-inno-request",
            Self::MatchingInnoRemoval => "matching-inno-removal",
            Self::DeleteIndexes => "delete-indexes",
            Self::InnoRemovalRequest => "inno-removal-request",
            Self::RemovalPristine => "removal-pristine",
            Self::WrapperLockName => "wrapper-lock-name",
            Self::WrapperLockHandle => "wrapper-lock-handle",
            Self::WrapperLeaseHeld => "wrapper-lease-held",
        }
    }
}
fn scalar(value: impl serde::Serialize) -> Result<String> {
    Ok(match serde_json::to_value(value)? {
        Value::String(text) => text,
        Value::Bool(value) => value.to_string(),
        _ => bail!("recovery scalar type unsupported"),
    })
}

// Placement and new removals must use their pinned payload. A newer signed
// Mac worker can complete only the original, authenticated CLI removal.
pub(super) fn authorize_newer_macos_removal(
    _request: &Path,
    mode: SetupMode,
    _existing: Option<&Installed>,
    owner: Option<&transaction::Owner>,
    _image: &Path,
) -> Result<bool> {
    let Some(_owner) = owner.filter(|owner| {
        mode == SetupMode::Complete && removal_copies::newer_macos_removal(&owner.active)
    }) else {
        return Ok(false);
    };
    #[cfg(target_os = "macos")]
    {
        let installed = _existing
            .filter(|installed| installed.record.locations == _owner.active.operation.locations)
            .context("removal_ownership_unproven: no exact original installation")?;
        removal_copies::retained_unix_removal(
            &files::pointer_path()?,
            &_owner.active,
            Some(_request),
        )?
        .with_context(|| {
            format!(
                "removal_ownership_unproven: {} is not the admitted removal's retained request",
                _request.display()
            )
        })?;
        verify_signature(&installed.record.signing, &[_image])
            .map_err(|error| anyhow::anyhow!("{}: {}", error.code, error.message))?;
        Ok(true)
    }
    #[cfg(not(target_os = "macos"))]
    Ok(false)
}

pub(super) fn review(
    request: &SetupRequest,
    clock: Clock,
) -> Result<(Setup, Option<transaction::PlacementRead>)> {
    let raw = files::read_operation(&request.operation)?;
    let digest = files::digest_bytes(&raw);
    let preview: SetupOperation = serde_json::from_slice(&raw)?;
    let pointer = files::pointer_path()?;
    super::refuse_retired_portable(&pointer)?;
    super::require_current_setup_request(&preview)?;
    // An abandoned owner (failed, or expired) of another operation is taken
    // over by this operation's own `--prepare` under the lock (setup_role
    // CONTRACT "Abandoned setup takeover"); its projections proceed as if no
    // owner existed, without re-validating the abandoned owner's live roots.
    let mut owner = if transaction::abandoned_owner(&pointer, &preview, clock())?.is_some()
        || transaction::DetachedRemoval::find(&pointer, &preview)?.is_some()
    {
        None
    } else if !plan::removes(preview.kind)
        && transaction::read_active(&pointer)
            .ok()
            .flatten()
            .is_some_and(|(active, _)| {
                active.stage == Stage::Settled && active.operation != preview
            })
    {
        transaction::Owner::observe_replacement(&pointer, &preview)?
    } else {
        transaction::Owner::observe(&pointer)?
    };
    if let Some(current) = &owner
        && current.active.operation != preview
    {
        if current.active.stage == Stage::Settled {
            current.verify_settled_for_setup(&pointer)?;
        } else if current.unsettled_completion_receipt(&pointer)?.is_none() {
            return Err(current.unfinished_refusal());
        }
        owner = None;
    }
    let at = owner
        .as_ref()
        .map_or_else(clock, |owner| owner.active.admitted_unix_ms);
    let operation = SetupOperation::decode(&raw, at)
        .map_err(|error| anyhow::anyhow!("setup_operation_refused: {}", error.code()))?;
    if let Some(owner) = &owner {
        owner
            .active
            .admit_same_operation(&operation)
            .map_err(|error| anyhow::anyhow!("{}", error.code()))?;
    }
    let receipt = files::read_receipt(
        Path::new(&operation.locations.state),
        &operation.operation_id,
    )?;
    if let Some(receipt) = &receipt {
        ensure!(
            receipt.operation_sha256 == digest && receipt.operation_id == operation.operation_id,
            "original receipt binding changed"
        );
    }
    let external = request
        .operation
        .parent()
        .context("operation parent missing")?
        .join(INVENTORY_FILE);
    let inventory_path = if external.try_exists()? {
        external
    } else {
        Path::new(&operation.locations.program).join(INVENTORY_FILE)
    };
    let inventory = files::read_inventory(&inventory_path, operation.payload_inventory_sha256)?;
    ensure!(
        inventory.version == setup_version()
            || owner
                .as_ref()
                .is_some_and(|owner| removal_copies::newer_macos_removal(&owner.active)),
        "recovery image/payload version mismatch"
    );
    let op_folder = request
        .operation
        .parent()
        .context("operation parent missing")?;
    let expected_orphan = if owner.is_some() {
        in_place::read_orphaned_pointer(op_folder)?
    } else {
        None
    };
    let (existing, orphaned) = match &owner {
        Some(owner) => (
            owner.existing_with_orphan(&pointer, expected_orphan.as_ref())?,
            None,
        ),
        None if !plan::removes(operation.kind) => match transaction::read_placement_installation()?
        {
            transaction::PlacementRead::Installed(installed) => (Some(*installed), None),
            other @ (transaction::PlacementRead::Orphaned(_)
            | transaction::PlacementRead::UnsettledKeepStorage(_)) => (None, Some(other)),
            transaction::PlacementRead::None => (None, None),
        },
        None => (files::read_installation()?, None),
    };
    let own = own_image()?;
    let mode = if plan::removes(operation.kind) {
        SetupMode::Complete
    } else {
        SetupMode::Prepare
    };
    if !authorize_newer_macos_removal(
        &request.operation,
        mode,
        existing.as_ref(),
        owner.as_ref(),
        &own.0,
    )? {
        authorize_image(
            &operation,
            &inventory,
            existing.as_ref(),
            mode,
            &own.0,
            own.1,
            owner.is_some(),
        )?;
    }
    if owner.is_none() {
        transaction::Owner::kept_removal(&pointer, &operation, clock(), true)?;
    }
    let receipt = receipt.unwrap_or_else(|| SetupReceipt {
        schema: SETUP_RECEIPT_SCHEMA.into(),
        operation_id: operation.operation_id,
        operation_sha256: digest,
        kind: operation.kind,
        expires_unix_ms: operation.expires_unix_ms,
        steps: vec![],
        retired: vec![],
        leftovers: vec![],
        failure: None,
        closed: false,
    });
    Ok((
        Setup {
            operation,
            operation_path: request.operation.clone(),
            mode: Mode::Complete,
            inventory,
            existing,
            clock,
            host: Host::current(),
            readiness: None,
            owner,
            purge_control: None,
            purged_data_root: None,
            takeover: None,
            receipt,
        },
        orphaned,
    ))
}

fn completed(setup: &mut Setup) -> Result<bool> {
    let Some(owner) = &setup.owner else {
        return Ok(false);
    };
    let pointer = files::pointer_path()?;
    let reconciled = if owner.active.stage == Stage::Settled {
        owner.settled_receipt(&pointer)?;
        None
    } else {
        let Some(receipt) = owner
            .unsettled_completion_receipt(&pointer)?
            .filter(|receipt| receipt.failure.is_none())
        else {
            return Ok(false);
        };
        Some(receipt)
    };
    if !plan::removes(setup.operation.kind) {
        setup.verify_payload()?;
    }
    if let Some(receipt) = reconciled {
        setup
            .owner
            .as_mut()
            .context("setup owner missing")?
            .settle(&receipt)?;
    }
    Ok(true)
}

/// Recreate the original request from its admitted owner, under a fresh
/// wrapper folder that already holds the exact original package inventory.
fn matching_inno_request(
    request: &SetupRequest,
    clock: Clock,
    confirm_existing_choice: bool,
) -> Result<String> {
    ensure!(cfg!(windows), "Inno recovery requires Windows");
    let incoming = SetupOperation::decode(&files::read_operation(&request.operation)?, clock())
        .map_err(|error| anyhow::anyhow!("setup_operation_refused: {}", error.code()))?;
    ensure!(
        incoming.requested_by == "inno",
        "an Inno operation is required"
    );
    let pointer = files::pointer_path()?;
    let Some((active, _)) = transaction::read_active(&pointer)? else {
        return Ok(String::new());
    };
    let original = &active.operation;
    let removing = plan::removes(incoming.kind);
    ensure!(
        !confirm_existing_choice || removing,
        "an Inno uninstall request is required"
    );
    let cli_inno = confirm_existing_choice
        && original.requested_by == "airkctl"
        && matches!(&active.target,
            airk_core::install_record::setup_recovery::active::Target::Remove { installation }
            if installation.record.installed_by.installer == airk_core::install_record::Installer::Inno);
    if (active.stage == Stage::Settled && !removing)
        || (original.requested_by != "inno" && !cli_inno)
        || plan::removes(original.kind) != removing
        || original.locations.program != incoming.locations.program
        || original.payload_inventory_sha256 != incoming.payload_inventory_sha256
    {
        if confirm_existing_choice && active.stage != Stage::Settled && plan::removes(original.kind)
        {
            let owner =
                transaction::Owner::observe(&pointer)?.context("original uninstall disappeared")?;
            return Err(owner.unfinished_refusal());
        }
        return Ok(String::new());
    }
    let folder = request
        .operation
        .parent()
        .context("operation folder missing")?;
    let inventory = files::read_inventory(
        &folder.join(INVENTORY_FILE),
        original.payload_inventory_sha256,
    )?;
    let (image, digest) = own_image()?;
    authorize_image(
        &incoming,
        &inventory,
        None,
        SetupMode::Plan,
        &image,
        digest,
        false,
    )?;
    let _owner = transaction::Owner::observe(&pointer)?.context("original setup disappeared")?;
    let custody = airk_process::directory::OpenedDirectory::open(folder)?;
    let name = "operation-request.json";
    let raw = canonical(original);
    let bound = airk_core::install_record::MAX_SETUP_OPERATION_BYTES;
    match airk_ipc::private_record::read_private_at(&custody, name, bound)? {
        Some(saved) => ensure!(saved == raw, "the original Inno recovery request changed"),
        None => {
            airk_ipc::private_record::write_private_at(&custody, name, &raw, bound, false)?;
            custody.sync_all()?;
        }
    }
    let path = folder.join(name);
    #[cfg(windows)]
    if !removing {
        inno::retain_recovery_shortcut(&pointer, original, &custody, active.operation_sha256)?;
    }
    if removing
        && !confirm_existing_choice
        && incoming.options.delete_indexes != original.options.delete_indexes
    {
        bail!(
            "The active uninstall has a different deletion choice. {} Continue it with the exact request at {}.",
            active.saved_scope(),
            super::display_path(&path)
        );
    }
    if !removing {
        reuse::publish_resume(folder, original)?;
    }
    Ok(path
        .to_str()
        .context("non-UTF-8 recovery request path")?
        .into())
}

#[cfg(windows)]
fn inno_removal_request(request: &SetupRequest, clock: Clock) -> Result<String> {
    let incoming = SetupOperation::decode(&files::read_operation(&request.operation)?, clock())
        .map_err(|error| anyhow::anyhow!("setup_operation_refused: {}", error.code()))?;
    ensure!(
        incoming.requested_by == "inno" && plan::removes(incoming.kind),
        "an Inno uninstall request is required"
    );
    let pointer = files::pointer_path()?;
    let owner =
        transaction::Owner::observe(&pointer)?.context("no original uninstall owns setup")?;
    let original = &owner.active.operation;
    ensure!(
        original.requested_by == "inno"
            && plan::removes(original.kind)
            && original.locations.program == incoming.locations.program
            && original.payload_inventory_sha256 == incoming.payload_inventory_sha256,
        "The saved Inno uninstall names a different package or folders. {}",
        owner.active.saved_scope()
    );
    let external = request
        .operation
        .parent()
        .context("operation folder missing")?
        .join(INVENTORY_FILE);
    let inventory = files::read_inventory(&external, original.payload_inventory_sha256)?;
    let (image, digest) = own_image()?;
    let installed = owner.existing(&pointer)?;
    authorize_image(
        original,
        &inventory,
        installed.as_ref(),
        SetupMode::Complete,
        &image,
        digest,
        true,
    )?;
    let (original_request, _) = inno::retained_removal_kit(&pointer, &owner)?
        .context("the verified saved uninstall request, image or inventory is missing")?;
    Ok(original_request
        .to_str()
        .context("non-UTF-8 original request path")?
        .into())
}

pub(super) fn emit(request: &SetupRequest, field: RecoveryField, clock: Clock) -> Result<()> {
    // An installer asks for its lease before it waits for another installer, so
    // that question neither waits nor judges what the other one is doing. A
    // removal still learns first which unfinished setup it would meet.
    if matches!(
        field,
        RecoveryField::WrapperLockHandle | RecoveryField::WrapperLeaseHeld
    ) {
        let raw = files::read_operation(&request.operation)?;
        let operation: SetupOperation = serde_json::from_slice(&raw)?;
        if !plan::removes(operation.kind) {
            return project(request, field, &lease(field)?);
        }
    }
    let pointer = files::pointer_path()?;
    super::refuse_retired_portable(&pointer)?;
    // Setup asks this during a review, which must leave a new account untouched.
    if field == RecoveryField::MatchingInnoRequest && transaction::read_active(&pointer)?.is_none()
    {
        return files::write_owner_file(
            request
                .operation
                .parent()
                .context("operation folder missing")?,
            &format!("recovery-{}.txt", field.name()),
            b"",
        );
    }
    let _lock = files::lock()?;
    if matches!(
        field,
        RecoveryField::MatchingInnoRequest | RecoveryField::MatchingInnoRemoval
    ) {
        let path =
            matching_inno_request(request, clock, field == RecoveryField::MatchingInnoRemoval)?;
        files::write_owner_file(
            request
                .operation
                .parent()
                .context("operation folder missing")?,
            &format!("recovery-{}.txt", field.name()),
            path.as_bytes(),
        )?;
        return Ok(());
    }
    if field == RecoveryField::InnoRemovalRequest {
        #[cfg(windows)]
        {
            let path = inno_removal_request(request, clock)?;
            files::write_owner_file(
                request
                    .operation
                    .parent()
                    .context("operation folder missing")?,
                "recovery-inno-removal-request.txt",
                path.as_bytes(),
            )?;
            return Ok(());
        }
        #[cfg(not(windows))]
        bail!("Inno recovery requires Windows");
    }
    let (mut setup, _orphaned) = review(request, clock)?;
    if matches!(
        field,
        RecoveryField::PlacementRequired | RecoveryField::CompletionRequired
    ) && in_place::is_unix_installer_request(setup.host, &setup.operation)
    {
        ensure!(
            setup.owner.is_some(),
            "setup_owner_refused: initial placement needs a reviewed operation and wrapper lease"
        );
    }
    let value = match field {
        RecoveryField::RequestedBy => setup.operation.requested_by.clone(),
        RecoveryField::Kind => scalar(setup.operation.kind)?,
        RecoveryField::OperationId => setup.operation.operation_id.to_string(),
        RecoveryField::InventorySha256 => setup.operation.payload_inventory_sha256.to_string(),
        RecoveryField::Program => setup.operation.locations.program.clone(),
        RecoveryField::Data => setup.operation.locations.data.clone(),
        RecoveryField::State => setup.operation.locations.state.clone(),
        RecoveryField::Cache => setup.operation.locations.cache.clone(),
        RecoveryField::Logs => setup.operation.locations.logs.clone(),
        RecoveryField::LoginStartup => setup.operation.options.login_startup.to_string(),
        RecoveryField::KeepsIndexes if settings_reset::was_reset(&setup.receipt) => "false".into(),
        RecoveryField::KeepsIndexes => {
            use airk_core::install_record::setup_recovery::active::Target;
            let owner = setup
                .owner
                .as_ref()
                .context("setup_owner_refused: no original placement owns setup")?;
            let Target::Place { publication } = &owner.active.target else {
                bail!("setup_owner_refused: the original operation is removing AIRK");
            };
            let candidate = &publication.candidate.record;
            match &publication.prior {
                Some(prior) => {
                    if in_place::current_state(&prior.record)
                        && prior.record.locations == candidate.locations
                    {
                        kept::index_outcome(&setup.receipt).into()
                    } else {
                        "false".into()
                    }
                }
                None if !kept::reuses_storage(&setup.operation, candidate.install_id)
                    && !matches!(
                        owner.active.selected_roots.state.initial,
                        airk_core::install_record::setup_recovery::RootObservation::Present { .. }
                    ) =>
                {
                    "false".into()
                }
                None => kept::index_outcome(&setup.receipt).into(),
            }
        }
        RecoveryField::Start => setup.operation.options.start.to_string(),
        RecoveryField::PlacementRequired => {
            if plan::removes(setup.operation.kind) {
                "false".into()
            } else if setup.receipt.reached(SetupPhase::Placed) {
                setup.verify_payload()?;
                "false".into()
            } else {
                "true".into()
            }
        }
        RecoveryField::CompletionRequired => (!completed(&mut setup)?).to_string(),
        RecoveryField::MatchingInnoRequest
        | RecoveryField::MatchingInnoRemoval
        | RecoveryField::InnoRemovalRequest => {
            unreachable!("resolved before exact-operation review")
        }
        RecoveryField::DeleteIndexes => scalar(setup.operation.options.delete_indexes)?,
        RecoveryField::RemovalPristine => (plan::removes(setup.operation.kind)
            && setup
                .owner
                .as_ref()
                .is_none_or(|owner| owner.active.stage == Stage::Admitted)
            && transaction::removal_receipt_before_effects(
                &setup.operation,
                Some(&setup.receipt),
                false,
            ))
        .to_string(),
        RecoveryField::WrapperLockName => wrapper_lease::name()?,
        RecoveryField::WrapperLockHandle | RecoveryField::WrapperLeaseHeld => lease(field)?,
    };
    project(request, field, &value)
}

fn lease(field: RecoveryField) -> Result<String> {
    Ok(if field == RecoveryField::WrapperLockHandle {
        wrapper_lease::windows_handle()?.to_string()
    } else {
        wrapper_lease::inherited()?.to_string()
    })
}

fn project(request: &SetupRequest, field: RecoveryField, value: &str) -> Result<()> {
    let folder = airk_process::directory::OpenedDirectory::open(
        request
            .operation
            .parent()
            .context("operation parent missing")?,
    )?;
    let output = format!("recovery-{}.txt", field.name());
    if field == RecoveryField::WrapperLockHandle {
        ensure!(
            airk_ipc::private_record::read_private_at(&folder, &output, 4096)?.is_none(),
            "opaque handle projection requires a fresh private context"
        );
    }
    ensure!(
        !value.chars().any(char::is_control),
        "recovery projection refuses control characters"
    );
    airk_ipc::private_record::write_private_at(
        &folder,
        &output,
        value.as_bytes(),
        airk_core::install_record::MAX_SETUP_OPERATION_BYTES,
        field != RecoveryField::WrapperLockHandle,
    )?;
    print!("{value}");
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! I4 ownership adapter around the existing bundle-scoped SMAppService bridge.
use super::*;
use airk_installer::service_manager::MacLoginState;

fn checked(install_id: Incarnation) -> Result<(Installed, PathBuf)> {
    ensure!(
        cfg!(target_os = "macos"),
        "login_startup_unsupported: this adapter requires macOS"
    );
    let pointer = files::pointer_path()?;
    verify_existing(&pointer)?;
    let installed =
        files::read_installation()?.context("login_startup_not_installed: no current I4")?;
    ensure!(
        installed.record.install_id == install_id,
        "login_startup_identity_mismatch: I4 changed"
    );
    let service = Path::new(&installed.record.locations.program)
        .join(&installed.record.executables.airk.path);
    let own = own_image()?;
    ensure!(
        own.0 == canonical_or_same(&service) && own.1 == installed.record.executables.airk.sha256,
        "login_startup_identity_mismatch: helper must execute from exact placed app"
    );
    let bundle = bundle_for_service(&service)?;
    #[cfg(target_os = "macos")]
    {
        let text = bundle.to_str().context("non-UTF-8 Mac bundle")?;
        let output = airk_process::bounded_command::execute(
            &airk_process::bounded_command::Invocation::new(
                "/usr/bin/codesign",
                &["--verify", "--strict", text],
            ),
        )?;
        ensure!(
            output.success,
            "login_startup_identity_mismatch: signed bundle resources changed"
        );
    }
    Ok((installed, bundle))
}

fn bundle_for_service(service: &Path) -> Result<PathBuf> {
    let bundle = service
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
        .context("Mac app topology missing")?
        .to_path_buf();
    ensure!(
        bundle.file_name() == Some(std::ffi::OsStr::new("AIRK.app")),
        "Mac app topology differs"
    );
    ensure!(
        service == bundle.join("Contents/MacOS/airksvc"),
        "Mac service topology differs"
    );
    Ok(bundle)
}

/// Returns true only if the authenticated placement opted out and launchd
/// confirms this user's exact job label is absent. Otherwise a verified legacy
/// job can be handled by its own bundle once removal reaches Prepared.
#[cfg(target_os = "macos")]
pub(super) fn review_older_removal(
    installed: &Installed,
    airk: &Path,
    operation: &Path,
) -> Result<bool> {
    use airk_installer::service_manager::MacRemovalJob;
    let bundle = bundle_for_service(airk)?;
    let mut owner = authorize_operation(operation, installed.record.install_id, "status")?;
    let pointer = files::pointer_path()?;
    verify_existing(&pointer)?;
    ensure!(
        removal_copies::newer_macos_removal(&owner.active)
            && owner
                .existing(&pointer)?
                .is_some_and(|current| current.record == installed.record
                    && current.pointer == installed.pointer),
        "login_startup_ownership_unproven: the saved installation changed"
    );
    let channel = &installed.record.channel;
    let continuation = resume_step(operation)?;
    let check = || -> Result<MacRemovalJob> {
        #[cfg(test)]
        if let Some(observed) = super::unix_removal_journey::launchd_removal_job(&bundle, channel) {
            return observed;
        }
        airk_installer::service_manager::macos_removal_job(&bundle, channel)
    };
    let job = check().map_err(|error| anyhow::anyhow!(
        "login_startup_ownership_unproven: Could not verify the AIRK sign-in entry for {}. Keep the installation and recovery files. After the entry is verified, resume the original removal. {error:#}\n{continuation}",
        bundle.display()
    ))?;
    let requested = owner.placement_requested_login(installed).map_err(|error| anyhow::anyhow!(
        "login_startup_ownership_unproven: Could not prove the original login choice for {}. Restore the original placement history and receipt, then resume. {error:#}\n{continuation}",
        bundle.display()
    ))?;
    // AIRK 1.9.7 first shipped support for authenticating a Submitted job
    // in the placed bundle. Its supported path still uses its own OS witness.
    let supports_submitted = airk_installer::runtime_install::state_contract::release_version(
        &installed.record.version,
    )? >= (1, 9, 7);
    ensure!(
        job != MacRemovalJob::Submitted || supports_submitted,
        "login_startup_legacy_submitted: launchd reports a Service Management (Submitted) job for io.iokaio.airk.service.{channel}. The installed AIRK cannot verify that job. In System Settings > General > Login Items & Extensions, turn off the AIRK entry for {} under Allow in the Background. If the entry cannot be identified, keep the installation and ask AIRK support to inspect the recovery files.\n{continuation}",
        bundle.display()
    );
    owner.revalidate()?;
    Ok(job == MacRemovalJob::Absent && !requested)
}

#[cfg(target_os = "macos")]
pub(super) fn resume_step(operation: &Path) -> Result<String> {
    let request = Setup::posix_quote(operation.to_str().context("non-UTF-8 setup operation")?);
    Ok(format!(
        "From the folder containing Install AIRK.command in the current signed AIRK disk image, run:\n'./Install AIRK.command' --resume {request}"
    ))
}

pub(super) fn direct(install_id: Incarnation, action: &str) -> Result<MacLoginState> {
    let (installed, bundle) = checked(install_id)?;
    airk_installer::service_manager::macos_i4_login(&bundle, &installed.record.channel, action)
}

pub(super) fn apply(
    airk: &Path,
    install_id: Incarnation,
    action: &str,
    operation: Option<&Path>,
) -> Result<MacLoginState> {
    #[cfg(all(test, target_os = "macos"))]
    if let Some(result) = super::unix_removal_journey::login(action, airk) {
        return result;
    }
    let mut owner = operation
        .map(|path| authorize_operation(path, install_id, action))
        .transpose()?;
    let (own_path, _) = own_image()?;
    let result = if canonical_or_same(airk) == own_path {
        direct(install_id, action)?
    } else {
        let operation = operation
            .context("login_startup_owner_unproven: external setup requires original operation")?;
        if owner
            .as_ref()
            .is_some_and(|owner| removal_copies::newer_macos_removal(&owner.active))
        {
            ensure!(
                owner.as_ref().is_some_and(|owner| owner.active.stage
                    == airk_core::install_record::setup_recovery::active::Stage::Prepared),
                "login_startup_owner_unproven: the saved removal must be Prepared before using the old bundle"
            );
        }
        let pointer = files::pointer_path()?;
        // The setup worker authorizes the action and verifies which exact
        // placed image is allowed to call the bundle-scoped OS API.
        verify_existing(&pointer)?;
        let installed =
            files::read_installation()?.context("login_startup_not_installed: no current I4")?;
        let expected = Path::new(&installed.record.locations.program)
            .join(&installed.record.executables.airk.path);
        ensure!(
            installed.record.install_id == install_id && expected == airk,
            "login_startup_identity_mismatch: helper must match the current installation"
        );
        let operation = operation.to_str().context("non-UTF-8 setup operation")?;
        let id = install_id.to_string();
        let output = airk_process::bounded_command::execute(
            &airk_process::bounded_command::Invocation::new(
                airk,
                &[
                    "__airk_role",
                    "service-login-control",
                    "--install-id",
                    &id,
                    "--action",
                    action,
                    "--operation",
                    operation,
                ],
            ),
        )?;
        ensure!(output.success, "login_startup_failed: {}", output.text);
        match output.text.trim() {
            "enabled" => MacLoginState::Enabled,
            "not_registered" => MacLoginState::NotRegistered,
            "requires_approval" => MacLoginState::RequiresApproval,
            "not_found" => MacLoginState::NotFound,
            _ => bail!("login_startup_failed: invalid helper status"),
        }
    };
    if let Some(owner) = &mut owner {
        owner.revalidate()?;
    }
    Ok(result)
}

fn authorize_operation(
    operation_path: &Path,
    install_id: Incarnation,
    action: &str,
) -> Result<transaction::Owner> {
    ensure!(
        matches!(action, "status" | "register" | "unregister"),
        "invalid Mac login action"
    );
    let raw = files::read_operation(operation_path)?;
    let preview: SetupOperation = serde_json::from_slice(&raw)?;
    let pointer = files::pointer_path()?;
    let admitted = transaction::admission_time(&pointer, &preview, files::digest_bytes(&raw))?
        .context("login_startup_owner_unproven: no matching active setup")?;
    let operation = SetupOperation::decode(&raw, admitted)
        .map_err(|error| anyhow::anyhow!("{}", error.code()))?;
    let mut owner = transaction::Owner::load(&pointer, &operation)?
        .context("login_startup_owner_unproven: active setup already settled")?;
    owner.authorize_login(install_id, action)?;
    Ok(owner)
}

/// Exact original-operation child; parent setup retains install.lock.
pub fn control(install_id: Incarnation, action: &str, operation_path: &Path) -> Result<()> {
    let mut owner = authorize_operation(operation_path, install_id, action)?;
    let state = direct(install_id, action)?;
    owner.revalidate()?;
    println!(
        "{}",
        match state {
            MacLoginState::Enabled => "enabled",
            MacLoginState::NotRegistered => "not_registered",
            MacLoginState::RequiresApproval => "requires_approval",
            MacLoginState::NotFound => "not_found",
        }
    );
    Ok(())
}

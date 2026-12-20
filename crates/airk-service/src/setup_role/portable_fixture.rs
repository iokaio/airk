// SPDX-License-Identifier: Apache-2.0
//! Windows debug-only entry to the real portable setup transaction.
use super::{SetupMode, SetupRequest};
use airk_ipc::portable_fixture::Fixture;
use anyhow::{Context, Result, ensure};
use std::path::Path;

fn check_setup_request(request: &SetupRequest) -> Result<()> {
    ensure!(
        request.cli_alias.is_none()
            && request.cli_alias_search_path.is_none()
            && request.managed_placement.is_none()
            && request.mode != SetupMode::AliasProbe,
        "portable I4 fixture refuses PATH lookup or alias changes"
    );
    ensure!(
        request.wrapper_script.is_none()
            && !request.wrapper_silent
            && !matches!(
                request.mode,
                SetupMode::WrapperLease | SetupMode::Prepare | SetupMode::RecoveryField(_)
            ),
        "portable I4 fixture refuses registry and external installer operations"
    );
    ensure!(
        matches!(
            request.mode,
            SetupMode::Plan | SetupMode::Complete | SetupMode::AdmitRemoval
        ),
        "portable I4 fixture refuses uninstall registration"
    );
    Ok(())
}

fn check_caller(fixture: &Fixture, program: &Path, removing: bool) -> Result<()> {
    ensure!(
        std::env::current_exe()?
            == program.join(airk_core::install_record::WINDOWS_PORTABLE_EXECUTABLES.0),
        "portable I4 fixture child service executable differs"
    );
    let launcher = airk_process::client_owner::observe()?;
    fixture.require_client(
        &launcher.windows_direct_launcher_image()?,
        removing,
        program,
    )?;
    ensure!(
        !launcher.exited(),
        "portable I4 fixture caller exited during verification"
    );
    Ok(())
}

pub async fn run(root: &Path, request: SetupRequest) -> Result<()> {
    check_setup_request(&request)?;
    let fixture = airk_ipc::portable_fixture::select(root, |fixture| {
        let _pin = fixture.pin_operation(&request.operation)?;
        let folder = request
            .operation
            .parent()
            .context("portable I4 fixture operation folder missing")?;
        let removing = folder.parent() == Some(fixture.recovery().as_path());
        let program = if removing {
            folder.join("recovery-program")
        } else {
            fixture.program()
        };
        ensure!(
            if removing {
                request.mode != SetupMode::Plan
            } else {
                request.mode != SetupMode::AdmitRemoval
            },
            "portable I4 fixture setup mode differs from its operation directory"
        );
        check_caller(fixture, &program, removing)
    })?;
    let _pin = fixture.pin_operation(&request.operation)?;
    super::run(request).await
}

pub fn admit_runtime(root: &Path, control: &Path) -> Result<()> {
    let root = airk_process::user_folders::checked_runtime_fixture_root(root, control)?;
    airk_ipc::portable_fixture::select(&root, |fixture| {
        ensure!(
            control == fixture.control(),
            "portable I4 fixture control directory differs"
        );
        check_caller(fixture, &fixture.program(), false)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests;

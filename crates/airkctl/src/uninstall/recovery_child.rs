// SPDX-License-Identifier: Apache-2.0
//! Shared R10 native setup launcher; an uncertain wait never kills admitted work.
use super::*;

pub(crate) struct RecoveryChild {
    #[cfg(windows)]
    child: airk_process::detached::DetachedChild,
    #[cfg(unix)]
    child: std::process::Child,
}
impl RecoveryChild {
    pub(crate) fn id(&self) -> u32 {
        self.child.id()
    }
    #[cfg(unix)]
    pub(super) fn wait_for_result(&mut self) -> Result<std::process::ExitStatus, ErrorLine> {
        self.child
            .wait()
            .map_err(|error| failed(format!("native uninstall result: {error}")))
    }

    pub(crate) fn wait(&mut self, timeout: std::time::Duration) -> Result<bool, ErrorLine> {
        #[cfg(windows)]
        let observed = self
            .child
            .wait_timeout(timeout)
            .map(|status| status.is_some());
        #[cfg(unix)]
        let observed = airk_process::detached::wait_for_exit(self.child.id(), timeout);
        observed.map_err(|error| failed(format!("native setup observation failed: {error}")))
    }
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(crate) fn attach_fixture(
    mut invocation: airk_process::bounded_command::Invocation,
) -> airk_process::bounded_command::Invocation {
    if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        invocation.args.extend([
            "--fixture-i4-root".into(),
            fixture.root().to_string_lossy().into_owned(),
        ]);
    }
    invocation
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub(crate) fn fixture_removal(airk: &Path, operation: &Path) -> Result<u32, ErrorLine> {
    let mut child = launch(airk, operation)?;
    let waited = child.child.wait_timeout(std::time::Duration::from_millis(
        airk_core::install_record::MAX_SETUP_OPERATION_LIFETIME_MS,
    ));
    match waited {
        Ok(Some(status)) if status.success() => Ok(child.id()),
        Ok(Some(status)) => Err(failed(format!("fixture removal failed: {status}"))),
        Ok(None) => Err(failed(
            "fixture removal is pending; preserve its original operation",
        )),
        Err(error) => Err(failed(format!("fixture removal observation: {error}"))),
    }
}

pub(crate) fn launch(airk: &Path, operation: &Path) -> Result<RecoveryChild, ErrorLine> {
    let arguments: Vec<std::ffi::OsString> = vec![
        "__airk_role".into(),
        "setup".into(),
        "--operation".into(),
        operation.into(),
    ];
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let arguments = if let Some(fixture) = airk_ipc::portable_fixture::selected() {
        let mut arguments = arguments;
        arguments.extend([
            "--fixture-i4-root".into(),
            fixture.root().as_os_str().into(),
        ]);
        arguments
    } else {
        arguments
    };
    spawn_private(airk, &arguments, None)
}

pub(super) fn launch_hook_cleanup(airkctl: &Path) -> Result<(), ErrorLine> {
    let directory = airkctl
        .parent()
        .ok_or_else(|| failed("retained CLI folder missing"))?;
    let arguments =
        ["agents", "hooks", "remove-all", "--output", "json"].map(std::ffi::OsString::from);
    spawn_private(airkctl, &arguments, Some(directory)).map(drop)
}

fn spawn_private(
    image: &Path,
    arguments: &[std::ffi::OsString],
    directory: Option<&Path>,
) -> Result<RecoveryChild, ErrorLine> {
    #[cfg(windows)]
    let child = airk_process::detached::spawn_detached_at(image, arguments, directory);
    #[cfg(unix)]
    let child = {
        let mut command = std::process::Command::new(image);
        if let Some(directory) = directory {
            command.current_dir(directory);
        }
        command
            .args(arguments)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        airk_process::detached::new_session(&mut command);
        airk_process::child_group::require_waitable_children()
            .and_then(|()| airk_process::detached::without_error_dialogs(|| command.spawn()))
    };
    child
        .map(|child| RecoveryChild { child })
        .map_err(|error| failed(format!("{}: {error}", image.display())))
}

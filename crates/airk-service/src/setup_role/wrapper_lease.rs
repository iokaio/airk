// SPDX-License-Identifier: Apache-2.0
//! OS-held exclusion across all outer placement producers; no TTL/PID clearing.
use super::*;
#[cfg(unix)]
const FD_ENV: &str = "AIRK_SETUP_WRAPPER_LEASE_FD";
const LOCK: &str = "wrapper.lock";

pub(super) fn name() -> Result<String> {
    #[cfg(windows)]
    {
        Ok(format!(
            "Global\\AIRK.SetupWrapper.{}",
            airk_ipc::endpoint::current_user()?
        ))
    }
    #[cfg(unix)]
    {
        Ok(files::pointer_path()?
            .parent()
            .context("authority parent missing")?
            .join(LOCK)
            .to_string_lossy()
            .into_owned())
    }
}

pub(super) fn windows_handle() -> Result<usize> {
    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;
        use windows_sys::Win32::System::Threading::MUTEX_MODIFY_STATE;
        airk_ipc::endpoint::with_current_user_job_security(|attributes, user| {
            let handle = airk_process::named_mutex::create(attributes, &name()?)?;
            // The existing policy validates a protected owner-only SE_KERNEL_OBJECT.
            airk_ipc::endpoint::require_job_user(handle.as_handle(), user)?;
            airk_process::client_owner::duplicate_to_launcher(
                handle.as_handle(),
                0x0010_0000 | MUTEX_MODIFY_STATE,
            )
        })
    }
    #[cfg(unix)]
    {
        bail!("wrapper mutex handle is Windows-only")
    }
}

#[cfg(windows)]
pub(super) fn take_windows_cleanup() -> Result<airk_process::named_mutex::Owned> {
    use std::os::windows::io::AsHandle;
    airk_ipc::endpoint::with_current_user_job_security(|attributes, user| {
        let handle = airk_process::named_mutex::create(attributes, &name()?)?;
        airk_ipc::endpoint::require_job_user(handle.as_handle(), user)?;
        airk_process::named_mutex::Owned::try_take(handle)?
            .context("installation_in_progress: another outer installer owns finalization")
    })
}

#[cfg(unix)]
fn inherited_file() -> Result<Option<(i32, std::fs::File)>> {
    use std::{ffi::OsStr, os::fd::FromRawFd};
    let Some(fd) = std::env::var(FD_ENV)
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|fd| *fd >= 3 && *fd < 4096)
    else {
        return Ok(None);
    };
    // SAFETY: fcntl atomically duplicates only a valid descriptor. An invalid
    // untrusted environment number never becomes a borrowed/owned Rust handle.
    let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) };
    if copy < 0 {
        return Ok(None);
    }
    // SAFETY: successful fcntl returned one new owned descriptor.
    let file = unsafe { std::fs::File::from_raw_fd(copy) };
    let pointer = files::pointer_path()?;
    let root = match airk_process::directory::OpenedDirectory::open(
        pointer.parent().context("authority parent")?,
    ) {
        Ok(root) => root,
        Err(_) => return Ok(None),
    };
    let expected = match root.open_file(OsStr::new(LOCK)) {
        Ok(file) => file,
        Err(_) => return Ok(None),
    };
    if airk_process::directory::identity(&file)? != airk_process::directory::identity(&expected)? {
        return Ok(None);
    }
    airk_ipc::endpoint::require_private_metadata_handle(&file)?;
    if file.try_lock().is_err() {
        return Ok(None);
    }
    Ok(Some((fd, file)))
}

pub(super) fn inherited() -> Result<bool> {
    #[cfg(unix)]
    {
        Ok(inherited_file()?.is_some())
    }
    #[cfg(windows)]
    {
        Ok(false)
    }
}

pub(super) fn protect_inherited() -> Result<()> {
    #[cfg(unix)]
    if let Some((fd, _file)) = inherited_file()? {
        // Descriptor flags are per-process; the shell/copy producers retain
        // their inherited descriptor, but this native child cannot leak it
        // into a resident service or another exec descendant.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        ensure!(
            flags >= 0 && unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } >= 0,
            "cannot protect inherited wrapper lease"
        );
    }
    Ok(())
}

pub(super) fn acquire(
    deadline: std::time::Instant,
) -> Result<airk_ipc::private_record::PrivateLock> {
    let pointer = files::pointer_path()?;
    let authority_path = pointer.parent().context("authority parent missing")?;
    airk_ipc::endpoint::prepare_root(authority_path)?;
    let authority = airk_process::directory::OpenedDirectory::open(authority_path)?;
    let lock = files::wait_for_lock(deadline, std::thread::sleep, || {
        airk_ipc::private_record::lock_at(
            &authority,
            LOCK,
            "installation_in_progress: another outer installer owns placement/finalization",
        )
    })?;
    let named = authority.open_regular_file(std::ffi::OsStr::new(LOCK))?;
    ensure!(
        airk_process::directory::identity(lock.as_file())?
            == airk_process::directory::identity(&named)?,
        "the installer lock changed during acquisition"
    );
    Ok(lock)
}

pub(super) fn exec_script(
    request: &SetupRequest,
    clock: Clock,
    reviewed: Option<&ReviewedPlacement>,
) -> Result<()> {
    #[cfg(windows)]
    {
        let _ = (request, clock, reviewed);
        bail!("Windows wrappers own their validated global mutex")
    }
    #[cfg(unix)]
    {
        use std::os::{fd::AsRawFd, unix::process::CommandExt};
        super::refuse_retired_portable(&files::pointer_path()?)?;
        let deadline = files::contention_deadline();
        let lock = acquire(deadline)?;
        // The lease serializes installers. The installation lock keeps one
        // settled installation in view while this run decides what is left to do.
        let settled = files::lock_until(deadline)?;
        settings_reset::archive_settled(&files::pointer_path()?, &settled)?;
        let (mut setup, orphaned_pointer) = recovery::review(request, clock)?;
        ensure!(
            matches!(setup.operation.requested_by.as_str(), "install-sh" | "dmg")
                || setup.operation.requested_by == "airkctl" && plan::removes(setup.operation.kind),
            "wrapper lease source is not a native installer/removal"
        );
        let script = request
            .wrapper_script
            .as_ref()
            .context("wrapper script missing")?;
        ensure!(script.is_absolute(), "wrapper script must be absolute");
        files::no_links(script)?;
        airk_ipc::private_record::require_regular_unlinked(script)?;
        let script = script.canonicalize()?;
        ensure!(
            !script.starts_with(canonical_or_same(Path::new(
                &setup.operation.locations.program
            ))),
            "wrapper script must remain outside tracked program"
        );
        if let Some(reviewed) = reviewed {
            ensure!(
                setup.owner.is_none()
                    && setup.receipt.steps.is_empty()
                    && reviewed.operation_digest.is_none(),
                "setup_review_refused: resume the original admitted operation without placement review arguments"
            );
            let orphaned = match orphaned_pointer.as_ref() {
                Some(transaction::PlacementRead::Orphaned(pointer)) => Some(
                    in_place::inspect_orphaned_pointer(setup.host, pointer, &reviewed.bases, true)?,
                ),
                Some(transaction::PlacementRead::UnsettledKeepStorage(locations)) => Some(
                    in_place::inspect_unsettled_keep_storage(setup.host, locations)?,
                ),
                _ => None,
            };
            reuse::settle_review(
                setup.host,
                &request.operation,
                &setup.operation,
                &setup.inventory,
                setup.existing.as_ref(),
                orphaned.as_ref(),
                reviewed,
                clock(),
            )?;
        }
        ensure!(
            plan::removes(setup.operation.kind) || reviewed.is_some() || setup.owner.is_some(),
            "setup_owner_refused: initial placement needs a reviewed operation"
        );
        if reviewed.is_some() {
            let reset =
                settings_reset::review(setup.host, &setup.operation, setup.existing.as_ref())?;
            settings_reset::require_review(
                request
                    .operation
                    .parent()
                    .context("operation folder missing")?,
                reset.as_ref(),
                request,
            )?;
        }
        setup.bind_alias_intent(request)?;
        drop(settled);
        let fd = lock.as_file().as_raw_fd();
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        ensure!(
            flags >= 0 && unsafe { libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) } >= 0,
            "cannot inherit wrapper lock"
        );
        // exec preserves this exact kernel lock/open description. Every shell
        // copy/mv descendant inherits it; abrupt shell death cannot release
        // exclusion while a producer still owns a descriptor.
        let mut command = std::process::Command::new("/bin/bash");
        command
            .arg(&script)
            .arg("--resume")
            .arg(&request.operation)
            .env(FD_ENV, fd.to_string())
            .env_remove("BASH_ENV")
            .env_remove("ENV")
            .env_remove("BASH_XTRACEFD");
        if request.wrapper_silent {
            command.arg("--silent");
        }
        if request.confirm_settings_reset {
            command.arg("--confirmed-settings-reset-handoff");
        }
        if let Some(reviewed) = reviewed {
            command
                .arg("--initial-lease-handoff")
                .arg("--review-operation-sha256")
                .arg(setup.receipt.operation_sha256.to_string())
                .arg("--review-transition")
                .arg(reviewed.transition.as_str())
                .arg("--review-prior-record-sha256")
                .arg(
                    reviewed
                        .prior_digest
                        .map_or_else(|| "none".into(), |digest| digest.to_string()),
                )
                .arg("--wait-until")
                .arg(
                    system_clock()
                        .saturating_add(
                            deadline
                                .saturating_duration_since(std::time::Instant::now())
                                .as_millis() as u64,
                        )
                        .to_string(),
                );
            for ((name, _), base) in plan::STORAGE_SUFFIXES.into_iter().zip(&reviewed.bases) {
                if let Some(base) = base {
                    command.arg(format!("--review-{name}-base")).arg(base);
                }
            }
        }
        let error = command.exec();
        Err(error).context("wrapper lease exec failed")
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Native-owned CLI alias receipts, selection and platform adapters.
use super::files;
use airk_core::identity::{Incarnation, Sha256Digest};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod intent;
mod note;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;
pub(super) use intent::extensions as executable_extensions;
pub(super) use intent::{AliasContext, PathSkips, bind, load_intent, probe, select};
#[cfg(windows)]
pub(super) use intent::{has_recovery_intent, retain_intent};
pub(super) use note::{remove_note, write_note};
#[cfg(windows)]
pub(super) use windows::{available, install, remove};

#[cfg(windows)]
pub(super) fn verified_removal_files(
    root: &airk_process::directory::OpenedDirectory,
    home: &Path,
    target: &Path,
    id: Incarnation,
) -> Vec<String> {
    // A malformed or unreadable receipt authorizes nothing. The roster can
    // still name every unrecognized file in one refusal.
    let mut files = windows::removal_files(root, home, target, id).unwrap_or_default();
    files.extend(note::removal_files(root, home, target, id).unwrap_or_default());
    files
}

use airk_ipc::install_shortcut::LIMIT;
#[cfg(test)]
pub(super) use airk_ipc::install_shortcut::posix_launcher;
pub(super) use airk_ipc::install_shortcut::{
    RECEIPT, Receipt, expected, launcher, validate, validate_alias,
};

/// Prove whether `bytes` is AIRK's exact generated POSIX CLI alias launcher
/// (`airk_ipc::install_shortcut::posix_launcher`) for an absolute target path
/// ending in `/bin/airk` or `/AIRK.app/Contents/MacOS/airk`. Returns that
/// target path only on an exact byte-for-byte match against the template.
#[cfg_attr(windows, allow(dead_code))]
pub(super) fn orphaned_unix_launcher_target(bytes: &[u8]) -> Option<PathBuf> {
    const PREFIX: &str = "#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\nexec '";
    const SUFFIX: &str = "' \"$@\"\n";
    if bytes.len() > LIMIT {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let quoted = text.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
    // Unescape POSIX single-quote escaping (`'\''`) and reject any stray `'`.
    let mut target = String::with_capacity(quoted.len());
    let mut rest = quoted;
    while let Some(pos) = rest.find('\'') {
        target.push_str(&rest[..pos]);
        rest = rest[pos..].strip_prefix(r"'\''")?;
        target.push('\'');
    }
    target.push_str(rest);
    if !target.starts_with('/')
        || target.contains('\0')
        || target.contains('\n')
        || !(target.ends_with("/bin/airk") || target.ends_with("/AIRK.app/Contents/MacOS/airk"))
    {
        return None;
    }
    let reencoded = format!("{PREFIX}{}{SUFFIX}", target.replace('\'', r"'\''"));
    (reencoded.as_bytes() == bytes).then(|| PathBuf::from(target))
}

#[cfg(unix)]
mod unix {
    use super::*;
    use airk_ipc::{endpoint, install_shortcut::require_private_launcher_handle, private_record};
    use airk_process::directory::OpenedDirectory;
    use std::{
        ffi::OsStr,
        io::{Read, Write},
        os::unix::fs::{MetadataExt, PermissionsExt},
    };

    fn parent(root: &OpenedDirectory) -> Result<()> {
        endpoint::require_protected_parent_handle(root.as_file())?;
        // SAFETY: scalar effective identity query.
        ensure!(
            root.as_file().metadata()?.uid() == unsafe { libc::geteuid() },
            "rk parent is not owned by this user"
        );
        Ok(())
    }

    fn directory(home: &Path, create: bool) -> Result<Option<OpenedDirectory>> {
        let mut root = OpenedDirectory::open(home)?;
        parent(&root)?;
        for name in [".local", "bin"] {
            root = match root.open_child(OsStr::new(name)) {
                Ok(child) => child,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && create => {
                    endpoint::create_root_at(&root, OsStr::new(name))?
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error.into()),
            };
            parent(&root)?;
        }
        Ok(Some(root))
    }

    fn read(root: &OpenedDirectory, name: &str, receipt: bool) -> Result<Option<Vec<u8>>> {
        let file = match root.open_file(OsStr::new(name)) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if receipt {
            endpoint::require_private_metadata_handle(&file)?;
        } else {
            require_private_launcher_handle(&file)?;
        }
        let mut bytes = Vec::new();
        file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT, "rk file exceeds bound");
        Ok(Some(bytes))
    }

    pub(crate) fn is_orphaned_launcher(home: &Path, target: &Path, alias: &str) -> Result<bool> {
        let Some(bin) = directory(home, false)? else {
            return Ok(false);
        };
        let Ok(Some(bytes)) = read(&bin, alias, false) else {
            return Ok(false);
        };
        let Some(old_target) = orphaned_unix_launcher_target(&bytes) else {
            return Ok(false);
        };
        Ok(old_target == target
            || airk_installer::path_absence::path_definitely_missing_on_connected_parent(
                &old_target,
            ))
    }

    /// If `~/.local/bin/<alias>` is AIRK's exact generated launcher pointing to
    /// another target whose absence cannot be proved (for example on an
    /// unmounted removable volume or unreadable parent), return the launcher
    /// path, target path, and reason so Setup leaves it in place and names it.
    pub(crate) fn unverified_orphaned_launcher(
        home: &Path,
        target: &Path,
        alias: &str,
    ) -> Option<(PathBuf, PathBuf, String)> {
        let bin = directory(home, false).ok()??;
        let bytes = read(&bin, alias, false).ok()??;
        let old_target = orphaned_unix_launcher_target(&bytes)?;
        if old_target == target {
            return None;
        }
        let reason = match airk_installer::path_absence::probe_path(&old_target) {
            airk_installer::path_absence::PathProbe::DriveDisconnected { drive } => {
                format!("volume {drive} is not mounted")
            }
            airk_installer::path_absence::PathProbe::Unreadable { detail } => detail,
            airk_installer::path_absence::PathProbe::DefinitelyMissing
            | airk_installer::path_absence::PathProbe::Present => return None,
        };
        Some((home.join(".local/bin").join(alias), old_target, reason))
    }

    pub(crate) fn available(
        program: &OpenedDirectory,
        home: &Path,
        target: &Path,
        install_id: Incarnation,
        alias: &str,
    ) -> Result<bool> {
        parent(program)?;
        let Some(bin) = directory(home, false)? else {
            return Ok(true);
        };
        let wanted = expected(home, target, install_id, alias)?;
        let receipt = read(program, RECEIPT, true)?;
        let owned = if let Some(bytes) = &receipt {
            let prior: Receipt = serde_json::from_slice(bytes)?;
            validate(bytes, &expected(home, target, install_id, &prior.alias)?)?;
            prior == wanted
        } else {
            false
        };
        for name in [
            alias.to_owned(),
            format!(".airk-cli-alias-{install_id}-{alias}.part"),
        ] {
            match std::fs::symlink_metadata(home.join(".local/bin").join(&name)) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
                Ok(_) if !owned => {
                    if name == alias && is_orphaned_launcher(home, target, alias)? {
                        continue;
                    }
                    return Ok(false);
                }
                Ok(_) => {}
            }
            match read(&bin, &name, false) {
                Ok(Some(_)) if name == alias => {}
                Ok(Some(bytes)) if bytes == launcher(target)? => {}
                _ => return Ok(false),
            }
        }
        Ok(true)
    }

    // The callback is a failure-injection seam; production supplies a no-op.
    pub(crate) fn install(
        program: &OpenedDirectory,
        home: &Path,
        target: &Path,
        install_id: Incarnation,
        alias: &str,
        checkpoint: impl Fn(&str) -> Result<()>,
    ) -> Result<String> {
        parent(program)?;
        let bin = directory(home, true)?.context("rk directory missing")?;
        let wanted = expected(home, target, install_id, alias)?;
        let body = launcher(target)?;
        let old_receipt = read(program, RECEIPT, true)?;
        if let Some(bytes) = &old_receipt {
            validate(bytes, &wanted)?;
        }
        // Any preexisting rk without our receipt is unowned, UNLESS it is
        // byte-for-byte AIRK's exact generated launcher for a deleted or same
        // AIRK executable (F3 Result 3).
        let current = read(&bin, alias, false)?;
        let replace = current.is_some();
        if let Some(bytes) = &current {
            if old_receipt.is_none() {
                let orphan = orphaned_unix_launcher_target(bytes).is_some_and(|old_target| {
                    old_target == target
                        || airk_installer::path_absence::path_definitely_missing_on_connected_parent(
                            &old_target,
                        )
                });
                ensure!(orphan, "preexisting CLI alias is unowned and was preserved");
            } else if bytes == &body {
                return Ok("owned CLI alias launcher unchanged".into());
            }
        }
        let stage = format!(".airk-cli-alias-{install_id}-{alias}.part");
        if old_receipt.is_none() {
            ensure!(
                read(&bin, &stage, false)?.is_none(),
                "preexisting rk staging file is unowned and was preserved"
            );
            private_record::write_owner_at(
                program,
                RECEIPT,
                &serde_json::to_vec(&wanted)?,
                LIMIT,
                false,
            )?;
        }
        checkpoint("receipt")?;
        let previous_stage = if old_receipt.is_some() {
            read(&bin, &stage, false)?
        } else {
            None
        };
        match previous_stage {
            Some(bytes) => ensure!(bytes == body, "changed rk staging file preserved"),
            None => {
                let mut file = bin.create_file(OsStr::new(&stage))?;
                endpoint::require_private_metadata_handle(&file)?;
                file.write_all(&body)?;
                file.set_permissions(std::fs::Permissions::from_mode(0o700))?;
                file.sync_all()?;
                require_private_launcher_handle(&file)?;
            }
        }
        checkpoint("staged")?;
        ensure!(
            read(&bin, alias, false)? == current,
            "CLI alias changed during staging"
        );
        ensure!(
            read(&bin, &stage, false)?.as_deref() == Some(body.as_slice()),
            "CLI alias staged bytes changed before publication"
        );
        bin.publish_file(OsStr::new(&stage), OsStr::new(alias), replace)?;
        bin.sync_all()?;
        checkpoint("published")?;
        ensure!(
            read(&bin, alias, false)? == Some(body),
            "rk publication changed"
        );
        Ok("owned rk launcher installed".into())
    }

    pub(crate) fn remove(
        program: &OpenedDirectory,
        home: &Path,
        target: &Path,
        install_id: Incarnation,
    ) -> Result<String> {
        parent(program)?;
        let Some(receipt) = read(program, RECEIPT, true)? else {
            return Ok("no rk launcher was owned".into());
        };
        let saved: Receipt = serde_json::from_slice(&receipt)?;
        let alias = saved.alias.as_str();
        validate(&receipt, &expected(home, target, install_id, alias)?)?;
        if let Some(bin) = directory(home, false)? {
            let body = launcher(target)?;
            if let Some(bytes) = read(&bin, alias, false)? {
                ensure!(bytes == body, "modified rk was preserved");
                // Held no-follow parent + setup lock, same Unix compare/unlink
                // limitation as the existing private-record owner.
                bin.unlink_file(OsStr::new(alias))?;
                bin.sync_all()?;
            }
            let stage = format!(".airk-cli-alias-{install_id}-{alias}.part");
            if let Some(bytes) = read(&bin, &stage, false)? {
                ensure!(bytes == body, "changed rk staging file preserved");
                bin.unlink_file(OsStr::new(&stage))?;
                bin.sync_all()?;
            }
        }
        private_record::remove_private_at(program, RECEIPT, &receipt)?;
        Ok("owned rk launcher removed".into())
    }
}

#[cfg(unix)]
pub(super) use unix::{
    available, install, is_orphaned_launcher, remove, unverified_orphaned_launcher,
};

pub(super) fn previous_alias(
    program: &airk_process::directory::OpenedDirectory,
    home: &Path,
    target: &Path,
    id: Incarnation,
) -> Result<Option<String>> {
    let Some(raw) = intent::read_owner(program, RECEIPT)? else {
        return Ok(None);
    };
    let old: Receipt = serde_json::from_slice(&raw)?;
    validate(&raw, &expected(home, target, id, &old.alias)?)?;
    Ok(Some(old.alias))
}

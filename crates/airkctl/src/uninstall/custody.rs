// SPDX-License-Identifier: Apache-2.0
//! Original-operation recovery custody, using the shared Rust payload owner.
use super::*;
use airk_core::install_record::{
    Executable, Signing,
    inno_handoff::{HANDOFF_FILE, InnoHandoff, MAX_HANDOFF_BYTES, is_uninstaller_name},
    payload_inventory::{MAX_INVENTORY_BYTES, PayloadInventory},
    setup_recovery::InstallationImage,
};
use airk_process::directory::OpenedDirectory;
use std::{
    cmp::Reverse,
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::Read,
};

pub(super) fn inventory(
    program: &Path,
    verified: &Verified,
) -> Result<(Vec<u8>, PayloadInventory), ErrorLine> {
    let path = program.join(INVENTORY_FILE);
    airk_ipc::private_record::require_regular_unlinked(&path)
        .map_err(|error| failed(format!("inventory: {error:#}")))?;
    let mut bytes = Vec::new();
    File::open(&path)
        .and_then(|file| {
            file.take(MAX_INVENTORY_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| failed(format!("inventory: {error}")))?;
    let inventory = PayloadInventory::decode(
        &bytes,
        Sha256Digest::from_bytes(Sha256::digest(&bytes).into()),
    )
    .map_err(|error| failed(format!("inventory: {error:#}")))?;
    let record = &verified.record;
    if inventory.version != record.version
        || inventory.channel != record.channel
        || inventory.target != record.target
        || inventory.admin_assets != record.admin_assets
        || inventory.signing.as_ref() != Some(&record.signing)
        || inventory.executables.airk != record.executables.airk.path
        || inventory.executables.airkctl != record.executables.airkctl.path
    {
        return Err(failed(
            "payload inventory differs from the verified I4 installation",
        ));
    }
    for image in [&record.executables.airk, &record.executables.airkctl] {
        let Some(file) = inventory.files.get(&image.path) else {
            return Err(failed("payload inventory omits the verified executable"));
        };
        if file.sha256 != image.sha256 || file.bytes != image.bytes {
            return Err(failed("payload inventory changes the verified executable"));
        }
    }
    Ok((bytes, inventory))
}

/// `create` makes the missing folders and records them.
fn private_parent(
    root: &OpenedDirectory,
    directory: &str,
    mut create: Option<&mut OwnFolder>,
) -> Result<OpenedDirectory, ErrorLine> {
    let mut parent = root.clone();
    if directory.is_empty() {
        return Ok(parent);
    }
    let mut path = String::from(RECOVERY_PROGRAM);
    for part in directory.split('/') {
        path.push('/');
        path.push_str(part);
        parent = match (parent.open_child(std::ffi::OsStr::new(part)), &mut create) {
            (Ok(child), _) => child,
            (Err(error), Some(own)) if error.kind() == std::io::ErrorKind::NotFound => own
                .make_folder(&parent, &path)
                .map_err(|error| failed(format!("recovery parent: {error:#}")))?,
            (Err(error), _) => return Err(failed(format!("recovery parent: {error}"))),
        };
        airk_ipc::endpoint::require_private_directory_handle(parent.as_file())
            .map_err(|error| failed(format!("recovery parent: {error:#}")))?;
    }
    Ok(parent)
}

fn recovery_sync_order<'a>(files: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut directories = BTreeSet::new();
    for mut relative in files {
        while let Some((parent, _)) = relative.rsplit_once('/') {
            directories.insert(parent);
            relative = parent;
        }
    }
    let mut directories: Vec<_> = directories.into_iter().rev().collect();
    directories.sort_by_cached_key(|parent| Reverse(parent.matches('/').count()));
    directories.push("");
    directories
}

pub(super) fn retain(
    program: &Path,
    own: &mut OwnFolder,
    verified: &Verified,
    bytes: &[u8],
    inventory: &PayloadInventory,
    signature: impl Fn(&Signing, &[&Path]) -> Result<(), (String, String)>,
) -> Result<PathBuf, ErrorLine> {
    let recovery = own.path().join(RECOVERY_PROGRAM);
    let recovery_pin = own
        .make_folder(&own.held().clone(), RECOVERY_PROGRAM)
        .map_err(|error| failed(format!("recovery runtime: {error:#}")))?;
    let source_root = OpenedDirectory::open(program)
        .map_err(|error| failed(format!("source program root: {error}")))?;
    for (relative, expected) in &inventory.files {
        let source = program.join(relative);
        airk_ipc::private_record::require_regular_unlinked(&source)
            .map_err(|error| failed(format!("{}: {error:#}", source.display())))?;
        let (directory, filename) = relative.rsplit_once('/').unwrap_or(("", relative));
        let parent = private_parent(&recovery_pin, directory, Some(own))?;
        let destination_leaf = std::ffi::OsStr::new(filename);
        let mut output = own
            .make_file(&parent, &format!("{RECOVERY_PROGRAM}/{relative}"))
            .map_err(|error| failed(format!("recovery file: {error:#}")))?;
        let mut source_parent = source_root.clone();
        let mut parts = relative.split('/').peekable();
        let mut leaf = None;
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                leaf = Some(part);
                break;
            }
            source_parent = source_parent
                .open_child(std::ffi::OsStr::new(part))
                .map_err(|error| failed(format!("source parent: {error}")))?;
        }
        let mut input = source_parent
            .open_file(std::ffi::OsStr::new(
                leaf.ok_or_else(|| failed("empty source payload name"))?,
            ))
            .map_err(|error| failed(format!("source payload: {error}")))?;
        #[cfg(windows)]
        source_parent
            .require_default_stream(std::ffi::OsStr::new(leaf.unwrap()), &input)
            .map_err(|error| failed(format!("source payload streams: {error}")))?;
        if input
            .metadata()
            .map_err(|error| failed(error.to_string()))?
            .len()
            != expected.bytes
        {
            return Err(failed("source payload changed size"));
        }
        let copied = std::io::copy(
            &mut (&mut input).take(expected.bytes.saturating_add(1)),
            &mut output,
        )
        .map_err(|error| failed(format!("copy recovery payload: {error}")))?;
        output
            .set_permissions(
                input
                    .metadata()
                    .map_err(|error| failed(error.to_string()))?
                    .permissions(),
            )
            .map_err(|error| failed(error.to_string()))?;
        output
            .sync_all()
            .map_err(|error| failed(format!("sync recovery payload: {error}")))?;
        drop(output);
        let mut copied_file = parent
            .open_file(destination_leaf)
            .map_err(|error| failed(format!("recovery file: {error}")))?;
        #[cfg(windows)]
        parent
            .require_default_stream(destination_leaf, &copied_file)
            .map_err(|error| failed(format!("recovery stream: {error}")))?;
        let mut actual = Sha256::new();
        std::io::copy(&mut copied_file, &mut actual)
            .map_err(|error| failed(format!("recovery hash: {error}")))?;
        if copied != expected.bytes
            || Sha256Digest::from_bytes(actual.finalize().into()) != expected.sha256
        {
            return Err(failed(format!(
                "{relative} changed while retaining recovery payload"
            )));
        }
    }
    own.publish(INVENTORY_FILE, bytes)
        .map_err(|error| failed(format!("recovery inventory: {error:#}")))?;
    // Flush the existing private directories from the leaves to the root.
    // Each walk drops its handles before the next, even for large payloads.
    for directory in recovery_sync_order(inventory.files.keys().map(String::as_str)) {
        private_parent(&recovery_pin, directory, None)?
            .sync_all()
            .map_err(|error| failed(format!("sync recovery directory: {error}")))?;
    }
    let airk = recovery.join(&inventory.executables.airk);
    let airkctl = recovery.join(&inventory.executables.airkctl);
    signature(
        &verified.record.signing,
        &[airkctl.as_path(), airk.as_path()],
    )
    .map_err(|(code, message)| failed(format!("{code}: {message}")))?;
    Ok(recovery)
}

#[cfg(unix)]
pub(super) fn verify_retained_executable(recovery: &Path, relative: &str) -> Result<(), ErrorLine> {
    use airk_ipc::endpoint;
    use anyhow::ensure;
    use std::os::unix::fs::MetadataExt;
    let check = || -> anyhow::Result<()> {
        endpoint::require_existing_root(recovery)?;
        let root = OpenedDirectory::open(recovery)?;
        endpoint::require_private_directory_handle(root.as_file())?;
        let (directory, leaf) = relative.rsplit_once('/').unwrap_or(("", relative));
        let parent = private_parent(&root, directory, None)
            .map_err(|line| anyhow::anyhow!("{}", line.message))?;
        let image = parent.open_file(std::ffi::OsStr::new(leaf))?;
        let meta = image.metadata()?;
        // SAFETY: geteuid has no pointer arguments.
        let owner = unsafe { libc::geteuid() };
        ensure!(
            meta.is_file()
                && meta.nlink() == 1
                && meta.uid() == owner
                && meta.mode() & 0o7022 == 0
                && meta.mode() & 0o100 != 0,
            "retained image is not an unlinked owner-controlled executable"
        );
        #[cfg(target_os = "macos")]
        {
            for ancestor in parent
                .ancestor_files()
                .chain(std::iter::once(parent.as_file()))
            {
                endpoint::require_no_granting_acl(ancestor)?;
            }
            endpoint::require_no_granting_acl(&image)?;
        }
        Ok(())
    };
    check().map_err(|error| {
        failed(format!(
            "retained removal executable {}: {error:#}",
            recovery.join(relative).display()
        ))
    })
}

#[cfg(windows)]
pub(super) fn verify_retained_executable(recovery: &Path, relative: &str) -> Result<(), ErrorLine> {
    let image = recovery.join(relative);
    airk_ipc::endpoint::require_owner_private(&image)
        .and_then(|()| airk_ipc::private_record::require_regular_unlinked(&image))
        .map_err(|error| {
            failed(format!(
                "retained removal executable {}: {error:#}",
                image.display()
            ))
        })
}

pub(super) struct Inno {
    pub path: PathBuf,
    _program: OpenedDirectory,
    // Keep the pair immutable through process creation. The caller releases
    // these before the primary thread can acquire Inno's exclusive DAT handle.
    _files: Vec<File>,
}

/// Why the uninstaller cannot run.
#[derive(Debug)]
pub(super) enum InnoRefusal {
    /// The system did not let AIRK read this file. It may be intact.
    Unreadable {
        path: PathBuf,
        error: std::io::Error,
        message: String,
    },
    Unverified(ErrorLine),
}

impl InnoRefusal {
    /// Only the error of the failed attempt says that the file is unreadable.
    fn of(path: &Path, refusal: FileRefusal) -> Self {
        match refusal.unread {
            Some(error) => Self::Unreadable {
                path: path.to_owned(),
                error,
                message: refusal.message,
            },
            None => failed(refusal.message).into(),
        }
    }
}

impl From<ErrorLine> for InnoRefusal {
    fn from(line: ErrorLine) -> Self {
        Self::Unverified(line)
    }
}

impl From<InnoRefusal> for ErrorLine {
    fn from(refusal: InnoRefusal) -> Self {
        match refusal {
            InnoRefusal::Unreadable { message, .. } => failed(message),
            InnoRefusal::Unverified(line) => line,
        }
    }
}

pub(super) fn inno(
    program: &Path,
    image: &InstallationImage,
    signature: impl Fn(&Signing, &[&Path]) -> Result<(), (String, String)>,
) -> Result<Inno, InnoRefusal> {
    let held = OpenedDirectory::open(program).map_err(|error| failed(error.to_string()))?;
    airk_ipc::endpoint::require_private_directory_handle(held.as_file())
        .map_err(|error| failed(format!("{error:#}")))?;
    let handoff_file = program.join(HANDOFF_FILE);
    let bytes = crate::install::read_owned(&handoff_file, MAX_HANDOFF_BYTES)
        .map_err(|refusal| InnoRefusal::of(&handoff_file, refusal))?;
    let handoff = InnoHandoff::decode(&bytes, image).map_err(|error| failed(format!("uninstaller handoff: {}; repair with the current installer or use its original uninstaller", error.code())))?;
    let mut candidates = Vec::new();
    for entry in std::fs::read_dir(program).map_err(|error| failed(error.to_string()))? {
        let entry = entry.map_err(|error| failed(error.to_string()))?;
        if let Some(name) = entry
            .file_name()
            .to_str()
            .filter(|name| is_uninstaller_name(name))
        {
            candidates.push(name.to_owned());
        }
    }
    if candidates.len() != 1 || candidates[0] != handoff.uninstaller.path {
        return Err(failed("uninstaller handoff is ambiguous or names another uninstaller").into());
    }
    let hold = |file: &Executable| -> Result<File, InnoRefusal> {
        let path = program.join(&file.path);
        let refuse = |refusal: FileRefusal| InnoRefusal::of(&path, refusal);
        let system = |error: std::io::Error| refuse(FileRefusal::system(error.to_string(), error));
        // Windows gives a folder in place of the file as an access error.
        let other = std::fs::symlink_metadata(&path).is_ok_and(|found| !found.is_file());
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options
                .share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ)
                .custom_flags(
                    windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
                );
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
        }
        let held = options.open(&path).map_err(|error| {
            if other {
                refuse(FileRefusal::invalid(error.to_string()))
            } else {
                system(error)
            }
        })?;
        airk_ipc::private_record::require_regular_unlinked(&path)
            .map_err(|error| refuse(FileRefusal::check(format!("{error:#}"), error)))?;
        airk_ipc::endpoint::require_owner_private(&path)
            .map_err(|error| failed(format!("{error:#}")))?;
        if held.metadata().map_err(system)?.len() != file.bytes
            || read_digest(&path, |file| file).map_err(refuse)? != file.sha256
        {
            return Err(failed(format!("{} differs from the finalized handoff", file.path)).into());
        }
        Ok(held)
    };
    let files = vec![hold(&handoff.uninstaller)?, hold(&handoff.data)?];
    #[cfg(windows)]
    for (entry, file) in [
        (&handoff.uninstaller, &files[0]),
        (&handoff.data, &files[1]),
    ] {
        airk_process::directory::require_default_stream(&program.join(&entry.path), file)
            .map_err(|error| failed(format!("Inno handoff streams: {error}")))?;
    }
    let path = program.join(&handoff.uninstaller.path);
    signature(&image.record.signing, &[&path])
        .map_err(|(code, message)| failed(format!("{code}: {message}")))?;
    Ok(Inno {
        path,
        _program: held,
        _files: files,
    })
}

#[cfg(test)]
mod tests;

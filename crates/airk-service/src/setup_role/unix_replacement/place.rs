// SPDX-License-Identifier: Apache-2.0
//! Publish a staged payload inside the pinned, stopped installation.
use super::*;
use airk_core::install_record::payload_inventory::InventoryFile;
use sha2::{Digest, Sha256};

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Seek},
};

pub(in crate::setup_role) fn install(setup: &mut Setup) -> Result<(usize, usize)> {
    let owner = setup.owner.as_ref().context("placement owner missing")?;
    verify_inventory_destination(setup)?;
    let stage = load_stage(owner, setup.host)?;
    let stage_root = stage.operation.parent().context("stage parent missing")?;
    let payload = stage_root.join(PAYLOAD);
    let (prior, root) = in_place::retained_prior_inventory(setup)?;
    let program = setup.program();
    let mac = setup.host == plan::Host::Macos;
    let outside_app = |relative: &str| !mac || !inside_app(relative);
    let files: Vec<_> = setup
        .inventory
        .files
        .iter()
        .filter(|(relative, _)| outside_app(relative))
        .collect();
    // Check every destination before publishing any of the files.
    for (relative, entry) in &files {
        recognized(&program, &root, relative, prior.files.get(*relative), entry)?;
    }
    if setup.host == plan::Host::Macos {
        place_app(&root, &program, stage_root, &prior, &setup.inventory)?;
    }
    let temporary = format!("{}.incoming", stage_name(&setup.operation));
    for (relative, entry) in files {
        let old = prior.files.get(relative);
        let destination = recognized(&program, &root, relative, old, entry)?;
        let source = payload.join(relative);
        if destination == Destination::New && file_mode_matches(&source, &program.join(relative))? {
            continue;
        }
        let (parent, leaf) =
            open_parent(&root, relative, true)?.context("placement parent missing")?;
        publish(
            &parent,
            leaf,
            OsStr::new(&temporary),
            &source,
            entry,
            destination != Destination::Absent,
        )
        .with_context(|| format!("could not place {relative}"))?;
    }

    let mut tracked: BTreeSet<_> = prior
        .files
        .keys()
        .chain(setup.inventory.files.keys())
        .cloned()
        .collect();
    tracked.extend(
        [
            RECORD_FILE,
            INVENTORY_FILE,
            shortcuts::RECEIPT,
            "airkctl-aliases.txt",
            "cli-alias-note-owner.json",
            "airkctl-link-owner.txt",
        ]
        .into_iter()
        .map(str::to_owned),
    );
    tracked.insert(stage_name(&setup.operation));
    let mut budget = 8192;
    report_unlisted(setup, &program, "", &tracked, &mut budget);
    let obsolete: Vec<_> = prior
        .files
        .into_iter()
        .filter(|(relative, _)| {
            outside_app(relative) && !setup.inventory.files.contains_key(relative)
        })
        .collect();
    let mut removed = 0;
    for (relative, old) in obsolete {
        let path = program.join(&relative);
        match retire(&root, &path, &relative, &old) {
            Ok(true) => removed += 1,
            Ok(false) => {}
            Err(error) => setup.leave(
                path.display().to_string(),
                format!(
                    "AIRK kept this old file because it could not verify it for removal. {error:#}"
                ),
                false,
            ),
        }
    }
    Ok((removed, 0))
}

fn report_unlisted(
    setup: &mut Setup,
    folder: &Path,
    prefix: &str,
    tracked: &BTreeSet<String>,
    budget: &mut usize,
) {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) => {
            setup.leave(
                folder.display().to_string(),
                format!("AIRK could not inspect this folder. {error}"),
                false,
            );
            return;
        }
    };
    for entry in entries {
        if *budget == 0 {
            setup.leave(
                folder.display().to_string(),
                "AIRK left other unlisted program files in this folder.",
                false,
            );
            return;
        }
        *budget -= 1;
        let Ok(entry) = entry else {
            setup.leave(
                folder.display().to_string(),
                "AIRK could not inspect a directory entry.",
                false,
            );
            continue;
        };
        let name = entry.file_name();
        let relative = format!("{prefix}{}", name.to_string_lossy());
        if tracked.contains(&relative) {
            continue;
        }
        let key = format!("{relative}/");
        let is_directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_directory
            && tracked
                .range(key.clone()..)
                .next()
                .is_some_and(|name| name.starts_with(&key))
        {
            report_unlisted(setup, &entry.path(), &key, tracked, budget);
        } else {
            setup.leave(
                entry.path().display().to_string(),
                "AIRK kept this program entry because neither package lists it.",
                false,
            );
        }
    }
}

#[derive(PartialEq)]
enum Destination {
    Absent,
    Old,
    New,
}

fn recognized(
    program: &Path,
    root: &OpenedDirectory,
    relative: &str,
    old: Option<&InventoryFile>,
    new: &InventoryFile,
) -> Result<Destination> {
    let inspect = || -> Result<Destination> {
        let Some((parent, leaf)) = open_parent(root, relative, false)? else {
            return Ok(Destination::Absent);
        };
        match parent.open_regular_file(leaf) {
            Ok(file) => drop(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Destination::Absent);
            }
            Err(error) => return Err(error.into()),
        }
        let path = program.join(relative);
        in_place::require_replacement_payload(&path)?;
        let bytes = files::digest_file(&path)?;
        if bytes == (new.sha256, new.bytes) {
            return Ok(Destination::New);
        }
        if old.is_some_and(|old| bytes == (old.sha256, old.bytes)) {
            return Ok(Destination::Old);
        }
        bail!("its bytes do not match either package")
    };
    inspect().map_err(|error| {
        let action = if old.is_some() {
            "Restore the file from the installed AIRK package and run the installer again."
        } else {
            "Move the file outside the AIRK program folder and run the installer again."
        };
        anyhow::anyhow!(
            "AIRK will not replace {relative} because it cannot recognize the file. {error:#}. {action}\n\
             in_place_payload_unverified"
        )
    })
}

fn open_parent<'a>(
    root: &OpenedDirectory,
    relative: &'a str,
    create: bool,
) -> Result<Option<(OpenedDirectory, &'a OsStr)>> {
    let mut parts = relative.split('/').peekable();
    let mut parent = root.clone();
    while let Some(part) = parts.next() {
        let part = OsStr::new(part);
        if parts.peek().is_none() {
            return Ok(Some((parent, part)));
        }
        parent = match parent.open_child(part) {
            Ok(child) => {
                require_owned_directory(&child)?;
                child
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && create => {
                let child = private_directory(&parent, part)?;
                parent.sync_all()?;
                child
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
    }
    bail!("file is outside the program folder")
}

#[cfg(unix)]
fn require_owned_directory(directory: &OpenedDirectory) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let metadata = directory.as_file().metadata()?;
    // SAFETY: geteuid has no pointer arguments.
    let owner = unsafe { libc::geteuid() };
    ensure!(
        metadata.uid() == owner && metadata.mode() & 0o022 == 0,
        "a program subfolder is owned by another account or writable by others"
    );
    Ok(())
}

#[cfg(windows)]
fn require_owned_directory(_directory: &OpenedDirectory) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn file_mode_matches(source: &Path, target: &Path) -> Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    let source_mode = fs::metadata(source)?.permissions().mode() & 0o755;
    let target_mode = fs::metadata(target)?.permissions().mode() & 0o7777;
    Ok(source_mode == target_mode)
}

#[cfg(windows)]
fn file_mode_matches(_source: &Path, _target: &Path) -> Result<bool> {
    Ok(true)
}

fn publish(
    parent: &OpenedDirectory,
    leaf: &OsStr,
    temporary: &OsStr,
    source: &Path,
    expected: &InventoryFile,
    replace: bool,
) -> Result<()> {
    let source_dir = OpenedDirectory::open(source.parent().context("source parent missing")?)?;
    let mut candidate =
        source_dir.open_regular_file(source.file_name().context("source file missing")?)?;
    match parent.open_regular_file(temporary) {
        Ok(mut file) => {
            #[cfg(windows)]
            airk_ipc::endpoint::require_private_metadata_handle(&file)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                let meta = file.metadata()?;
                // SAFETY: geteuid has no pointer arguments.
                let uid = unsafe { libc::geteuid() };
                ensure!(
                    in_place::unix_package_metadata_allowed(
                        meta.is_file(),
                        meta.uid(),
                        uid,
                        meta.mode(),
                        meta.nlink()
                    ),
                    "the retained incoming file is not owned by this installer"
                );
            }
            let len = file.metadata()?.len();
            ensure!(len <= expected.bytes, "the retained incoming file changed");
            let mut left = Sha256::new();
            let mut right = Sha256::new();
            io::copy(&mut file, &mut left)?;
            io::copy(&mut (&mut candidate).take(len), &mut right)?;
            ensure!(
                left.finalize() == right.finalize(),
                "the retained incoming file changed"
            );
            candidate.rewind()?;
            drop(file);
            parent.unlink_file(temporary)?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut outgoing = parent.create_file(temporary)?;
    airk_ipc::endpoint::require_private_metadata_handle(&outgoing)?;
    io::copy(&mut candidate, &mut outgoing)?;
    outgoing.rewind()?;
    let mut hash = Sha256::new();
    let bytes = io::copy(&mut outgoing, &mut hash)?;
    ensure!(
        bytes == expected.bytes
            && Sha256Digest::from_bytes(hash.finalize().into()) == expected.sha256,
        "the staged file changed during placement"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = candidate.metadata()?.permissions().mode() & 0o755;
        outgoing.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    outgoing.sync_all()?;
    drop(outgoing);
    parent.publish_file(temporary, leaf, replace)?;
    parent.sync_all()?;
    Ok(())
}

fn retire(
    root: &OpenedDirectory,
    path: &Path,
    relative: &str,
    expected: &InventoryFile,
) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
        Ok(_) => {}
    }
    verify_file(path, expected)?;
    let Some((parent, leaf)) = open_parent(root, relative, false)? else {
        return Ok(false);
    };
    parent.unlink_file(leaf)?;
    Ok(true)
}

fn place_app(
    root: &OpenedDirectory,
    program: &Path,
    stage_root: &Path,
    prior: &PayloadInventory,
    incoming: &PayloadInventory,
) -> Result<()> {
    let live = program.join(APP);
    let incoming_signing = incoming
        .signing
        .as_ref()
        .context("candidate signing identity missing")?;
    if verify_app(&live, incoming, incoming_signing).is_ok() {
        return Ok(());
    }
    let prior_signing = prior
        .signing
        .as_ref()
        .context("installed signing identity missing")?;
    verify_app(&live, prior, prior_signing)
        .context("the installed AIRK.app changed. Restore AIRK.app from its original package, then run the installer again")?;
    let placement = stage_root.join(PLACEMENT);
    let ready_app = || -> Result<OpenedDirectory> {
        if placement
            .symlink_metadata()
            .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
        {
            let stage = OpenedDirectory::open(stage_root)?;
            private_directory(&stage, OsStr::new(PLACEMENT))?;
            copy_app(&stage_root.join(PAYLOAD), &placement, incoming)?;
            sync_payload(&placement)?;
            stage.sync_all()?;
        }
        let stage = OpenedDirectory::open(&placement)?;
        airk_ipc::endpoint::require_private_directory_handle(stage.as_file())?;
        require_stage_volume(root, &stage.open_child(OsStr::new(APP))?)?;
        let mut entries = fs::read_dir(&placement)?;
        ensure!(
            entries
                .next()
                .transpose()?
                .is_some_and(|entry| entry.file_name() == APP)
                && entries.next().is_none(),
            "the placement folder contains unrecognized entries"
        );
        verify_app(&placement.join(APP), incoming, incoming_signing)?;
        Ok(stage)
    };
    let stage = ready_app().with_context(|| format!(
        "AIRK could not prepare the app exchange at {}. Move that folder outside the AIRK program folder and keep it, then run the recovery command again",
        placement.display()
    ))?;
    swap_entries(root, c"AIRK.app", &stage, c"AIRK.app")?;
    root.sync_all()?;
    stage.sync_all()?;
    Ok(())
}

pub(in crate::setup_role) fn preflight_swap(setup: &Setup) -> Result<()> {
    if setup.host != plan::Host::Macos {
        return Ok(());
    }
    let install = setup
        .existing
        .as_ref()
        .context("original installation missing")?;
    let probe = format!(".airk-swap-{}", install.record.install_id);
    check_swap_volume(&setup.program(), &probe)
        .context("AIRK needs a volume that supports swapping the installed app. The service and the installation were left in place")
}

#[cfg(any(target_os = "macos", test))]
fn remove_stale_swap_probes(
    root: &OpenedDirectory,
    program: &Path,
    names: [&str; 2],
) -> Result<()> {
    let mut stale = Vec::new();
    for name in names {
        let probe = match root.open_child(OsStr::new(name)) {
            Ok(probe) => probe,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("cannot open swap probe {name}"));
            }
        };
        let path = program.join(name);
        airk_ipc::endpoint::require_private_directory_handle(probe.as_file())
            .with_context(|| format!("swap probe {name} is not a private folder"))?;
        ensure!(
            fs::read_dir(&path)?.next().transpose()?.is_none(),
            "swap probe {name} is not empty"
        );
        stale.push(path);
    }
    for path in stale {
        fs::remove_dir(path)?;
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn swap_probe_retry_removes_only_empty_private_directories() -> Result<()> {
    let folder = airk_host::test_support::tempdir()?;
    let program = folder.path();
    let root = OpenedDirectory::open(program)?;
    let names = [
        ".airk-replacement-fixture.probe-a",
        ".airk-replacement-fixture.probe-b",
    ];
    for name in names {
        private_directory(&root, OsStr::new(name))?;
    }
    let file = program.join(names[1]).join("foreign.txt");
    fs::write(&file, b"keep this file")?;
    let error = remove_stale_swap_probes(&root, program, names).unwrap_err();
    assert!(error.to_string().contains(".probe-b is not empty"));
    assert!(program.join(names[0]).is_dir());
    assert_eq!(fs::read(&file)?, b"keep this file");

    fs::remove_file(&file)?;
    remove_stale_swap_probes(&root, program, names)?;
    for name in names {
        assert!(!program.join(name).exists());
    }
    remove_stale_swap_probes(&root, program, names)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn check_swap_volume(program: &Path, stage: &str) -> Result<()> {
    use std::{ffi::CString, os::unix::fs::MetadataExt};
    let root = OpenedDirectory::open(program)?;
    let app = root.open_child(OsStr::new(APP))?;
    ensure!(
        root.as_file().metadata()?.dev() == app.as_file().metadata()?.dev(),
        "AIRK.app is on another volume"
    );
    let first = format!("{stage}.probe-a");
    let second = format!("{stage}.probe-b");
    remove_stale_swap_probes(&root, program, [&first, &second])?;
    private_directory(&root, OsStr::new(&first))?;
    let result = (|| -> Result<()> {
        private_directory(&root, OsStr::new(&second))?;
        let exchange = swap_entries(
            &root,
            &CString::new(first.as_str())?,
            &root,
            &CString::new(second.as_str())?,
        );
        fs::remove_dir(program.join(&second))?;
        exchange
    })();
    fs::remove_dir(program.join(&first))?;
    root.sync_all()?;
    result
}

#[cfg(not(target_os = "macos"))]
fn check_swap_volume(_program: &Path, _stage: &str) -> Result<()> {
    bail!("AIRK.app placement requires macOS")
}

#[cfg(target_os = "macos")]
fn swap_entries(
    left: &OpenedDirectory,
    left_name: &std::ffi::CStr,
    right: &OpenedDirectory,
    right_name: &std::ffi::CStr,
) -> Result<()> {
    use std::os::fd::AsRawFd;
    // SAFETY: both directory descriptors and the terminated names are held through rename.
    let result = unsafe {
        libc::renameatx_np(
            left.as_file().as_raw_fd(),
            left_name.as_ptr(),
            right.as_file().as_raw_fd(),
            right_name.as_ptr(),
            libc::RENAME_SWAP,
        )
    };
    if result != 0 {
        return Err(io::Error::last_os_error()).context("could not swap AIRK.app on this volume");
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn swap_entries(
    _left: &OpenedDirectory,
    _left_name: &std::ffi::CStr,
    _right: &OpenedDirectory,
    _right_name: &std::ffi::CStr,
) -> Result<()> {
    bail!("AIRK.app placement requires macOS")
}

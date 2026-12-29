// SPDX-License-Identifier: Apache-2.0
//! Shared bounded I4 filesystem reader. Platform folder discovery and signature
//! policy stay with callers; only `recorded` asks the service, for `Health`.
use airk_core::install_record::{
    Executable, InstallPointer, InstallRecord, Installer, MAX_POINTER_BYTES, MAX_RECORD_BYTES,
    Signing, setup_recovery::active::ActiveSetup,
};
use airk_process::directory::OpenedDirectory;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

mod history;
mod recorded;
pub use history::{
    KeepRecord, active_owner, active_owner_for_setup_review, completed_inventory, keep_locations,
    matching_keep, same_retained_locations, settled_setups, setup_inventory, setup_placement,
    start_refusal,
};

pub use recorded::{BoundService, Recorded, RecordedDiscovery, read_recorded};

/// A verified installation.
#[derive(Debug)]
pub struct Verified {
    pub pointer: InstallPointer,
    pub record: InstallRecord,
    pub airk: PathBuf,
    pub airkctl: PathBuf,
}

/// What discovery found.
#[derive(Debug)]
pub enum Discovery {
    /// No install pointer exists for this user.
    NotFound,
    Verified(Box<Verified>),
    /// A check failed; `code` is the refusal, never a partial result.
    Unverified {
        code: String,
        message: String,
    },
}

fn unverified(code: &str, message: impl Into<String>) -> Discovery {
    Discovery::Unverified {
        code: code.into(),
        message: message.into(),
    }
}

/// Give the owner a reversible way to clear only the retired registration
/// metadata. Callers supply decoded metadata, and this grants no authority.
pub fn retired_portable_refusal(
    pointer: &Path,
    active: Option<&ActiveSetup>,
    record: Option<&InstallRecord>,
) -> Option<String> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if crate::portable_fixture::selected().is_some() {
        return None;
    }

    let path = if active.is_some_and(ActiveSetup::is_portable_registration) {
        pointer.with_file_name("active-setup.json")
    } else if record.is_some_and(|record| record.installed_by.installer == Installer::Portable) {
        pointer.to_owned()
    } else {
        return None;
    };
    Some(format!(
        "portable_registration_retired: Close any old AIRK installer or uninstaller. Move only {} to a private backup outside the AIRK installation metadata directory, then retry. The extracted portable folder and its files can stay where they are.",
        path.display(),
    ))
}

/// Why a file was not accepted.
#[derive(Debug)]
pub struct FileRefusal {
    pub message: String,
    /// The system's own error when the file is there and could not be read. A
    /// missing file and a file that fails a check have none.
    pub unread: Option<std::io::Error>,
}

impl FileRefusal {
    /// The file fails a check, whatever the system says about it.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            unread: None,
        }
    }

    /// The system did not open or read the file.
    pub fn system(message: impl Into<String>, error: std::io::Error) -> Self {
        Self {
            message: message.into(),
            unread: (error.kind() != std::io::ErrorKind::NotFound).then_some(error),
        }
    }

    /// A check that ends with the system's error when it could not look.
    pub fn check(message: impl Into<String>, error: anyhow::Error) -> Self {
        match error.downcast::<std::io::Error>() {
            Ok(error) => Self::system(message, error),
            Err(_) => Self::invalid(message),
        }
    }
}

/// A regular, single-component file that is not a link.
fn regular(path: &Path) -> Result<std::fs::Metadata, FileRefusal> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| FileRefusal::system(error.to_string(), error))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(FileRefusal::invalid(format!(
            "{} is not a regular file",
            path.display()
        )));
    }
    Ok(metadata)
}

/// An owner-private regular file read within `limit` bytes.
pub fn owned_bytes(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    read_owned(path, limit).map_err(|refusal| refusal.message)
}

/// As [`owned_bytes`], with the system's error when the file could not be read.
pub fn read_owned(path: &Path, limit: usize) -> Result<Vec<u8>, FileRefusal> {
    read_owned_with(path, limit, |path| std::fs::File::open(path))
}

/// `open` can run only once, so the refusal carries the error of that attempt.
fn read_owned_with<R: Read>(
    path: &Path,
    limit: usize,
    open: impl FnOnce(&Path) -> std::io::Result<R>,
) -> Result<Vec<u8>, FileRefusal> {
    regular(path)?;
    crate::endpoint::require_owner_private(path)
        .map_err(|error| FileRefusal::invalid(format!("{}: {error:#}", path.display())))?;
    let mut bytes = Vec::new();
    open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut bytes))
        .map_err(|error| FileRefusal::system(error.to_string(), error))?;
    if bytes.len() > limit {
        return Err(FileRefusal::invalid(format!(
            "{} exceeds {limit} bytes",
            path.display()
        )));
    }
    Ok(bytes)
}

/// An executable at its recorded path, opened.
type OpenedImage = (PathBuf, std::fs::File);

/// The recorded `airksvc` and `airk`, opened. The folders above the program
/// folder are the user's own layout and may be links, so its parent is resolved
/// once, here. The program folder itself may not be a link or a Windows reparse
/// point. The paths keep the recorded spelling.
fn sized_pair(program: &Path, record: &InstallRecord) -> Result<[OpenedImage; 2], String> {
    let (Some(parent), Some(name)) = (program.parent(), program.file_name()) else {
        return Err(format!("{} is not a program folder", program.display()));
    };
    let root = parent
        .canonicalize()
        .and_then(|parent| OpenedDirectory::open(&parent)?.open_child(name))
        .map_err(|error| format!("{}: {error}", program.display()))?;
    Ok([
        sized(&root, program, &record.executables.airk)?,
        sized(&root, program, &record.executables.airkctl)?,
    ])
}

/// The opened regular file of the recorded size below `root`, the opened
/// `program`. No folder on the way and not the file itself may be a link or a
/// Windows reparse point, and the file has one name. Its content is not read.
fn sized(
    root: &OpenedDirectory,
    program: &Path,
    listed: &Executable,
) -> Result<OpenedImage, String> {
    let path = program.join(&listed.path);
    let failed = |error: std::io::Error| format!("{}: {error}", path.display());
    let relative = Path::new(&listed.path);
    let name = relative
        .file_name()
        .ok_or_else(|| format!("{} names no file", path.display()))?;
    let mut folder = root.clone();
    for component in relative.parent().into_iter().flat_map(Path::iter) {
        folder = folder.open_child(component).map_err(failed)?;
    }
    let file = folder.open_regular_file(name).map_err(failed)?;
    if file.metadata().map_err(failed)?.len() != listed.bytes {
        return Err(format!("{} changed size", path.display()));
    }
    Ok((path, file))
}

/// Refuse an opened executable whose content has another digest than recorded.
fn unchanged((path, file): &mut OpenedImage, listed: &Executable) -> Result<(), String> {
    let mut hash = Sha256::new();
    std::io::copy(file, &mut hash).map_err(|error| error.to_string())?;
    let digest = airk_core::identity::Sha256Digest::from_bytes(hash.finalize().into());
    if digest != listed.sha256 {
        return Err(format!("{} changed content", path.display()));
    }
    Ok(())
}

/// Read and verify the installation the pointer at `pointer_path` names.
pub fn read(
    pointer_path: &Path,
    signature: impl Fn(&Signing, &[&Path]) -> Result<(), (String, String)>,
) -> Discovery {
    let image = match read_metadata(pointer_path) {
        Ok(Some(image)) => image,
        Ok(None) => return Discovery::NotFound,
        Err((code, message)) => return unverified(&code, message),
    };
    let pointer = image.pointer;
    let record = image.record;
    let listed = &record.executables;
    let pair = sized_pair(Path::new(&pointer.program), &record).and_then(|mut pair| {
        unchanged(&mut pair[0], &listed.airk)?;
        unchanged(&mut pair[1], &listed.airkctl)?;
        Ok(pair)
    });
    // Both files stay open until the signature check, which opens the paths
    // again, has finished. Windows then refuses to write, rename, delete or
    // replace them in between.
    let [(airk, airk_file), (airkctl, airkctl_file)] = match pair {
        Ok(pair) => pair,
        Err(message) => return unverified("installation_unverified", message),
    };
    let signed = signature(&record.signing, &[airkctl.as_path(), airk.as_path()]);
    drop((airk_file, airkctl_file));
    if let Err((code, message)) = signed {
        return unverified(&code, message);
    }
    Discovery::Verified(Box::new(Verified {
        pointer,
        record,
        airk,
        airkctl,
    }))
}

/// Canonical owner-private I4 metadata only. This deliberately returns no
/// Verified value and grants no executable, start, adoption or write authority.
/// Explicit signed repair can inspect an otherwise damaged installation;
/// ordinary discovery still verifies both actual images and C10 afterwards.
pub fn read_metadata(
    pointer_path: &Path,
) -> Result<Option<airk_core::install_record::setup_recovery::InstallationImage>, (String, String)>
{
    let error = |code: &str, message: String| (code.to_owned(), message);
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let fixture = crate::portable_fixture::selected();
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if fixture.is_some_and(|fixture| pointer_path != fixture.pointer()) {
        return Err(error(
            "installation_unverified",
            "portable I4 fixture refuses a different pointer".into(),
        ));
    }
    match std::fs::symlink_metadata(pointer_path) {
        Err(failure) if failure.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(failure) => return Err(error("installation_unverified", failure.to_string())),
        Ok(_) => {}
    }
    for folder in pointer_path.ancestors().skip(1).take(2) {
        match std::fs::symlink_metadata(folder) {
            Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
            _ => {
                return Err(error(
                    "installation_unverified",
                    format!("{} is not a plain folder", folder.display()),
                ));
            }
        }
    }
    let pointer_bytes = owned_bytes(pointer_path, MAX_POINTER_BYTES)
        .map_err(|message| error("installation_unverified", message))?;
    let pointer = InstallPointer::decode(&pointer_bytes)
        .map_err(|refusal| error(refusal.code(), "the install pointer is invalid".into()))?;
    let program = PathBuf::from(&pointer.program);
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    let _fixture_program = if let Some(fixture) = fixture {
        if program != fixture.program() {
            return Err(error(
                "installation_unverified",
                "portable I4 fixture refuses a different program".into(),
            ));
        }
        let pin = airk_process::directory::OpenedDirectory::open(&program)
            .map_err(|cause| error("installation_unverified", cause.to_string()))?;
        crate::endpoint::require_private_directory_handle(pin.as_file())
            .map_err(|cause| error("installation_unverified", cause.to_string()))?;
        Some(pin)
    } else {
        None
    };
    let record_bytes = owned_bytes(&program.join(&pointer.record), MAX_RECORD_BYTES)
        .map_err(|message| error("installation_unverified", message))?;
    let record = InstallRecord::decode(&record_bytes, &pointer)
        .map_err(|refusal| error(refusal.code(), "the install record is invalid".into()))?;
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(fixture) = fixture {
        fixture
            .require_record(&record)
            .map_err(|cause| error("installation_unverified", cause.to_string()))?;
    }
    Ok(Some(
        airk_core::install_record::setup_recovery::InstallationImage { pointer, record },
    ))
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub const I4_FIXTURE_SERVICE_IMAGE: &str = "service/airksvc.exe";
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub const I4_FIXTURE_CLIENT_IMAGE: &str = "bin/airk.exe";

/// Admit the pinned image pair only in a Windows debug I4 fixture process.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn verify_i4_fixture_images(
    root: &Path,
    signing: &Signing,
    images: &[&Path],
) -> anyhow::Result<()> {
    use crate::endpoint::require_owner_private;
    use anyhow::{Context, ensure};
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let program: PathBuf = root.join("program");
    let (service, client) = airk_core::install_record::WINDOWS_PORTABLE_EXECUTABLES;
    ensure!(
        images
            == [
                program.join(client).as_path(),
                program.join(service).as_path()
            ]
            && matches!(signing, Signing::Windows { publisher, identity_eku }
                if publisher == "AIRK disposable I4 fixture" && identity_eku == "0.0"),
        "I4 fixture recording refuses images outside the admitted test layout"
    );
    for image in images {
        let metadata = std::fs::symlink_metadata(image)?;
        ensure!(
            metadata.is_file() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
            "I4 fixture image is redirected"
        );
        require_owner_private(image).context("I4 fixture image owner differs")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Error, ErrorKind};

    /// Some bytes, and then the system's error.
    struct Broken(Cursor<&'static [u8]>);

    impl Read for Broken {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            match self.0.read(buffer)? {
                0 => Err(Error::from_raw_os_error(5)),
                read => Ok(read),
            }
        }
    }

    /// The file on disk is intact, so another look at it would find no error.
    #[test]
    fn a_failed_read_keeps_its_own_error_and_no_other_refusal_has_one() {
        let owner = tempfile::tempdir().unwrap();
        let root = owner.path().canonicalize().unwrap().join("private");
        crate::endpoint::prepare_root(&root).unwrap();
        crate::private_record::write_private(&root, "file", b"intact", 64, true).unwrap();
        let file = root.join("file");
        let broken = |_: &Path| Ok(Broken(Cursor::new(b"int")));
        let transient = |_: &Path| -> std::io::Result<Broken> { Err(Error::from_raw_os_error(5)) };
        for refusal in [
            read_owned_with(&file, 64, broken).unwrap_err(),
            read_owned_with(&file, 64, transient).unwrap_err(),
        ] {
            let error = refusal.unread.expect("the system's error stays");
            assert_eq!(error.raw_os_error(), Some(5));
            assert_eq!(refusal.message, error.to_string());
        }
        assert_eq!(owned_bytes(&file, 64).unwrap(), b"intact");

        let gone = |_: &Path| -> std::io::Result<Broken> { Err(ErrorKind::NotFound.into()) };
        for refusal in [
            read_owned_with(&file, 64, gone).unwrap_err(),
            read_owned(&root.join("absent"), 64).unwrap_err(),
            read_owned(&root, 64).unwrap_err(),
            read_owned(&file, 3).unwrap_err(),
        ] {
            assert!(refusal.unread.is_none(), "{refusal:?}");
        }
        assert_eq!(
            owned_bytes(&file, 3).unwrap_err(),
            format!("{} exceeds 3 bytes", file.display())
        );
    }
}

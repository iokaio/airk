// SPDX-License-Identifier: Apache-2.0
//! Existing managed shortcut ownership formats shared by setup and doctor.
use crate::{endpoint, install_reader::Verified};
use airk_core::identity::{Incarnation, Sha256Digest};
use airk_process::directory::OpenedDirectory;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    io::Read,
    path::{Path, PathBuf},
};

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

pub const RECEIPT: &str = "cli-alias-owner.json";
pub const LIMIT: usize = 32768;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub schema: String,
    pub install_id: Incarnation,
    pub alias: String,
    pub launcher_path: PathBuf,
    pub target: PathBuf,
    launcher_sha256: Sha256Digest,
}

pub fn validate_alias(alias: &str) -> Result<()> {
    let bytes = alias.as_bytes();
    ensure!(
        !bytes.is_empty()
            && bytes.len() <= 32
            && bytes[0].is_ascii_alphabetic()
            && bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')),
        "CLI alias must be 1..32 ASCII letters/digits/_/-, starting with a letter"
    );
    let lower = alias.to_ascii_lowercase();
    ensure!(
        !matches!(
            lower.as_str(),
            "airk" | "airkctl" | "airksvc" | "con" | "prn" | "aux" | "nul"
        ) && !(lower.len() == 4
            && (lower.starts_with("com") || lower.starts_with("lpt"))
            && lower.as_bytes()[3].is_ascii_digit()),
        "CLI alias is reserved"
    );
    Ok(())
}

#[cfg(any(unix, test, feature = "test-support"))]
pub fn posix_launcher(target: &Path) -> Result<Vec<u8>> {
    ensure!(target.is_absolute(), "CLI target must be absolute");
    let target = target.to_str().context("CLI target must be UTF-8")?;
    ensure!(!target.contains('\0'), "CLI target contains NUL");
    let quoted = target.replace('\'', "'\\''");
    let bytes =
        format!("#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\nexec '{quoted}' \"$@\"\n")
            .into_bytes();
    ensure!(bytes.len() <= LIMIT, "CLI launcher exceeds bound");
    Ok(bytes)
}

pub fn launcher(target: &Path) -> Result<Vec<u8>> {
    #[cfg(windows)]
    {
        ensure!(
            target.is_absolute() && target.file_name() == Some(std::ffi::OsStr::new("airk.exe")),
            "CLI target must be canonical airk.exe"
        );
        Ok(b"@echo off\r\nsetlocal EnableExtensions DisableDelayedExpansion\r\nset \"ERRORLEVEL=\"\r\n\"%~dp0airk.exe\" %*\r\nexit /b %errorlevel%\r\n".to_vec())
    }
    #[cfg(not(windows))]
    {
        posix_launcher(target)
    }
}

pub fn expected(
    home: &Path,
    target: &Path,
    install_id: Incarnation,
    alias: &str,
) -> Result<Receipt> {
    validate_alias(alias)?;
    ensure!(home.is_absolute(), "CLI home must be absolute");
    #[cfg(windows)]
    let launcher_path = target
        .parent()
        .context("CLI target parent missing")?
        .join(format!("{alias}.cmd"));
    #[cfg(not(windows))]
    let launcher_path = home.join(".local/bin").join(alias);
    Ok(Receipt {
        schema: "airk-cli-alias-owner/1".into(),
        install_id,
        alias: alias.into(),
        launcher_path,
        target: target.to_owned(),
        launcher_sha256: digest(&launcher(target)?),
    })
}

pub fn validate(bytes: &[u8], expected: &Receipt) -> Result<()> {
    ensure!(bytes.len() <= LIMIT, "CLI receipt exceeds bound");
    let actual: Receipt = serde_json::from_slice(bytes)?;
    ensure!(&actual == expected, "CLI ownership receipt changed");
    Ok(())
}

pub const NOTE: &str = "airkctl-aliases.txt";
pub const NOTE_OWNER: &str = "cli-alias-note-owner.json";

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub schema: String,
    pub install_id: Incarnation,
    pub target: PathBuf,
    pub alias: Option<String>,
    pub note_sha256: Sha256Digest,
}

/// The target as the note spells it. The install record names its executables
/// with `/`, so a Windows reader can hold `program\bin/airk.exe` where setup
/// held `program\bin\airk.exe`. The note's hash covers this text, so both
/// callers must produce the same bytes for the same path.
fn note_path(target: &Path) -> PathBuf {
    target.components().collect()
}

pub fn note_body(
    home: &Path,
    target: &Path,
    id: Incarnation,
    alias: Option<&str>,
) -> Result<Vec<u8>> {
    let target = note_path(target);
    let shortcut = match alias {
        Some(alias) => expected(home, &target, id, alias)?
            .launcher_path
            .display()
            .to_string(),
        None => "none".into(),
    };
    let text = format!(
        "AIRK command-line client\nCanonical executable: {}\nSelected alias: {}\nShortcut: {}\nThe running native client remains airk.\nFor bare commands, add the executable/shortcut directory to your PATH if needed.\nNo shell profile was edited. Existing shell aliases/functions can shadow executable lookup.\n",
        target.display(),
        alias.unwrap_or("none"),
        shortcut
    );
    ensure!(text.len() <= LIMIT, "alias note exceeds bound");
    Ok(text.into_bytes())
}

/// The selection proved by the existing private setup receipts.
pub enum Observation {
    NoReceipt,
    None,
    Selected(Receipt),
}

pub fn observe(installation: &Verified) -> Result<Observation> {
    let root = OpenedDirectory::open(Path::new(&installation.record.locations.program))?;
    observe_at(
        &root,
        &airk_process::user_folders::home()?,
        &installation.airkctl,
        installation.record.install_id,
    )
}

fn observe_at(
    root: &OpenedDirectory,
    home: &Path,
    target: &Path,
    id: Incarnation,
) -> Result<Observation> {
    let receipt = read_owner(root, RECEIPT)?;
    let note = read_owner(root, NOTE_OWNER)?
        .map(|bytes| decode_note(&bytes, home, target, id))
        .transpose()?;
    if let Some((_, expected)) = &note
        && let Some(actual) = read_owner(root, NOTE)?
    {
        ensure!(&actual == expected, "the alias note changed");
    }
    let Some(bytes) = receipt else {
        return match note {
            None => Ok(Observation::NoReceipt),
            Some((Note { alias: None, .. }, _)) => Ok(Observation::None),
            Some((
                Note {
                    alias: Some(alias), ..
                },
                _,
            )) => {
                anyhow::bail!(
                    "the shortcut {alias} has a setup note but no launcher ownership receipt"
                )
            }
        };
    };

    let selected: Receipt = serde_json::from_slice(&bytes)?;
    validate(&bytes, &expected(home, target, id, &selected.alias)?)?;
    if let Some((note, _)) = note {
        ensure!(
            note.alias.as_deref() == Some(selected.alias.as_str()),
            "shortcut ownership receipts disagree"
        );
    }
    let parent = OpenedDirectory::open(
        selected
            .launcher_path
            .parent()
            .context("shortcut launcher parent missing")?,
    )?;
    let name = selected
        .launcher_path
        .file_name()
        .context("shortcut launcher name missing")?;
    #[cfg(unix)]
    let check_launcher = require_private_launcher_handle;
    #[cfg(not(unix))]
    let check_launcher = endpoint::require_private_metadata_handle;
    let actual = read_checked(
        &parent,
        name.to_str()
            .context("shortcut launcher name is not UTF-8")?,
        check_launcher,
    )?
    .context("the selected shortcut launcher is missing")?;
    ensure!(
        digest(&actual) == selected.launcher_sha256,
        "the selected shortcut launcher changed"
    );
    Ok(Observation::Selected(selected))
}

pub fn decode_note(
    bytes: &[u8],
    home: &Path,
    target: &Path,
    id: Incarnation,
) -> Result<(Note, Vec<u8>)> {
    ensure!(bytes.len() <= LIMIT, "alias note exceeds bound");
    let note: Note = serde_json::from_slice(bytes)?;
    ensure!(
        note.schema == "airk-cli-alias-note/1" && note.install_id == id && note.target == target,
        "alias note ownership changed"
    );
    let expected = note_body(home, target, id, note.alias.as_deref())?;
    ensure!(
        digest(&expected) == note.note_sha256,
        "alias note hash changed"
    );
    Ok((note, expected))
}

/// Require the original owner-executable mode of a Unix shortcut on its open handle.
#[cfg(unix)]
pub fn require_private_launcher_handle(file: &std::fs::File) -> Result<()> {
    use std::os::unix::fs::MetadataExt;

    let metadata = file.metadata()?;
    // SAFETY: scalar effective identity query.
    let uid = unsafe { libc::geteuid() };
    ensure!(
        metadata.is_file()
            && metadata.uid() == uid
            && metadata.nlink() == 1
            && metadata.mode() & 0o7777 == 0o700,
        "rk is not the original owner-executable regular file"
    );
    Ok(())
}

/// Reopen a receipt through its held protected installation parent.
pub fn read_owner(root: &OpenedDirectory, name: &str) -> Result<Option<Vec<u8>>> {
    read_checked(root, name, endpoint::require_private_metadata_handle)
}

fn read_checked(
    root: &OpenedDirectory,
    name: &str,
    check: impl FnOnce(&std::fs::File) -> Result<()>,
) -> Result<Option<Vec<u8>>> {
    endpoint::require_protected_parent_handle(root.as_file())?;
    let file = match root.open_file(OsStr::new(name)) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    check(&file)?;
    #[cfg(windows)]
    root.require_default_stream(OsStr::new(name), &file)?;
    let mut bytes = Vec::new();
    file.take(LIMIT as u64 + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= LIMIT,
        "alias ownership metadata exceeds bound"
    );
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_checks_none_owned_and_modified_without_repairing() -> Result<()> {
        let temporary = crate::test_support::PrivateTempDir::new()?;
        let home = temporary.path();
        let program = home.join("program");
        endpoint::prepare_root(&program)?;
        let root = OpenedDirectory::open(&program)?;
        let target_dir = program.join("bin");
        endpoint::prepare_root(&target_dir)?;
        let target = target_dir.join(if cfg!(windows) { "airk.exe" } else { "airk" });
        let id = Incarnation::from_bytes([41; 16]);
        assert!(matches!(
            observe_at(&root, home, &target, id)?,
            Observation::NoReceipt
        ));
        let text = format!(
            "AIRK command-line client\nCanonical executable: {}\nSelected alias: none\nShortcut: none\nThe running native client remains airk.\nFor bare commands, add the executable/shortcut directory to your PATH if needed.\nNo shell profile was edited. Existing shell aliases/functions can shadow executable lookup.\n",
            target.display()
        );
        let note = serde_json::json!({
            "schema": "airk-cli-alias-note/1", "install_id": id, "target": target,
            "alias": null, "note_sha256": digest(text.as_bytes()),
        });
        crate::private_record::write_owner_at(
            &root,
            NOTE_OWNER,
            &serde_json::to_vec(&note)?,
            LIMIT,
            false,
        )?;
        assert!(matches!(
            observe_at(&root, home, &target, id)?,
            Observation::None
        ));
        root.unlink_file(OsStr::new(NOTE_OWNER))?;

        let path = if cfg!(windows) {
            target_dir.join("rk7.cmd")
        } else {
            home.join(".local/bin/rk7")
        };
        let expected_body = if cfg!(windows) {
            b"@echo off\r\nsetlocal EnableExtensions DisableDelayedExpansion\r\nset \"ERRORLEVEL=\"\r\n\"%~dp0airk.exe\" %*\r\nexit /b %errorlevel%\r\n".to_vec()
        } else {
            format!(
                "#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\nexec '{}' \"$@\"\n",
                target.display()
            )
            .into_bytes()
        };
        let receipt = serde_json::json!({
            "schema": "airk-cli-alias-owner/1", "install_id": id, "alias": "rk7",
            "launcher_path": path, "target": target, "launcher_sha256": digest(&expected_body),
        });
        crate::private_record::write_owner_at(
            &root,
            RECEIPT,
            &serde_json::to_vec(&receipt)?,
            LIMIT,
            false,
        )?;
        assert!(observe_at(&root, home, &target, id).is_err());
        let parent = path.parent().unwrap();
        endpoint::prepare_root(parent)?;
        let pinned = OpenedDirectory::open(parent)?;
        let name = path.file_name().unwrap();
        let mut launcher = endpoint::create_private_file_at(&pinned, name)?;
        use std::io::Write;
        launcher.write_all(&expected_body)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            launcher.set_permissions(std::fs::Permissions::from_mode(0o700))?;
        }
        drop(launcher);
        assert!(matches!(
            observe_at(&root, home, &target, id)?,
            Observation::Selected(selected) if selected.alias == "rk7" && selected.launcher_path == path
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let launcher = pinned.open_file(name)?;
            launcher.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            assert!(observe_at(&root, home, &target, id).is_err());
            launcher.set_permissions(std::fs::Permissions::from_mode(0o700))?;
        }
        std::fs::write(&path, b"foreign bytes")?;
        assert!(observe_at(&root, home, &target, id).is_err());
        assert_eq!(std::fs::read(&path)?, b"foreign bytes");
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn note_text_is_the_same_for_either_separator() -> Result<()> {
        let id = Incarnation::from_bytes([42; 16]);
        let home = Path::new(r"C:\Users\owner");
        let expected = concat!(
            "AIRK command-line client\n",
            "Canonical executable: C:\\AIRK\\program\\bin\\airk.exe\n",
            "Selected alias: rk\n",
            "Shortcut: C:\\AIRK\\program\\bin\\rk.cmd\n",
            "The running native client remains airk.\n",
            "For bare commands, add the executable/shortcut directory to your PATH if needed.\n",
            "No shell profile was edited. Existing shell aliases/functions can shadow executable lookup.\n",
        );
        for target in [
            r"C:\AIRK\program\bin\airk.exe",
            r"C:\AIRK\program\bin/airk.exe",
            "C:/AIRK/program/bin/airk.exe",
        ] {
            let body = note_body(home, Path::new(target), id, Some("rk"))?;
            assert_eq!(String::from_utf8(body)?, expected, "{target}");
        }
        Ok(())
    }

    /// Setup writes the note through `Path::join`; doctor reads the target from
    /// the install record, whose executable paths use `/`.
    #[test]
    fn doctor_accepts_the_setup_note_and_refuses_a_changed_one() -> Result<()> {
        let temporary = crate::test_support::PrivateTempDir::new()?;
        let home = temporary.path();
        let program = home.join("program");
        endpoint::prepare_root(&program)?;
        endpoint::prepare_root(&program.join("bin"))?;
        let root = OpenedDirectory::open(&program)?;
        let id = Incarnation::from_bytes([43; 16]);
        let (name, recorded) = if cfg!(windows) {
            ("airk.exe", "bin/airk.exe")
        } else {
            ("airk", "bin/airk")
        };
        let written = program.join("bin").join(name);
        let read = program.join(recorded);
        let text = format!(
            "AIRK command-line client\nCanonical executable: {}\nSelected alias: none\nShortcut: none\nThe running native client remains airk.\nFor bare commands, add the executable/shortcut directory to your PATH if needed.\nNo shell profile was edited. Existing shell aliases/functions can shadow executable lookup.\n",
            written.display()
        );
        let owner = |hash: Sha256Digest| {
            serde_json::to_vec(&serde_json::json!({
                "schema": "airk-cli-alias-note/1", "install_id": id, "target": written,
                "alias": null, "note_sha256": hash,
            }))
        };
        let write = |name: &str, bytes: &[u8]| {
            crate::private_record::write_owner_at(&root, name, bytes, LIMIT, false)
        };
        write(NOTE_OWNER, &owner(digest(text.as_bytes()))?)?;
        write(NOTE, text.as_bytes())?;
        assert!(matches!(
            observe_at(&root, home, &read, id)?,
            Observation::None
        ));

        let refusal = || match observe_at(&root, home, &read, id) {
            Ok(_) => panic!("a changed note was accepted"),
            Err(error) => error.to_string(),
        };
        root.unlink_file(OsStr::new(NOTE))?;
        write(NOTE, text.replace("none", "other").as_bytes())?;
        assert_eq!(refusal(), "the alias note changed");

        root.unlink_file(OsStr::new(NOTE))?;
        root.unlink_file(OsStr::new(NOTE_OWNER))?;
        write(NOTE_OWNER, &owner(digest(b"another note"))?)?;
        assert_eq!(refusal(), "alias note hash changed");
        Ok(())
    }
}

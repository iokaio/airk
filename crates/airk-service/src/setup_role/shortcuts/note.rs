// SPDX-License-Identifier: Apache-2.0
//! Exact-byte ownership for the human-readable alias installation note.
use super::*;
use airk_ipc::private_record;
use airk_process::directory::OpenedDirectory;

use airk_ipc::install_shortcut::{NOTE, NOTE_OWNER as OWNER, Note, decode_note, note_body as body};

fn saved(
    root: &OpenedDirectory,
    home: &Path,
    target: &Path,
    id: Incarnation,
) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
    let Some(raw) = intent::read_owner(root, OWNER)? else {
        return Ok(None);
    };
    let (_, expected) = decode_note(&raw, home, target, id)?;
    Ok(Some((raw, expected)))
}

// All note/owner retirement paths use the platform's exact final-handle policy.
fn remove_exact(root: &OpenedDirectory, name: &str, expected: &[u8]) -> Result<()> {
    #[cfg(windows)]
    {
        super::windows::remove_exact(root, name, expected)
    }
    #[cfg(not(windows))]
    {
        private_record::remove_private_at(root, name, expected).map(|_| ())
    }
}

pub(in crate::setup_role) fn write_note(
    root: &OpenedDirectory,
    home: &Path,
    target: &Path,
    id: Incarnation,
    alias: Option<&str>,
) -> Result<()> {
    let text = body(home, target, id, alias)?;
    let old = saved(root, home, target, id)?;
    let actual = intent::read_owner(root, NOTE)?;
    if let Some((raw, old_body)) = old {
        if let Some(actual) = actual {
            ensure!(actual == old_body, "modified alias note preserved");
            if actual == text {
                return Ok(());
            }
            remove_exact(root, NOTE, &old_body)?;
        }
        remove_exact(root, OWNER, &raw)?;
    } else {
        ensure!(actual.is_none(), "unowned alias note preserved");
    }
    let note = Note {
        schema: "airk-cli-alias-note/1".into(),
        install_id: id,
        target: target.to_owned(),
        alias: alias.map(str::to_owned),
        note_sha256: files::digest_bytes(&text),
    };
    private_record::write_owner_at(root, OWNER, &serde_json::to_vec(&note)?, LIMIT, false)?;
    private_record::write_owner_at(root, NOTE, &text, LIMIT, false)
}

#[cfg(windows)]
pub(in crate::setup_role) fn removal_files(
    root: &OpenedDirectory,
    home: &Path,
    target: &Path,
    id: Incarnation,
) -> Result<Vec<String>> {
    let Some((_, expected)) = saved(root, home, target, id)? else {
        return Ok(Vec::new());
    };
    let mut files = vec![OWNER.into()];
    if intent::read_owner(root, NOTE)
        .is_ok_and(|actual| actual.as_deref() == Some(expected.as_slice()))
    {
        files.push(NOTE.into());
    }
    Ok(files)
}

pub(in crate::setup_role) fn remove_note(
    root: &OpenedDirectory,
    home: &Path,
    target: &Path,
    id: Incarnation,
) -> Result<()> {
    if let Some((raw, text)) = saved(root, home, target, id)? {
        remove_exact(root, NOTE, &text)?;
        remove_exact(root, OWNER, &raw)?;
    }
    Ok(())
}

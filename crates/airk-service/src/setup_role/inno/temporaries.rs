// SPDX-License-Identifier: Apache-2.0
//! Temporary files of a killed Setup. Inno 6.7.1 writes each program file as
//! `is-XXXXXXXXXX.tmp` in the folder of its destination, gives it its full
//! length first, writes it from the start and then renames it. So a killed
//! Setup leaves the first bytes of one program file, and zeros after them.
use super::*;
use effects::program_files;
use std::io::{Read, Seek};

fn setup_gives_this_name(name: &str) -> bool {
    name.strip_prefix("is-")
        .and_then(|rest| rest.strip_suffix(".tmp"))
        .is_some_and(|id| {
            id.len() == 10
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase())
        })
}

fn split(relative: &str) -> (&str, &str) {
    relative.rsplit_once('/').unwrap_or(("", relative))
}

/// Whether `temporary` is `installed` up to some byte and zero from there on.
/// `installed` must be the verified file: its digest is taken from the same
/// bytes that are compared.
fn begins(
    temporary: &mut impl Read,
    installed: &mut impl Read,
    expected: &Executable,
) -> io::Result<bool> {
    use sha2::{Digest, Sha256};
    const PART: usize = 1 << 20;
    let mut hash = Sha256::new();
    let (mut left, mut right) = (Vec::with_capacity(PART), Vec::with_capacity(PART));
    let (mut total, mut only_zeros) = (0, false);
    loop {
        left.clear();
        right.clear();
        temporary
            .by_ref()
            .take(PART as u64)
            .read_to_end(&mut left)?;
        installed
            .by_ref()
            .take(PART as u64)
            .read_to_end(&mut right)?;
        if left.len() != right.len() {
            return Ok(false);
        }
        if left.is_empty() {
            break;
        }
        total += left.len() as u64;
        hash.update(&right);
        let same = if only_zeros {
            0
        } else {
            left.iter().zip(&right).take_while(|(a, b)| a == b).count()
        };
        only_zeros |= same < left.len();
        if left[same..].iter().any(|byte| *byte != 0) {
            return Ok(false);
        }
    }
    Ok(total == expected.bytes
        && Sha256Digest::from_bytes(hash.finalize().into()) == expected.sha256)
}

/// Remove each temporary file that Setup can prove to be its own. Everything
/// else stays, also a file that cannot be read now, and an uninstall names it.
pub(super) fn retire(
    root: &OpenedDirectory,
    program: &Path,
    inventory: &PayloadInventory,
    inventory_sha256: Sha256Digest,
    uninstaller: &Executable,
) -> Result<()> {
    let roster = files::digest_file(&program.join(INVENTORY_FILE))
        .ok()
        .filter(|(sha256, _)| *sha256 == inventory_sha256)
        .map(|(sha256, bytes)| Executable {
            path: INVENTORY_FILE.into(),
            sha256,
            bytes,
        });
    let written = inventory
        .files
        .iter()
        .map(|(path, file)| Executable {
            path: path.clone(),
            sha256: file.sha256,
            bytes: file.bytes,
        })
        .chain(roster)
        .chain([uninstaller.clone()])
        .filter(|file| file.bytes > 0)
        .collect::<Vec<_>>();
    for relative in files::program_entries(program, true)?.0 {
        let (folder, name) = split(&relative);
        if !setup_gives_this_name(name) {
            continue;
        }
        let ours = |temporary: &mut std::fs::File| -> io::Result<bool> {
            let bytes = temporary.metadata()?.len();
            for file in &written {
                if split(&file.path).0 != folder || file.bytes != bytes {
                    continue;
                }
                let path = plan::program_file(program, &file.path);
                let Ok(mut installed) = std::fs::File::open(path) else {
                    continue;
                };
                temporary.rewind()?;
                if begins(temporary, &mut installed, file)? {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        // Removal marks a file before it looks at it. Look first, so that a
        // file of someone else is never marked.
        let proven = std::fs::File::open(plan::program_file(program, &relative))
            .and_then(|mut file| ours(&mut file))
            .unwrap_or(false);
        if proven {
            // A file that is in use stays and is named like the others.
            let _ = program_files::remove_where(root, &relative, ours);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_start_of_the_verified_file_and_zeros_is_proof() {
        // Longer than two read parts, and never zero.
        let whole = (0..2_500_000_u32)
            .map(|at| (at % 251) as u8 + 1)
            .collect::<Vec<_>>();
        let expected = Executable {
            path: "service/airksvc.exe".into(),
            sha256: files::digest_bytes(&whole),
            bytes: whole.len() as u64,
        };
        let proven = |temporary: &[u8], installed: &[u8]| {
            begins(&mut &*temporary, &mut &*installed, &expected).unwrap()
        };
        // 917504 is where the kill of the 1.9.203 repair stopped the service.
        for written in [0, 1, 917_504, 1 << 20, 1_500_000, whole.len()] {
            let mut temporary = whole.clone();
            temporary[written..].fill(0);
            assert!(proven(&temporary, &whole), "{written}");
            if written < whole.len() {
                *temporary.last_mut().unwrap() = 1;
                assert!(!proven(&temporary, &whole), "{written}, then other bytes");
            }
            assert!(!proven(&whole[..written], &whole) || written == whole.len());
        }
        let mut damaged = whole.clone();
        damaged[2_000_000] ^= 1;
        assert!(!proven(&damaged, &damaged), "a damaged installed file");
        assert!(!proven(&whole, &damaged));
    }

    #[test]
    fn the_name_is_the_one_that_inno_gives() {
        assert!(setup_gives_this_name("is-Z3PLFFVY5I.tmp"));
        for other in [
            "is-Z3PLFFVY5.tmp",
            "is-Z3PLFFVY5IA.tmp",
            "is-z3plffvy5i.tmp",
            "is-Z3PLFFVY5I.exe",
            "Z3PLFFVY5I.tmp",
        ] {
            assert!(!setup_gives_this_name(other), "{other}");
        }
    }
}

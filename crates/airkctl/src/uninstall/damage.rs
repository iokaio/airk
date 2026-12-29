// SPDX-License-Identifier: Apache-2.0
//! Program files that stop a removal before it starts. A removal keeps a
//! complete copy of the program to finish an interrupted run, so every listed
//! file must be as installed. Setup can place missing files again. It refuses
//! to replace a changed file, and it replaces `AIRK.app` only as a whole.
use airk_core::{
    identity::Sha256Digest,
    install_record::{
        payload_inventory::{INVENTORY_FILE, MAX_INVENTORY_BYTES, PayloadInventory},
        setup_recovery::InstallationImage,
    },
};
use std::path::{Path, PathBuf};

/// Named in full. The rest is counted, and `airk service repair` lists it.
const SHOWN: usize = 3;
const APP: &str = "AIRK.app";

#[derive(Debug, PartialEq, Eq)]
enum Fault {
    Missing,
    Changed,
    /// The system did not let AIRK read the file. It may be intact.
    Unreadable(String),
    /// A link, a file with a second name or no file at all stands there.
    Unusable(String),
}

/// The files of one installation that are not as installed.
#[derive(Debug, Default)]
pub(crate) struct Damage {
    program: PathBuf,
    version: String,
    target: String,
    files: Vec<(String, Fault)>,
}

/// Inventory names are relative and use `/` on every platform.
fn placed(program: &Path, relative: &str) -> PathBuf {
    program.join(relative.split('/').collect::<PathBuf>())
}

fn fault(path: &Path, digest: Sha256Digest, bytes: Option<u64>) -> Option<Fault> {
    match crate::repair::digest(path) {
        Ok((observed, size))
            if observed == digest && bytes.is_none_or(|expected| expected == size) =>
        {
            None
        }
        Ok(_) => Some(Fault::Changed),
        Err(error)
            if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
        {
            Some(Fault::Missing)
        }
        Err(error) if error.is::<std::io::Error>() => Some(Fault::Unreadable(format!("{error:#}"))),
        Err(error) => Some(Fault::Unusable(format!("{error:#}"))),
    }
}

/// Read every listed file against the inventory that the finished setup
/// approved. Nothing is written.
pub(super) fn find(image: &InstallationImage, approved: Sha256Digest) -> anyhow::Result<Damage> {
    let record = &image.record;
    let program = Path::new(&record.locations.program);
    let mut damage = Damage {
        program: program.to_owned(),
        version: record.version.clone(),
        target: record.target.clone(),
        files: Vec::new(),
    };
    let inventory = program.join(INVENTORY_FILE);
    if let Some(found) = fault(&inventory, approved, None) {
        damage.files.push((INVENTORY_FILE.into(), found));
        return Ok(damage);
    }
    let bytes = crate::install::owned_bytes(&inventory, MAX_INVENTORY_BYTES)
        .map_err(|message| anyhow::anyhow!(message))?;
    for (relative, listed) in &PayloadInventory::decode(&bytes, approved)?.files {
        if let Some(found) = fault(
            &placed(program, relative),
            listed.sha256,
            Some(listed.bytes),
        ) {
            damage.files.push((relative.clone(), found));
        }
    }
    Ok(damage)
}

/// Why the installation at `pointer` could not be verified, when its records
/// are intact and a program file is the reason.
pub(crate) fn of_unverified(pointer: &Path) -> Option<Damage> {
    // An unfinished setup must be finished first. Its own message says how.
    if airk_ipc::install_reader::start_refusal(pointer, None).is_some() {
        return None;
    }
    let image = airk_ipc::install_reader::read_metadata(pointer).ok()??;
    let approved = airk_ipc::install_reader::setup_inventory(pointer, &image).ok()??;
    find(&image, approved)
        .ok()
        .filter(|damage| !damage.is_empty())
}

impl Damage {
    pub(super) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    fn paths(&self, wanted: impl Fn(&Fault) -> bool) -> Vec<String> {
        self.files
            .iter()
            .filter(|(_, fault)| wanted(fault))
            .map(|(relative, _)| placed(&self.program, relative).display().to_string())
            .collect()
    }

    /// The refusal for a person: the files, and what to do about them.
    pub(crate) fn message(&self) -> String {
        let mut text = String::from(super::NOTHING_REMOVED);
        let unreadable = self.files.iter().find_map(|(relative, fault)| match fault {
            Fault::Unreadable(error) => Some(unread(&placed(&self.program, relative), error)),
            _ => None,
        });
        let repair = unreadable.is_none();
        let missing = self.paths(|fault| *fault == Fault::Missing);
        push_files(&mut text, &missing, ["is", "are"], "missing", repair);
        let changed = self.paths(|fault| *fault == Fault::Changed);
        push_files(&mut text, &changed, ["was", "were"], "changed", repair);
        for (relative, fault) in &self.files {
            if let Fault::Unusable(error) = fault {
                text.push(' ');
                text.push_str(&unread(&placed(&self.program, relative), error));
                break;
            }
        }
        // The next try names every damaged file again, with its repair.
        if let Some(unreadable) = unreadable {
            text.push_str(&format!(" {unreadable} {TRY_AGAIN}"));
            return text;
        }
        let app = self.program.join(APP);
        let inside_app = |relative: &str| Path::new(relative).starts_with(APP);
        text.push_str(" Repair AIRK first, then run this command again.");
        // Setup refuses until each of these is out of its way.
        let whole_app = self.files.iter().any(|(name, _)| inside_app(name))
            && std::fs::symlink_metadata(&app).is_ok();
        let outside = self
            .files
            .iter()
            .filter(|(name, fault)| *fault == Fault::Changed && !(whole_app && inside_app(name)))
            .count();
        let files = match outside {
            0 => None,
            1 => Some("the changed file"),
            _ => Some("the changed files"),
        };
        let moved = match (whole_app, files) {
            (true, Some(files)) => Some(format!("{} and {files} outside it", app.display())),
            (true, None) => Some(app.display().to_string()),
            (false, files) => files.map(str::to_owned),
        };
        if let Some(moved) = moved {
            text.push_str(&format!(
                " Before the repair, move {moved} to another folder."
            ));
        }
        text.push(' ');
        text.push_str(&crate::repair::by_hand(&self.version, &self.target));
        text
    }
}

/// What to do about a file that cannot be read, before anything is repaired.
pub(super) const TRY_AGAIN: &str = "Close any program using the file and check that you can read it. Then try removing AIRK again.";

pub(super) fn unread(path: &Path, error: &str) -> String {
    format!(
        "AIRK could not read this program file: {} ({error}).",
        path.display()
    )
}

/// `repair` lets a long list name the command that shows the rest of it.
fn push_files(text: &mut String, paths: &[String], verb: [&str; 2], state: &str, repair: bool) {
    match paths {
        [] => {}
        [only] => text.push_str(&format!(" This program file {} {state}: {only}.", verb[0])),
        many => {
            let shown = many.iter().take(SHOWN).cloned().collect::<Vec<_>>();
            text.push_str(&format!(
                " {} program files {} {state}: {}",
                many.len(),
                verb[1],
                shown.join(", ")
            ));
            if many.len() > SHOWN {
                text.push_str(&format!(" and {} more", many.len() - SHOWN));
                if repair {
                    text.push_str(". Run airk service repair to see all of them");
                }
            }
            text.push('.');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn damage(program: &Path, files: &[(&str, Fault)]) -> String {
        Damage {
            program: program.to_owned(),
            version: "1.10.4".into(),
            target: "x86_64-pc-windows-msvc".into(),
            files: files
                .iter()
                .map(|(name, fault)| {
                    let fault = match fault {
                        Fault::Missing => Fault::Missing,
                        Fault::Changed => Fault::Changed,
                        Fault::Unreadable(error) => Fault::Unreadable(error.clone()),
                        Fault::Unusable(error) => Fault::Unusable(error.clone()),
                    };
                    ((*name).to_owned(), fault)
                })
                .collect(),
        }
        .message()
    }

    /// Setup replaces `AIRK.app` only as a whole, and no changed file outside
    /// it. One repair needs every move that the message names.
    #[test]
    fn damage_inside_the_mac_app_asks_to_move_the_whole_app() {
        let home = tempfile::tempdir().unwrap();
        let program = home.path();
        let inside = "AIRK.app/Contents/Resources/NOTICES";
        let app = program.join(APP);
        let moves = |text: &str| -> String {
            let start = text.find(" Before the repair, ").expect(text);
            text[start + 20..text.find(" To repair it, ").expect(text)].to_owned()
        };
        std::fs::create_dir(&app).unwrap();
        for fault in [
            || Fault::Missing,
            || Fault::Changed,
            || Fault::Unusable("aliased runtime file".into()),
        ] {
            let whole = format!("move {} to another folder.", app.display());
            let help = "share/help.html";
            assert_eq!(moves(&damage(program, &[(inside, fault())])), whole);
            assert_eq!(
                moves(&damage(
                    program,
                    &[(inside, fault()), (help, Fault::Missing)]
                )),
                whole
            );
            assert_eq!(
                moves(&damage(
                    program,
                    &[(inside, fault()), (help, Fault::Changed)]
                )),
                format!(
                    "move {} and the changed file outside it to another folder.",
                    app.display()
                )
            );
            assert_eq!(
                moves(&damage(
                    program,
                    &[
                        (inside, fault()),
                        ("AIRK.app/Contents/Info.plist", Fault::Changed),
                        ("bin/airk", Fault::Changed),
                        (help, Fault::Changed)
                    ]
                )),
                format!(
                    "move {} and the changed files outside it to another folder.",
                    app.display()
                )
            );
        }
        // Setup places the app again when all of it is gone.
        std::fs::remove_dir(&app).unwrap();
        let text = damage(program, &[(inside, Fault::Missing)]);
        assert!(!text.contains("Before the repair"), "{text}");
        let text = damage(
            program,
            &[
                (inside, Fault::Missing),
                ("share/help.html", Fault::Changed),
            ],
        );
        assert_eq!(moves(&text), "move the changed file to another folder.");
    }

    /// The file may be intact, so nothing is repaired or moved before AIRK can
    /// read it. The files that are known to be damaged are still named.
    #[test]
    fn a_file_that_cannot_be_read_gets_only_the_advice_to_try_again() {
        let home = tempfile::tempdir().unwrap();
        let program = home.path();
        std::fs::create_dir(program.join(APP)).unwrap();
        let place = |name: &str| placed(program, name).display().to_string();
        let denied = || Fault::Unreadable("Access is denied. (os error 5)".into());
        let sealed = "AIRK.app/Contents/Info.plist";
        for unread in ["share/help.html", sealed] {
            let end = format!(
                " AIRK could not read this program file: {} (Access is denied. (os error 5)). Close any program using the file and check that you can read it. Then try removing AIRK again.",
                place(unread)
            );
            let gone = format!(" This program file is missing: {}.", place("a"));
            let changed = format!(" This program file was changed: {}.", place("b"));
            let app = "AIRK.app/Contents/PkgInfo";
            let both = format!(
                " 2 program files were changed: {}, {}.",
                place(app),
                place("b")
            );
            let many = format!(
                " 5 program files are missing: {}, {}, {} and 2 more.",
                place("a"),
                place("c"),
                place("d")
            );
            let cases = [
                (vec![], String::new()),
                (vec![("a", Fault::Missing)], gone.clone()),
                (vec![("b", Fault::Changed)], changed.clone()),
                (
                    vec![("a", Fault::Missing), ("b", Fault::Changed)],
                    format!("{gone}{changed}"),
                ),
                (vec![(app, Fault::Changed), ("b", Fault::Changed)], both),
                (
                    ["a", "c", "d", "e", "f"]
                        .map(|name| (name, Fault::Missing))
                        .into(),
                    many,
                ),
            ];
            for (mut files, known) in cases {
                files.insert(files.len() / 2, (unread, denied()));
                assert_eq!(
                    damage(program, &files),
                    format!("{}{known}{end}", crate::uninstall::NOTHING_REMOVED)
                );
            }
        }
    }

    #[test]
    fn many_files_are_counted_and_the_first_ones_are_named() {
        let program = Path::new("/programs/AIRK");
        let missing = |count: usize| -> Vec<(&str, Fault)> {
            ["a", "b", "c", "d", "e"][..count]
                .iter()
                .map(|name| (*name, Fault::Missing))
                .collect()
        };
        let shown = ["a", "b", "c"].map(|name| program.join(name).display().to_string());
        let text = damage(program, &missing(3));
        assert!(
            text.contains(&format!(
                " 3 program files are missing: {}. ",
                shown.join(", ")
            )),
            "{text}"
        );
        let text = damage(program, &missing(5));
        assert!(
            text.contains(&format!(
                " 5 program files are missing: {} and 2 more. Run airk service repair to see all of them. ",
                shown.join(", ")
            )),
            "{text}"
        );
        let text = damage(
            program,
            &[("a", Fault::Unreadable("Access is denied".into()))],
        );
        assert!(
            text.contains(&format!(
                "AIRK could not read this program file: {} (Access is denied).",
                shown[0]
            )),
            "{text}"
        );
    }
}

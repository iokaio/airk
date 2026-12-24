// SPDX-License-Identifier: Apache-2.0
//! The one way to a client's settings file, for reading and for writing. Its
//! contract is `agent_clients/CONTRACT.md`.
//!
//! An existing file is never written in place. The new text goes to a private
//! file beside it, `<file>.airk-new`, and one native swap exchanges the two.
//! AIRK knows its own file by the identity that it got when AIRK made it.
//! After the swap, the file that came out is compared with the one that the
//! edit was made from. When another program saved in that moment, a second
//! swap puts its version back. When AIRK cannot tell what happened, it keeps
//! every file and names it.
use super::{io::MAX_BYTES, native};
use airk_process::directory::{EntryKind, ObjectIdentity, OpenedDirectory};
use std::{
    ffi::{OsStr, OsString},
    fmt,
    fs::File,
    io::{self, ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

/// How long another program may hold the file before AIRK gives up.
const BUSY_LIMIT: Duration = Duration::from_secs(2);
const BUSY_STEP: Duration = Duration::from_millis(50);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditFailureKind {
    /// AIRK cannot make this edit safely. Nothing was changed.
    Refused,
    /// A file of another change stands beside the settings. Nothing was changed.
    Unfinished,
    /// Another program saved the file meanwhile. Its version stands.
    Changed,
    /// The file may have either content. The message names every file kept.
    OutcomeUnknown,
}

#[derive(Debug)]
pub struct EditFailure {
    pub kind: EditFailureKind,
    message: String,
}

impl EditFailure {
    fn new(kind: EditFailureKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl fmt::Display for EditFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl From<String> for EditFailure {
    fn from(message: String) -> Self {
        Self::new(EditFailureKind::Refused, message)
    }
}

impl From<&str> for EditFailure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

type Result<T> = std::result::Result<T, EditFailure>;

fn refused(path: &Path, reason: impl fmt::Display) -> EditFailure {
    format!("AIRK did not change {}: {reason}", shown(path)).into()
}

fn changed(path: &Path) -> EditFailure {
    EditFailure::new(
        EditFailureKind::Changed,
        format!(
            "Another program changed {} at the same moment. AIRK kept that version.",
            shown(path)
        ),
    )
}

fn shown(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(plain) if !plain.starts_with("UNC") => plain.to_owned(),
        _ => text,
    }
}

/// Try again while another program holds the file.
fn patient<T>(mut run: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let until = Instant::now() + BUSY_LIMIT;
    loop {
        match run() {
            Err(error) if native::busy(&error) && Instant::now() < until => {
                std::thread::sleep(BUSY_STEP);
            }
            outcome => return outcome,
        }
    }
}

/// `None` when the name is free.
fn entry(folder: &OpenedDirectory, name: &OsStr) -> io::Result<Option<EntryKind>> {
    match folder.entry_kind(name) {
        Ok(kind) => Ok(Some(kind)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Open the folder `path`, name by name, without following a link. A missing
/// folder below `create_below` is made in the held one above it. `None` when
/// a folder is missing.
pub(super) fn open_folder(
    path: &Path,
    create_below: Option<&Path>,
) -> io::Result<Option<OpenedDirectory>> {
    let start: PathBuf = path
        .components()
        .take_while(|part| matches!(part, Component::Prefix(_) | Component::RootDir))
        .collect();
    let mut folder = OpenedDirectory::open(&start)?;
    let mut at = start;
    for part in path.components() {
        let name = match part {
            Component::Prefix(_) | Component::RootDir => continue,
            Component::Normal(name) => name,
            _ => return Err(io::Error::other("its folder is not a plain path")),
        };
        let inside = create_below.is_some_and(|root| at.starts_with(root));
        at.push(name);
        match entry(&folder, name)? {
            Some(EntryKind::Directory) => {}
            Some(EntryKind::Redirected) => {
                return Err(io::Error::other(format!(
                    "{} is a link; AIRK does not follow linked configuration folders",
                    shown(&at)
                )));
            }
            Some(_) => {
                let reason = format!("{} is not a folder", shown(&at));
                return Err(io::Error::other(reason));
            }
            None if inside => {
                let made =
                    folder.create_child_directory(name, 0o777, |path| std::fs::create_dir(path));
                if let Err(error) = made
                    && error.kind() != ErrorKind::AlreadyExists
                {
                    return Err(error);
                }
            }
            None => return Ok(None),
        }
        folder = folder.open_child(name)?;
    }
    Ok(Some(folder))
}

/// The settings file in its held folder. While it is held, Windows lets no one
/// rename the folder or one above it, and Unix resolves names from the folder
/// itself, so that no other file can take the place of this path.
pub(super) struct Place {
    folder: OpenedDirectory,
    folder_path: PathBuf,
    name: OsString,
    path: PathBuf,
}

/// One observed version.
struct Version {
    identity: ObjectIdentity,
    text: Vec<u8>,
    access: native::Access,
}

impl Version {
    /// The same object with the same text. The access may differ.
    fn is(&self, other: &Self) -> bool {
        self.identity == other.identity && self.text == other.text
    }

    fn is_exactly(&self, other: &Self) -> bool {
        self.is(other) && self.access == other.access
    }
}

type Look = io::Result<Option<Version>>;

impl Place {
    /// `None` when the folder does not exist. A link in any part of the path
    /// is refused. `create_below` allows new folders inside that one.
    pub fn find(path: &Path, create_below: Option<&Path>) -> io::Result<Option<Self>> {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(io::Error::other("it is not a file path"));
        };
        let Some(named) = open_folder(parent, create_below)? else {
            return Ok(None);
        };
        // Raw Windows path calls need the long form. Unix can keep the
        // original descriptor and all mutations remain relative to it.
        #[cfg(windows)]
        let (folder, folder_path) = {
            let folder_path = parent.canonicalize()?;
            let folder = OpenedDirectory::open(&folder_path)?;
            if folder.identity()? != named.identity()? {
                return Err(io::Error::other("its folder changed"));
            }
            (folder, folder_path)
        };
        #[cfg(unix)]
        let (folder, folder_path) = (named, parent.to_path_buf());
        Ok(Some(Self {
            path: folder_path.join(name),
            folder,
            folder_path,
            name: name.to_owned(),
        }))
    }

    /// The name of a file that AIRK makes beside the settings. There are two:
    /// `new` holds AIRK's text, and on Windows `old` gets the displaced file.
    fn beside(&self, end: &str) -> OsString {
        let mut name = self.name.clone();
        name.push(".airk-");
        name.push(end);
        name
    }

    /// Refuse while a file of another change stands beside the settings. It
    /// can belong to a change that is running, or hold the only copy of the
    /// settings, so AIRK does not judge it.
    pub fn require_no_other_change(&self) -> Result<()> {
        let mut present = Vec::new();
        for name in [self.beside("new"), self.beside("old")] {
            // A name that AIRK cannot look at is not free either.
            if !matches!(entry(&self.folder, &name), Ok(None)) {
                present.push(shown(&self.folder_path.join(name)));
            }
        }
        if present.is_empty() {
            return Ok(());
        }
        let settings = shown(&self.path);
        let missing = match entry(&self.folder, &self.name) {
            Ok(None) => format!(" {settings} is missing."),
            _ => String::new(),
        };
        Err(EditFailure::new(
            EditFailureKind::Unfinished,
            format!(
                "A change of {settings} is running or was interrupted.{missing} AIRK changed nothing. Compare {} with {settings}. Keep the one that you want under the name of the settings file, delete the other, and try again.",
                present.join(" and ")
            ),
        ))
    }

    /// A regular file of this account without a second name, or `None`. All
    /// of this is known before the first byte is read.
    fn version(&self, name: &OsStr) -> Look {
        match entry(&self.folder, name)? {
            None => return Ok(None),
            Some(EntryKind::File) => {}
            Some(EntryKind::Redirected) => {
                return Err(io::Error::other(
                    "it is a link; AIRK does not follow linked configuration files",
                ));
            }
            Some(_) => return Err(io::Error::other("it is not a regular file")),
        }
        let mut file = match patient(|| self.folder.open_regular_file(name)) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) if error.kind() == ErrorKind::InvalidInput => {
                return Err(io::Error::other(
                    "it is a link, has a second name, or is not a regular file",
                ));
            }
            Err(error) => return Err(error),
        };
        let access = native::Access::of(&file)?;
        access.require_own()?;
        let mut text = Vec::new();
        Read::by_ref(&mut file)
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut text)?;
        if text.len() > MAX_BYTES {
            return Err(io::Error::other("it is larger than 1 MiB"));
        }
        Ok(Some(Version {
            identity: airk_process::directory::identity(&file)?,
            text,
            access,
        }))
    }

    /// The present text, for a reader.
    pub fn read(&self) -> io::Result<Option<String>> {
        self.version(&self.name)?
            .map(|version| {
                String::from_utf8(version.text)
                    .map_err(|_| io::Error::other("it is not UTF-8 text"))
            })
            .transpose()
    }

    /// Whether an edit would accept this file. Writes nothing.
    pub fn require_replaceable(&self) -> Result<()> {
        self.version(&self.name)
            .and_then(|found| found.map_or(Ok(()), |version| version.access.require_replaceable()))
            .map_err(|error| refused(&self.path, error))
    }

    /// Remove the file `name` when it is the object `identity` and `accepts`
    /// its text. Answers whether the name is free afterwards.
    fn remove(
        &self,
        name: &OsStr,
        identity: ObjectIdentity,
        accepts: impl Fn(&[u8]) -> bool,
    ) -> bool {
        let matches = |file: &mut File| -> io::Result<bool> {
            let mut text = Vec::new();
            Read::by_ref(file)
                .take(MAX_BYTES as u64 + 1)
                .read_to_end(&mut text)?;
            Ok(airk_process::directory::identity(file)? == identity && accepts(&text))
        };
        // Both forms flush the folder after the removal. The name decides, not
        // that flush.
        #[cfg(windows)]
        let _ = patient(|| self.folder.remove_verified_file(name, matches));
        #[cfg(unix)]
        let _ = (|| {
            // Another process of this account could still exchange the file
            // here. Unix has no removal that is bound to an open file.
            if matches(&mut self.folder.open_regular_file(name)?)? {
                self.folder.unlink_file(name)?;
            }
            io::Result::Ok(())
        })();
        matches!(entry(&self.folder, name), Ok(None))
    }

    /// Make the changed names durable. A file system without such a flush is
    /// no failure.
    fn flush(&self) -> io::Result<()> {
        #[cfg(test)]
        if let Some(outcome) = tests::flush_outcome() {
            return outcome;
        }
        native::flush(&self.folder)
    }
}

/// An existing file whose text the caller edits next.
pub(super) struct Existing {
    place: Place,
    version: Version,
    text: String,
}

/// What an edit starts from.
pub(super) enum Start {
    Existing(Existing),
    Absent(Place),
}

impl Place {
    pub fn start(self) -> Result<Start> {
        let fail = |error: io::Error| refused(&self.path, error);
        self.require_no_other_change()?;
        let Some(version) = self.version(&self.name).map_err(fail)? else {
            return Ok(Start::Absent(self));
        };
        version.access.require_replaceable().map_err(fail)?;
        let text = String::from_utf8(version.text.clone())
            .map_err(|_| refused(&self.path, "it is not UTF-8 text"))?;
        Ok(Start::Existing(Existing {
            place: self,
            version,
            text,
        }))
    }
}

/// AIRK's own file beside the settings, and the text that it holds.
struct Staged<'a> {
    place: &'a Place,
    new: OsString,
    old: OsString,
    identity: ObjectIdentity,
    text: &'a [u8],
}

impl<'a> Staged<'a> {
    /// Make the file and write the complete text. With `access` it is private
    /// until the swap (Windows) or has exactly that access before any text is
    /// in it (Unix). Without, it gets the access that its folder gives.
    fn make(place: &'a Place, text: &'a [u8], access: Option<&native::Access>) -> Result<Self> {
        let path = &place.path;
        let (new, old) = (place.beside("new"), place.beside("old"));
        let created = match access {
            #[cfg(windows)]
            Some(_) => crate::endpoint::create_private_file_at(&place.folder, &new)
                .map_err(|error| format!("{error:#}")),
            _ => place
                .folder
                .create_file(&new)
                .map_err(|error| error.to_string()),
        };
        let mut file = match created {
            Ok(file) => file,
            Err(error) => {
                // Another change can have taken the name a moment ago.
                place.require_no_other_change()?;
                return Err(refused(path, error));
            }
        };
        let identity = match airk_process::directory::identity(&file) {
            Ok(identity) => identity,
            Err(error) => {
                #[cfg(windows)]
                airk_process::directory::discard_created_file(&file).map_err(|cleanup| {
                    refused(
                        path,
                        format!("{error}; could not remove the staged file: {cleanup}"),
                    )
                })?;
                return Err(refused(path, error));
            }
        };
        let written = access
            .map_or(Ok(()), |access| access.give(&file))
            .and_then(|()| write_all(&mut file, text))
            .and_then(|()| file.sync_all());
        drop(file);
        let staged = Self {
            place,
            new,
            old,
            identity,
            text,
        };
        match written {
            Ok(()) => Ok(staged),
            Err(error) => Err(staged.withdraw(refused(path, error))),
        }
    }

    fn is_ours(&self, version: &Version) -> bool {
        version.identity == self.identity && version.text == self.text
    }

    fn look(&self, name: &OsStr) -> Look {
        self.place.version(name)
    }

    /// Remove AIRK's own file, which can hold only a part of the text.
    fn remove_own(&self) -> bool {
        let part = |text: &[u8]| self.text.starts_with(text);
        self.place.remove(&self.new, self.identity, part)
    }

    /// The settings are untouched. Take AIRK's own file away again.
    fn withdraw(&self, mut failure: EditFailure) -> EditFailure {
        if !self.remove_own() {
            failure.message.push_str(&format!(
                " AIRK could not delete {}. Look at it and delete it before you try again.",
                shown(&self.place.folder_path.join(&self.new))
            ));
        }
        failure
    }

    /// Before the settings change: they are still the version `before`, AIRK's
    /// file is still its own, and the second name is free.
    fn last_look(&self, before: Option<&Version>, allowed: &dyn Fn() -> bool) -> Result<()> {
        let path = &self.place.path;
        // It also shows whether this file system has a flush.
        let live = self
            .place
            .flush()
            .and_then(|()| self.look(&self.place.name))
            .map_err(|error| self.withdraw(refused(path, error)))?;
        let same = match (&live, before) {
            (Some(live), Some(before)) => live.is_exactly(before),
            (None, None) => true,
            _ => false,
        };
        if !same {
            return Err(self.withdraw(changed(path)));
        }
        if !matches!(self.look(&self.new), Ok(Some(version)) if self.is_ours(&version)) {
            let reason = "another program changed the file that AIRK made for the new text";
            return Err(self.withdraw(refused(path, reason)));
        }
        if !matches!(entry(&self.place.folder, &self.old), Ok(None)) {
            let reason = format!("{} exists", shown(&self.place.folder_path.join(&self.old)));
            return Err(self.withdraw(refused(path, reason)));
        }
        if !allowed() {
            return Err(self.withdraw(refused(path, "the sign-in ended before the change")));
        }
        Ok(())
    }

    /// AIRK cannot tell which version the user wants. Nothing is removed, and
    /// every file is named.
    fn uncertain(&self, reason: impl fmt::Display) -> EditFailure {
        let place = self.place;
        let settings = shown(&place.path);
        let kept: Vec<_> = [&self.new, &self.old]
            .into_iter()
            .filter(|name| !matches!(entry(&place.folder, name), Ok(None)))
            .map(|name| shown(&place.folder_path.join(name)))
            .collect();
        let next = match (&kept[..], entry(&place.folder, &place.name)) {
            ([], _) => format!("Look at {settings}."),
            (_, Ok(None)) => format!(
                "{settings} is missing. AIRK kept {}. Give the one that you want that name, and delete the rest.",
                kept.join(" and ")
            ),
            _ => format!(
                "Compare {settings} with {}, which AIRK kept. Keep the one that you want under the name of the settings file, and delete the rest.",
                kept.join(" and ")
            ),
        };
        EditFailure::new(
            EditFailureKind::OutcomeUnknown,
            format!("The change of {settings} did not finish ({reason}). {next}"),
        )
    }

    /// After an exchange that failed, and after the one that puts a version
    /// back: look at the settings and at both names of this edit. `original`
    /// is the version of the user that must not get lost. It gets its name
    /// back only when no file has that name.
    ///
    /// Answers whether the settings are `original` now. AIRK's own text is
    /// then nowhere any more. Everything else is uncertain.
    fn settle(&self, original: Option<&Version>, reason: &dyn fmt::Display) -> Result<bool> {
        let place = self.place;
        let mut live = self.look(&place.name);
        if let (Ok(None), Some(original)) = (&live, original) {
            let found = [&self.new, &self.old]
                .into_iter()
                .find(|name| matches!(self.look(name), Ok(Some(found)) if found.is(original)));
            if let Some(name) = found {
                let _ = place.folder.publish_file(name, &place.name, false);
                live = self.look(&place.name);
            }
        }
        let (Ok(live), Ok(new), Ok(old)) = (live, self.look(&self.new), self.look(&self.old))
        else {
            return Err(self.uncertain(reason));
        };
        let only_ours =
            |found: &Option<Version>| found.as_ref().is_none_or(|version| self.is_ours(version));
        let gone = live.as_ref().is_none_or(|live| !self.is_ours(live));
        if !(gone && old.is_none() && only_ours(&new)) {
            return Err(self.uncertain(reason));
        }
        place.flush().map_err(|error| self.uncertain(error))?;
        if new.is_some() && !self.remove_own() {
            return Err(self.uncertain("AIRK could not delete its own file"));
        }
        Ok(live
            .zip(original)
            .is_some_and(|(live, original)| live.is(original)))
    }

    /// Exchange the settings for the file `from`. On Windows they go to `out`,
    /// elsewhere to `from`.
    fn exchange(&self, from: &OsStr, out: &OsStr, allowed: &dyn Fn() -> bool) -> io::Result<()> {
        let place = self.place;
        patient(|| {
            #[cfg(test)]
            if let Some(outcome) = tests::before_swap(place, from, out) {
                return outcome;
            }
            // Windows would replace a file with the second name.
            if from != out && entry(&place.folder, out)?.is_some() {
                return Err(io::Error::from(ErrorKind::AlreadyExists));
            }
            if !allowed() {
                return Err(io::Error::other("the sign-in ended before the change"));
            }
            native::swap(&place.folder, &place.folder_path, &place.name, from, out)
        })
    }

    /// Put the version `out`, which the swap displaced, back in the place of
    /// AIRK's text.
    fn put_back(&self, out: &Version) -> Result<bool> {
        let outcome = if cfg!(windows) {
            self.exchange(&self.old, &self.new, &|| true)
        } else {
            self.exchange(&self.new, &self.new, &|| true)
        };
        match outcome {
            Ok(()) => self.settle(Some(out), &"another program saved it twice"),
            Err(error) => self.settle(Some(out), &error),
        }
    }

    /// Put AIRK's file in the place of `version`.
    fn replace(&self, version: &Version, allowed: &dyn Fn() -> bool) -> Result<()> {
        let place = self.place;
        let path = &place.path;
        self.last_look(Some(version), allowed)?;
        // Windows gives the displaced file its own name. The others exchange
        // the two names.
        let displaced = if cfg!(windows) { &self.old } else { &self.new };
        if let Err(error) = self.exchange(&self.new, displaced, allowed) {
            return Err(if self.settle(Some(version), &error)? {
                refused(path, format!("it cannot be exchanged safely ({error})"))
            } else {
                changed(path)
            });
        }
        let out = match self.look(displaced) {
            Ok(Some(out)) => out,
            Ok(None) => return Err(self.uncertain("the earlier version is gone")),
            Err(error) => return Err(self.uncertain(format!("the earlier version: {error}"))),
        };
        // Only AIRK's own file proves that the change was made. Any other one
        // says nothing about the version that came out.
        let live = match self.look(&place.name) {
            Ok(Some(live)) if self.is_ours(&live) => live,
            Err(error) => return Err(self.uncertain(error)),
            Ok(_) => return Err(self.uncertain("another program changed it at the same moment")),
        };
        if !out.is_exactly(version) {
            // Another program saved between the last look and the swap.
            self.put_back(&out)?;
            return Err(changed(path));
        }
        if live.access != version.access {
            // Someone changed it at this moment. The earlier text goes back.
            // On Windows it takes over the access that the name has now.
            return Err(if self.put_back(&out)? {
                refused(path, "its permissions cannot be kept")
            } else {
                changed(path)
            });
        }
        place.flush().map_err(|error| self.uncertain(error))?;
        if !place.remove(displaced, out.identity, |text| text == out.text) {
            return Err(self.uncertain("AIRK could not delete the earlier version"));
        }
        Ok(())
    }

    /// Move AIRK's file to the name of the settings. Never replaces a file.
    fn give_name(&self) -> anyhow::Result<()> {
        let place = self.place;
        #[cfg(test)]
        if let Some(outcome) = tests::before_swap(place, &self.new, &self.new) {
            return Ok(outcome?);
        }
        place.folder.publish_file(&self.new, &place.name, false)
    }

    /// Give AIRK's file the free name of the settings.
    fn publish(&self, allowed: &dyn Fn() -> bool) -> Result<()> {
        let place = self.place;
        let path = &place.path;
        self.last_look(None, allowed)?;
        if let Err(error) = self.give_name() {
            let error = format!("{error:#}");
            self.settle(None, &error)?;
            return Err(match entry(&place.folder, &place.name) {
                Ok(None) => refused(path, error),
                _ => changed(path),
            });
        }
        if !matches!(self.look(&place.name), Ok(Some(live)) if self.is_ours(&live)) {
            return Err(self.uncertain("another program changed it at the same moment"));
        }
        place.flush().map_err(|error| self.uncertain(error))
    }
}

fn write_all(file: &mut File, text: &[u8]) -> io::Result<()> {
    #[cfg(test)]
    if let Some(length) = tests::interrupted_after() {
        file.write_all(&text[..length])?;
        return Err(io::Error::other("fixture"));
    }
    file.write_all(text)
}

impl Existing {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Exchange the file for one with the text `after`.
    pub fn replace(self, after: &str, allowed: &dyn Fn() -> bool) -> Result<()> {
        let staged = Staged::make(&self.place, after.as_bytes(), Some(&self.version.access))?;
        #[cfg(any(test, feature = "test-support"))]
        super::io::observe_before_publish(&self.place.path);
        staged.replace(&self.version, allowed)
    }
}

impl Place {
    /// Create the settings file, which does not exist. Never replaces one.
    pub fn create(self, text: &str, allowed: &dyn Fn() -> bool) -> Result<()> {
        let staged = Staged::make(&self, text.as_bytes(), None)?;
        #[cfg(any(test, feature = "test-support"))]
        super::io::observe_before_publish(&self.path);
        staged.publish(allowed)
    }
}

#[cfg(test)]
mod tests;

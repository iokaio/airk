// SPDX-License-Identifier: Apache-2.0
//! The folders that exclusions remember, while files are found and read
//! (Decision 210). An exclusion follows its folder, so wherever such a folder
//! lies in its source folder now, nothing in it is found or read.
//!
//! The walk leaves it out by its identity, and every read asks again about each
//! folder on the way that it holds open. So another folder that takes the place
//! of an admitted one between the two is refused before its first byte. An
//! identity that cannot be read is an error; it never means "another folder".
use crate::native_name_boundary::{components_start_with, native_components, same};
use airk_core::index_catalog::DenyId;
pub use airk_process::root_identity::FolderIdentity;
use anyhow::{Result, ensure};
use std::{
    fs::File,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

/// A read met an excluded folder at a path that the walk had admitted. The
/// source changed meanwhile, so the scan is repeated.
#[derive(Debug)]
pub struct ExcludedFolderMet;
impl std::fmt::Display for ExcludedFolderMet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("an excluded folder is at this path now")
    }
}
impl std::error::Error for ExcludedFolderMet {}

/// One exclusion that follows its folder.
#[derive(Clone, Debug)]
pub struct Followed {
    pub rule_id: DenyId,
    /// The canonical path of its source folder.
    pub source: PathBuf,
    /// Relative to it, with `/` between its parts.
    pub path: String,
}

/// A folder that an exclusion remembers.
#[derive(Clone, Debug)]
pub struct Remembered {
    pub rule_id: DenyId,
    pub source: PathBuf,
    pub folder: FolderIdentity,
}

/// Where the walk met a remembered folder last, relative to its source folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Met {
    pub rule_id: DenyId,
    pub folder: FolderIdentity,
    pub path: Option<String>,
}

/// Saves a folder that is new at the path of its exclusion, before the walk goes
/// on. `false` means that the exclusion covers it by its path only.
pub type Save = Box<dyn Fn(DenyId, FolderIdentity) -> Result<bool> + Send + Sync>;

struct State {
    known: Vec<(Remembered, Option<String>)>,
    /// A scan of the whole index has ended and left no branch out unread.
    everywhere: bool,
}

struct Shared {
    rules: Vec<Followed>,
    /// The source folders of the rules, by the parts of their paths.
    sources: Vec<Vec<String>>,
    state: Mutex<State>,
    save: Save,
}

/// One handle for a scan and for every read of an index.
#[derive(Clone, Default)]
pub struct RememberedFolders(Folders);

#[derive(Clone, Default)]
enum Folders {
    #[default]
    None,
    /// They could not be read. Nothing below a source folder is read then.
    Unknown,
    Known(Arc<Shared>),
}

/// It is not known which folders the exclusions remember.
#[derive(Debug)]
pub struct FoldersUnknown;
impl std::fmt::Display for FoldersUnknown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the folders of the exclusions could not be read")
    }
}
impl std::error::Error for FoldersUnknown {}

impl RememberedFolders {
    /// For input that no exclusion covers, and for an index without one.
    pub fn none() -> Self {
        Self(Folders::None)
    }

    /// If their list or their source folder cannot be read. Every walk and read is
    /// refused.
    pub fn unknown() -> Self {
        Self(Folders::Unknown)
    }

    fn shared(&self) -> Result<Option<&Shared>> {
        match &self.0 {
            Folders::None => Ok(None),
            Folders::Unknown => Err(FoldersUnknown.into()),
            Folders::Known(shared) => Ok(Some(shared)),
        }
    }

    pub fn new(rules: Vec<Followed>, known: Vec<Remembered>, save: Save) -> Self {
        if rules.is_empty() {
            return Self(Folders::None);
        }
        let mut sources: Vec<_> = rules.iter().map(|rule| parts(&rule.source)).collect();
        sources.sort();
        sources.dedup();
        Self(Folders::Known(Arc::new(Shared {
            rules,
            sources,
            state: Mutex::new(State {
                known: known.into_iter().map(|folder| (folder, None)).collect(),
                everywhere: false,
            }),
            save,
        })))
    }

    /// For reads, which find nothing new.
    pub fn known(rules: Vec<Followed>, known: Vec<Remembered>) -> Self {
        Self::new(rules, known, Box::new(|_, _| Ok(false)))
    }

    /// Take over the folders of `later`, a newer reading of the same exclusions. A
    /// walk that already runs with this handle leaves them out from now on. `false`
    /// if one of the two could not be read, so this handle cannot stand for both.
    pub fn renew(&self, later: &Self) -> bool {
        match (&self.0, &later.0) {
            (Folders::None, Folders::None) | (Folders::Unknown, Folders::Unknown) => true,
            (Folders::Known(now), Folders::Known(later)) => {
                if !Arc::ptr_eq(now, later) {
                    let known = later.state().known.clone();
                    now.state().known = known;
                }
                true
            }
            _ => false,
        }
    }

    /// Whether reads need a check at all.
    pub fn any(&self) -> bool {
        match &self.0 {
            Folders::None => false,
            Folders::Unknown => true,
            Folders::Known(shared) => !shared.state().known.is_empty(),
        }
    }

    /// Whether the walk stays out of the folder `path`, which is `relative` in
    /// `source`. `denied` says that an exclusion covers this path already. Only
    /// the folder at the path of an exclusion itself is asked about then.
    pub(crate) fn walked(
        &self,
        source: &Path,
        relative: &str,
        path: &Path,
        denied: bool,
    ) -> Result<bool> {
        #[cfg(test)]
        hook::at(hook::Step::Walk, path);
        let Some(shared) = self.shared()? else {
            return Ok(false);
        };
        let rule = shared
            .rules
            .iter()
            .filter(|_| denied)
            .find(|rule| same(&rule.path, relative) && same_folder(&rule.source, source));
        if relative.is_empty() || (denied && rule.is_none()) {
            return Ok(false);
        }
        // In another case, this is still the path of the exclusion and no new one.
        let relative = rule.map_or(relative, |rule| &rule.path);
        let folder = match FolderIdentity::of(path) {
            Ok(Some(folder)) => folder,
            Ok(None) => return Ok(false),
            // It is gone, so the walk finds nothing in it.
            Err(error) if is_gone(&error) => return Ok(false),
            Err(error) => return Err(error.context("read the identity of a source folder")),
        };
        if shared.met(source, &folder, relative)? {
            return Ok(true);
        }
        let Some(rule) = rule else {
            return Ok(false);
        };
        let volume = FolderIdentity::of(source)?.map(|source| source.volume);
        if folder.lasts() && volume == Some(folder.volume) && (shared.save)(rule.rule_id, folder)? {
            shared.state().known.push((
                Remembered {
                    rule_id: rule.rule_id,
                    source: source.to_path_buf(),
                    folder,
                },
                Some(relative.to_owned()),
            ));
        }
        Ok(false)
    }

    /// How many parts at the end of `path` lie below a source folder. Each of them
    /// is checked with [`Self::refuse`] as soon as it is open.
    pub(crate) fn parts_below(&self, path: &Path) -> usize {
        let path = parts(path);
        let shared = match &self.0 {
            Folders::Known(shared) if self.any() => shared,
            // Each part then refuses the read.
            Folders::Unknown => return path.len(),
            _ => return 0,
        };
        let below = |source: &Vec<String>| {
            components_start_with(&path, source).then(|| path.len() - source.len())
        };
        shared.sources.iter().filter_map(below).max().unwrap_or(0)
    }

    /// Refuse a remembered folder that was opened, whether it lies on the way to
    /// what is read or is the last part itself.
    pub(crate) fn refuse(&self, opened: &File) -> Result<()> {
        let Some(shared) = self.shared()? else {
            return Ok(());
        };
        let number = FolderIdentity::number_of(opened)?;
        let state = shared.state();
        let mut named = state
            .known
            .iter()
            .filter(|(known, _)| (known.folder.volume, known.folder.file) == number)
            .peekable();
        // A file can have the number of a folder that is gone.
        if named.peek().is_none() || !opened.metadata()?.is_dir() {
            return Ok(());
        }
        let folder = FolderIdentity::of_opened(opened)?;
        for (known, _) in named {
            ensure!(!known.folder.is_still(&folder)?, ExcludedFolderMet);
        }
        Ok(())
    }

    /// Where the walk met each remembered folder.
    pub fn places(&self) -> Vec<Met> {
        let Folders::Known(shared) = &self.0 else {
            return Vec::new();
        };
        let met = |(known, path): &(Remembered, Option<String>)| Met {
            rule_id: known.rule_id,
            folder: known.folder,
            path: path.clone(),
        };
        shared.state().known.iter().map(met).collect()
    }

    /// The scan that ends now looked at every folder of the index.
    pub(crate) fn ended_everywhere(&self) {
        if let Folders::Known(shared) = &self.0 {
            shared.state().everywhere = true;
        }
    }

    /// Whether a folder that has no place is nowhere in the index.
    pub fn looked_everywhere(&self) -> bool {
        matches!(&self.0, Folders::Known(shared) if shared.state().everywhere)
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `folder` is remembered. Its place is noted for every exclusion
    /// that remembers it.
    fn met(&self, source: &Path, folder: &FolderIdentity, relative: &str) -> Result<bool> {
        let mut met = false;
        for (known, place) in &mut self.state().known {
            if known.folder.is_still(folder)? {
                met = true;
                if same_folder(&known.source, source) {
                    *place = Some(relative.to_owned());
                }
            }
        }
        Ok(met)
    }
}

fn parts(path: &Path) -> Vec<String> {
    native_components(&path.to_string_lossy())
}

fn same_folder(left: &Path, right: &Path) -> bool {
    let (left, right) = (parts(left), parts(right));
    left.len() == right.len() && components_start_with(&left, &right)
}

pub(crate) fn is_gone(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

/// Lets a test exchange folders at an exact step of a scan.
#[cfg(test)]
pub(crate) mod hook {
    use std::{cell::RefCell, path::Path};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Step {
        /// The walk is about to ask which folder this is.
        Walk,
        /// A protected read is about to open this path.
        Open,
    }
    type Hook = Box<dyn FnMut(Step, &Path)>;
    thread_local! {
        static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
    }

    pub(crate) fn at(step: Step, path: &Path) {
        HOOK.with_borrow_mut(|hook| {
            if let Some(hook) = hook {
                hook(step, path);
            }
        });
    }

    /// Run `work` while every step on this thread calls `hook`.
    pub(crate) fn with<T>(hook: impl FnMut(Step, &Path) + 'static, work: impl FnOnce() -> T) -> T {
        struct Clear;
        impl Drop for Clear {
            fn drop(&mut self) {
                HOOK.with_borrow_mut(Option::take);
            }
        }
        HOOK.with_borrow_mut(|open| *open = Some(Box::new(hook)));
        let _clear = Clear;
        work()
    }
}

#[cfg(test)]
mod tests;

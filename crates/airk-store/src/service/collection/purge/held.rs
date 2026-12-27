// SPDX-License-Identifier: Apache-2.0
//! The directories of one removal turn, held open from before their inventory.
use super::*;
use crate::store_fs::{SetupDirectory, file_identity};
use std::collections::BTreeMap;

/// Every entry is deleted through a directory that was open before its inventory
/// and that its path still named after it. A directory that takes the place of
/// one of them later has the same path and is never touched. The same holds for a
/// file: it is deleted only while it is the file that the inventory saw.
pub(crate) struct HeldDirectories {
    collection: PathBuf,
    directories: BTreeMap<PathBuf, SetupDirectory>,
    files: BTreeMap<PathBuf, (u64, u64)>,
}

impl HeldDirectories {
    /// `None` if the collection directory does not exist.
    pub(super) fn open(registration: &ProjectRegistration) -> Result<Option<Self>> {
        let directory = Path::new(&registration.data_root)
            .join("collections-1.4")
            .join(&registration.collection);
        Self::open_collection(&directory)
    }

    pub(in crate::service::collection) fn open_collection(
        directory: &Path,
    ) -> Result<Option<Self>> {
        let namespace = directory.parent().context("removal namespace missing")?;
        let collection = directory
            .file_name()
            .context("removed collection name missing")?;
        crate::managed_collection::validate_ancestors(directory)?;
        match fs::symlink_metadata(directory) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
            Ok(_) => ensure!(
                plain(directory)?.is_dir(),
                "invalid removed collection directory"
            ),
        }
        let namespace = namespace.canonicalize()?;
        let mut held = Self {
            collection: namespace.join(collection),
            directories: BTreeMap::new(),
            files: BTreeMap::new(),
        };
        held.directories.insert(
            namespace.clone(),
            SetupDirectory::open_canonical(&namespace)?,
        );
        held.hold(&held.collection.clone())?;
        Ok(Some(held))
    }

    pub(crate) fn collection(&self) -> &Path {
        &self.collection
    }

    /// Opens a child of a held directory.
    pub(in crate::service::collection) fn hold(&mut self, path: &Path) -> Result<()> {
        let (parent, name) = self.entry(path)?;
        let opened = parent.open_dir(name)?;
        self.directories.insert(path.to_path_buf(), opened);
        Ok(())
    }

    /// Whether every path still names the directory that is held for it.
    pub(crate) fn check(&self) -> Result<()> {
        for (path, held) in &self.directories {
            ensure!(
                SetupDirectory::open_canonical(path)?.identity()? == held.identity()?,
                "removal directory changed: {}",
                path.display()
            );
        }
        Ok(())
    }

    /// Records which file an inventory found under this name.
    pub(in crate::service::collection) fn found(&mut self, path: &Path) -> Result<()> {
        let (parent, name) = self.entry(path)?;
        let identity = file_identity(&parent.open_entry(name)?)?;
        self.files.insert(path.to_path_buf(), identity);
        Ok(())
    }

    /// Refuse linked retired recorder metadata before other removal effects.
    pub(super) fn preflight_retired_usage_lock(&mut self) -> Result<()> {
        let path = self.collection().join("usage.lock");
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                ensure!(plain(&path)?.is_file(), "invalid removal metadata");
                self.found(&path)?;
                self.check()
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    pub(in crate::service::collection) fn remove_file(&self, path: &Path) -> Result<()> {
        let (parent, name) = self.entry(path)?;
        let present = parent.open_entry(name)?;
        ensure!(
            self.files.get(path) == Some(&file_identity(&present)?),
            "removal file changed: {}",
            path.display()
        );
        parent.remove_file_if_identity(name, &present)
    }

    /// Removes a held directory that has become empty.
    pub(in crate::service::collection) fn remove_directory(&mut self, path: &Path) -> Result<()> {
        let owned = self
            .directories
            .remove(path)
            .context("removal directory is not held")?;
        let (parent, name) = self.entry(path)?;
        parent.unlink_empty_dir_if_identity(name, &owned)
    }

    pub(in crate::service::collection) fn sync(&self, path: &Path) -> Result<()> {
        self.directories
            .get(path)
            .context("removal directory is not held")?
            .sync()
    }

    fn entry<'a>(&'a self, path: &'a Path) -> Result<(&'a SetupDirectory, &'a std::ffi::OsStr)> {
        let parent = path.parent().context("removal entry without a parent")?;
        Ok((
            self.directories
                .get(parent)
                .context("removal directory is not held")?,
            path.file_name().context("removal entry without a name")?,
        ))
    }
}

/// A test runs this between the steps of a turn, to change what is on the disk
/// or to stop the turn there.
#[cfg(test)]
pub(crate) type Observer = Box<dyn FnMut(&'static str, &Path) -> Result<()>>;
#[cfg(test)]
thread_local! {
    pub(crate) static STEPS: std::cell::RefCell<Option<Observer>> =
        const { std::cell::RefCell::new(None) };
}
pub(crate) fn reached(_step: &'static str, _path: &Path) -> Result<()> {
    #[cfg(test)]
    if let Some(mut observer) = STEPS.take() {
        let result = observer(_step, _path);
        STEPS.set(Some(observer));
        return result;
    }
    Ok(())
}

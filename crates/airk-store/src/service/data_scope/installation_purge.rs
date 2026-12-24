// SPDX-License-Identifier: Apache-2.0
//! Selective index storage disposal for an admitted installation removal.
use super::*;
use crate::{
    quota::clean_break_inventory,
    service::{
        EmbeddingLease, ProjectLease, ServiceLease, SourceWatchLease, collection::Collection,
    },
    store_fs::{SetupDirectory, SetupFileMode},
};
use airk_core::service::ProjectRegistration;
use std::ffi::OsStr;

pub struct InstallationStoragePurge {
    pub removed: usize,
    pub preserved: Vec<PathBuf>,
}

/// Retire exact in-root storage while the caller retains setup exclusion.
/// Report other entries without descending into unproved directories.
pub fn purge_installation_storage(
    pinned: &File,
    data: &Path,
    control: Option<&Path>,
) -> Result<InstallationStoragePurge> {
    let root = SetupDirectory::from_file(pinned.try_clone()?)?;
    let named = SetupDirectory::open_canonical(data)?;
    ensure!(
        root.identity()? == named.identity()?,
        "purge data root changed"
    );
    let mut result = InstallationStoragePurge {
        removed: 0,
        preserved: Vec::new(),
    };
    let Some(control) = control else {
        for entry in root.entries()? {
            result.preserved.push(data.join(entry?));
        }
        return Ok(result);
    };
    let _service = ServiceLease::acquire(control)?;
    let _source = SourceWatchLease::acquire(control)?;
    let _embedding = EmbeddingLease::acquire(control)?;
    let registry = crate::service::registry::ServiceRegistry::open_saved(control)?;
    let namespace = registry.incarnation()?;
    let registrations = registry
        .bindings()?
        .into_iter()
        .map(|binding| {
            registry
                .retained_project(binding)
                .map(|project| project.registration)
        })
        .collect::<Result<Vec<_>>>()?;
    drop(registry);
    let scope = PurgeScope {
        control,
        namespace,
        registrations: &registrations,
        device: root.identity()?.0,
    };
    scope.visit(&root, data, &mut result, 0)?;
    result.preserved.sort();
    Ok(result)
}

struct PurgeScope<'a> {
    control: &'a Path,
    namespace: Incarnation,
    registrations: &'a [ProjectRegistration],
    device: u64,
}

impl PurgeScope<'_> {
    fn has_owner(&self, root: &SetupDirectory, path: &Path) -> Result<bool> {
        let bytes = initial_owner_bytes(path, self.control, self.namespace)?;
        Ok(root
            .read_file(OsStr::new(OWNER), MAX_BYTES)
            .is_ok_and(|actual| actual == bytes))
    }

    fn visit(
        &self,
        root: &SetupDirectory,
        path: &Path,
        result: &mut InstallationStoragePurge,
        depth: usize,
    ) -> Result<bool> {
        let owns_storage = self.has_owner(root, path)?;
        let mut metadata = Vec::new();
        for name in root.entries()? {
            let name = name?;
            let child_path = path.join(&name);
            if owns_storage
                && name.to_str().is_some_and(|text| {
                    matches!(
                        text,
                        OWNER
                            | PART
                            | LOCK
                            | ".lifecycle-1.4.lock"
                            | "usage-quota.lock"
                            | ".quota-1.4"
                            | "collections-1.4"
                    )
                })
            {
                metadata.push(name);
                continue;
            }
            if depth < 16
                && child_path
                    .to_str()
                    .is_some_and(|text| text.len() <= 4096 && !text.chars().any(char::is_control))
                && let Ok(child) = root.open_dir(&name)
                && child.identity()?.0 == self.device
                && (self
                    .registrations
                    .iter()
                    .any(|row| Path::new(&row.data_root).starts_with(&child_path))
                    || self.has_owner(&child, &child_path)?)
            {
                if self.visit(&child, &child_path, result, depth + 1)? {
                    remove_empty(root, &name, &child, result)?;
                }
            } else {
                result.preserved.push(child_path);
            }
        }
        if owns_storage {
            self.remove_metadata(root, path, metadata, result)?;
        }
        Ok(owns_storage)
    }

    fn remove_metadata(
        &self,
        root: &SetupDirectory,
        path: &Path,
        names: Vec<std::ffi::OsString>,
        result: &mut InstallationStoragePurge,
    ) -> Result<()> {
        let collections = OsStr::new("collections-1.4");
        if names.iter().any(|name| name == collections)
            && !self.remove_collections(root, path, result)?
        {
            for name in names.iter().filter(|name| *name != collections) {
                result.preserved.push(path.join(name));
            }
            return Ok(());
        }

        // Canonical writers use this shared lifecycle advisory. Hold it
        // through disposal of the exact metadata records, with the owner last.
        let lifecycle_name = OsStr::new(".lifecycle-1.4.lock");
        let lifecycle = if names.iter().any(|name| name == lifecycle_name) {
            let file = root
                .open_file(lifecycle_name, SetupFileMode::ReadWrite)
                .and_then(|file| Ok((file.metadata()?.len() == 0).then_some(file)));
            let Ok(Some(file)) = file else {
                result.preserved.extend(
                    names
                        .iter()
                        .filter(|name| *name != collections)
                        .map(|name| path.join(name)),
                );
                return Ok(());
            };
            file.try_lock()
                .context("index storage still has a live writer")?;
            Some(file)
        } else {
            None
        };
        let quota = OsStr::new(".quota-1.4");
        if names.iter().any(|name| name == quota) && !self.remove_quota(root, path, result)? {
            for name in names
                .iter()
                .filter(|name| *name != quota && *name != collections)
            {
                result.preserved.push(path.join(name));
            }
            return Ok(());
        }
        let owner_bytes = initial_owner_bytes(path, self.control, self.namespace)?;
        for name in [PART, LOCK, "usage-quota.lock", OWNER] {
            let name = OsStr::new(name);
            if !names.iter().any(|entry| entry == name) {
                continue;
            }
            let file = root.open_file(name, SetupFileMode::ReadWrite);
            let approved = file.and_then(|file| {
                let matched = if name == OWNER || name == PART {
                    let mut bytes = Vec::new();
                    (&file).take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
                    if name == OWNER {
                        bytes == owner_bytes
                    } else {
                        owner_bytes.starts_with(&bytes)
                    }
                } else {
                    file.metadata()?.len() == 0
                };
                Ok(matched.then_some(file))
            });
            if let Ok(Some(file)) = approved {
                if name != OWNER && name != PART {
                    file.try_lock()
                        .context("index metadata still has a live writer")?;
                }
                root.unlink_file_if_identity(name, &file)?;
                result.removed += 1;
            } else {
                result.preserved.push(path.join(name));
            }
        }
        if let Some(file) = lifecycle {
            root.unlink_file_if_identity(lifecycle_name, &file)?;
            result.removed += 1;
        }
        Ok(())
    }

    fn remove_collections(
        &self,
        root: &SetupDirectory,
        path: &Path,
        result: &mut InstallationStoragePurge,
    ) -> Result<bool> {
        let name = OsStr::new("collections-1.4");
        let location = path.join(name);
        let Ok(collections) = root.open_dir(name) else {
            result.preserved.push(location);
            return Ok(false);
        };
        if collections.identity()?.0 != self.device {
            result.preserved.push(location);
            return Ok(false);
        }
        for name in collections.entries()? {
            let name = name?;
            if name == ".writer-locks" {
                continue;
            }
            let collection = location.join(&name);
            let registration = self.registrations.iter().find(|row| {
                Path::new(&row.data_root) == path && name == OsStr::new(&row.collection)
            });
            let Some(registration) = registration else {
                result.preserved.push(collection);
                continue;
            };
            if collections
                .open_dir(&name)
                .and_then(|child| child.identity())
                .ok()
                .is_none_or(|identity| identity.0 != self.device)
            {
                result.preserved.push(collection);
                continue;
            }
            let lease = ProjectLease::acquire(self.control, registration.binding)?;
            for turn in 0..128 {
                match Collection::purge_for_clean_break_turn(registration, &lease) {
                    Ok(true) => {
                        result.removed += 1;
                        break;
                    }
                    Ok(false) => ensure!(
                        turn < 127,
                        "index disposal did not settle at {}",
                        collection.display()
                    ),
                    Err(error) if error.chain().any(|cause| cause.is::<std::io::Error>()) => {
                        return Err(error);
                    }
                    Err(_) => {
                        result.preserved.push(collection);
                        break;
                    }
                }
            }
        }

        let name_locks = OsStr::new(".writer-locks");
        if let Ok(writers) = collections.open_dir(name_locks)
            && writers.identity()?.0 == self.device
        {
            for name in writers.entries()? {
                let name = name?;
                let file = name
                    .to_str()
                    .filter(|text| crate::validate_collection(text).is_ok())
                    .and_then(|_| writers.open_file(&name, SetupFileMode::ReadWrite).ok());
                if let Some(file) =
                    file.filter(|file| file.metadata().is_ok_and(|meta| meta.len() == 0))
                {
                    file.try_lock()
                        .context("index writer still holds its advisory")?;
                    writers.unlink_file_if_identity(&name, &file)?;
                    result.removed += 1;
                } else {
                    result.preserved.push(location.join(name_locks).join(name));
                }
            }
            remove_empty(&collections, name_locks, &writers, result)?;
        } else if collections
            .entries()?
            .any(|entry| entry.is_ok_and(|name| name == name_locks))
        {
            result.preserved.push(location.join(name_locks));
        }
        remove_empty(root, name, &collections, result)
    }

    fn remove_quota(
        &self,
        root: &SetupDirectory,
        path: &Path,
        result: &mut InstallationStoragePurge,
    ) -> Result<bool> {
        let Ok(mut inventory) = clean_break_inventory(root, path, self.registrations) else {
            result.preserved.push(path.join(".quota-1.4"));
            return Ok(false);
        };
        // The existing census verifies canonical quota records and retention
        // rules. Each unlink still opens a regular single-linked leaf.
        for (relative, maximum, locked) in inventory.files {
            let parent = self.directory(root, &relative[..relative.len() - 1])?;
            let name = OsStr::new(relative.last().context("quota record name missing")?);
            let file = parent.open_file(
                name,
                if locked {
                    SetupFileMode::ReadWrite
                } else {
                    SetupFileMode::Read
                },
            )?;
            ensure!(
                file.metadata()?.len() <= maximum,
                "index quota record changed"
            );
            if locked {
                file.try_lock()
                    .context("index quota still has a live writer")?;
            }
            parent.unlink_file_if_identity(name, &file)?;
            result.removed += 1;
        }
        inventory
            .directories
            .sort_by_key(|path| std::cmp::Reverse(path.len()));
        for relative in inventory.directories {
            let parent = self.directory(root, &relative[..relative.len() - 1])?;
            let name = OsStr::new(relative.last().context("quota directory name missing")?);
            let child = parent.open_dir(name)?;
            if !remove_empty(&parent, name, &child, result)? {
                result
                    .preserved
                    .push(path.join(relative.iter().collect::<PathBuf>()));
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn directory(&self, root: &SetupDirectory, relative: &[String]) -> Result<SetupDirectory> {
        let mut directory = root.try_clone()?;
        for name in relative {
            directory = directory.open_dir(OsStr::new(name))?;
            ensure!(
                directory.identity()?.0 == self.device,
                "index storage crosses a filesystem"
            );
        }
        Ok(directory)
    }
}

fn remove_empty(
    parent: &SetupDirectory,
    name: &OsStr,
    directory: &SetupDirectory,
    result: &mut InstallationStoragePurge,
) -> Result<bool> {
    if directory.entries()?.next().transpose()?.is_some() {
        return Ok(false);
    }
    parent.unlink_empty_dir_if_identity(name, directory)?;
    result.removed += 1;
    Ok(true)
}

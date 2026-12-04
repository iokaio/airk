// SPDX-License-Identifier: Apache-2.0
//! Windows folders used for Workbench client discovery and account probes.
use airk_process::user_folders::{KnownFolder, known_folder};
use std::path::{Path, PathBuf};

#[cfg(all(debug_assertions, feature = "test-support"))]
const FIXTURE_PREFIX: &str = "airk-workbench-known-folders-";

#[cfg(all(debug_assertions, feature = "test-support"))]
fn fixture_root() -> Option<PathBuf> {
    std::env::var_os("AIRK_TEST_WORKBENCH_KNOWN_FOLDERS").map(PathBuf::from)
}

#[cfg(all(debug_assertions, feature = "test-support"))]
pub(super) fn fixture_active() -> bool {
    fixture_root().is_some()
}

pub(super) fn folder_path(folder: KnownFolder) -> Option<PathBuf> {
    resolve_folder(
        folder,
        #[cfg(all(debug_assertions, feature = "test-support"))]
        fixture_root().as_deref(),
        |folder| known_folder(folder).ok(),
    )
}

fn resolve_folder(
    folder: KnownFolder,
    #[cfg(all(debug_assertions, feature = "test-support"))] fixture: Option<&Path>,
    native: impl FnOnce(KnownFolder) -> Option<PathBuf>,
) -> Option<PathBuf> {
    #[cfg(all(debug_assertions, feature = "test-support"))]
    if let Some(root) = fixture {
        return fixture_folder(root, folder);
    }
    native(folder)
}

#[cfg(all(debug_assertions, feature = "test-support"))]
fn fixture_folder(root: &Path, folder: KnownFolder) -> Option<PathBuf> {
    use airk_process::directory::OpenedDirectory;

    if root.parent()? != std::env::temp_dir()
        || !root.file_name()?.to_str()?.starts_with(FIXTURE_PREFIX)
    {
        return None;
    }
    let path = root.join(match folder {
        KnownFolder::Profile => "profile",
        KnownFolder::LocalAppData => "local",
        KnownFolder::RoamingAppData => "roaming",
    });
    let _directory = OpenedDirectory::open(&path).ok()?;
    path.canonicalize().ok()
}

pub(super) fn executable(folder: KnownFolder, relative: &str) -> Option<PathBuf> {
    let candidate = folder_path(folder)?.join(Path::new(relative));
    #[cfg(all(debug_assertions, feature = "test-support"))]
    let _parent = if fixture_active() {
        use airk_process::directory::OpenedDirectory;
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

        let parent = OpenedDirectory::open(candidate.parent()?).ok()?;
        if candidate.symlink_metadata().ok()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return None;
        }
        Some(parent)
    } else {
        None
    };
    let path = candidate.canonicalize().ok()?;
    path.is_file().then_some(path)
}

#[cfg(all(test, debug_assertions, feature = "test-support"))]
mod tests {
    use super::*;

    #[test]
    fn fixture_folders_never_consult_native_profile_classes() {
        let root = tempfile::Builder::new()
            .prefix(FIXTURE_PREFIX)
            .tempdir()
            .unwrap();
        let refuse_native = |folder| panic!("consulted native profile class {folder:?}");
        for (folder, name) in [
            (KnownFolder::Profile, "profile"),
            (KnownFolder::LocalAppData, "local"),
            (KnownFolder::RoamingAppData, "roaming"),
        ] {
            assert_eq!(
                resolve_folder(folder, Some(root.path()), refuse_native),
                None
            );
            assert_eq!(
                resolve_folder(folder, Some(Path::new(".")), refuse_native),
                None
            );
            let path = root.path().join(name);
            std::fs::create_dir(&path).unwrap();
            assert_eq!(
                resolve_folder(folder, Some(root.path()), refuse_native),
                Some(path.canonicalize().unwrap())
            );
        }
    }
}

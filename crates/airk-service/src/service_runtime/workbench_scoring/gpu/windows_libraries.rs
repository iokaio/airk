// SPDX-License-Identifier: Apache-2.0
//! Admit the user-installed CUDA libraries without searching the working directory.

use airk_core::workbench_scoring::ReadRefusal;
use airk_ipc::endpoint::require_trusted_library_handle;
use airk_process::directory::OpenedDirectory;
use std::{ffi::OsStr, fs::File, os::windows::ffi::OsStrExt};
use windows_sys::Win32::System::LibraryLoader::{
    AddDllDirectory, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, RemoveDllDirectory, SetDefaultDllDirectories,
};

struct Directory {
    _root: OpenedDirectory,
    cookie: *mut std::ffi::c_void,
}

// SAFETY: the cookie names a process-wide loader entry. Windows permits
// removal on another thread and the pinned file handles are Send.
unsafe impl Send for Directory {}

impl Drop for Directory {
    fn drop(&mut self) {
        // SAFETY: every admitted directory owns one process loader cookie.
        unsafe { RemoveDllDirectory(self.cookie) };
    }
}

pub(super) struct VendorSearch {
    _directories: Vec<Directory>,
    _markers: Vec<File>,
}

impl VendorSearch {
    pub(super) fn admit() -> Result<Self, ReadRefusal> {
        let path = std::env::var_os("PATH").ok_or(ReadRefusal::ProviderUnavailable)?;
        let mut roots = Vec::new();
        let mut markers = Vec::new();
        for marker in ["cudart64_12.dll", "cudnn64_9.dll"] {
            let (path, directory, file) = std::env::split_paths(&path)
                .filter(|path| path.is_absolute())
                .find_map(|path| {
                    let directory = OpenedDirectory::open(&path).ok()?;
                    require_trusted_library_handle(directory.as_file()).ok()?;
                    let file = directory.open_regular_file(OsStr::new(marker)).ok()?;
                    require_trusted_library_handle(&file).ok()?;
                    Some((path, directory, file))
                })
                .ok_or(ReadRefusal::ProviderUnavailable)?;
            if !roots.iter().any(|(root, _)| *root == path) {
                roots.push((path, directory));
            }
            markers.push(file);
        }
        // SAFETY: ordinary process DLL search is narrowed to the application,
        // System32 and explicitly admitted paths. The cwd and PATH are absent.
        if unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) } == 0 {
            return Err(ReadRefusal::ProviderUnavailable);
        }
        let mut directories = Vec::with_capacity(roots.len());
        for (path, root) in roots {
            let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: the protected, pinned directory is an absolute Windows path
            // and the terminated string lives through this call.
            let cookie = unsafe { AddDllDirectory(wide.as_ptr()) };
            if cookie.is_null() {
                return Err(ReadRefusal::ProviderUnavailable);
            }
            directories.push(Directory {
                _root: root,
                cookie,
            });
        }
        Ok(Self {
            _directories: directories,
            _markers: markers,
        })
    }
}

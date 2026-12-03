// SPDX-License-Identifier: Apache-2.0

use airk_core::{identity::Sha256Digest, workbench_scoring::FilePin};
use airk_process::directory::{OpenedDirectory, identity};
use anyhow::{Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, Metadata},
    io::{Read, Seek},
    path::{Component, Path},
};

/// A descriptor-relative file and the directory chain that admitted it.
pub(super) struct HeldFile {
    directory: OpenedDirectory,
    file: File,
    before: Metadata,
}

impl HeldFile {
    pub(super) fn open(root: &OpenedDirectory, path: &Path, executable: bool) -> Result<Self> {
        let mut components = path.components();
        let mut directory = root.clone();
        loop {
            let Some(Component::Normal(name)) = components.next() else {
                bail!("qualification paths must be relative to the held runtime root");
            };
            if components.as_path().as_os_str().is_empty() {
                let file = if executable {
                    directory.open_executable(name)?
                } else {
                    directory.open_regular_file(name)?
                };
                let before = file.metadata()?;
                return Ok(Self {
                    directory,
                    file,
                    before,
                });
            }
            directory = directory.open_child(name)?;
        }
    }

    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    pub(super) fn observed_len(&self) -> u64 {
        self.before.len()
    }

    pub(super) fn bytes(&mut self, limit: u64) -> Result<Vec<u8>> {
        ensure!(
            (1..=limit).contains(&self.before.len()),
            "qualification file exceeds size bound"
        );
        let mut bytes = Vec::new();
        self.file.by_ref().take(limit + 1).read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() as u64 == self.before.len(),
            "qualification file changed during read"
        );
        Ok(bytes)
    }

    pub(super) fn authenticate(&mut self, expected: &FilePin, running: bool) -> Result<()> {
        if running {
            platform::match_main_image(&self.file)?;
        }
        ensure!(
            self.before.len() == expected.bytes,
            "native image length differs"
        );
        let mut reader = self.file.by_ref().take(expected.bytes);
        let mut digest = Sha256::new();
        let read = std::io::copy(&mut reader, &mut digest)?;
        ensure!(
            read == expected.bytes
                && Sha256Digest::from_bytes(digest.finalize().into()) == expected.sha256,
            "native image digest differs"
        );
        if running {
            platform::match_main_image(&self.file)?;
        }
        self.file.rewind()?;
        Ok(())
    }

    pub(super) fn recheck(
        &self,
        root: &OpenedDirectory,
        path: &Path,
        executable: bool,
    ) -> Result<()> {
        let again = Self::open(root, path, executable)?;
        ensure!(
            self.directory.identity()? == again.directory.identity()?
                && identity(&self.file)? == identity(&again.file)?
                && same_metadata(&self.before, &self.file.metadata()?)?
                && same_metadata(&self.before, &again.before)?,
            "held qualification file or directory changed"
        );
        Ok(())
    }
}

fn same_metadata(before: &Metadata, after: &Metadata) -> Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (before.ctime(), before.ctime_nsec(), before.nlink())
            != (after.ctime(), after.ctime_nsec(), after.nlink())
        {
            return Ok(false);
        }
    }
    Ok(before.len() == after.len() && before.modified()? == after.modified()?)
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use anyhow::Context;

    pub(super) fn match_main_image(file: &File) -> Result<()> {
        let running =
            File::open("/proc/self/exe").context("kernel running-image descriptor unavailable")?;
        ensure!(
            identity(&running)? == identity(file)?,
            "running image is a different Unix object"
        );
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::{Foundation::HANDLE, System::Threading::GetCurrentProcess};

    const PROCESS_IMAGE_FILE_MAPPING: u32 = 44;

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryInformationProcess(
            process: HANDLE,
            information_class: u32,
            information: *const HANDLE,
            information_length: u32,
            return_length: *mut u32,
        ) -> i32;
    }

    pub(super) fn match_main_image(file: &File) -> Result<()> {
        let candidate = file.as_raw_handle();
        // SAFETY: Class 44 takes one live executable file handle by reference.
        // The current-process pseudo-handle and the file remain live throughout.
        let status = unsafe {
            NtQueryInformationProcess(
                GetCurrentProcess(),
                PROCESS_IMAGE_FILE_MAPPING,
                &candidate,
                size_of::<HANDLE>() as u32,
                std::ptr::null_mut(),
            )
        };
        ensure!(
            status == 0,
            "Windows image mapping did not accept held file (NTSTATUS {status:#010x})"
        );
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use airk_process::directory::ObjectIdentity;
    use std::mem::MaybeUninit;

    const PROC_PIDREGIONPATHINFO: i32 = 8;

    #[repr(C)]
    struct RegionInfo {
        protection: u32,
        maximum_protection: u32,
        inheritance: u32,
        flags: u32,
        offset: u64,
        counters: [u32; 14],
        address: u64,
        size: u64,
    }

    #[repr(C)]
    struct RegionWithPath {
        region: RegionInfo,
        vnode: libc::vnode_info_path,
    }

    unsafe extern "C" {
        static _mh_execute_header: u8;
    }

    pub(super) fn match_main_image(file: &File) -> Result<()> {
        let address = (&raw const _mh_execute_header) as u64;
        let mut region = MaybeUninit::<RegionWithPath>::uninit();
        let size = size_of::<RegionWithPath>() as i32;
        // SAFETY: The Mach-O executable header resides in this process. The
        // buffer matches proc_regionwithpathinfo from the matching Darwin ABI.
        let count = unsafe {
            libc::proc_pidinfo(
                libc::getpid(),
                PROC_PIDREGIONPATHINFO,
                address,
                region.as_mut_ptr().cast(),
                size,
            )
        };
        ensure!(
            count == size,
            "macOS executable region could not be witnessed"
        );
        // SAFETY: proc_pidinfo reported initialization of the entire structure.
        let region = unsafe { region.assume_init() };
        ensure!(
            address
                .checked_sub(region.region.address)
                .is_some_and(|offset| offset < region.region.size),
            "macOS returned a different mapped region"
        );
        let stat = region.vnode.vip_vi.vi_stat;
        ensure!(
            stat.vst_ino != 0
                && identity(file)?
                    == ObjectIdentity::Unix {
                        device: stat.vst_dev as libc::dev_t as u64,
                        inode: stat.vst_ino,
                    },
            "running image is a different macOS vnode"
        );
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
mod platform {
    use super::*;

    pub(super) fn match_main_image(_: &File) -> Result<()> {
        bail!("running-image witness unavailable on this platform")
    }
}

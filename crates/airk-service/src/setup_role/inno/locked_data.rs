// SPDX-License-Identifier: Apache-2.0
//! Verify the Inno uninstall log through the wrapper's own live file object.
use super::*;
use airk_process::{client_owner, directory};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{DuplicateHandle, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HANDLE},
    Storage::FileSystem::{FILE_GENERIC_READ, FILE_TYPE_DISK, FILE_WRITE_DATA, GetFileType},
    System::{
        Diagnostics::{
            Debug::ReadProcessMemory,
            ProcessSnapshotting::{
                HPSS, HPSSWALK, PSS_CAPTURE_HANDLE_BASIC_INFORMATION, PSS_CAPTURE_HANDLES,
                PSS_HANDLE_ENTRY, PSS_HANDLE_HAVE_BASIC_INFORMATION, PSS_WALK_HANDLES,
                PssCaptureSnapshot, PssFreeSnapshot, PssWalkMarkerCreate, PssWalkMarkerFree,
                PssWalkSnapshot,
            },
        },
        Memory::{
            CreateFileMappingW, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
            PAGE_READONLY, UnmapViewOfFile,
        },
        Threading::GetCurrentProcess,
    },
};

pub(super) fn verify_inno(metadata: &File, handoff: &InnoHandoff) -> Result<()> {
    let launcher = client_owner::observe()?;
    let process = launcher.windows_direct_launcher_for_inspection()?;
    let image = launcher.windows_direct_launcher_image()?;
    ensure!(
        files::digest_file(&image)? == (handoff.uninstaller.sha256, handoff.uninstaller.bytes),
        "inno_custody_unverified: the direct launcher is not the original uninstaller"
    );
    verify_from_process(process.as_raw_handle(), metadata, &handoff.data)?;
    ensure!(
        !launcher.exited(),
        "inno_custody_unverified: the original uninstaller exited during cleanup"
    );
    Ok(())
}

pub(in crate::setup_role) fn verify_from_process(
    process: HANDLE,
    metadata: &File,
    expected: &Executable,
) -> Result<()> {
    let actual = directory::identity(metadata)?;
    let mut handles = null_mut();
    // SAFETY: process is live and the output pointer is valid. Capture only
    // handle facts, without reading the launcher's memory or object names.
    status(unsafe {
        PssCaptureSnapshot(
            process,
            PSS_CAPTURE_HANDLES | PSS_CAPTURE_HANDLE_BASIC_INFORMATION,
            0,
            &mut handles,
        )
    })?;
    let handles = Snapshot(handles);
    let mut cursor = null_mut();
    // SAFETY: default allocator and writable marker output.
    status(unsafe { PssWalkMarkerCreate(null(), &mut cursor) })?;
    let cursor = Marker(cursor);
    for _ in 0..8192 {
        let mut entry = PSS_HANDLE_ENTRY::default();
        // SAFETY: live snapshot and marker with exact writable entry storage.
        let next = unsafe {
            PssWalkSnapshot(
                handles.0,
                PSS_WALK_HANDLES,
                cursor.0,
                (&mut entry as *mut PSS_HANDLE_ENTRY).cast(),
                mem::size_of::<PSS_HANDLE_ENTRY>() as u32,
            )
        };
        if next == ERROR_NO_MORE_ITEMS {
            bail!("inno_custody_unverified: the original uninstaller does not hold its DAT");
        }
        status(next)?;
        let read_write = FILE_GENERIC_READ | FILE_WRITE_DATA;
        if entry.Flags & PSS_HANDLE_HAVE_BASIC_INFORMATION == 0
            || entry.GrantedAccess & read_write != read_write
        {
            continue;
        }
        let mut handle = null_mut();
        // SAFETY: snapshot handle values belong to this retained process.
        // Request only read access and leave the source handle untouched.
        if unsafe {
            DuplicateHandle(
                process,
                entry.Handle,
                GetCurrentProcess(),
                &mut handle,
                FILE_GENERIC_READ,
                0,
                0,
            )
        } == 0
        {
            continue;
        }
        // SAFETY: successful duplication returned an owned handle. Check its
        // type and file identity again, since handle numbers can be reused.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        if unsafe { GetFileType(handle.as_raw_handle()) } != FILE_TYPE_DISK {
            continue;
        }
        let file = File::from(handle);
        if directory::identity(&file).ok() == Some(actual) {
            return verify_bytes(&file, expected);
        }
    }
    bail!("inno_custody_unverified: uninstaller handle inventory exceeds its bound")
}

fn verify_bytes(file: &File, expected: &Executable) -> Result<()> {
    ensure!(
        file.metadata()?.len() == expected.bytes,
        "inno_custody_unverified: finalized uninstaller files changed"
    );
    let length = usize::try_from(expected.bytes)?;
    ensure!(
        length != 0 && length <= isize::MAX as usize,
        "inno_custody_unverified: invalid uninstall log length"
    );
    // SAFETY: create an unnamed read-only mapping of the live DAT. Its
    // exclusive handle stays open in Inno, which waits for our program.
    // Mapping does not reposition Inno's shared file cursor.
    let mapping =
        unsafe { CreateFileMappingW(file.as_raw_handle(), null(), PAGE_READONLY, 0, 0, null()) };
    if mapping.is_null() {
        return Err(io::Error::last_os_error()).context("could not map the original Inno DAT");
    }
    // SAFETY: successful creation returned a new owned section handle.
    let mapping = unsafe { OwnedHandle::from_raw_handle(mapping) };
    // SAFETY: the read-only view is bounded to the verified file length.
    let view = unsafe { MapViewOfFile(mapping.as_raw_handle(), FILE_MAP_READ, 0, 0, length) };
    if view.Value.is_null() {
        return Err(io::Error::last_os_error()).context("could not read the original Inno DAT");
    }
    let view = View(view);
    let mut hash = Sha256::new();
    let mut buffer = vec![0_u8; length.min(64 * 1024)];
    for offset in (0..length).step_by(buffer.len()) {
        let size = buffer.len().min(length - offset);
        let mut read = 0;
        // SAFETY: the mapped range is live and the destination is owned.
        // Copy through the kernel so a mapped file is never borrowed as an
        // immutable Rust slice before its contents have been authenticated.
        let copied = unsafe {
            ReadProcessMemory(
                GetCurrentProcess(),
                view.0.Value.cast::<u8>().wrapping_add(offset).cast(),
                buffer.as_mut_ptr().cast(),
                size,
                &mut read,
            )
        };
        if copied == 0 {
            return Err(io::Error::last_os_error()).context("could not read the original Inno DAT");
        }
        ensure!(
            read == size,
            "inno_custody_unverified: short uninstall log read"
        );
        hash.update(&buffer[..size]);
    }
    ensure!(
        Sha256Digest::from_bytes(hash.finalize().into()) == expected.sha256,
        "inno_custody_unverified: finalized uninstaller files changed"
    );
    Ok(())
}

fn status(result: u32) -> io::Result<()> {
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result as i32))
    }
}

struct Snapshot(HPSS);
impl Drop for Snapshot {
    fn drop(&mut self) {
        // SAFETY: PssCaptureSnapshot placed the snapshot in this process.
        unsafe { PssFreeSnapshot(GetCurrentProcess(), self.0) };
    }
}

struct Marker(HPSSWALK);
impl Drop for Marker {
    fn drop(&mut self) {
        // SAFETY: this is the owned marker from PssWalkMarkerCreate.
        unsafe { PssWalkMarkerFree(self.0) };
    }
}

struct View(MEMORY_MAPPED_VIEW_ADDRESS);
impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: this is the live view returned by MapViewOfFile.
        unsafe { UnmapViewOfFile(self.0) };
    }
}

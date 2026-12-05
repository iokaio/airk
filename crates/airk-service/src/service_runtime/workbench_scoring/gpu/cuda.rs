// SPDX-License-Identifier: Apache-2.0
//! Optional device admission for the CUDA gte route. The driver stays loaded
//! through session lifetime and all placement checks.

use airk_core::workbench_scoring::ReadRefusal;
use std::ffi::{CStr, c_void};

#[cfg(windows)]
type Handle = windows_sys::Win32::Foundation::HMODULE;
#[cfg(target_os = "linux")]
type Handle = *mut c_void;

pub(super) struct Driver(Handle);

// SAFETY: the reference-counted native module may be used or released on
// another thread. The thread-local CUDA context never leaves probe().
unsafe impl Send for Driver {}

impl Driver {
    pub(super) fn open() -> Result<Self, ReadRefusal> {
        #[cfg(windows)]
        let handle = {
            use windows_sys::Win32::System::LibraryLoader::{
                LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
            };
            let name: Vec<u16> = "nvcuda.dll".encode_utf16().chain([0]).collect();
            // SAFETY: nul-terminated UTF-16; system-only CUDA driver search.
            unsafe {
                LoadLibraryExW(
                    name.as_ptr(),
                    std::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            }
        };
        #[cfg(target_os = "linux")]
        let handle = [
            c"/usr/lib/x86_64-linux-gnu/libcuda.so.1",
            c"/usr/lib/wsl/lib/libcuda.so.1",
            c"/usr/lib64/libcuda.so.1",
            c"/usr/lib/libcuda.so.1",
        ]
        .into_iter()
        .find_map(|path| {
            // SAFETY: hardcoded system path, nul-terminated, no chdir or loader search.
            let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            (!handle.is_null()).then_some(handle)
        })
        .unwrap_or(std::ptr::null_mut());
        if handle.is_null() {
            return Err(ReadRefusal::ProviderUnavailable);
        }
        Ok(Self(handle))
    }

    /// Read free memory on the same ordinal explicitly requested by ORT.
    pub(super) fn probe(&self, ordinal: i32) -> Result<u64, ReadRefusal> {
        type Context = *mut c_void;
        // SAFETY: all requested names and signatures are from the CUDA driver
        // API. Out-parameters live for the calls. A pushed context is always
        // popped on this thread before its primary reference is released.
        unsafe {
            let init = self.symbol::<unsafe extern "system" fn(u32) -> i32>(c"cuInit")?;
            let device_get =
                self.symbol::<unsafe extern "system" fn(*mut i32, i32) -> i32>(c"cuDeviceGet")?;
            let retain = self.symbol::<unsafe extern "system" fn(*mut Context, i32) -> i32>(
                c"cuDevicePrimaryCtxRetain",
            )?;
            let release = self
                .symbol::<unsafe extern "system" fn(i32) -> i32>(c"cuDevicePrimaryCtxRelease_v2")?;
            let push =
                self.symbol::<unsafe extern "system" fn(Context) -> i32>(c"cuCtxPushCurrent_v2")?;
            let pop = self
                .symbol::<unsafe extern "system" fn(*mut Context) -> i32>(c"cuCtxPopCurrent_v2")?;
            let memory = self.symbol::<unsafe extern "system" fn(*mut usize, *mut usize) -> i32>(
                c"cuMemGetInfo_v2",
            )?;
            status(init(0))?;
            let mut device = 0;
            status(device_get(&mut device, ordinal))?;
            let mut context = std::ptr::null_mut();
            status(retain(&mut context, device))?;
            let observed = (|| {
                status(push(context))?;
                let (mut free, mut total) = (0, 0);
                let result = memory(&mut free, &mut total);
                let mut dropped = std::ptr::null_mut();
                status(pop(&mut dropped))?;
                status(result)?;
                if dropped != context || free > total || total == 0 {
                    return Err(ReadRefusal::ProviderUnavailable);
                }
                Ok(free as u64)
            })();
            status(release(device))?;
            observed
        }
    }

    unsafe fn symbol<F: Copy>(&self, name: &CStr) -> Result<F, ReadRefusal> {
        #[cfg(windows)]
        let address = {
            use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
            // SAFETY: the admitted module is held by self and the symbol is terminated.
            unsafe { GetProcAddress(self.0, name.as_ptr().cast()) }
                .map_or(std::ptr::null(), |function| function as *const c_void)
        };
        #[cfg(target_os = "linux")]
        // SAFETY: the admitted module is held by self and the symbol is terminated.
        let address = unsafe { libc::dlsym(self.0, name.as_ptr()) }.cast_const();
        if address.is_null() || size_of::<F>() != size_of::<*const c_void>() {
            return Err(ReadRefusal::ProviderUnavailable);
        }
        // SAFETY: the caller selects the exact native signature for this symbol.
        Ok(unsafe { std::mem::transmute_copy(&address) })
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        // SAFETY: exactly one owned loader reference; subordinate native
        // contexts and the owning ORT session have already settled.
        unsafe {
            #[cfg(windows)]
            windows_sys::Win32::Foundation::FreeLibrary(self.0);
            #[cfg(target_os = "linux")]
            libc::dlclose(self.0);
        }
    }
}

fn status(code: i32) -> Result<(), ReadRefusal> {
    if code == 0 {
        Ok(())
    } else {
        Err(ReadRefusal::ProviderUnavailable)
    }
}

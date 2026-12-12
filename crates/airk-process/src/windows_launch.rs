// SPDX-License-Identifier: Apache-2.0
//! Windows command-line quoting and noninteractive process launch settings.
use std::io;

pub fn without_error_dialogs<T>(action: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            GetThreadErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
            SEM_NOOPENFILEERRORBOX, SetThreadErrorMode,
        };
        struct Restore(u32);
        impl Drop for Restore {
            fn drop(&mut self) {
                // SAFETY: restores this thread's own scalar error mode, with no output pointer.
                unsafe {
                    SetThreadErrorMode(self.0, std::ptr::null_mut());
                }
            }
        }
        // SAFETY: GetThreadErrorMode takes no pointers and observes only this thread.
        let original = unsafe { GetThreadErrorMode() };
        // SAFETY: scalar mode and no returned pointer; all prior flags are preserved.
        if unsafe {
            SetThreadErrorMode(
                original | SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        let _restore = Restore(original);
        action()
    }
    #[cfg(not(windows))]
    action()
}

pub fn windows_argument(value: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for ch in value.chars() {
        if ch == '\\' {
            slashes += 1;
            continue;
        }
        if ch == '"' {
            out.extend(std::iter::repeat_n('\\', slashes * 2 + 1));
        } else {
            out.extend(std::iter::repeat_n('\\', slashes));
        }
        slashes = 0;
        out.push(ch);
    }
    out.extend(std::iter::repeat_n('\\', slashes * 2));
    out.push('"');
    out
}

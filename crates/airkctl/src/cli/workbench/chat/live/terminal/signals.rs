// SPDX-License-Identifier: Apache-2.0
//! Request an orderly foreground shutdown without touching Rust I/O from a signal handler.
use std::{
    io,
    mem::MaybeUninit,
    sync::atomic::{AtomicBool, Ordering},
};

static EXIT: AtomicBool = AtomicBool::new(false);

extern "C" fn request_exit(_: libc::c_int) {
    EXIT.store(true, Ordering::Relaxed);
}

pub(super) struct Signals(Vec<(libc::c_int, libc::sigaction)>);

impl Signals {
    pub(super) fn install() -> io::Result<Self> {
        let mut guard = Self(Vec::with_capacity(3));
        EXIT.store(false, Ordering::Relaxed);
        // SAFETY: We initialize the handler, mask and flags before registering. Each
        // successful registration writes the previous action into a live stack slot.
        let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
        action.sa_sigaction = request_exit as *const () as usize;
        unsafe { libc::sigemptyset(&mut action.sa_mask) };
        for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
            let mut old = MaybeUninit::uninit();
            if unsafe { libc::sigaction(sig, &action, old.as_mut_ptr()) } != 0 {
                return Err(io::Error::last_os_error());
            }
            guard.0.push((sig, unsafe { old.assume_init() }));
        }
        Ok(guard)
    }
    pub(super) fn exiting(&self) -> bool {
        EXIT.load(Ordering::Relaxed)
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        for (sig, old) in self.0.iter().rev() {
            // SAFETY: Each stored value came from a successful registration for this signal.
            unsafe { libc::sigaction(*sig, old, std::ptr::null_mut()) };
        }
    }
}

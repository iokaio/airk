// SPDX-License-Identifier: Apache-2.0
//! Lower the calling thread to background priority for optional work that
//! runs beside an active agent, such as the decision 88 background hasher.
//! The change is thread-local and best effort; it reports whether it applied.

/// Windows enters background mode, which also lowers I/O and memory priority.
#[cfg(windows)]
pub fn lower_current_thread() -> bool {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
    };
    // SAFETY: the pseudo handle names the calling thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) != 0 }
}

/// Linux applies a nice value to the calling thread only.
#[cfg(target_os = "linux")]
pub fn lower_current_thread() -> bool {
    // SAFETY: gettid has no preconditions; setpriority on a thread ID
    // affects only that thread on Linux.
    unsafe {
        let tid = libc::syscall(libc::SYS_gettid) as libc::id_t;
        libc::setpriority(libc::PRIO_PROCESS, tid, 19) == 0
    }
}

/// macOS uses the background quality-of-service class.
#[cfg(target_os = "macos")]
pub fn lower_current_thread() -> bool {
    // SAFETY: applies to the calling thread only.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_BACKGROUND, 0) == 0 }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn lower_current_thread() -> bool {
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn background_thread_priority_applies_to_a_new_thread() {
        let applied = std::thread::spawn(super::lower_current_thread)
            .join()
            .unwrap();
        assert!(applied);
    }
}

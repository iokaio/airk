// SPDX-License-Identifier: Apache-2.0
//! Raw Windows named mutex creation; user/ACL policy belongs to the caller.
use std::{
    io,
    marker::PhantomData,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Security::SECURITY_ATTRIBUTES,
    System::Threading::{
        CreateMutexW, MUTEX_MODIFY_STATE, OpenMutexW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE,
        WaitForSingleObject,
    },
};

fn terminated(name: &str) -> io::Result<Vec<u16>> {
    let name = std::ffi::OsStr::new(name).encode_wide().collect::<Vec<_>>();
    if name.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "NUL in mutex name",
        ));
    }
    Ok(name.into_iter().chain(Some(0)).collect())
}

pub fn create(attributes: &SECURITY_ATTRIBUTES, name: &str) -> io::Result<OwnedHandle> {
    let name = terminated(name)?;
    // SAFETY: live native security attributes/descriptor and terminated name.
    let handle = unsafe { CreateMutexW(attributes, 0, name.as_ptr()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful CreateMutexW transfers this owned handle.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// Open a mutex that exists. `None` when nobody holds a handle to one.
pub fn open(name: &str) -> io::Result<Option<OwnedHandle>> {
    let name = terminated(name)?;
    // SAFETY: terminated name; no pointer outlives the call.
    let handle = unsafe {
        OpenMutexW(
            SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE,
            0,
            name.as_ptr(),
        )
    };
    if handle.is_null() {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND as i32) {
            Ok(None)
        } else {
            Err(error)
        };
    }
    // SAFETY: successful OpenMutexW transfers this owned handle.
    Ok(Some(unsafe { OwnedHandle::from_raw_handle(handle) }))
}

/// Ownership of a mutex by this thread, given back on drop. Windows also
/// gives it back when the thread or the process ends.
pub struct Owned {
    handle: OwnedHandle,
    /// Only the thread that owns a mutex may release it.
    _thread: PhantomData<*const ()>,
}

impl Owned {
    /// Take the mutex without waiting. `None` when another thread owns it.
    pub fn try_take(handle: OwnedHandle) -> io::Result<Option<Self>> {
        // SAFETY: the owned handle is live; a zero timeout does not block.
        match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
            // An abandoned mutex belongs to this thread now. What its last
            // owner left unfinished is the caller's question.
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Some(Self {
                handle,
                _thread: PhantomData,
            })),
            WAIT_TIMEOUT => Ok(None),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: this thread owns the mutex through this live handle.
        unsafe { ReleaseMutex(self.handle.as_raw_handle()) };
    }
}

#[cfg(test)]
#[test]
fn one_thread_owns_a_mutex_until_it_gives_it_back() {
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES as Attributes;
    let name = format!("Local\\airk-named-mutex-test-{}", std::process::id());
    // Looking creates nothing.
    assert!(open(&name).unwrap().is_none());
    assert!(open(&name).unwrap().is_none());
    let attributes = Attributes {
        nLength: std::mem::size_of::<Attributes>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 0,
    };
    let owned = Owned::try_take(create(&attributes, &name).unwrap()).unwrap();
    assert!(owned.is_some());
    let other_can_take = || {
        let name = name.clone();
        let take = move || {
            let handle = open(&name).unwrap().unwrap();
            Owned::try_take(handle).unwrap().is_some()
        };
        std::thread::spawn(take).join().unwrap()
    };
    assert!(!other_can_take());
    // A second handle keeps the mutex in place after the first owner is gone.
    let kept = open(&name).unwrap();
    drop(owned);
    assert!(other_can_take());
    drop(kept);
    assert!(open(&name).unwrap().is_none());
}

// SPDX-License-Identifier: Apache-2.0
//! Native per-user folders (split U84): the Windows Known Folders through
//! the process token and the Unix passwd home, never inherited environment
//! overrides. Moved from `airk-cli` `user_paths.rs` by
//! `scripts/dev/split_u84b_user_folders.py`; shared by the service and `airk`.
use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

/// The Known Folders AIRK resolves on Windows.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnownFolder {
    Profile,
    LocalAppData,
    RoamingAppData,
}

/// A native user directory: absolute, UTF-8, at most 4,096 bytes, no control characters.
pub fn checked(path: PathBuf) -> Result<PathBuf> {
    let text = path
        .to_str()
        .context("native user directory is not UTF-8")?;
    ensure!(
        path.is_absolute() && text.len() <= 4096 && !text.chars().any(char::is_control),
        "invalid native user directory"
    );
    Ok(path)
}

#[cfg(windows)]
pub fn known_folder(folder: KnownFolder) -> Result<PathBuf> {
    #[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
    ensure!(
        folder != KnownFolder::LocalAppData || i4_fixture_root().is_none(),
        "native LocalAppData discovery refused in an I4 fixture"
    );
    raw_known_folder(folder)
}

#[cfg(windows)]
pub fn saved_user_path() -> Option<OsString> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::{ffi::c_void, os::windows::ffi::OsStringExt, ptr};
    use windows_sys::Win32::{
        Security::{TOKEN_DUPLICATE, TOKEN_QUERY},
        System::{
            Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock},
            Threading::{GetCurrentProcess, OpenProcessToken},
        },
    };

    let mut raw_token = ptr::null_mut();
    // SAFETY: writable handle storage and the current process pseudo-handle.
    if unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY | TOKEN_DUPLICATE,
            &mut raw_token,
        )
    } == 0
    {
        return None;
    }
    // SAFETY: OpenProcessToken transferred one handle on success.
    let token = unsafe { OwnedHandle::from_raw_handle(raw_token) };

    struct Environment(*mut c_void);
    impl Drop for Environment {
        fn drop(&mut self) {
            // SAFETY: CreateEnvironmentBlock allocated this block and it is still owned here.
            unsafe { DestroyEnvironmentBlock(self.0) };
        }
    }

    let mut block = ptr::null_mut();
    // SAFETY: output storage and the same-user token live through the call. FALSE
    // requests the saved user and system environment without inherited overrides.
    if unsafe { CreateEnvironmentBlock(&mut block, token.as_raw_handle(), 0) } == 0 {
        return None;
    }
    let block = Environment(block);
    if block.0.is_null() {
        return None;
    }

    let mut cursor = block.0.cast::<u16>();
    // SAFETY: the API supplies a double-NUL-terminated UTF-16 block. The
    // iterator stops at the first empty entry and does not retain any other key.
    unsafe {
        while *cursor != 0 {
            let start = cursor;
            while *cursor != 0 {
                cursor = cursor.add(1);
            }
            let entry = std::slice::from_raw_parts(start, cursor.offset_from(start) as usize);
            if entry.len() >= 5
                && entry[..5].iter().zip(b"PATH=").all(|(&unit, &byte)| {
                    unit == u16::from(byte) || unit == u16::from(byte.to_ascii_lowercase())
                })
            {
                return Some(OsString::from_wide(&entry[5..]));
            }
            cursor = cursor.add(1);
        }
    }
    None
}

/// Trust only local disk paths for a Windows discovery probe.
#[cfg(windows)]
pub fn local_discovery_path(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

    if !path.is_absolute() {
        return false;
    }
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return false;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return false;
    };
    if components.any(|part| part == Component::ParentDir) {
        return false;
    }
    let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: an absolute root with one trailing slash and a null terminator.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 3 | 6)
}

/// Read a configured npm prefix without invoking npm or copying its credentials.
pub fn npm_prefix(home: &Path) -> Option<PathBuf> {
    use std::io::Read;

    fn absolute(value: OsString) -> Option<PathBuf> {
        checked(PathBuf::from(value)).ok()
    }

    std::env::var_os("NPM_CONFIG_PREFIX")
        .or_else(|| std::env::var_os("npm_config_prefix"))
        .and_then(absolute)
        .or_else(|| {
            const LIMIT: u64 = 64 * 1024;
            let metadata = home.join(".npmrc");
            let file = std::fs::File::open(metadata).ok()?;
            if !file.metadata().ok()?.is_file() {
                return None;
            }
            let mut bytes = Vec::new();
            file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
            if bytes.len() as u64 > LIMIT {
                return None;
            }
            let text = std::str::from_utf8(&bytes).ok()?;
            let value = text.lines().rev().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == "prefix").then(|| value.trim().trim_matches(['"', '\'']))
            })?;
            if let Some(relative) = value
                .strip_prefix("~/")
                .or_else(|| value.strip_prefix("${HOME}/"))
                .or_else(|| value.strip_prefix("${USERPROFILE}\\"))
            {
                return checked(home.join(relative)).ok();
            }
            absolute(value.into())
        })
}

/// Keep an unresponsive filesystem lookup from occupying a request thread.
/// A stuck worker retains its slot until it settles, so retries are bounded.
pub fn bounded_user_lookup<T: Send + 'static>(
    timeout: std::time::Duration,
    lookup: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    };

    const MAX_ACTIVE: usize = 8;
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    struct Slot;
    impl Drop for Slot {
        fn drop(&mut self) {
            ACTIVE.fetch_sub(1, Ordering::AcqRel);
        }
    }

    ACTIVE
        .try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
            (count < MAX_ACTIVE).then_some(count + 1)
        })
        .ok()?;
    let slot = Slot;
    let (send, receive) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("airk-user-discovery".into())
        .spawn(move || {
            let _slot = slot;
            let _ = send.send(lookup());
        })
        .ok()?;
    receive.recv_timeout(timeout).ok()
}

#[cfg(windows)]
pub struct WindowsSearchFolders {
    pub folders: Vec<PathBuf>,
    pub saved_path_read: bool,
}

#[cfg(windows)]
fn discovery_path(
    saved: Option<OsString>,
    fallback: impl FnOnce() -> Option<OsString>,
) -> (OsString, bool) {
    match saved {
        Some(saved) => (saved, true),
        None => (fallback().unwrap_or_default(), false),
    }
}

#[cfg(all(test, windows))]
mod windows_discovery_tests {
    use super::*;

    #[test]
    fn saved_windows_path_uses_the_account_block_before_the_service_environment() {
        let saved = OsString::from(r"C:\fixture\account-bin");
        let (path, saved_read) =
            discovery_path(Some(saved), || panic!("service PATH was consulted"));
        assert_eq!(path, r"C:\fixture\account-bin");
        assert!(saved_read);

        let (path, saved_read) = discovery_path(None, || Some(r"C:\fixture\service-bin".into()));
        assert_eq!(path, r"C:\fixture\service-bin");
        assert!(!saved_read);
    }
}

#[cfg(windows)]
pub fn windows_search_folders() -> WindowsSearchFolders {
    let (path, saved_path_read) = discovery_path(saved_user_path(), || std::env::var_os("PATH"));
    let prefix = home().ok().and_then(|home| npm_prefix(&home));
    let local = known_folder(KnownFolder::LocalAppData).ok();
    let roaming = known_folder(KnownFolder::RoamingAppData).ok();
    let folders = std::env::split_paths(&path)
        .chain(prefix)
        .chain(roaming.map(|parent| parent.join("npm")))
        .chain(local.map(|parent| parent.join("Microsoft/WinGet/Links")))
        .chain(
            program_files()
                .ok()
                .map(|parent| parent.join("WinGet/Links")),
        )
        .take(256)
        .collect();
    WindowsSearchFolders {
        folders,
        saved_path_read,
    }
}

/// Resolve a fixed executable candidate which may be an installer-managed link.
#[cfg(windows)]
pub fn resolve_executable(candidate: &Path) -> Option<PathBuf> {
    let path = candidate.canonicalize().ok()?;
    path.is_file().then_some(path)
}

/// Look for a fixed program name on the absolute directories in the process PATH.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn path_executable(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    path_executable_in(name, std::env::split_paths(&path))
}

/// Look for an executable in an already selected Unix search path.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn path_executable_in(
    name: &str,
    folders: impl IntoIterator<Item = impl AsRef<Path>>,
) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    folders
        .into_iter()
        .map(|folder| folder.as_ref().to_path_buf())
        .filter(|directory| directory.is_absolute())
        .find_map(|directory| {
            let program = directory.join(name).canonicalize().ok()?;
            let info = program.metadata().ok()?;
            (info.is_file() && info.permissions().mode() & 0o111 != 0).then_some(program)
        })
}

#[cfg(windows)]
fn raw_known_folder(folder: KnownFolder) -> Result<PathBuf> {
    let id = match folder {
        KnownFolder::Profile => &windows_sys::Win32::UI::Shell::FOLDERID_Profile,
        KnownFolder::LocalAppData => &windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData,
        KnownFolder::RoamingAppData => &windows_sys::Win32::UI::Shell::FOLDERID_RoamingAppData,
    };
    raw_folder_by_id(id)
}

/// Machine-wide Program Files from the Windows Known Folder authority.
#[cfg(windows)]
pub fn program_files() -> Result<PathBuf> {
    raw_folder_by_id(&windows_sys::Win32::UI::Shell::FOLDERID_ProgramFiles)
}

#[cfg(windows)]
fn raw_folder_by_id(id: &windows_sys::core::GUID) -> Result<PathBuf> {
    use std::os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::{
        Security::{TOKEN_IMPERSONATE, TOKEN_QUERY},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    struct Allocated(*mut u16);
    impl Drop for Allocated {
        fn drop(&mut self) {
            // SAFETY: SHGetKnownFolderPath uses COM task allocation, including on failure.
            unsafe {
                windows_sys::Win32::System::Com::CoTaskMemFree(self.0.cast());
            }
        }
    }
    let mut token = std::ptr::null_mut();
    // SAFETY: scalar rights, this process's pseudo-handle and writable token output.
    ensure!(
        unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_QUERY | TOKEN_IMPERSONATE,
                &mut token,
            )
        } != 0,
        "native user token unavailable: {}",
        std::io::Error::last_os_error()
    );
    // SAFETY: successful OpenProcessToken transfers one owned real handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut pointer = std::ptr::null_mut();
    // SAFETY: valid folder GUID, current process identity and writable output.
    // DONT_VERIFY performs discovery without creating or probing the target directory.
    let result = unsafe {
        windows_sys::Win32::UI::Shell::SHGetKnownFolderPath(
            id,
            0x4000,
            token.as_raw_handle(),
            &mut pointer,
        )
    };
    let allocation = Allocated(pointer);
    ensure!(
        result >= 0 && !allocation.0.is_null(),
        "native user folder is unavailable (HRESULT {result:#x})"
    );
    let mut length = 0usize;
    // SAFETY: the successful SDK result is a null-terminated UTF-16 allocation.
    while length < 32768 && unsafe { *allocation.0.add(length) } != 0 {
        length += 1;
    }
    ensure!(length < 32768, "native user folder exceeds path allowance");
    // SAFETY: the bounded prefix belongs to the still-owned native allocation.
    checked(PathBuf::from(OsString::from_wide(unsafe {
        std::slice::from_raw_parts(allocation.0, length)
    })))
}

#[cfg(windows)]
pub fn home() -> Result<PathBuf> {
    known_folder(KnownFolder::Profile)
}

#[cfg(unix)]
pub fn home() -> Result<PathBuf> {
    unix_account(|_, password| checked(PathBuf::from(passwd_value(password.pw_dir)?)))
}

#[cfg(unix)]
pub(crate) struct LoginAccount {
    pub uid: libc::uid_t,
    pub home: PathBuf,
    pub name: OsString,
    pub shell: PathBuf,
}

#[cfg(unix)]
pub(crate) fn login_account() -> Result<LoginAccount> {
    unix_account(|uid, password| {
        Ok(LoginAccount {
            uid,
            home: checked(PathBuf::from(passwd_value(password.pw_dir)?))?,
            name: passwd_value(password.pw_name)?,
            shell: checked(PathBuf::from(passwd_value(password.pw_shell)?))?,
        })
    })
}

/// Whether `gid` is the account's own private group: its primary group, with
/// the account's name and no other member. Debian, Ubuntu and Fedora create
/// one for each user and then let the group write by default. The members are
/// the listed ones and every account of the system's account list that has it
/// as its primary group. A network directory can hide its accounts from that
/// list, and then they are not seen.
#[cfg(target_os = "linux")]
pub fn is_private_group(gid: u32) -> Result<bool> {
    let (name, primary) =
        unix_account(|_, password| Ok((passwd_value(password.pw_name)?, password.pw_gid)))?;
    if gid != primary {
        return Ok(false);
    }
    let mut buffer = vec![0u8; 64 * 1024];
    // SAFETY: an all-zero group is a valid output slot for getgrgid_r.
    let mut group: libc::group = unsafe { std::mem::zeroed() };
    let mut result = std::ptr::null_mut();
    // SAFETY: writable outputs and the exact size of the scratch buffer.
    let status = unsafe {
        libc::getgrgid_r(
            gid,
            &mut group,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
            &mut result,
        )
    };
    if status != 0 || result.is_null() || group.gr_gid != gid {
        return Ok(false);
    }
    let mut members = Vec::new();
    let mut member = group.gr_mem;
    // SAFETY: gr_mem is a null-terminated array inside the live buffer.
    while !member.is_null() && !unsafe { *member }.is_null() {
        // SAFETY: the entry checked above points at a terminated name.
        members.push(passwd_value(unsafe { *member })?);
        // SAFETY: the array continues up to its null entry.
        member = unsafe { member.add(1) };
    }
    members.extend(accounts_with_primary_group(gid)?);
    Ok(private_group(
        &name,
        &passwd_value(group.gr_name)?,
        &members,
    ))
}

/// Every account in the system's list with this primary group.
#[cfg(target_os = "linux")]
fn accounts_with_primary_group(gid: u32) -> Result<Vec<OsString>> {
    // The list has one position for the whole process, and only this function
    // reads it.
    static LIST: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _list = LIST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut names = Vec::new();
    // SAFETY: serialized by LIST.
    unsafe { libc::setpwent() };
    let result = loop {
        // SAFETY: errno is this thread's slot. Clearing it separates the end
        // of the list from an error.
        unsafe { *libc::__errno_location() = 0 };
        // SAFETY: serialized by LIST; the entry is copied before the next call.
        let entry = unsafe { libc::getpwent() };
        if entry.is_null() {
            let error = std::io::Error::last_os_error();
            break match error.raw_os_error() {
                Some(0 | libc::ENOENT) => Ok(names),
                _ => Err(error).context("the account list cannot be read"),
            };
        }
        // SAFETY: a returned entry is valid until the next getpwent.
        let entry = unsafe { &*entry };
        if entry.pw_gid == gid {
            match passwd_value(entry.pw_name) {
                Ok(name) => names.push(name),
                Err(error) => break Err(error),
            }
        }
    };
    // SAFETY: serialized by LIST.
    unsafe { libc::endpwent() };
    result
}

#[cfg(any(target_os = "linux", test))]
fn private_group(account: &std::ffi::OsStr, group: &std::ffi::OsStr, members: &[OsString]) -> bool {
    group == account && members.iter().all(|member| member == account)
}

#[cfg(test)]
#[test]
fn a_private_group_has_the_accounts_name_and_no_other_member() {
    let private = |group: &str, members: &[&str]| {
        let members: Vec<_> = members.iter().map(OsString::from).collect();
        private_group("ada".as_ref(), group.as_ref(), &members)
    };
    assert!(private("ada", &[]));
    assert!(private("ada", &["ada"]));
    assert!(!private("ada", &["ada", "grace"]));
    assert!(!private("users", &[]));
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn the_account_list_has_this_account_under_its_primary_group() {
    let account = |_, password: &libc::passwd| {
        let name = passwd_value(password.pw_name)?;
        Ok((name, password.pw_gid))
    };
    let (name, primary) = unix_account(account).unwrap();
    assert!(
        accounts_with_primary_group(primary)
            .unwrap()
            .contains(&name)
    );
    // Nobody has the reserved value.
    let nobody = accounts_with_primary_group(u32::MAX).unwrap();
    assert_eq!(nobody, Vec::<OsString>::new());
}

#[cfg(unix)]
fn passwd_value(pointer: *const libc::c_char) -> Result<OsString> {
    use std::{ffi::CStr, os::unix::ffi::OsStringExt};
    ensure!(!pointer.is_null(), "native account field is unavailable");
    // SAFETY: callers pass a field of a successful getpwuid_r while its buffer is live.
    let bytes = unsafe { CStr::from_ptr(pointer) }.to_bytes();
    ensure!(
        bytes.len() <= 4096,
        "native account field exceeds allowance"
    );
    Ok(OsString::from_vec(bytes.to_vec()))
}

#[cfg(unix)]
fn unix_account<T>(read: impl FnOnce(libc::uid_t, &libc::passwd) -> Result<T>) -> Result<T> {
    // SAFETY: scalar identity and limit queries take no writable pointers.
    let uid = unsafe { libc::geteuid() };
    let suggested = unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) };
    let mut size = if suggested > 0 {
        (suggested as usize).clamp(1024, 1024 * 1024)
    } else {
        16384
    };
    loop {
        let mut buffer = vec![0u8; size];
        // SAFETY: output structure is initialized by getpwuid_r on success.
        let mut password: libc::passwd = unsafe { std::mem::zeroed() };
        let mut result = std::ptr::null_mut();
        // SAFETY: writable output, correctly bounded scratch allocation and result pointer.
        let status = unsafe {
            libc::getpwuid_r(
                uid,
                &mut password,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                &mut result,
            )
        };
        if status == libc::ERANGE && size < 1024 * 1024 {
            size = (size * 2).min(1024 * 1024);
            continue;
        }
        ensure!(
            status == 0
                && !result.is_null()
                && password.pw_uid == uid
                && !password.pw_dir.is_null(),
            "native user home is unavailable"
        );
        return read(uid, &password);
    }
}

#[cfg(not(any(windows, unix)))]
pub fn home() -> Result<PathBuf> {
    anyhow::bail!("native user directories are unsupported on this platform")
}

/// The fixed per-user I4 install pointer (`docs/split/contracts.md` §5.2):
/// native folders, never inherited `HOME`, `XDG_*` or `LOCALAPPDATA`
/// overrides. The setup role writes it; `airk` and later installers read
/// it. Moved from `airk` `install.rs` (split Phase 7) so both share one
/// definition.
pub fn install_pointer() -> Result<PathBuf> {
    #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
    if let Some(root) = i4_fixture_root() {
        return Ok(root.join("install-pointer").join("current.json"));
    }

    #[cfg(windows)]
    let base = known_folder(KnownFolder::LocalAppData)?.join("AIRK");
    #[cfg(target_os = "macos")]
    let base = home()?.join("Library/Application Support/AIRK");
    #[cfg(all(unix, not(target_os = "macos")))]
    let base = home()?.join(".config/airk");
    #[cfg(not(any(windows, unix)))]
    anyhow::bail!("AIRK installations are unsupported on this platform");
    #[cfg(any(windows, unix))]
    Ok(base.join("install-pointer").join("current.json"))
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
static I4_FIXTURE_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Confine and validate one root before selecting it for the lifetime of this
/// Windows debug fixture process. Validation receives the ordinary drive path
/// used by the I4 record and only runs after native installation overlap checks.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn select_i4_fixture_root<T>(
    root: &Path,
    validate: impl FnOnce(&Path) -> Result<T>,
) -> Result<T> {
    ensure!(i4_fixture_root().is_none(), "I4 fixture already selected");
    let (local, validated) = validate_i4_fixture_root(root, validate)?;
    I4_FIXTURE_ROOT
        .set(local)
        .map_err(|_| anyhow::anyhow!("I4 fixture already selected"))?;
    Ok(validated)
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn validate_i4_fixture_root<T>(
    root: &Path,
    validate: impl FnOnce(&Path) -> Result<T>,
) -> Result<(PathBuf, T)> {
    use std::{
        os::windows::ffi::OsStrExt,
        path::{Component, Prefix},
    };
    use windows_sys::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};

    let canonical = canonical_location(root)?;
    let local_app_data = canonical_location(&raw_known_folder(KnownFolder::LocalAppData)?)?;
    let native = canonical_location(&local_app_data.join("AIRK"))?;
    let program_root = canonical_location(&local_app_data.join("AIRK Service"))?;
    let overlaps = |native: &Path| {
        canonical
            .components()
            .zip(native.components())
            .all(|(left, right)| {
                let wide = |part: Component<'_>| {
                    part.as_os_str()
                        .encode_wide()
                        .chain(Some(0))
                        .collect::<Vec<_>>()
                };
                let (left, right) = (wide(left), wide(right));
                // SAFETY: both UTF-16 strings are terminated and live through the call.
                (unsafe { CompareStringOrdinal(left.as_ptr(), -1, right.as_ptr(), -1, 1) })
                    == CSTR_EQUAL
            })
    };
    ensure!(
        !overlaps(&native)
            && !overlaps(&local_app_data.join("AIRK"))
            && !overlaps(&program_root)
            && !overlaps(&local_app_data.join("AIRK Service")),
        "I4 fixture overlaps the fixed installation root"
    );
    let _pinned = crate::directory::OpenedDirectory::open(root)
        .context("I4 fixture root is missing or redirected")?;
    ensure!(
        canonical_location(root)? == canonical,
        "I4 fixture root changed during admission"
    );
    ensure!(
        matches!(canonical.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::VerbatimDisk(_))),
        "I4 fixture root must be a local Windows drive path"
    );
    let local = PathBuf::from(
        canonical
            .to_str()
            .and_then(|path| path.strip_prefix(r"\\?\"))
            .context("I4 fixture root must be a local Windows drive path")?,
    );
    let validated = validate(&local)?;
    Ok((local, validated))
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub const RUNTIME_FIXTURE_ROOT_ENV: &str = "AIRK_TEST_RUNTIME_FIXTURE_ROOT";

/// Admit the control folder of the disposable standalone runtime layout.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn checked_runtime_fixture_root(root: &Path, control: &Path) -> Result<PathBuf> {
    let (root, ()) = validate_i4_fixture_root(root, |local| {
        ensure!(
            control.canonicalize()? == local.canonicalize()?.join("state/control"),
            "runtime fixture control is outside its private layout"
        );
        Ok(())
    })?;
    Ok(root)
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
pub fn i4_fixture_root() -> Option<&'static Path> {
    I4_FIXTURE_ROOT.get().map(PathBuf::as_path)
}

/// An absolute location whose existing ancestor is canonicalized and whose
/// missing suffix is kept; parent traversal is refused (U86).
pub fn canonical_location(path: &Path) -> Result<PathBuf> {
    checked(path.to_path_buf())?;
    ensure!(
        !path
            .components()
            .any(|part| matches!(part, std::path::Component::ParentDir)),
        "parent traversal is not a native location"
    );
    let mut parent = path.to_path_buf();
    let mut suffix = Vec::new();
    while !parent.try_exists()? {
        suffix.push(
            parent
                .file_name()
                .context("missing native location ancestor")?
                .to_owned(),
        );
        ensure!(parent.pop(), "missing native location ancestor");
    }
    ensure!(
        parent.is_dir(),
        "native location ancestor must be a directory"
    );
    let mut resolved = parent.canonicalize()?;
    for part in suffix.into_iter().rev() {
        resolved.push(part);
    }
    checked(resolved)
}

// SPDX-License-Identifier: Apache-2.0
//! Same-user executable-path candidates. PIDs here never authorize a signal.
use anyhow::Result;
#[cfg(any(windows, target_os = "macos", test))]
use anyhow::ensure;
use serde::{Deserialize, Serialize};
use std::{
    borrow::Cow,
    ffi::OsStr,
    path::{Path, PathBuf},
};
#[cfg(target_os = "linux")]
mod linux_credentials;

const MAX_SCANNED: usize = 16384;
const MAX_MATCHES: usize = 64;
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Audit {
    pub matching_executable_pids: Vec<u32>,
    pub scanned: u32,
    pub complete: bool,
    pub unobserved: u32,
    pub failure: Option<String>,
}
impl Audit {
    fn empty() -> Self {
        Self {
            matching_executable_pids: Vec::new(),
            scanned: 0,
            complete: true,
            unobserved: 0,
            failure: None,
        }
    }
    pub fn unavailable() -> Self {
        Self {
            complete: false,
            failure: Some("process_observation_unavailable".into()),
            ..Self::empty()
        }
    }
    fn matched(&mut self, pid: u32) {
        if self.matching_executable_pids.len() < MAX_MATCHES {
            self.matching_executable_pids.push(pid);
        } else {
            self.complete = false;
            self.failure = Some("matching_process_budget".into());
        }
    }
    fn order_matches(&mut self) {
        self.matching_executable_pids.sort_unstable();
        self.matching_executable_pids.dedup();
    }

    fn missed(&mut self) {
        self.unobserved = self.unobserved.saturating_add(1);
        self.complete = false;
    }
}
fn matches(actual: &Path, expected: &Path) -> bool {
    match (actual.canonicalize(), expected.canonicalize()) {
        (Ok(actual), Ok(expected)) => actual == expected,
        _ => same_spelling(&path_key(actual), &path_key(expected)),
    }
}

fn path_key(path: &Path) -> Cow<'_, OsStr> {
    #[cfg(windows)]
    {
        Cow::Owned(
            path.to_string_lossy()
                .trim_start_matches(r"\\?\")
                .replace('/', r"\")
                .to_lowercase()
                .into(),
        )
    }
    #[cfg(not(windows))]
    {
        Cow::Borrowed(path.as_os_str())
    }
}

fn same_spelling(actual: &OsStr, expected: &OsStr) -> bool {
    #[cfg(windows)]
    {
        actual == expected
    }
    #[cfg(not(windows))]
    {
        Path::new(actual) == Path::new(expected)
    }
}

struct ImagePath<'a> {
    canonical: Option<PathBuf>,
    spelling: Cow<'a, OsStr>,
}

impl<'a> ImagePath<'a> {
    fn of(path: &'a Path) -> Self {
        Self {
            canonical: path.canonicalize().ok(),
            spelling: path_key(path),
        }
    }

    fn matches(&self, expected: &Self) -> bool {
        match (self.canonical.as_deref(), expected.canonical.as_deref()) {
            (Some(actual), Some(expected)) => actual == expected,
            _ => same_spelling(&self.spelling, &expected.spelling),
        }
    }
}

/// Linux can additionally report the executable without its kernel deletion suffix.
type ImageMatcher<'a, T> = dyn Fn(&Path, Option<&Path>) -> Option<T> + 'a;

pub fn audit(executable: &Path) -> Audit {
    audit_where(&|actual| matches(actual, executable), &|comm| {
        executable
            .file_name()
            .is_none_or(|name| comm_matches(comm, name))
    })
}

fn comm_matches(comm: &[u8], basename: &OsStr) -> bool {
    let bytes = basename.as_encoded_bytes();
    comm == &bytes[..bytes.len().min(15)]
}

/// Same-user processes whose executable path satisfies `matcher`.
/// On Linux, `possible_comm` must accept every expected exec-time name.
pub fn audit_where(
    matcher: &dyn Fn(&Path) -> bool,
    possible_comm: &dyn Fn(&[u8]) -> bool,
) -> Audit {
    let mut result = platform(
        &|path, deleted| (matcher(path) || deleted.is_some_and(matcher)).then_some(()),
        possible_comm,
        &mut |audit, pid, ()| audit.matched(pid),
    )
    .unwrap_or_else(|_| Audit::unavailable());
    result.order_matches();
    result
}

/// Observe one approved image roster with one native census. Each image keeps
/// its own matches and match limit. Census completeness is shared across the
/// roster, and no candidate here authorizes stopping a process.
pub(crate) fn audit_images(paths: &[&Path]) -> Vec<Audit> {
    audit_images_with(paths, platform)
}

fn audit_images_with(
    paths: &[&Path],
    census: impl FnOnce(
        &ImageMatcher<'_, Vec<usize>>,
        &dyn Fn(&[u8]) -> bool,
        &mut dyn FnMut(&mut Audit, u32, Vec<usize>),
    ) -> Result<Audit>,
) -> Vec<Audit> {
    if paths.is_empty() {
        return Vec::new();
    }
    let expected: Vec<_> = paths.iter().map(|path| ImagePath::of(path)).collect();
    let mut reports = vec![Audit::empty(); paths.len()];
    let result = census(
        &|path, deleted| {
            let actual = ImagePath::of(path);
            let deleted = deleted.map(ImagePath::of);
            let matches: Vec<_> = expected
                .iter()
                .enumerate()
                .filter_map(|(index, expected)| {
                    (actual.matches(expected)
                        || deleted.as_ref().is_some_and(|path| path.matches(expected)))
                    .then_some(index)
                })
                .collect();
            (!matches.is_empty()).then_some(matches)
        },
        &|comm| {
            paths
                .iter()
                .any(|path| path.file_name().is_none_or(|name| comm_matches(comm, name)))
        },
        &mut |_, pid, matches| {
            for index in matches {
                reports[index].matched(pid);
            }
        },
    );
    let Ok(result) = result else {
        return vec![Audit::unavailable(); paths.len()];
    };
    for report in &mut reports {
        report.scanned = result.scanned;
        report.unobserved = result.unobserved;
        report.complete &= result.complete;
        if result.failure.is_some() {
            report.failure.clone_from(&result.failure);
        }
        report.order_matches();
    }
    reports
}

#[cfg(target_os = "linux")]
fn proc_executable_match<T>(actual: &Path, matcher: &ImageMatcher<'_, T>) -> Option<T> {
    use std::os::unix::ffi::OsStrExt;
    let deleted = actual.as_os_str().as_bytes().strip_suffix(b" (deleted)");
    matcher(
        actual,
        deleted.map(|bytes| Path::new(OsStr::from_bytes(bytes))),
    )
}

#[cfg(target_os = "linux")]
fn platform<T>(
    matcher: &ImageMatcher<'_, T>,
    possible_comm: &dyn Fn(&[u8]) -> bool,
    accept: &mut dyn FnMut(&mut Audit, u32, T),
) -> Result<Audit> {
    use airk_process::directory::OpenedDirectory;
    use linux_credentials::{
        Disposition, denied_disposition, disposition, read_distinct_comm, read_status,
    };
    use std::{os::fd::AsRawFd, os::unix::fs::MetadataExt};

    // SAFETY: read-only native effective-user identity, independent of environment.
    let uid = unsafe { libc::geteuid() };
    let caller = read_status(Path::new("/proc/thread-self/status")).ok();
    let proc = OpenedDirectory::open(Path::new("/proc"))?;
    let mut result = Audit::empty();
    for entry in std::fs::read_dir("/proc")? {
        if result.scanned as usize == MAX_SCANNED {
            result.complete = false;
            result.failure = Some("process_scan_budget".into());
            break;
        }
        result.scanned += 1;
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                result.missed();
                continue;
            }
        };
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };
        let candidate = proc.open_child(&entry.file_name()).and_then(|directory| {
            directory
                .as_file()
                .metadata()
                .map(|metadata| (directory, metadata))
        });
        let (directory, metadata) = match candidate {
            Ok(candidate) => candidate,
            Err(error) => {
                if disposition(error.raw_os_error(), None, None) == Disposition::Unobserved {
                    result.missed();
                }
                continue;
            }
        };
        if metadata.uid() != uid {
            continue;
        }
        // Hold the task directory across both reads so PID reuse cannot supply
        // another process's credentials after a denied executable observation.
        let task = PathBuf::from(format!("/proc/self/fd/{}", directory.as_file().as_raw_fd()));
        match std::fs::read_link(task.join("exe")) {
            Ok(path) => {
                if let Some(image) = proc_executable_match(&path, matcher) {
                    accept(&mut result, pid, image);
                }
            }
            Err(error) => {
                let errno = error.raw_os_error();
                let observed = if errno == Some(libc::EACCES) {
                    denied_disposition(caller, read_status(&task.join("status")), || {
                        read_distinct_comm(&task.join("stat"), pid, possible_comm)
                    })
                } else {
                    disposition(errno, None, None)
                };
                if observed == Disposition::Unobserved {
                    result.missed();
                }
            }
        }
    }
    Ok(result)
}
#[cfg(windows)]
fn platform<T>(
    matcher: &ImageMatcher<'_, T>,
    _possible_comm: &dyn Fn(&[u8]) -> bool,
    accept: &mut dyn FnMut(&mut Audit, u32, T),
) -> Result<Audit> {
    use std::{
        ffi::OsString,
        os::windows::{
            ffi::OsStringExt,
            io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle},
        },
    };
    use windows_sys::Win32::System::{
        ProcessStatus::K32EnumProcesses,
        Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        },
    };
    let mut pids = vec![0u32; MAX_SCANNED];
    let mut bytes = 0u32;
    // SAFETY: writable fixed-capacity PID buffer and sized output length.
    ensure!(
        unsafe {
            K32EnumProcesses(
                pids.as_mut_ptr(),
                std::mem::size_of_val(pids.as_slice()) as u32,
                &mut bytes,
            )
        } != 0,
        "native process enumeration failed"
    );
    ensure!(
        bytes as usize <= std::mem::size_of_val(pids.as_slice()) && bytes.is_multiple_of(4),
        "invalid process enumeration length"
    );
    let mut result = Audit::empty();
    if bytes as usize == std::mem::size_of_val(pids.as_slice()) {
        result.complete = false;
        result.failure = Some("process_scan_budget".into());
    }
    pids.truncate(bytes as usize / 4);
    let user = crate::local_ipc::current_user()?;
    for pid in pids.into_iter().filter(|pid| !windows_kernel_pid(*pid)) {
        result.scanned += 1;
        // SAFETY: read-only query rights; no terminate/suspend/write capability.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            // Limited query access is granted to a process's own user at any
            // integrity level, so a denial is another account's process and
            // an invalid parameter is one that exited after enumeration.
            let error = std::io::Error::last_os_error().raw_os_error();
            if !other_or_gone(error) {
                record_windows_miss(&mut result, pid, "open", error);
            }
            continue;
        }
        // SAFETY: a successful OpenProcess transfers one owned native handle.
        let process = unsafe { OwnedHandle::from_raw_handle(process) };
        // The open handle keeps the PID from being reused, so a failed query
        // below is a miss only while the process is still running.
        let exit_code = || {
            let mut code = 0u32;
            // SAFETY: live read-only handle and writable exit-code storage.
            (unsafe { GetExitCodeProcess(process.as_raw_handle(), &mut code) } != 0).then_some(code)
        };
        let mut path = vec![0u16; 32768];
        let mut length = path.len() as u32;
        // SAFETY: live read-only handle, writable path buffer and bounded length.
        let queried = unsafe {
            QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut length)
        } != 0;
        if !queried || length == 0 || length as usize >= path.len() {
            let error = if queried {
                None
            } else {
                std::io::Error::last_os_error().raw_os_error()
            };
            if windows_image_query_incomplete(exit_code(), &user, || {
                crate::local_ipc::process_handle_user(process.as_handle()).ok()
            }) {
                record_windows_miss(&mut result, pid, "image", error);
            }
            continue;
        }
        let path = PathBuf::from(OsString::from_wide(&path[..length as usize]));
        let Some(image) = matcher(&path, None) else {
            continue;
        };
        match crate::local_ipc::process_handle_user(process.as_handle()) {
            Ok(owner) if owner == user => accept(&mut result, pid, image),
            Ok(_) => (),
            Err(error) if still_running(exit_code()) => {
                let code = error
                    .downcast_ref::<std::io::Error>()
                    .and_then(std::io::Error::raw_os_error);
                record_windows_miss(&mut result, pid, "owner", code);
            }
            Err(_) => (),
        }
    }
    Ok(result)
}

/// The System Idle Process (PID 0) and the kernel System process (PID 4) have
/// fixed IDs on every supported Windows version and never run a user image. An
/// elevated token can open PID 4, but its image query fails (Win32 error 31).
#[cfg(any(windows, test))]
fn windows_kernel_pid(pid: u32) -> bool {
    matches!(pid, 0 | 4)
}

/// An open process with an unreadable image stays a candidate unless its
/// retained handle establishes an exit or a different primary-token user.
#[cfg(any(windows, test))]
fn windows_image_query_incomplete(
    exit_code: Option<u32>,
    current_user: &str,
    process_user: impl FnOnce() -> Option<String>,
) -> bool {
    still_running(exit_code)
        && process_user()
            .as_deref()
            .is_none_or(|sid| sid == current_user)
}

#[cfg(windows)]
fn record_windows_miss(audit: &mut Audit, pid: u32, stage: &str, error: Option<i32>) {
    audit.missed();
    audit
        .failure
        .get_or_insert_with(|| format!("process pid={pid} query={stage} win32_error={error:?}"));
}

/// Pure (Windows): an `OpenProcess` failure that does not hide a process of
/// this user: access denied (5, another account) or invalid parameter (87,
/// the process exited after enumeration).
#[cfg_attr(not(windows), allow(dead_code))]
fn other_or_gone(error: Option<i32>) -> bool {
    matches!(error, Some(5) | Some(87))
}
/// Pure (Windows): whether a process whose image or owner query failed may
/// still be running, from `GetExitCodeProcess` on its open handle. Only an
/// observed exit code other than `STILL_ACTIVE` (259) proves it exited (a
/// process that exits while setup drains); an unknown answer stays a miss.
#[cfg_attr(not(windows), allow(dead_code))]
fn still_running(exit_code: Option<u32>) -> bool {
    exit_code.is_none_or(|code| code == 259)
}
// A failed path lookup is not exit proof. Darwin also returns ESRCH for a
// live process whose executable vnode/path cannot be recovered. Fresh BSD
// state is queried independently, using libc's actual proc_bsdinfo ABI.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug)]
struct MacPathMiss {
    pid: u32,
    path_count: i32,
    path_error: Option<i32>,
    path_well_formed: bool,
    bsd_count: i32,
    bsd_size: usize,
    bsd_error: Option<i32>,
    observed_pid: u32,
    expected_uid: u32,
    observed_uid: u32,
    status: u32,
}
#[cfg(any(target_os = "macos", test))]
impl MacPathMiss {
    fn proven_gone(&self, no_such_process: i32, zombie: u32) -> bool {
        // Permissions, empty/invalid replies and bound violations cannot be
        // excused by another query. Only a missing-path ESRCH is eligible.
        self.path_count == 0
            && self.path_error == Some(no_such_process)
            && (self.bsd_count == 0 && self.bsd_error == Some(no_such_process)
                || self.bsd_count > 0
                    && self.bsd_count as usize == self.bsd_size
                    && self.observed_pid == self.pid
                    && self.observed_uid == self.expected_uid
                    && self.status == zombie)
    }
    fn record(&self, audit: &mut Audit, no_such_process: i32, zombie: u32) {
        if self.proven_gone(no_such_process, zombie) {
            return;
        }
        audit.missed();
        // Keep every miss in the counters, and the first bounded native facts
        // in the existing string. This changes no serialized Audit shape.
        audit.failure.get_or_insert_with(|| format!(
            "macos_process_path_unobserved: pid={}, path_count={}, path_errno={:?}, path_well_formed={}, bsd_count={}, bsd_expected_bytes={}, bsd_errno={:?}, observed_pid={}, expected_uid={}, observed_uid={}, status={}",
            self.pid, self.path_count, self.path_error, self.path_well_formed,
            self.bsd_count, self.bsd_size, self.bsd_error, self.observed_pid,
            self.expected_uid, self.observed_uid, self.status
        ));
    }
}
#[cfg(target_os = "macos")]
fn macos_path_miss(pid: i32, count: i32, error: Option<i32>, well_formed: bool) -> MacPathMiss {
    // SAFETY: all-zero proc_bsdinfo is valid output storage; the binding and
    // field layout come from the pinned libc, not a handwritten C mirror.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info);
    // SAFETY: read-only query into the exact native structure. arg=1 includes
    // unreaped zombies; without it an exiting task can vanish from live-only
    // lookup while its terminal state remains available to the kernel.
    let bytes = unsafe {
        *libc::__error() = 0;
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            1,
            (&mut info as *mut libc::proc_bsdinfo).cast(),
            size as i32,
        )
    };
    let bsd_error = std::io::Error::last_os_error().raw_os_error();
    MacPathMiss {
        pid: pid as u32,
        path_count: count,
        path_error: error,
        path_well_formed: well_formed,
        bsd_count: bytes,
        bsd_size: size,
        bsd_error,
        observed_pid: info.pbi_pid,
        // SAFETY: read-only native effective-user observation.
        expected_uid: unsafe { libc::geteuid() },
        observed_uid: info.pbi_uid,
        status: info.pbi_status,
    }
}
#[cfg(any(target_os = "macos", test))]
fn macos_path_end(path: &[u8], count: i32) -> Option<usize> {
    if count <= 0 || count as usize >= path.len() {
        return None;
    }
    // Keep the original valid-path interpretation: locate the first NUL.
    // Do not introduce a new relation between that index and the API count.
    path.iter().position(|byte| *byte == 0)
}
#[cfg(target_os = "macos")]
fn platform<T>(
    matcher: &ImageMatcher<'_, T>,
    _possible_comm: &dyn Fn(&[u8]) -> bool,
    accept: &mut dyn FnMut(&mut Audit, u32, T),
) -> Result<Audit> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    #[link(name = "proc")]
    unsafe extern "C" {
        fn proc_listpids(kind: u32, info: u32, buffer: *mut libc::c_void, bytes: i32) -> i32;
        fn proc_pidpath(pid: i32, buffer: *mut libc::c_void, bytes: u32) -> i32;
    }
    let mut pids = vec![0i32; MAX_SCANNED];
    // SAFETY: native same-effective-user filter and aligned, bounded PID storage.
    const PROC_UID_ONLY: u32 = 4;
    let bytes = unsafe {
        proc_listpids(
            PROC_UID_ONLY,
            libc::geteuid(),
            pids.as_mut_ptr().cast(),
            std::mem::size_of_val(pids.as_slice()) as i32,
        )
    };
    ensure!(
        bytes > 0 && bytes as usize <= std::mem::size_of_val(pids.as_slice()) && bytes % 4 == 0,
        "native process enumeration failed"
    );
    let mut result = Audit::empty();
    if bytes as usize == std::mem::size_of_val(pids.as_slice()) {
        result.complete = false;
        result.failure = Some("process_scan_budget".into());
    }
    pids.truncate(bytes as usize / 4);
    for pid in pids.into_iter().filter(|pid| *pid > 0) {
        result.scanned += 1;
        let mut path = vec![0u8; 4096];
        // SAFETY: read-only path query into a fixed output buffer.
        let count = unsafe {
            *libc::__error() = 0;
            proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32)
        };
        let error = std::io::Error::last_os_error().raw_os_error();
        let end = macos_path_end(&path, count);
        let Some(end) = end else {
            macos_path_miss(pid, count, error, false).record(&mut result, libc::ESRCH, libc::SZOMB);
            continue;
        };
        path.truncate(end);
        if let Some(image) = matcher(&PathBuf::from(OsString::from_vec(path)), None) {
            accept(&mut result, pid as u32, image);
        }
    }
    Ok(result)
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn platform<T>(
    _matcher: &ImageMatcher<'_, T>,
    _possible_comm: &dyn Fn(&[u8]) -> bool,
    _accept: &mut dyn FnMut(&mut Audit, u32, T),
) -> Result<Audit> {
    Ok(Audit::unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_census_reports_candidates_for_each_approved_image() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let first = owner.path().join("alpha.exe");
        let second = owner.path().join("bravo.exe");
        let third = owner.path().join("charlie.exe");
        let literal_suffix = owner.path().join("alpha.exe (deleted)");
        let foreign = owner.path().join("foreign.exe");
        let paths = [
            first.as_path(),
            second.as_path(),
            third.as_path(),
            literal_suffix.as_path(),
        ];
        let mut censuses = 0;
        let reports = audit_images_with(&paths, |match_image, possible_comm, accept| {
            censuses += 1;
            assert!(possible_comm(b"alpha.exe") && possible_comm(b"charlie.exe"));
            assert!(!possible_comm(b"foreign.exe"));
            let mut audit = Audit::empty();
            for (pid, image, deleted) in [
                (31, &first, None),
                (22, &second, None),
                (50, &foreign, None),
                (11, &literal_suffix, Some(first.as_path())),
            ] {
                audit.scanned += 1;
                if let Some(matches) = match_image(image, deleted) {
                    accept(&mut audit, pid, matches);
                }
            }
            audit.scanned += 1;
            audit.missed();
            Ok(audit)
        });
        assert_eq!(censuses, 1);
        assert_eq!(reports.len(), paths.len());
        assert_eq!(reports[0].matching_executable_pids, [11, 31]);
        assert_eq!(reports[1].matching_executable_pids, [22]);
        assert!(reports[2].matching_executable_pids.is_empty());
        assert_eq!(reports[3].matching_executable_pids, [11]);
        assert!(
            reports
                .iter()
                .all(|audit| { audit.scanned == 5 && audit.unobserved == 1 && !audit.complete })
        );
        Ok(())
    }

    #[test]
    fn exec_comm_compares_the_basename_at_the_kernel_byte_limit() {
        assert!(comm_matches(b"airk", OsStr::new("airk")));
        assert!(comm_matches(
            b"long-airk-launc",
            OsStr::new("long-airk-launcher")
        ));
        assert!(!comm_matches(b"(sd-pam)", OsStr::new("airk")));
        assert!(!comm_matches(
            b"long-airk-launcher",
            OsStr::new("long-airk-launcher")
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn deleted_owned_executable_remains_a_read_only_process_candidate() -> Result<()> {
        use std::process::{Command, Stdio};
        let owner = airk_host::test_support::tempdir()?;
        let executable = owner.path().canonicalize()?.join("airk");
        std::fs::copy(std::env::current_exe()?, &executable)?;
        let child = Command::new(&executable)
            .args(["--exact", "service_manager::tests::manager_command_fixture"])
            .env("AIRK_MANAGER_COMMAND_FIXTURE", "blocked-input")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        struct Owned(std::process::Child);
        impl Drop for Owned {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let child = Owned(child);
        std::fs::remove_file(&executable)?;
        let observation = audit(&executable);
        assert!(
            observation.matching_executable_pids.contains(&child.0.id()),
            "deleted owned fixture not observed: {observation:?}"
        );
        Ok(())
    }
    #[test]
    fn a_failed_query_is_excused_only_by_an_observed_exit() {
        assert!(!still_running(Some(0)));
        assert!(!still_running(Some(1)));
        assert!(still_running(Some(259)), "STILL_ACTIVE");
        assert!(still_running(None), "unknown exit state stays a miss");
    }
    #[test]
    fn only_the_idle_and_kernel_system_pids_are_skipped() {
        assert!(windows_kernel_pid(0), "System Idle Process");
        assert!(windows_kernel_pid(4), "kernel System process");
        for pid in [1, 2, 3, 5, 8, 400, 4004] {
            assert!(!windows_kernel_pid(pid), "pid {pid} stays audited");
        }
    }
    #[test]
    fn unreadable_windows_image_requires_exit_or_a_different_primary_token_user() {
        const INSTALL_USER: &str = "S-1-5-21-123-456-789-500";
        const SYSTEM_USER: &str = "S-1-5-18";
        for status in [Some(259), None] {
            assert!(!windows_image_query_incomplete(
                status,
                INSTALL_USER,
                || { Some(SYSTEM_USER.into()) }
            ));
            assert!(windows_image_query_incomplete(status, INSTALL_USER, || {
                Some(INSTALL_USER.into())
            }));
            assert!(windows_image_query_incomplete(status, INSTALL_USER, || {
                None
            }));
        }
        assert!(!windows_image_query_incomplete(
            Some(0),
            INSTALL_USER,
            || { panic!("an observed exit already rules out the process") }
        ));
    }

    #[test]
    fn only_another_accounts_or_an_exited_process_is_not_a_miss() {
        assert!(other_or_gone(Some(5)));
        assert!(other_or_gone(Some(87)));
        for error in [None, Some(0), Some(6), Some(1314)] {
            assert!(!other_or_gone(error), "{error:?}");
        }
    }
    #[test]
    fn same_user_exact_executable_audit_finds_self_without_a_stop_capability() -> Result<()> {
        let executable = std::env::current_exe()?;
        let result = audit(&executable);
        ensure!(
            result
                .matching_executable_pids
                .contains(&std::process::id()),
            "current owned test process was not observed: {result:?}"
        );
        assert!(
            result.matching_executable_pids.len() <= MAX_MATCHES
                && result.scanned as usize <= MAX_SCANNED
        );
        let other = airk_host::test_support::tempdir()?
            .path()
            .join("not-an-airk-executable");
        assert!(!matches(&executable, &other));
        Ok(())
    }
    // Literal Darwin controls are independent of the native adapter: ESRCH=3,
    // EPERM=1, EACCES=13, SZOMB=5. No libc dependency is needed on Windows.
    fn mac_miss() -> MacPathMiss {
        MacPathMiss {
            pid: 42,
            path_count: 0,
            path_error: Some(3),
            path_well_formed: false,
            bsd_count: 136,
            bsd_size: 136,
            bsd_error: Some(0),
            observed_pid: 42,
            expected_uid: 501,
            observed_uid: 501,
            status: 2,
        }
    }
    #[test]
    fn mac_path_esrch_does_not_excuse_a_live_process() {
        let miss = mac_miss();
        assert!(!miss.proven_gone(3, 5));
        let mut audit = Audit::empty();
        miss.record(&mut audit, 3, 5);
        assert!(!audit.complete);
        assert_eq!(audit.unobserved, 1);
        let detail = audit.failure.unwrap();
        assert!(
            detail.contains("pid=42")
                && detail.contains("path_errno=Some(3)")
                && detail.contains("bsd_count=136")
                && detail.contains("status=2")
        );
    }
    #[test]
    fn mac_only_fresh_bsd_absence_or_exact_terminal_state_excuses_path_esrch() {
        let mut terminal = mac_miss();
        terminal.status = 5;
        assert!(terminal.proven_gone(3, 5));
        let mut absent = mac_miss();
        absent.bsd_count = 0;
        absent.bsd_error = Some(3);
        assert!(absent.proven_gone(3, 5));
        for miss in [terminal, absent] {
            let mut audit = Audit::empty();
            audit.scanned = 1;
            miss.record(&mut audit, 3, 5);
            assert!(audit.complete);
            assert_eq!(audit.scanned, 1);
            assert_eq!(audit.unobserved, 0);
            assert!(audit.failure.is_none());
        }
    }
    #[test]
    fn mac_permission_unknown_and_malformed_queries_remain_incomplete() {
        let mut cases = Vec::new();
        for error in [None, Some(0), Some(1), Some(13), Some(22)] {
            let mut miss = mac_miss();
            miss.status = 5;
            miss.path_error = error;
            cases.push(miss);
            let mut miss = mac_miss();
            miss.bsd_count = 0;
            miss.bsd_error = error;
            cases.push(miss);
        }
        for count in [-1, 1, 135, 137, 4096] {
            let mut miss = mac_miss();
            miss.status = 5;
            miss.bsd_count = count;
            cases.push(miss);
        }
        for count in [-1, 1, 4096] {
            let mut miss = mac_miss();
            miss.status = 5;
            miss.path_count = count;
            cases.push(miss);
        }
        for miss in cases {
            assert!(!miss.proven_gone(3, 5), "{miss:?}");
            let mut audit = Audit::empty();
            miss.record(&mut audit, 3, 5);
            assert!(!audit.complete && audit.unobserved == 1 && audit.failure.is_some());
        }
    }
    #[test]
    fn mac_reused_or_mismatched_pid_cannot_inherit_terminal_proof() {
        let mut miss = mac_miss();
        miss.status = 5;
        miss.observed_pid = 43;
        assert!(!miss.proven_gone(3, 5));
        // Reuse of the same number by a live process also remains unknown.
        miss.observed_pid = 42;
        miss.status = 2;
        assert!(!miss.proven_gone(3, 5));
    }
    #[test]
    fn mac_all_unknowns_stay_in_denominator_first_diagnostic_is_bounded() {
        let mut audit = Audit::empty();
        for pid in [42, 43, 44] {
            let mut miss = mac_miss();
            miss.pid = pid;
            miss.observed_pid = pid;
            audit.scanned += 1;
            miss.record(&mut audit, 3, 5);
        }
        assert_eq!(audit.scanned, 3);
        assert_eq!(audit.unobserved, 3);
        assert!(!audit.complete);
        let detail = audit.failure.unwrap();
        assert!(detail.contains("pid=42") && !detail.contains("pid=43"));
        assert!(detail.len() < 512);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_native_bsd_abi_and_live_self_never_prove_exit() {
        assert_eq!(libc::ESRCH, 3);
        assert_eq!(libc::SZOMB, 5);
        assert_eq!(std::mem::size_of::<libc::proc_bsdinfo>(), 136);
        let own = macos_path_miss(std::process::id() as i32, 0, Some(3), false);
        assert_eq!(own.bsd_count, 136);
        assert_eq!(own.observed_pid, std::process::id());
        assert_eq!(own.observed_uid, own.expected_uid);
        assert!(!own.proven_gone(libc::ESRCH, libc::SZOMB), "{own:?}");
    }
    #[test]
    fn mac_valid_path_keeps_original_first_nul_interpretation() {
        let path = b"abc\0\0\0";
        assert_eq!(macos_path_end(path, 3), Some(3));
        // A count including NUL is also interpreted as before this fix;
        // no unrelated return-count normalization is imposed on valid paths.
        assert_eq!(macos_path_end(path, 4), Some(3));
        for count in [-1, 0, 6, 7] {
            assert_eq!(macos_path_end(path, count), None);
        }
        assert_eq!(macos_path_end(b"abcdef", 3), None);
    }
    #[test]
    fn mac_foreign_or_unknown_uid_terminal_state_cannot_excuse_miss() {
        for uid in [0, 502, u32::MAX] {
            let mut miss = mac_miss();
            miss.status = 5;
            miss.observed_uid = uid;
            assert!(!miss.proven_gone(3, 5), "{miss:?}");
            let mut audit = Audit::empty();
            miss.record(&mut audit, 3, 5);
            assert!(!audit.complete && audit.unobserved == 1);
            assert!(audit.failure.unwrap().contains("expected_uid=501"));
        }
    }
}

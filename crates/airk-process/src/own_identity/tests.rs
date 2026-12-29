// SPDX-License-Identifier: Apache-2.0
use super::*;

#[test]
fn the_log_names_the_start_that_was_used_and_nothing_else() {
    for (by_sign_in, variable, expected) in [
        (false, Some("mac_identity_own"), Some("mac_identity_own")),
        (
            false,
            Some("mac_identity_starter_call_missing"),
            Some("mac_identity_starter_call_missing"),
        ),
        (
            false,
            Some("mac_identity_starter_call_failed"),
            Some("mac_identity_starter_call_failed"),
        ),
        (false, None, None),
        (false, Some(""), None),
        (false, Some("mac_identity_sign_in"), None),
        (false, Some("something else"), None),
        (true, None, Some("mac_identity_sign_in")),
        (true, Some("mac_identity_own"), Some("mac_identity_sign_in")),
    ] {
        assert_eq!(
            StartIdentity::observed(by_sign_in, variable.map(OsStr::new)).map(StartIdentity::code),
            expected,
            "{by_sign_in} {variable:?}"
        );
    }
}

#[cfg(target_os = "macos")]
mod native {
    use super::super::native::{ServiceChild, SetDisclaim, spawn_with};
    use super::*;
    use std::{
        ffi::{OsString, c_int},
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    type ResponsibleFor = unsafe extern "C" fn(libc::pid_t) -> libc::pid_t;

    fn responsible(pid: u32) -> u32 {
        // SAFETY: a terminated name, and the signature that Apple's own tools use.
        let found = unsafe {
            libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_get_pid_responsible_for_pid".as_ptr(),
            )
        };
        assert!(
            !found.is_null(),
            "this macOS cannot name a responsible process"
        );
        let call = unsafe { std::mem::transmute::<*mut libc::c_void, ResponsibleFor>(found) };
        unsafe { call(pid.cast_signed()) }.cast_unsigned()
    }

    fn disclaim() -> Option<SetDisclaim> {
        // SAFETY: as in the code under test.
        let found = unsafe {
            libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_spawnattrs_setdisclaim".as_ptr(),
            )
        };
        assert!(!found.is_null(), "this macOS has no disclaim call");
        Some(unsafe { std::mem::transmute::<*mut libc::c_void, SetDisclaim>(found) })
    }

    unsafe extern "C" fn refuse(_: *mut libc::posix_spawnattr_t, _: c_int) -> c_int {
        libc::EPERM
    }

    struct Service(ServiceChild);
    impl Drop for Service {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn arguments(script: &str, report: &Path) -> Vec<OsString> {
        ["-c".into(), script.into(), "service".into(), report.into()].to_vec()
    }

    /// The report that the started process writes under a temporary name first.
    fn read(report: &Path) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Ok(text) = std::fs::read_to_string(report) {
                return text;
            }
            assert!(
                Instant::now() < deadline,
                "the started process wrote no report"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    const REPORT: &str = r#"
{ /bin/pwd; echo "$AIRK_START_IDENTITY"; /bin/ps -o pgid= -p $$; /bin/ls /dev/fd; } > "$1.part"
/bin/mv "$1.part" "$1"
exec /bin/sleep 60"#;

    fn started(call: Option<SetDisclaim>, report: &Path) -> (Service, StartIdentity, Vec<String>) {
        let (child, identity) = spawn_with(
            call,
            Path::new("/bin/sh"),
            &arguments(REPORT, report),
            Path::new("/"),
        )
        .unwrap();
        let service = Service(child);
        let lines = read(report)
            .lines()
            .map(|line| line.trim().to_owned())
            .collect();
        (service, identity, lines)
    }

    /// One case per way to start. Each service runs, in its own session, at the
    /// same place and without a file of its starter; only the responsible
    /// process and the logged code differ.
    #[test]
    fn a_service_starts_with_its_own_identity_or_falls_back_to_its_starters() {
        let folder = tempfile::tempdir().unwrap();
        let starters = responsible(std::process::id());
        for (name, call, expected, code) in [
            ("own", disclaim(), StartIdentity::Own, "mac_identity_own"),
            (
                "missing",
                None,
                StartIdentity::CallMissing,
                "mac_identity_starter_call_missing",
            ),
            (
                "refused",
                Some(refuse as SetDisclaim),
                StartIdentity::CallFailed,
                "mac_identity_starter_call_failed",
            ),
        ] {
            // An open file, without close-on-exec, that a child must not keep.
            let file = std::fs::File::open("/dev/null").unwrap();
            let file = std::os::fd::AsRawFd::as_raw_fd(&file);
            // SAFETY: duplicates the test's own open descriptor and owns the copy.
            let held = unsafe { libc::fcntl(file, libc::F_DUPFD, 60) };
            assert!(held >= 60);
            let held = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(held) };
            let number = std::os::fd::AsRawFd::as_raw_fd(&held).to_string();
            let (mut service, identity, lines) = started(call, &folder.path().join(name));
            let pid = service.0.id();
            assert_eq!(identity, expected, "{name}");
            assert_eq!(&lines[..3], ["/", code, &pid.to_string()], "{name}");
            assert_eq!(&lines[3..6], ["0", "1", "2"], "{name}");
            assert!(!lines[6..].contains(&number), "{name}: {lines:?}");
            let responsible = responsible(pid);
            if expected == StartIdentity::Own {
                assert_eq!(responsible, pid, "{name}");
                assert_ne!(responsible, starters, "{name}");
            } else {
                // When the program that was responsible for this test has ended, as
                // after an SSH login, macOS names every process left as its own.
                let orphaned = starters == std::process::id();
                assert!(
                    responsible == starters || (orphaned && responsible == pid),
                    "{name}: {responsible}"
                );
            }
            assert!(service.0.try_wait().unwrap().is_none(), "{name}");
        }
    }

    #[test]
    fn a_started_service_reports_its_end_and_a_missing_program_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let start = |program: &str, script: &str| {
            spawn_with(
                disclaim(),
                Path::new(program),
                &arguments(script, &folder.path().join("unused")),
                Path::new("/"),
            )
        };
        let (mut ended, _) = start("/bin/sh", "exit 7").unwrap();
        assert_eq!(ended.wait().unwrap().code(), Some(7));
        assert_eq!(ended.try_wait().unwrap().unwrap().code(), Some(7));
        ended.kill().unwrap();

        let (mut killed, _) = start("/bin/sh", "exec /bin/sleep 60").unwrap();
        assert!(killed.try_wait().unwrap().is_none());
        killed.kill().unwrap();
        assert!(!killed.wait().unwrap().success());

        let missing: PathBuf = folder.path().join("missing");
        let error = start(missing.to_str().unwrap(), "").err().unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
    }
}

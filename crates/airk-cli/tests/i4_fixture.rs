// SPDX-License-Identifier: Apache-2.0
//! Exercise the Windows I4 fixture through the actual foreground role and control pipe.
#![cfg(windows)]

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
mod common;

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
mod detached_service_job {
    use super::common::i4_fixture::I4Fixture;
    use airk_cli::role_admission::starter_job_fixture::{CONTROLLER_ENV, controller_identity};
    use airk_core::service::{ControlMethod, ControlResponse};
    use airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV;
    use anyhow::{Context, Result, ensure};
    use std::{
        io::{self, Read, Write},
        os::windows::{
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        path::PathBuf,
        process::{Command, Stdio},
    };
    use windows_sys::Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob,
                JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
                SetInformationJobObject,
            },
            Threading::{
                CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, OpenProcess,
                PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
            },
        },
    };

    const DRIVER_ROOT: &str = "AIRK_206_02_JOB_START_FIXTURE";
    const DRIVER: &str = "detached_service_job::start_inside_job";

    #[test]
    fn start_inside_job() -> Result<()> {
        let Some(root) = std::env::var_os(DRIVER_ROOT) else {
            return Ok(());
        };
        let root = PathBuf::from(root);
        let runtime = PathBuf::from(
            std::env::var_os(RUNTIME_FIXTURE_ROOT_ENV).context("fixture runtime root")?,
        );
        let control = runtime.join("state/control");
        airk_process::user_folders::checked_runtime_fixture_root(&runtime, &control)?;
        let mut gate = [0];
        io::stdin().read_exact(&mut gate)?;
        ensure!(gate == [1], "fixture launcher was not admitted");

        // Probe the kernel separately from the product's launch policy. This
        // helper only lists libtest cases and cannot open service state.
        let explicit = Command::new(std::env::current_exe()?)
            .arg("--list")
            .env_remove(DRIVER_ROOT)
            .creation_flags(CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let native_result = explicit
            .as_ref()
            .map(|_| 0)
            .unwrap_or_else(|e| e.raw_os_error().unwrap_or(-1));

        let mut empty = io::empty();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut streams = airkctl::cli::Io {
            read_attempt: None,
            stdin: &mut empty,
            stdout: &mut out,
            stderr: &mut err,
            full_responses: false,
            window_scope: false,
        };
        let code = airkctl::start::with_starter_job_fixture(&control, || {
            airkctl::install::with_fixture_discovery(I4Fixture::discovery_at(root), || {
                airkctl::cli::run(
                    vec![
                        "airk".into(),
                        "--service-runtime-dir".into(),
                        control.as_os_str().into(),
                        "service".into(),
                        "start".into(),
                        "--json".into(),
                    ],
                    &mut streams,
                )
            })
        })?;
        let report = format!(
            "native breakaway creation={native_result}, CLI exit={code}\n{}\n{}",
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err)
        );
        airk_ipc::private_record::write_private(
            &runtime,
            "job-start-proof.txt",
            report.as_bytes(),
            8192,
            false,
        )?;
        ensure!(code == 0, "private service start returned {code}");
        Ok(())
    }

    fn starter_job(flags: u32) -> Result<OwnedHandle> {
        // SAFETY: default attributes and no name create a private noninheritable job.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        ensure!(!raw.is_null(), io::Error::last_os_error());
        // SAFETY: successful creation transfers ownership exactly once.
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: all-zero limits are valid before the selected flags are set.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = flags;
        // SAFETY: live job handle with the class's exact initialized structure.
        ensure!(
            unsafe {
                SetInformationJobObject(
                    job.as_raw_handle(),
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of_val(&limits) as u32,
                )
            } != 0,
            io::Error::last_os_error()
        );
        Ok(job)
    }

    fn open(pid: u32, rights: u32) -> Result<OwnedHandle> {
        // SAFETY: scalar arguments; the known child is live when opened.
        let raw = unsafe { OpenProcess(rights, 0, pid) };
        ensure!(!raw.is_null(), io::Error::last_os_error());
        // SAFETY: success transferred the new process handle.
        Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
    }

    fn assigned(process: HANDLE, job: Option<&OwnedHandle>) -> Result<bool> {
        let mut member = 0;
        let job = job.map_or(std::ptr::null_mut(), AsRawHandle::as_raw_handle);
        // SAFETY: retained handles refer to the process and optional job; member is writable.
        ensure!(
            unsafe { IsProcessInJob(process, job, &mut member) } != 0,
            io::Error::last_os_error()
        );
        Ok(member != 0)
    }

    fn wait(process: HANDLE, milliseconds: u32) -> Result<bool> {
        // SAFETY: this retained process handle has SYNCHRONIZE and the timeout is bounded.
        match unsafe { WaitForSingleObject(process, milliseconds) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error().into()),
        }
    }

    fn attempt(label: &str, flags: u32, nested: bool) -> Result<bool> {
        let parent = tempfile::tempdir()?;
        let image = std::env::current_exe()?;
        let fixture = I4Fixture::prepare(parent.path(), &image)?;
        let control = super::common::runtime_control(parent.path(), "detached-runtime")?;
        let runtime = control
            .parent()
            .and_then(std::path::Path::parent)
            .context("fixture runtime root")?;
        let mut controller = Command::new(&image)
            .args([
                "--exact",
                "detached_service_job::own_fixture_until_pipe_closes",
            ])
            .env(DRIVER_ROOT, &fixture.root)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let middle = nested
            .then(|| starter_job(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE))
            .transpose()?;
        let starter = starter_job(flags)?;
        let mut launcher = Command::new(&image)
            .args(["--exact", DRIVER])
            .current_dir(&fixture.root)
            .env(DRIVER_ROOT, &fixture.root)
            .env(RUNTIME_FIXTURE_ROOT_ENV, runtime)
            .env(CONTROLLER_ENV, controller_identity(&controller)?)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        for job in middle.iter().chain(std::iter::once(&starter)) {
            // SAFETY: both handles are retained and the starter is gated on stdin.
            ensure!(
                unsafe { AssignProcessToJobObject(job.as_raw_handle(), launcher.as_raw_handle()) }
                    != 0,
                io::Error::last_os_error()
            );
            ensure!(
                assigned(launcher.as_raw_handle(), Some(job))?,
                "launcher job assignment lost"
            );
        }
        launcher
            .stdin
            .take()
            .context("fixture gate")?
            .write_all(&[1])?;
        ensure!(
            wait(launcher.as_raw_handle(), 100_000)?,
            "private client launcher timed out"
        );
        let status = launcher.wait()?;
        let diagnostic =
            airk_ipc::private_record::read_private(runtime, "job-start-proof.txt", 8192)?
                .context("missing private client proof")?;
        let diagnostic = std::str::from_utf8(&diagnostic)?;
        ensure!(
            status.success(),
            "private client launcher failed: {status}\n{diagnostic}"
        );
        let raw_result = diagnostic
            .lines()
            .next()
            .context("missing native launch result")?;
        let allows = flags & JOB_OBJECT_LIMIT_BREAKAWAY_OK != 0;
        let expected_native = if allows { 0 } else { 5 };
        assert_eq!(
            raw_result,
            format!("native breakaway creation={expected_native}, CLI exit=0")
        );

        let version = env!("CARGO_PKG_VERSION");
        let request = |method| {
            airkctl::service::request(&control, method, version)
                .map_err(|line| anyhow::anyhow!(line.message))
        };
        let ControlResponse::Health { observation } = request(ControlMethod::Health)? else {
            anyhow::bail!("private service did not answer Health")
        };
        ensure!(
            observation.executable_sha256 == airk_cli::runtime_pair::digest_file(&fixture.airk)?,
            "Health did not identify the private service image"
        );
        assert!(matches!(
            request(ControlMethod::KeepRunning { change: None })?,
            ControlResponse::KeepRunning {
                keep_running: true,
                ..
            }
        ));
        let service = open(
            observation.process_id,
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
        )?;
        let inherited = assigned(service.as_raw_handle(), Some(&starter))?;
        let in_any_job = assigned(service.as_raw_handle(), None)?;
        drop(starter);
        let kills_on_close = flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE != 0;
        let survived = !wait(
            service.as_raw_handle(),
            if inherited && kills_on_close {
                10_000
            } else {
                0
            },
        )?;
        let advisory = diagnostic.lines().any(|line| line == "airk: warning: A Windows job may stop AIRK when the program that started it closes, even with Keep running on.");
        eprintln!(
            "{label}: {raw_result}, member of starter job={inherited}, in any job={in_any_job}, survived={survived}, advisory={advisory}"
        );
        assert_eq!(inherited, !allows);
        assert_eq!(advisory, if allows { in_any_job } else { kills_on_close });
        if allows
            && !nested
            && std::env::var_os("AIRK_TEST_EXPECT_UNRESTRICTED_JOB_BREAKAWAY").is_some()
        {
            assert!(
                !in_any_job,
                "the service remained in a host job after breakaway"
            );
        }
        if survived {
            let ControlResponse::Health { observation: after } = request(ControlMethod::Health)?
            else {
                anyhow::bail!("surviving service did not answer Health")
            };
            assert_eq!(after.instance, observation.instance);
        }
        if let Some(middle) = middle {
            drop(middle);
            assert!(
                wait(service.as_raw_handle(), 10_000)?,
                "restrictive ancestor left its service alive"
            );
        }

        // An abrupt exit of the fixture closes the same pipe. The controller's
        // exit must reap even a service that escaped every job.
        drop(controller.stdin.take());
        ensure!(
            wait(controller.as_raw_handle(), 10_000)?,
            "fixture controller did not exit"
        );
        ensure!(controller.wait()?.success(), "fixture controller failed");
        assert!(
            wait(service.as_raw_handle(), 10_000)?,
            "private fixture did not end its service"
        );
        Ok(survived)
    }

    #[test]
    fn own_fixture_until_pipe_closes() -> Result<()> {
        if std::env::var_os(DRIVER_ROOT).is_some() {
            io::copy(&mut io::stdin(), &mut io::sink())?;
        }
        Ok(())
    }

    #[test]
    fn installed_service_obeys_starter_job_lifetime() -> Result<()> {
        let allows = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
        let allowed = attempt("allows breakaway", allows, false)?;
        let forbidden = attempt(
            "forbids breakaway",
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            false,
        )?;
        let nested = attempt(
            "allows breakaway below a restrictive ancestor",
            allows,
            true,
        )?;
        let no_kill = attempt("forbids breakaway without kill-on-close", 0, false)?;
        assert_eq!(
            [allowed, forbidden, nested, no_kill],
            [true, false, true, true]
        );
        Ok(())
    }
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn lifecycle_children_refuse_without_the_private_runtime_root() -> anyhow::Result<()> {
    use airk_process::user_folders::RUNTIME_FIXTURE_ROOT_ENV;
    use std::{process::Command, process::Stdio};

    let owner = tempfile::tempdir()?;
    let control = common::runtime_control(owner.path(), "lifecycle")?;
    for (role, flag, value) in [
        (
            "service-detached",
            "--start-request",
            "01010101010101010101010101010101",
        ),
        ("record-error", "--operation", "service_setup"),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_airksvc"))
            .env_remove(RUNTIME_FIXTURE_ROOT_ENV)
            .args(["__airk_role", role, "--runtime-dir"])
            .arg(&control)
            .args([flag, value])
            .stdin(Stdio::null())
            .output()?;
        assert!(!output.status.success(), "{role} accepted an unbound child");
        let stderr = String::from_utf8(output.stderr)?;
        assert!(
            stderr.contains("role_admission_refused: private runtime fixture root is required"),
            "{role}: {stderr}"
        );
        assert!(std::fs::read_dir(&control)?.next().is_none());
    }
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn isolated_i4_guard_refuses_native_overlap_redirection_and_fallback() -> anyhow::Result<()> {
    use airk_process::user_folders::{self, KnownFolder};
    use std::{fs, os::windows::process::CommandExt, process::Command};

    let app_data = user_folders::known_folder(KnownFolder::LocalAppData)?;
    for root in [
        app_data.clone(),
        app_data.join("AIRK"),
        app_data.join("AIRK/fixture-overlap-child"),
    ] {
        let error = user_folders::select_i4_fixture_root(&root, |_| -> anyhow::Result<()> {
            panic!("overlap reached fixture validation");
        })
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "I4 fixture overlaps the fixed installation root"
        );
    }

    let owner = tempfile::tempdir()?;
    let root = owner.path().join("private-root");
    fs::create_dir(&root)?;
    let junction = owner.path().join("junction");
    let create = Command::new("cmd.exe")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(&junction)
        .arg(&root)
        .creation_flags(0x0800_0000)
        .output()?;
    assert!(create.status.success(), "{create:?}");
    let error = user_folders::select_i4_fixture_root(&junction, |_| -> anyhow::Result<()> {
        panic!("junction reached fixture validation");
    })
    .unwrap_err();
    assert!(format!("{error:#}").contains("redirected directory refused"));
    fs::remove_dir(&junction)?;
    let traversal = owner.path().join("private-root/../private-root");
    let error = user_folders::select_i4_fixture_root(&traversal, |_| -> anyhow::Result<()> {
        panic!("parent traversal reached fixture validation");
    })
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "parent traversal is not a native location"
    );

    let error = user_folders::select_i4_fixture_root(&root, |_| -> anyhow::Result<()> {
        anyhow::bail!("invalid fixture metadata")
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "invalid fixture metadata");
    assert!(user_folders::i4_fixture_root().is_none());

    user_folders::select_i4_fixture_root(&root, |admitted| {
        assert_eq!(admitted.canonicalize()?, root.canonicalize()?);
        Ok(())
    })?;
    let error = user_folders::known_folder(KnownFolder::LocalAppData).unwrap_err();
    assert_eq!(
        error.to_string(),
        "native LocalAppData discovery refused in an I4 fixture"
    );
    assert!(user_folders::known_folder(KnownFolder::Profile).is_ok());
    assert_eq!(
        user_folders::install_pointer()?,
        user_folders::i4_fixture_root()
            .unwrap()
            .join("install-pointer/current.json")
    );
    let error = user_folders::select_i4_fixture_root(&root, |_| -> anyhow::Result<()> {
        panic!("second selection reached fixture validation");
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "I4 fixture already selected");
    owner.close()?;
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
#[test]
fn isolated_i4_uses_the_private_pointer_for_start_recording_and_inventory() -> anyhow::Result<()> {
    use airk_core::{
        service::{ControlMethod, ControlResponse},
        storage_admin::StorageLocationKind,
    };
    use std::{path::Path, time::Duration};

    let parent = std::env::temp_dir().canonicalize()?;
    // The inert test image supplies a file identity only. This test starts just airk.
    let mut fixture = common::i4_fixture::I4Fixture::prepare(&parent, &std::env::current_exe()?)?;
    let owned = fixture.root.parent().unwrap().to_path_buf();
    assert_escaped_installation_refused(&mut fixture)?;
    std::fs::write(
        fixture.root.join("cache/fixture.bin"),
        b"private cache sample",
    )?;
    let service = fixture.start()?;
    let fixture = service.installation();
    let ControlResponse::StorageInventory { inventory } =
        service.request(ControlMethod::StorageInventory {})?
    else {
        anyhow::bail!("storage did not discover the fixture installation");
    };
    let expected = ["program", "data", "state", "cache", "logs"];
    assert_eq!(inventory.locations.len(), expected.len());
    for (observed, name) in inventory.locations.iter().zip(expected) {
        assert_eq!(Path::new(&observed.path), fixture.root.join(name));
    }
    let ControlResponse::StoragePurgePlan { plan, plan_digest } =
        service.request(ControlMethod::StoragePurgePlan {
            kind: StorageLocationKind::Cache,
        })?
    else {
        anyhow::bail!("purge planning did not discover the fixture cache");
    };
    assert_eq!(Path::new(&plan.path), fixture.root.join("cache"));
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].relative, "fixture.bin");
    assert_eq!(plan.digest()?, plan_digest);
    assert!(fixture.pointer.with_file_name("install.lock").is_file());
    let current = fixture.root.join("logs/logs-1.4/current.jsonl");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if current.is_file() && std::fs::metadata(&current)?.len() > 0 {
            break;
        }
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "fixture log was not written"
        );
        std::thread::yield_now();
    }
    assert!(!fixture.control.join("logs-1.4").try_exists()?);
    service.shutdown()?;
    assert!(!owned.try_exists()?);
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
fn assert_escaped_installation_refused(
    fixture: &mut common::i4_fixture::I4Fixture,
) -> anyhow::Result<()> {
    use airk_core::{
        identity::Sha256Digest,
        install_record::{
            InstallPointer, InstallRecord, MAX_POINTER_BYTES, MAX_RECORD_BYTES, RECORD_FILE,
            Signing, canonical,
        },
    };
    use airk_ipc::{endpoint, private_record::write_private};
    use sha2::{Digest, Sha256};
    use std::fs;

    // Exercise adoption with private stand-ins for another installation's roots.
    let outside = fixture.root.parent().unwrap().join("other-installation");
    endpoint::create_root(&outside)?;
    let outside_state = outside.join("state");
    let outside_logs = outside.join("logs");
    endpoint::create_root(&outside_state)?;
    endpoint::create_root(&outside_logs)?;
    let program = fixture.root.join("program");
    let pointer_folder = fixture.pointer.parent().unwrap();
    let original_pointer = fs::read(&fixture.pointer)?;
    let original_record = fs::read(program.join(RECORD_FILE))?;
    let pointer = InstallPointer::decode(&original_pointer).unwrap();
    let original = InstallRecord::decode(&original_record, &pointer).unwrap();

    let real_control = std::mem::replace(&mut fixture.control, outside_state.clone());
    assert_foreground_refused(fixture, "I4 fixture control is outside the installation")?;
    fixture.control = real_control;

    let mut escaped_state = original.clone();
    escaped_state.locations.state = outside_state.to_str().unwrap().into();
    let mut escaped_logs = original.clone();
    escaped_logs.locations.logs = outside_logs.to_str().unwrap().into();
    let mut escaped_image = original.clone();
    escaped_image.executables.airkctl.path = "other/airk.exe".into();
    let mut wrong_signer = original.clone();
    wrong_signer.signing = Signing::Windows {
        publisher: "another publisher".into(),
        identity_eku: "0.0".into(),
    };
    for (record, expected) in [
        (
            escaped_state,
            "I4 fixture record escapes its disposable layout",
        ),
        (
            escaped_logs,
            "I4 fixture record escapes its disposable layout",
        ),
        (escaped_image, "I4 fixture record: install_file_malformed"),
        (
            wrong_signer,
            "I4 fixture recording refuses images outside the admitted test layout",
        ),
    ] {
        let bytes = canonical(&record);
        let mut updated = pointer.clone();
        updated.record_sha256 = Sha256Digest::from_bytes(Sha256::digest(&bytes).into());
        write_private(&program, RECORD_FILE, &bytes, MAX_RECORD_BYTES, true)?;
        write_private(
            pointer_folder,
            "current.json",
            &canonical(&updated),
            MAX_POINTER_BYTES,
            true,
        )?;
        assert_foreground_refused(fixture, expected)?;
        assert!(fs::read_dir(&outside_state)?.next().is_none());
        assert!(fs::read_dir(&outside_logs)?.next().is_none());
        assert!(fs::read_dir(&fixture.control)?.next().is_none());
        assert!(fs::read_dir(fixture.root.join("logs"))?.next().is_none());
        assert!(
            !fixture
                .pointer
                .with_file_name("install.lock")
                .try_exists()?
        );
    }
    write_private(
        &program,
        RECORD_FILE,
        &original_record,
        MAX_RECORD_BYTES,
        true,
    )?;
    write_private(
        pointer_folder,
        "current.json",
        &original_pointer,
        MAX_POINTER_BYTES,
        true,
    )?;
    Ok(())
}

#[cfg(all(debug_assertions, feature = "test-i4-fixture"))]
fn assert_foreground_refused(
    fixture: &common::i4_fixture::I4Fixture,
    expected: &str,
) -> anyhow::Result<()> {
    use std::{
        io::Read,
        time::{Duration, Instant},
    };

    let (job, mut child) = fixture.spawn()?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        anyhow::ensure!(
            Instant::now() < deadline,
            "fixture did not refuse admission: {expected}"
        );
        std::thread::yield_now();
    };
    job.terminate_and_wait(Duration::from_secs(5))?;
    assert!(job.member_pids()?.is_empty());
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .take(4096)
        .read_to_string(&mut stderr)?;
    assert!(
        !status.success() && stderr.contains(expected),
        "{status}: {stderr}"
    );
    Ok(())
}

#[cfg(not(all(debug_assertions, feature = "test-i4-fixture")))]
#[test]
fn normal_airk_rejects_the_fixture_option_before_opening_state() -> anyhow::Result<()> {
    use std::os::windows::process::CommandExt;
    let parent = tempfile::tempdir()?;
    let control = parent.path().join("unopened-control");
    let root = parent.path().join("unopened-i4");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_airksvc"))
        .creation_flags(0x08000000)
        .args(["__airk_role", "service-foreground", "--runtime-dir"])
        .arg(&control)
        .arg("--fixture-i4-root")
        .arg(&root)
        .output()?;
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("role_admission_refused: unexpected role argument"),
        "{output:?}"
    );
    assert!(!control.try_exists()? && !root.try_exists()?);
    Ok(())
}

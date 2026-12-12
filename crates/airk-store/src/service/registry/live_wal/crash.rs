// SPDX-License-Identifier: Apache-2.0
//! Kill a private fixture after an actual WAL append or checkpoint page write.
use super::*;
use rusqlite::ffi;
use std::{
    ffi::{c_int, c_void},
    io::{BufRead, BufReader},
    marker::PhantomData,
    process::{Command, Stdio},
    sync::{OnceLock, mpsc},
};

const FIXTURE_ROOT: &str = "AIRK_TEST_REGISTRY_WAL_CRASH_ROOT";
const CRASH_PHASE: &str = "AIRK_TEST_REGISTRY_WAL_CRASH_PHASE";
const AT_CUT: &str = "airk registry WAL write reached the interruption boundary";
const CHILD: &str = "service::registry::live_wal::crash::registry_wal_crash_child";

type WritePage = unsafe extern "C" fn(*mut ffi::sqlite3_file, *const c_void, c_int, i64) -> c_int;

struct WriteBoundary {
    write: WritePage,
    partial_frame: bool,
}
static BOUNDARY: OnceLock<WriteBoundary> = OnceLock::new();

struct Hook<'connection> {
    file: *mut ffi::sqlite3_file,
    original: *const ffi::sqlite3_io_methods,
    _methods: Box<ffi::sqlite3_io_methods>,
    _connection: PhantomData<&'connection Connection>,
}

impl Hook<'_> {
    fn install(connection: &Connection, partial_frame: bool) -> Result<Hook<'_>> {
        let mut file = std::ptr::null_mut::<ffi::sqlite3_file>();
        let control = if partial_frame {
            ffi::SQLITE_FCNTL_JOURNAL_POINTER
        } else {
            ffi::SQLITE_FCNTL_FILE_POINTER
        };
        // SAFETY: an initialized connection owns the open SQLite main and
        // WAL handles. The output is one writable SQLite file pointer.
        let status = unsafe {
            ffi::sqlite3_file_control(
                connection.handle(),
                c"main".as_ptr(),
                control,
                (&mut file as *mut *mut ffi::sqlite3_file).cast(),
            )
        };
        ensure!(
            status == ffi::SQLITE_OK && !file.is_null(),
            "fixture VFS handle unavailable"
        );
        // SAFETY: the SQLite connection owns this initialized file for the
        // borrowed lifetime. The fixture replaces only this handle's methods.
        let original = unsafe { (*file).pMethods };
        ensure!(!original.is_null(), "fixture VFS has not opened its file");
        // SAFETY: the VFS table remains live with the borrowed connection.
        let mut methods = Box::new(unsafe { *original });
        let write = methods.xWrite.context("fixture VFS cannot write")?;
        BOUNDARY
            .set(WriteBoundary {
                write,
                partial_frame,
            })
            .map_err(|_| anyhow::anyhow!("duplicate fixture write boundary"))?;
        methods.xWrite = Some(interrupt_after_write);
        // SAFETY: the boxed table stays at this address through Hook::drop.
        unsafe { (*file).pMethods = &*methods };
        Ok(Hook {
            file,
            original,
            _methods: methods,
            _connection: PhantomData,
        })
    }
}

impl Drop for Hook<'_> {
    fn drop(&mut self) {
        // SAFETY: the borrowed connection still owns the file and the original
        // vtable. Restore it before freeing the fixture table.
        unsafe { (*self.file).pMethods = self.original };
    }
}

unsafe extern "C" fn interrupt_after_write(
    file: *mut ffi::sqlite3_file,
    bytes: *const c_void,
    length: c_int,
    offset: i64,
) -> c_int {
    let Some(boundary) = BOUNDARY.get() else {
        return ffi::SQLITE_IOERR_WRITE;
    };
    let length = if boundary.partial_frame {
        length.min(12)
    } else {
        length
    };
    // SAFETY: SQLite supplied live pointers and the original VFS contract
    // permits writing any prefix of the supplied buffer at this offset.
    let status = unsafe { (boundary.write)(file, bytes, length, offset) };
    if status == ffi::SQLITE_OK {
        let mut output = std::io::stdout().lock();
        if writeln!(output, "{AT_CUT}")
            .and_then(|()| output.flush())
            .is_ok()
        {
            // The parent holds the pipe and waits for this exact event before
            // terminating this test child. EOF also prevents a resumed commit.
            let _ = std::io::stdin().read_exact(&mut [0u8; 1]);
            std::process::abort();
        }
        return ffi::SQLITE_IOERR_WRITE;
    }
    status
}

#[test]
fn registry_wal_crash_child() -> Result<()> {
    let Some(root) = std::env::var_os(FIXTURE_ROOT) else {
        return Ok(());
    };
    let root = Path::new(&root).canonicalize()?;
    ensure!(
        root.parent() == Some(std::env::temp_dir().canonicalize()?.as_path()),
        "crash child requires an isolated temporary registry"
    );
    let phase = std::env::var(CRASH_PHASE)?;
    ensure!(
        matches!(phase.as_str(), "commit" | "checkpoint"),
        "invalid crash fixture"
    );
    let lease = super::super::super::ServiceLease::acquire(&root)?;
    let namespace = retained_namespace(&root)?;
    let registry = ServiceRegistry::open_for_service(&lease, namespace)?;
    let connection = &registry.connection;
    connection.pragma_update(None, "wal_autocheckpoint", 0)?;
    let _hook = Hook::install(connection, phase == "commit")?;
    if phase == "commit" {
        connection.execute("UPDATE service_meta SET revision=99 WHERE id=1", [])?;
    } else {
        connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    }
    anyhow::bail!("fixture write returned before interruption")
}

fn kill_at_write(root: &Path, phase: &str) -> Result<()> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .args(["--exact", CHILD, "--nocapture"])
        .env(FIXTURE_ROOT, root)
        .env(CRASH_PHASE, phase)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command.spawn()?;
    let stdout = child.stdout.take().context("fixture stdout missing")?;
    let (signal, reached) = mpsc::sync_channel(1);
    let reader = std::thread::spawn(move || {
        for line in BufReader::new(stdout)
            .lines()
            .map_while(std::result::Result::ok)
        {
            if line.ends_with(AT_CUT) {
                let _ = signal.send(());
                break;
            }
        }
    });
    let event = reached.recv_timeout(Duration::from_secs(15));
    let killed = child.kill();
    let status = child.wait();
    reader.join().expect("fixture reader panicked");
    event.context("fixture did not reach its actual VFS write")?;
    killed.context("fixture exited before its injected cut")?;
    ensure!(!status?.success(), "fixture process was not interrupted");
    Ok(())
}

fn committed_fixture() -> Result<(tempfile::TempDir, Incarnation)> {
    let (directory, lease, namespace) = super::tests::fixture()?;
    let registry = ServiceRegistry::open_for_service(&lease, namespace)?;
    registry
        .connection
        .pragma_update(None, "wal_autocheckpoint", 0)?;
    registry
        .connection
        .execute("UPDATE service_meta SET revision=41 WHERE id=1", [])?;
    Ok((directory, namespace))
}

fn recover(root: &Path, namespace: Incarnation) -> Result<()> {
    let lease = super::super::super::ServiceLease::acquire(root)?;
    ServiceRegistry::recover_existing_after_stop(&lease, namespace)?;
    validate_stopped_registry_files(&root.join(DATABASE))?;
    let mut reopened = ServiceRegistry::open_saved(root)?;
    assert_eq!(reopened.incarnation()?, namespace);
    assert_eq!(reopened.list(None, None, 16)?.revision, 41);
    Ok(())
}

#[test]
fn killed_commit_preserves_the_previous_committed_snapshot_and_discards_a_torn_tail() -> Result<()>
{
    let (fixture, namespace) = committed_fixture()?;
    let root = fixture.path();
    let log = root.join(LOG);
    let original = fs::read(&log)?;
    assert!(original.len() > 32);
    kill_at_write(root, "commit")?;
    let torn = fs::read(&log)?;
    assert_eq!(torn.len(), original.len() + 12);
    assert_eq!(&torn[..original.len()], original);
    recover(root, namespace)
}

#[test]
fn killed_checkpoint_replays_the_committed_snapshot_after_writing_the_main_file() -> Result<()> {
    let (fixture, namespace) = committed_fixture()?;
    let root = fixture.path();
    let before = fs::read(root.join(DATABASE))?;
    let log = fs::read(root.join(LOG))?;
    kill_at_write(root, "checkpoint")?;
    assert_ne!(fs::read(root.join(DATABASE))?, before);
    assert_eq!(fs::read(root.join(LOG))?, log);
    recover(root, namespace)
}

#[test]
fn damaged_complete_frame_refuses_recovery_and_preserves_evidence() -> Result<()> {
    let (fixture, namespace) = committed_fixture()?;
    let root = fixture.path();
    let before = fs::read(root.join(DATABASE))?;
    let wal = root.join(LOG);
    let mut damaged = fs::read(&wal)?;
    damaged[32 + 24] ^= 1;
    fs::write(&wal, &damaged)?;
    let lease = super::super::super::ServiceLease::acquire(root)?;
    let error = ServiceRegistry::recover_existing_after_stop(&lease, namespace)
        .expect_err("accepted a damaged complete frame");
    assert!(format!("{error:#}").contains("WAL frame checksum mismatch"));
    assert_eq!(fs::read(root.join(DATABASE))?, before);
    assert_eq!(fs::read(wal)?, damaged);
    Ok(())
}

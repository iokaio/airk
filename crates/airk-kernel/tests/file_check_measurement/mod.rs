// SPDX-License-Identifier: Apache-2.0
//! Decision 186 measurement on the same native fixture on two source revisions.
#![cfg(windows)]

use airk_core::{
    identity::framed_digest,
    index_freshness::{RefreshAttempt, RefreshReceipt},
    service::{JobKind, JobOutcome, ProjectRegistration},
    stage_timing,
};
use airk_ingest::read_counts::{self, ReadCounts};
use airk_kernel::{Kernel, RefreshRequest};
use airk_store::service::{ProjectLease, data_scope, registry::ServiceRegistry};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File, FileTimes},
    mem::MaybeUninit,
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

const COLLECTION: &str = "h5-measure";
const SOURCE_A: &[u8] = b"original alpha\n";
const SOURCE_B: &[u8] = b"original bravo\n";
const EDIT_B: &[u8] = b"modified bravo\n";
const CONTROL: &[u8] = b".airkignore\nomitted.txt\n";
const DAY_MS: u64 = 86_400_000;
const MINUTE_MS: u64 = 60_000;

fn cpu_100ns() -> Result<u64> {
    let (mut birth, mut exit, mut kernel, mut user) = (
        MaybeUninit::uninit(),
        MaybeUninit::uninit(),
        MaybeUninit::uninit(),
        MaybeUninit::uninit(),
    );
    // SAFETY: the pseudo-handle is valid for this process and the four
    // writable FILETIME slots are initialized on success.
    unsafe {
        if GetProcessTimes(
            GetCurrentProcess(),
            birth.as_mut_ptr(),
            exit.as_mut_ptr(),
            kernel.as_mut_ptr(),
            user.as_mut_ptr(),
        ) == 0
        {
            return Err(std::io::Error::last_os_error()).context("process CPU counters");
        }
        let ticks = |time: windows_sys::Win32::Foundation::FILETIME| {
            (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
        };
        Ok(ticks(kernel.assume_init()) + ticks(user.assume_init()))
    }
}

struct MeasurementOwner {
    kernel: Kernel,
    registry: ServiceRegistry,
    lease: ProjectLease,
    service: airk_core::identity::Incarnation,
}

impl MeasurementOwner {
    fn new(root: &Path, data: &Path, control: &Path) -> Result<Self> {
        fs::create_dir(data)?;
        fs::create_dir(control)?;
        let service = airk_kernel::service_broker::new_instance_id()?;
        let project = ProjectRegistration::new(
            root.to_str().context("fixture source utf8")?.into(),
            data.to_str().context("fixture storage utf8")?.into(),
            COLLECTION.into(),
        )?;
        let mut registry = ServiceRegistry::open(control, service)?;
        registry.register(&project)?;
        data_scope::bind(data, control, registry.incarnation()?)?;
        let mut lease = ProjectLease::acquire(control, project.binding)?;
        registry.admit_worker(&mut lease)?;
        let kernel = Kernel::open_service_collection(root, Some(data.into()), COLLECTION)?;
        Ok(Self {
            kernel,
            registry,
            lease,
            service,
        })
    }
}

fn measure(
    owner: &mut MeasurementOwner,
    phase: &str,
    now_ms: u64,
    monotonic_ms: u64,
    expected_documents: (u64, u64),
    expected_probes: u64,
) -> Result<RefreshReceipt> {
    let job = owner.registry.enqueue_internal(
        owner.lease.identity().0,
        owner.service,
        JobKind::Index,
        airk_kernel::service_broker::new_instance_id()?,
    )?;
    let claimed = owner
        .registry
        .claim_job_id(&owner.lease, job.id)?
        .context("automatic job was not claimed")?;
    let attempt = RefreshAttempt {
        job_id: job.id,
        attempt: claimed.attempts,
    };
    assert_eq!(attempt.attempt, 1);
    stage_timing::reset();
    let start = Instant::now();
    let cpu = cpu_100ns()?;
    let scan = || {
        owner.kernel.refresh_service_sources(RefreshRequest {
            refresh: Some(attempt),
            ..Default::default()
        })
    };
    #[cfg(feature = "test-support")]
    let (_, receipt) = airk_kernel::with_test_file_values(
        std::rc::Rc::new(std::cell::RefCell::new(NativeClock {
            native: Default::default(),
            wall_ns: i64::try_from(now_ms * 1_000_000)?,
            elapsed_ns: i64::try_from(monotonic_ms * 1_000_000)?,
        })),
        scan,
    )?;
    #[cfg(not(feature = "test-support"))]
    let (_, receipt) = scan()?;
    let elapsed_us = start.elapsed().as_micros();
    let cpu_100ns = cpu_100ns()? - cpu;
    assert_eq!(receipt.proof.refresh, Some(attempt));
    owner.registry.complete_job(
        &owner.lease,
        job.id,
        JobOutcome::Succeeded {
            revision: Some(receipt.proof.publication),
        },
    )?;
    let ReadCounts {
        documents,
        ignore,
        repository,
        headers,
        probes,
    } = read_counts::last().context("the automatic scan did not record its reads")?;
    let stages = stage_timing::snapshot();
    assert!(!stages.is_empty(), "enable airk-core/stage-timing");
    let stage_calls = |name| {
        stages
            .iter()
            .find(|stage| stage.stage == name)
            .map_or(0, |stage| stage.calls)
    };
    println!(
        "{}",
        serde_json::json!({
            "phase": phase,
            "job": job.id,
            "attempt": attempt.attempt,
            "clock": cfg!(feature = "test-support").then_some([now_ms, monotonic_ms]),
            "documents": [documents.opens, documents.bytes],
            "ignore": [ignore.opens, ignore.bytes],
            "repository": [repository.opens, repository.bytes],
            "headers": [headers.opens, headers.bytes],
            "probes": probes,
            "cpu_100ns": cpu_100ns,
            "elapsed_us": elapsed_us,
            "stages": stages
        }),
    );
    assert_eq!(
        (documents.opens, documents.bytes),
        expected_documents,
        "{phase}"
    );
    assert_eq!(probes, expected_probes, "{phase}");
    assert_eq!(stage_calls("scan.read"), documents.opens, "{phase}");
    assert_eq!(repository.opens, 0, "{phase}");
    assert_eq!(headers.opens, 0, "{phase}");
    if cfg!(feature = "test-support") {
        assert!(
            ignore.opens >= 1 && ignore.bytes >= CONTROL.len() as u64,
            "{phase}"
        );
        assert_eq!(stage_calls("scan.probe"), probes, "{phase}");
    } else {
        assert_eq!((ignore.opens, ignore.bytes), (0, 0), "{phase}");
    }
    Ok(receipt)
}

#[cfg(feature = "test-support")]
struct NativeClock {
    native: airk_ingest::file_checks::NativeValues,
    wall_ns: i64,
    elapsed_ns: i64,
}

#[cfg(feature = "test-support")]
impl airk_ingest::file_checks::ValueSource for NativeClock {
    fn file(&mut self, file: &File, path: &Path) -> airk_ingest::file_checks::Observation {
        self.native.file(file, path)
    }

    fn now_unix_ns(&mut self) -> i64 {
        self.wall_ns
    }

    fn elapsed_ns(&mut self) -> i64 {
        self.elapsed_ns
    }
}

fn write_document(path: &Path, bytes: &[u8], observed_at: SystemTime) -> Result<()> {
    fs::write(path, bytes)?;
    File::options()
        .write(true)
        .open(path)?
        .set_times(FileTimes::new().set_modified(observed_at))?;
    Ok(())
}

#[test]
#[ignore = "runs alone with airk-core/stage-timing and a guarded AIRK_H5_FIXTURE"]
fn native_automatic_file_read_measurement() -> Result<()> {
    let candidate = cfg!(feature = "test-support");
    if !candidate {
        ensure!(
            std::env::var("AIRK_H5_BASELINE").as_deref() == Ok("6ffd012b1"),
            "baseline requires the instrumented 6ffd012b1 tree",
        );
    }
    let fixture =
        std::path::PathBuf::from(std::env::var_os("AIRK_H5_FIXTURE").context("fixture path")?);
    ensure!(
        fixture.is_absolute(),
        "supply an absolute private fixture path"
    );
    let fixture = fixture.canonicalize()?;
    ensure!(
        fs::read(fixture.join("h5-owned"))? == b"private H5 fixture\n",
        "foreign fixture directory",
    );
    let root = fixture.join("source");
    let state = tempfile::tempdir_in(&fixture)?;
    let data = state.path().join("data");
    let original_time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    write_document(&root.join("a.txt"), SOURCE_A, original_time)?;
    write_document(&root.join("b.txt"), SOURCE_B, original_time)?;
    fs::write(root.join(".airkignore"), CONTROL)?;
    fs::write(root.join("omitted.txt"), b"never count this file\n")?;
    let mut owner = MeasurementOwner::new(&root, &data, &state.path().join("control"))?;
    // Put the first index immediately before its slot, then prime during the
    // grace period. Both measured checks are past the grace period and the
    // original file change times are older than the injected scan margins.
    let current_day =
        u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())? / DAY_MS;
    let digest = framed_digest(b"airk/full-read-time/1", &[COLLECTION.as_bytes()]);
    let offset = u64::from_be_bytes(digest.as_bytes()[..8].try_into()?) % DAY_MS;
    let slot = (current_day + 2) * DAY_MS + offset;
    let first = slot - 10_000;
    let prime = slot + 1_000;
    let unchanged = slot + 16 * MINUTE_MS;
    let edited = unchanged + 4_000;
    let monotonic = |wall_ms| 120_000 + wall_ms - first;
    let both = (SOURCE_A.len() + SOURCE_B.len()) as u64;

    #[cfg(windows)]
    if let Some(output) = std::env::var_os("AIRK_TEST_MOUNT_OUTPUT") {
        let output = std::path::PathBuf::from(output);
        ensure!(
            output.is_absolute() && root.starts_with(output.canonicalize()?),
            "mounted refusal requires a fixture under AIRK_TEST_MOUNT_OUTPUT"
        );
        let error = measure(&mut owner, "initial", first, monotonic(first), (2, both), 0)
            .err()
            .context("traversal through the mounted folder unexpectedly succeeded")?;
        assert!(
            error
                .chain()
                .any(|cause| cause.to_string() == "source traversal encountered a reparse point"),
            "{error:#}"
        );
        println!("mounted folder refused by the protected source traversal: {error:#}");
        return Ok(());
    }

    let first_result = measure(&mut owner, "initial", first, monotonic(first), (2, both), 0)?;
    let primed = measure(&mut owner, "prime", prime, monotonic(prime), (2, both), 0)?;
    assert_eq!(primed.proof.publication, first_result.proof.publication);
    #[cfg(feature = "test-support")]
    {
        let collection = airk_store::service::collection::Collection::existing(
            &data,
            root.to_str().context("fixture source utf8")?,
            COLLECTION,
        )?;
        let stored = collection.selected_store()?.plain_read()?.stored_files()?;
        let checks = stored
            .checks
            .context("missing candidate file check record")?;
        assert_eq!(checks.full_read_unix_ms, Some(prime));
        assert!(unchanged > slot + 15 * MINUTE_MS && prime > slot);
        println!("daily_slot_ms={slot} full_read_unix_ms={prime} measurement_ms={unchanged}");
    }
    let (opens, bytes, probes) = if candidate { (0, 0, 2) } else { (2, both, 0) };
    let same = measure(
        &mut owner,
        "same",
        unchanged,
        monotonic(unchanged),
        (opens, bytes),
        probes,
    )?;
    assert_eq!(same.proof.publication, primed.proof.publication);
    assert_eq!(SOURCE_B.len(), EDIT_B.len());
    write_document(
        &root.join("b.txt"),
        EDIT_B,
        original_time + Duration::from_secs(10),
    )?;
    let (opens, bytes, probes) = if candidate {
        (1, EDIT_B.len() as u64, 2)
    } else {
        (2, both, 0)
    };
    let changed = measure(
        &mut owner,
        "same-size-edit",
        edited,
        monotonic(edited),
        (opens, bytes),
        probes,
    )?;
    assert_ne!(changed.proof.publication, same.proof.publication);
    Ok(())
}

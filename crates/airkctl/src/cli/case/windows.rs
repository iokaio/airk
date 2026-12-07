// SPDX-License-Identifier: Apache-2.0
//! Windows foreground witness for one exact native executable.
use super::{CaseRefusal as Refusal, Context};
use crate::{install, workbench::broker::TerminalWorkbenchOwner};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    service::{ControlMethod, ControlResponse, WindowLease},
    workbench_records::{
        CASE_BUILD_LIMIT, CASE_FIXTURE_LIMIT, CASE_OUTPUT_LIMIT, CASE_TIMEOUT, CaseObservation,
        CaseRunDeclaration, MANUSCRIPT_DOCX, WorkbenchId, require_unique_json_keys,
    },
};
use airk_ipc::{
    endpoint::create_private_file_at,
    workbench_recording::{
        self as wire, Channel, Code, Reply, Request,
        case_files::{DOCUMENT, OUTPUTS, PinnedInput, RECORDS, STAGING, digest, open_run_dir},
    },
};
use airk_process::child_job::{ChildJob, JobSettlement};
use anyhow::{Context as _, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    ffi::OsStr,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{RecvTimeoutError, sync_channel},
    time::{Duration, Instant},
};

pub(super) fn execute(
    cx: &mut Context,
    selected_control: Option<&Path>,
) -> Result<WorkbenchId, Refusal> {
    let mut bytes = Vec::new();
    cx.io
        .stdin
        .take(wire::MAX_FRAME_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Refusal::NoWitnessedRun)?;
    if bytes.len() > wire::MAX_FRAME_BYTES || require_unique_json_keys(&bytes).is_err() {
        return Err(Refusal::NoWitnessedRun);
    }
    let declaration: CaseRunDeclaration =
        serde_json::from_slice(&bytes).map_err(|_| Refusal::NoWitnessedRun)?;
    if declaration.format != MANUSCRIPT_DOCX {
        return Err(Refusal::FormatMismatch);
    }
    declaration
        .reviewed_case()
        .map_err(|_| Refusal::AssertionsMismatch)?;
    let install::Discovery::Verified(installation) = install::discover() else {
        return Err(Refusal::NoWitnessedRun);
    };
    let control = PathBuf::from(&installation.record.locations.state);
    if let Some(selected) = selected_control
        && !selected
            .canonicalize()
            .ok()
            .zip(control.canonicalize().ok())
            .is_some_and(|(selected, installed)| selected == installed)
    {
        return Err(Refusal::OutOfScope);
    }
    let window = TerminalWorkbenchOwner::open_case(declaration.selection.clone())
        .map_err(|_| Refusal::Stale)?;
    let (expected_instance, window_id, lease) = window.case_credentials();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Refusal::NoWitnessedRun)?;
    runtime.block_on(async {
        let (mut channel, instance) = wire::connect_verified(&installation)
            .await
            .map_err(|_| Refusal::NoWitnessedRun)?;
        if instance != expected_instance {
            return Err(Refusal::Stale);
        }
        let generation = fresh().map_err(|_| Refusal::NoWitnessedRun)?;
        let expected_build = declaration.build.artifact_sha256;
        let expected_fixture = declaration
            .fixture
            .content_sha256
            .ok_or(Refusal::FixtureChanged)?;
        let deadline = Instant::now() + CASE_TIMEOUT;
        let reserved = exchange(
            &mut channel,
            Request::BeginCaseWitness {
                expected_instance,
                owner_generation: generation,
                window_id,
                lease: lease.clone(),
                declaration: Box::new(declaration),
            },
            deadline,
        )
        .await?;
        let Reply::CaseWitnessReserved {
            run_id,
            build,
            fixture,
            ..
        } = reserved
        else {
            return Err(refusal(reserved));
        };
        let observed = match with_live_window(&control, expected_instance, window_id, lease, || {
            witness(
                &control,
                run_id,
                &build,
                &fixture,
                expected_build,
                expected_fixture,
                deadline,
            )
        }) {
            Ok(observed) => observed,
            Err(reason) => {
                let _ = exchange(
                    &mut channel,
                    Request::CancelCaseWitness { run_id },
                    deadline,
                )
                .await;
                return Err(reason);
            }
        };
        match exchange(
            &mut channel,
            Request::FinishCaseWitness { run_id, observed },
            deadline,
        )
        .await?
        {
            Reply::CaseWitnessRecorded {
                run_id: recorded, ..
            } if recorded == run_id => Ok(recorded),
            other => Err(refusal(other)),
        }
    })
}

fn with_live_window<T>(
    control: &Path,
    instance: Incarnation,
    window_id: Incarnation,
    lease: WindowLease,
    run: impl FnOnce() -> Result<T, Refusal>,
) -> Result<T, Refusal> {
    let (close, live) = sync_channel(1);
    std::thread::scope(|scope| {
        let renewal = scope.spawn(move || {
            while live.recv_timeout(Duration::from_secs(10)) == Err(RecvTimeoutError::Timeout) {
                let response = crate::service::request_fenced(
                    control,
                    ControlMethod::WindowRenew {
                        connection_class: None,
                        window_id,
                        lease: lease.clone(),
                    },
                    env!("CARGO_PKG_VERSION"),
                    Some(instance),
                );
                if !matches!(response, Ok(ControlResponse::WindowRenewed { .. })) {
                    return Err(Refusal::Stale);
                }
            }
            Ok(())
        });
        let result = run();
        let _ = close.send(());
        renewal.join().map_err(|_| Refusal::Stale)??;
        result
    })
}

async fn exchange(
    channel: &mut Channel,
    request: Request,
    deadline: Instant,
) -> Result<Reply, Refusal> {
    channel
        .exchange_with_witness(
            fresh().map_err(|_| Refusal::NoWitnessedRun)?,
            request,
            Default::default(),
            deadline.saturating_duration_since(Instant::now()),
            |_, _| anyhow::bail!("unexpected case-witness request"),
        )
        .await
        .map_err(|_| Refusal::NoWitnessedRun)
}

fn fresh() -> Result<Incarnation> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|error| anyhow::anyhow!("{error}"))?;
    ensure!(bytes != [0; 16], "invalid native request ID");
    Ok(Incarnation::from_bytes(bytes))
}

fn refusal(reply: Reply) -> Refusal {
    match reply {
        Reply::CaseWitnessRefused { reason } => reason,
        Reply::Refused {
            code: Code::RecordingScopeStale,
            ..
        } => Refusal::Stale,
        _ => Refusal::NoWitnessedRun,
    }
}

fn witness(
    control: &Path,
    run_id: WorkbenchId,
    build: &Path,
    fixture: &Path,
    expected_build: Sha256Digest,
    expected_fixture: Sha256Digest,
    deadline: Instant,
) -> Result<CaseObservation, Refusal> {
    let exe = PinnedInput::open(build, true).map_err(|_| Refusal::CustodyUnavailable)?;
    let held_fixture =
        PinnedInput::open(fixture, false).map_err(|_| Refusal::CustodyUnavailable)?;
    let input = held_fixture
        .bytes(CASE_FIXTURE_LIMIT)
        .map_err(|_| Refusal::CustodyUnavailable)?;
    let build_sha256 = exe
        .sha256(CASE_BUILD_LIMIT)
        .map_err(|_| Refusal::CustodyUnavailable)?;
    let fixture_sha256 = Sha256Digest::from_bytes(Sha256::digest(&input).into());
    if build_sha256 != expected_build {
        return Err(Refusal::BuildMismatch);
    }
    if fixture_sha256 != expected_fixture {
        return Err(Refusal::FixtureChanged);
    }
    let directory = open_run_dir(control, run_id).map_err(|_| Refusal::CustodyUnavailable)?;
    let cwd = control.join(RECORDS).join(OUTPUTS).join(run_id.to_string());
    let stage = create_private_file_at(&directory, OsStr::new(STAGING))
        .map_err(|_| Refusal::CustodyUnavailable)?;
    let job =
        ChildJob::unassigned_with_process_limit(1).map_err(|_| Refusal::CustodyUnavailable)?;
    let settlement = job
        .watch_settlement()
        .map_err(|_| Refusal::CustodyUnavailable)?;
    if Instant::now() >= deadline
        || !build
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    {
        return Err(Refusal::CustodyUnavailable);
    }
    let child = job
        .spawn_admitted_command(
            build,
            &[MANUSCRIPT_DOCX.into()],
            &cwd,
            &BTreeMap::new(),
            |child| {
                ensure!(
                    Instant::now() < deadline && child.assigned_to(&job)?,
                    "case child is not in its own Job"
                );
                let mapped = PinnedInput::open(&child.image_path()?, true)?;
                ensure!(
                    exe.same_file(&mapped)?,
                    "case process mapped a different image"
                );
                Ok(())
            },
        )
        .map_err(|_| Refusal::CustodyUnavailable)?;
    let output_sha256 = capture(&job, &settlement, child, stage, input, deadline)
        .map_err(|error| output_failure("capture", error))?;
    directory
        .publish_file(OsStr::new(STAGING), OsStr::new(DOCUMENT), false)
        .map_err(|error| output_failure("publish", error))?;
    directory
        .sync_all()
        .map_err(|error| output_failure("flush", error.into()))?;
    Ok(CaseObservation {
        build_sha256,
        fixture_sha256,
        output_sha256,
    })
}

fn output_failure(stage: &str, error: anyhow::Error) -> Refusal {
    #[cfg(any(test, feature = "test-support"))]
    eprintln!("Case witness {stage}: {error:#}");
    let _ = (stage, error);
    Refusal::OutputNotFromRun
}

fn capture(
    job: &ChildJob,
    settlement: &JobSettlement<'_>,
    mut child: airk_process::AtomicJobChild,
    stage: File,
    input: Vec<u8>,
    deadline: Instant,
) -> Result<Sha256Digest> {
    let mut stdin = child.stdin.take().context("case stdin unavailable")?;
    let stdout = child.stdout.take().context("case stdout unavailable")?;
    let mut stderr = child.stderr.take().context("case stderr unavailable")?;
    std::thread::scope(|scope| {
        let send = scope.spawn(move || stdin.write_all(&input));
        let save = scope.spawn(move || spool(stdout, stage));
        let discard = scope.spawn(move || io::copy(&mut stderr, &mut io::sink()));
        let outcome = child.wait_until(deadline);
        if outcome.is_err() {
            job.drain();
        }
        let delivered = send
            .join()
            .map_err(|_| anyhow::anyhow!("case input worker failed"))?;
        let saved = save
            .join()
            .map_err(|_| anyhow::anyhow!("case output worker failed"))?;
        let discarded = discard
            .join()
            .map_err(|_| anyhow::anyhow!("case stderr worker failed"))?;
        delivered.context("deliver case stdin")?;
        discarded.context("drain case stderr")?;
        let output = saved.context("save case stdout")?;
        let exit = outcome.context("wait for case exit")?;
        ensure!(exit.success(), "case executable returned {exit}");
        settlement
            .wait_empty(deadline)
            .context("settle the case Job")?;
        ensure!(
            Instant::now() < deadline,
            "case execution deadline expired after exit"
        );
        Ok(output)
    })
}

fn spool(stdout: File, mut stage: File) -> Result<Sha256Digest> {
    let mut limited = stdout.take(CASE_OUTPUT_LIMIT);
    let written = io::copy(&mut limited, &mut stage)?;
    let mut extra = [0; 1];
    ensure!(
        written != 0 && limited.into_inner().read(&mut extra)? == 0,
        "case stdout is empty or exceeds its byte limit"
    );
    stage.sync_all()?;
    digest(&stage, CASE_OUTPUT_LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_ipc::endpoint::{create_root, create_root_at};
    use airk_process::directory::OpenedDirectory;

    #[test]
    fn case_native_capture_publishes_exact_stdout() -> Result<()> {
        let owner = tempfile::tempdir()?;
        let root = owner.path().join("control");
        create_root(&root)?;
        let control = OpenedDirectory::open(&root)?;
        let records = create_root_at(&control, OsStr::new(RECORDS))?;
        let outputs = create_root_at(&records, OsStr::new(OUTPUTS))?;
        let id = WorkbenchId::try_from(Incarnation::from_bytes([19; 16]))?;
        create_root_at(&outputs, OsStr::new(&id.to_string()))?;
        let build = owner.path().join("exporter.exe");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../airk-cli/tests/fixtures/case_witness/exporter.rs");
        let compiled = std::process::Command::new("rustc")
            .args(["--edition", "2024"])
            .arg(source)
            .arg("-o")
            .arg(&build)
            .output()?;
        ensure!(
            compiled.status.success(),
            "failed to build the fixture executable: {}",
            String::from_utf8_lossy(&compiled.stderr)
        );
        let fixture = owner.path().join("fixture.txt");
        std::fs::write(&fixture, b"BLUE HARBOR")?;
        let build_sha = PinnedInput::open(&build, true)?.sha256(CASE_BUILD_LIMIT)?;
        let fixture_sha = PinnedInput::open(&fixture, false)?.sha256(CASE_FIXTURE_LIMIT)?;
        let observed = witness(
            &root,
            id,
            &build,
            &fixture,
            build_sha,
            fixture_sha,
            Instant::now() + CASE_TIMEOUT,
        )?;
        let saved = open_run_dir(&root, id)?.open_regular_file(OsStr::new(DOCUMENT))?;
        assert_eq!(digest(&saved, CASE_OUTPUT_LIMIT)?, observed.output_sha256);
        assert_eq!(
            (observed.build_sha256, observed.fixture_sha256),
            (build_sha, fixture_sha)
        );
        Ok(())
    }
}

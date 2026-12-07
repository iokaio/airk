// SPDX-License-Identifier: Apache-2.0
//! Standalone offline inference gate for a packaged service image.

use super::model::{self, Bundle, Resident};
use airk_core::workbench_scoring::{GTE_COLD_MS, GTE_GPU_COLD_MS, GteRoute};
use anyhow::{Context, Result, ensure};
use ort::session::RunOptions;
use std::time::{Duration, Instant};

const QUERY: &str = "When does the bank post the settlement payout date?";
const PASSAGE: &str = "Settlement date: the date the bank posts the payout.";
// Row zero of gte-panel-tensors.json and gte-panel-int8.json. The Python
// ORT 1.30.0 reference independently froze the pair and the INT8 logit.
const IDS: [i64; 28] = [
    50281, 3039, 1057, 253, 4310, 1501, 253, 10858, 2075, 483, 3522, 32, 50282, 52, 3592, 1338,
    3522, 27, 253, 3522, 253, 4310, 9319, 253, 2075, 483, 15, 50282,
];
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
const INT8_LOGIT: f32 = 3.270_627_3;
const INT8_TOLERANCE: f32 = 1e-4;
// Independent Python ORT 1.30.0 BASIC reference on the same FP16 graph.
const FP16_LOGIT: f32 = 3.265_836_2;
const FP16_TOLERANCE: f32 = 0.01;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub(super) fn darwin_arm64_int8_witness() -> Result<[f32; 30]> {
    use airk_core::{
        identity::Sha256Digest,
        workbench_scoring::{GteCatalog, raw_digest},
    };

    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Witness {
        schema: String,
        target: String,
        ort_version: String,
        ort_lock_sha256: Sha256Digest,
        graph_sha256: Sha256Digest,
        tensors_sha256: Sha256Digest,
        scores_in_panel_order: [f32; 30],
    }

    let witness: Witness = serde_json::from_slice(include_bytes!(
        "../../../../../scripts/workbench-scoring/gte-panel-darwin-arm64-int8.json"
    ))?;
    let tensors = include_bytes!("../../../../../scripts/workbench-scoring/gte-panel-tensors.json");
    let ort_lock = include_bytes!("../../../../../scripts/static-onnx-runtime-lock.json");
    let catalog = GteCatalog::decode(super::CATALOG)?;
    // SAFETY: the statically linked ORT API base and its version string have
    // process lifetime. Reading them does not create an ORT environment.
    let version = unsafe {
        let base = ort::sys::OrtGetApiBase();
        ensure!(!base.is_null(), "gte linked ORT API base unavailable");
        let text = ((*base).GetVersionString)();
        ensure!(!text.is_null(), "gte linked ORT version unavailable");
        std::ffi::CStr::from_ptr(text).to_str()?
    };
    ensure!(
        witness.schema == "airk.workbench.gte-panel-reference/1"
            && witness.target == "aarch64-apple-darwin"
            && witness.ort_version == version
            && witness.ort_lock_sha256 == raw_digest(ort_lock)
            && witness.tensors_sha256 == raw_digest(tensors)
            && catalog.files.iter().any(|file| {
                file.path == GteRoute::Cpu.graph() && file.sha256 == witness.graph_sha256
            })
            && witness
                .scores_in_panel_order
                .iter()
                .all(|score| score.is_finite()),
        "gte Darwin arm64 INT8 witness identity differs"
    );
    Ok(witness.scores_in_panel_order)
}

const TIMING_PAIRS: usize = 4;
const TIMING_RUNS: usize = 7;

pub(crate) fn run(gpu: bool, timing: bool) -> Result<serde_json::Value> {
    let route = if gpu {
        model::configured_gpu_route()
            .context("gte GPU qualification refused: ProviderUnavailable")?
    } else {
        GteRoute::Cpu
    };
    let budget = if timing {
        Duration::from_secs(60)
    } else if gpu {
        // The GPU route is admitted off the request path with its own budget.
        Duration::from_millis(GTE_GPU_COLD_MS)
    } else {
        Duration::from_millis(GTE_COLD_MS)
    };
    let deadline = Instant::now() + budget;
    let (finished, wait) = std::sync::mpsc::channel::<()>();
    // Session creation cannot be interrupted through RunOptions. This is
    // a standalone command process, so it can enforce the deadline itself.
    let watchdog = std::thread::spawn(move || {
        if wait.recv_timeout(budget) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            eprintln!("Workbench scoring qualification exceeded its deadline");
            std::process::exit(1);
        }
    });
    let result = (|| {
        let executable = model::executable()
            .map_err(|reason| anyhow::anyhow!("gte executable refused: {reason:?}"))?;
        let bundle = Bundle::load(&executable, route, deadline)
            .map_err(|reason| anyhow::anyhow!("gte payload refused: {reason:?}"))?;
        let scratch = gpu.then(tempfile::tempdir).transpose()?;
        let lease = scratch
            .as_ref()
            .map(|scratch| -> Result<_> {
                let root = scratch.path().join("owner");
                airk_ipc::endpoint::prepare_root(&root)?;
                Ok(std::sync::Arc::new(
                    airk_store::service::ServiceLease::acquire(&root)?,
                ))
            })
            .transpose()?;
        let options = RunOptions::new()?;
        let opening = Instant::now();
        let mut resident =
            Resident::open(bundle, route, lease, &options, deadline).map_err(|reason| {
                #[cfg(all(
                    feature = "gte-cuda",
                    target_arch = "x86_64",
                    any(windows, all(target_os = "linux", target_env = "gnu"))
                ))]
                if let Some(detail) = super::gpu::last_admission_error() {
                    return anyhow::anyhow!("gte session refused: {reason:?} ({detail})");
                }
                anyhow::anyhow!("gte session refused: {reason:?}")
            })?;
        let open_ms = opening.elapsed().as_secs_f64() * 1000.0;
        let logit = resident.qualify_pair(QUERY, PASSAGE, &IDS, &options, deadline)?;
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let int8_reference = darwin_arm64_int8_witness()?[0];
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        let int8_reference = INT8_LOGIT;
        let (reference, tolerance) = match route {
            GteRoute::Cpu => (int8_reference, INT8_TOLERANCE),
            GteRoute::Cuda => (FP16_LOGIT, FP16_TOLERANCE),
        };
        let error = (logit - reference).abs();
        ensure!(
            error <= tolerance,
            "gte {route:?} reference error {error} for logit {logit}"
        );
        let peak = peak_rss_bytes().context("gte peak resident memory unavailable")?;
        ensure!(
            peak < (2 << 30),
            "gte resident memory exceeded its bound: {peak}"
        );
        ensure!(Instant::now() < deadline, "gte qualification timed out");
        let mut report = serde_json::json!({
            "backend": route.backend(),
            "logit": logit,
            "reference_logit": reference,
            "tolerance": tolerance,
            "tolerance_passed": true,
            "peak_resident_bytes": peak,
        });
        if timing {
            // Same shape on both routes: four pairs of about 440 tokens each.
            let passage =
                "The service loads the scoring graph once and returns one logit for each pair. "
                    .repeat(28);
            let inputs = vec![passage; TIMING_PAIRS];
            let mut samples = Vec::with_capacity(TIMING_RUNS);
            for _ in 0..=TIMING_RUNS {
                let started = Instant::now();
                let logits = resident
                    .score(QUERY, &inputs, &options, deadline)
                    .map_err(|reason| anyhow::anyhow!("gte timing batch refused: {reason:?}"))?;
                ensure!(
                    logits.len() == TIMING_PAIRS && logits.iter().all(|v| v.is_finite()),
                    "gte timing batch returned invalid logits"
                );
                samples.push(started.elapsed().as_secs_f64() * 1000.0);
            }
            let first = samples.remove(0);
            samples.sort_by(f64::total_cmp);
            report["timing"] = serde_json::json!({
                "session_open_ms": open_ms,
                "pairs": TIMING_PAIRS,
                "first_batch_ms": first,
                "warm_batch_ms": {
                    "runs": samples.len(),
                    "min": samples[0],
                    "p50": samples[samples.len() / 2],
                    "max": samples[samples.len() - 1],
                },
                "peak_resident_bytes_after": peak_rss_bytes(),
            });
            report["panel"] = panel_against_fp32(&mut resident, &options, deadline)?;
        }
        if gpu {
            report["placement"] = resident
                .placement_report()
                .context("gte session lacked GPU placement evidence")?;
        }
        Ok(report)
    })();
    drop(finished);
    watchdog
        .join()
        .map_err(|_| anyhow::anyhow!("gte deadline watcher failed"))?;
    result
}

#[cfg(windows)]
pub(super) fn peak_rss_bytes() -> Option<u64> {
    use windows_sys::Win32::System::{
        ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
        Threading::GetCurrentProcess,
    };

    let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size,
        ..Default::default()
    };
    // SAFETY: current-process pseudo handle and writable native output record.
    let status = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
    (status != 0).then_some(counters.PeakWorkingSetSize as u64)
}

#[cfg(unix)]
pub(super) fn peak_rss_bytes() -> Option<u64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: getrusage writes precisely this process's native rusage record.
    let peak = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0 {
            return None;
        }
        u64::try_from(usage.assume_init().ru_maxrss).ok()?
    };
    #[cfg(target_os = "linux")]
    return peak.checked_mul(1024);
    #[cfg(not(target_os = "linux"))]
    Some(peak)
}

#[cfg(not(any(windows, unix)))]
pub(super) fn peak_rss_bytes() -> Option<u64> {
    None
}

/// Score the frozen 30-pair, 10-group panel on the resident route and compare it
/// with the independent FP32 reference: per-pair logit error and, per group of
/// three passages, whether the ranking order matches.
fn panel_against_fp32(
    resident: &mut Resident,
    options: &RunOptions,
    deadline: Instant,
) -> Result<serde_json::Value> {
    #[derive(serde::Deserialize)]
    struct Reference {
        scores_in_panel_order: Vec<f32>,
    }
    let reference: Reference = serde_json::from_slice(include_bytes!(
        "../../../../../scripts/workbench-scoring/gte-panel-fp32.json"
    ))?;
    let panel = include_str!("../../../../../scripts/workbench-scoring/gte-panel.tsv");
    let rows: Vec<(&str, String)> = panel
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let mut fields = line.splitn(4, '\t');
            let query = fields.next().unwrap_or_default();
            let passage = fields.nth(2).unwrap_or_default().replace("\\n", "\n");
            (query, passage)
        })
        .collect();
    ensure!(
        rows.len() == 30 && reference.scores_in_panel_order.len() == 30,
        "gte panel or FP32 reference roster differs"
    );
    let order = |logits: &[f32]| {
        super::presentation::order(logits.to_vec())
            .into_iter()
            .map(|position| position.ordinary_rank)
            .collect::<Vec<_>>()
    };
    let (mut maximum, mut total, mut matching) = (0.0_f32, 0.0_f32, 0);
    for (group, expected) in reference
        .scores_in_panel_order
        .as_chunks::<3>()
        .0
        .iter()
        .enumerate()
    {
        let query = rows[group * 3].0;
        let passages: Vec<String> = rows[group * 3..group * 3 + 3]
            .iter()
            .map(|(_, passage)| passage.clone())
            .collect();
        let logits = resident
            .score(query, &passages, options, deadline)
            .map_err(|reason| anyhow::anyhow!("gte panel group {group} refused: {reason:?}"))?;
        ensure!(logits.len() == 3, "gte panel group {group} logit count");
        for (observed, wanted) in logits.iter().zip(expected) {
            let error = (observed - wanted).abs();
            maximum = maximum.max(error);
            total += error;
        }
        matching += usize::from(order(&logits) == order(expected));
    }
    Ok(serde_json::json!({
        "pairs": 30,
        "groups": 10,
        "groups_matching_fp32_order": matching,
        "max_abs_error_vs_fp32": maximum,
        "mean_abs_error_vs_fp32": total / 30.0,
    }))
}

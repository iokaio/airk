// SPDX-License-Identifier: Apache-2.0
//! Standalone offline inference gate for a packaged service image.

use super::model::{self, Bundle, Resident};
use airk_core::workbench_scoring::{GTE_COLD_MS, GteRoute};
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

pub(crate) fn run(timing: bool) -> Result<serde_json::Value> {
    let route = GteRoute::Cpu;
    let budget = if timing {
        Duration::from_secs(60)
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
        let options = RunOptions::new()?;
        let opening = Instant::now();
        // The Balanced preset's policy for this host, as the service uses.
        let policy = model::ThreadPolicy::for_host(
            std::thread::available_parallelism().map_or(1, usize::from),
            airk_core::service_resources::ResourcePreset::Balanced,
        );
        let mut resident = Resident::open(bundle, policy, None)
            .map_err(|reason| anyhow::anyhow!("gte session refused: {reason:?}"))?;
        let open_ms = opening.elapsed().as_secs_f64() * 1000.0;
        let logit = resident.qualify_pair(QUERY, PASSAGE, &IDS, &options)?;
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let int8_reference = darwin_arm64_int8_witness()?[0];
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        let int8_reference = INT8_LOGIT;
        let (reference, tolerance) = (int8_reference, INT8_TOLERANCE);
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
                let logits = logits.logits;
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
        Ok(report)
    })();
    drop(finished);
    watchdog
        .join()
        .map_err(|_| anyhow::anyhow!("gte deadline watcher failed"))?;
    result
}

/// The frozen 30-pair INT8 witness for this target, in panel order.
fn int8_witness() -> Result<Vec<f32>> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    return Ok(darwin_arm64_int8_witness()?.to_vec());
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        #[derive(serde::Deserialize)]
        struct Scores {
            scores_in_panel_order: Vec<f32>,
        }
        let scores: Scores = serde_json::from_slice(include_bytes!(
            "../../../../../scripts/workbench-scoring/gte-panel-int8.json"
        ))?;
        Ok(scores.scores_in_panel_order)
    }
}

/// Parse `1x4,2x2s`: sessions, `x`, intra-op threads, and `s` for spinning.
fn thread_policies(list: &str) -> Result<Vec<model::ThreadPolicy>> {
    list.split(',')
        .map(|item| {
            let (item, spinning) = match item.strip_suffix('s') {
                Some(item) => (item, true),
                None => (item, false),
            };
            let (sessions, threads) = item
                .split_once('x')
                .context("a thread policy is SESSIONSxTHREADS, with s for spinning")?;
            let policy = model::ThreadPolicy {
                sessions: sessions.parse()?,
                intra_threads: threads.parse()?,
                spinning,
            };
            ensure!(
                (1..=8).contains(&policy.sessions) && (1..=64).contains(&policy.intra_threads),
                "a thread policy takes 1 to 8 sessions and 1 to 64 threads"
            );
            Ok(policy)
        })
        .collect()
}

/// Diagnostic only: time eight-pair requests under chosen thread policies
/// and check every session of each policy against the INT8 witness
/// (decision 86, item 4). It never gates packaging and changes no setting.
pub(crate) fn run_threads(args: &[String]) -> Result<serde_json::Value> {
    #[derive(serde::Deserialize)]
    struct Frozen {
        indices: [usize; 1],
        input_ids: Vec<i64>,
    }
    let mut policies = vec![model::ThreadPolicy::DEFAULT];
    let (mut tokens, mut runs, mut pairs) = (vec![128_usize, 256, 512], 10_usize, 8_usize);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().with_context(|| format!("{arg} takes a value"));
        match arg.as_str() {
            "--policies" => policies = thread_policies(value()?)?,
            "--tokens" => {
                tokens = value()?
                    .split(',')
                    .map(str::parse)
                    .collect::<Result<_, _>>()?;
            }
            "--runs" => runs = value()?.parse()?,
            "--pairs" => pairs = value()?.parse()?,
            other => anyhow::bail!("unknown thread diagnostic option {other}"),
        }
    }
    ensure!(
        (1..=200).contains(&runs)
            && (1..=GteRoute::MAX_PAIRS).contains(&pairs)
            && !tokens.is_empty()
            && tokens.iter().all(|width| (32..=512).contains(width)),
        "runs are 1 to 200, pairs 1 to 8 and token widths 32 to 512"
    );
    let executable = model::executable()
        .map_err(|reason| anyhow::anyhow!("gte executable refused: {reason:?}"))?;
    let frozen: Vec<Frozen> = serde_json::from_slice(include_bytes!(
        "../../../../../scripts/workbench-scoring/gte-panel-tensors.json"
    ))?;
    let witness = int8_witness()?;
    ensure!(frozen.len() == witness.len(), "gte witness roster differs");
    let options = RunOptions::new()?;
    let far = || Instant::now() + Duration::from_secs(3600);
    let mut reports = Vec::with_capacity(policies.len());
    for policy in policies {
        let bundle = Bundle::load(&executable, GteRoute::Cpu, far())
            .map_err(|reason| anyhow::anyhow!("gte payload refused: {reason:?}"))?;
        let opening = Instant::now();
        let mut resident = Resident::open(bundle, policy, None)
            .map_err(|reason| anyhow::anyhow!("gte session refused: {reason:?}"))?;
        let open_ms = opening.elapsed().as_secs_f64() * 1000.0;
        let mut witness_error = 0.0_f32;
        for pair in &frozen {
            let [index] = pair.indices;
            for logit in resident
                .score_ids(&pair.input_ids, &options)
                .map_err(|reason| anyhow::anyhow!("gte witness pair refused: {reason:?}"))?
            {
                witness_error = witness_error.max((logit - witness[index]).abs());
            }
        }
        // " z" is one token, so the repeat count sets the pair width exactly.
        let overhead = resident.pair_width(QUERY, " z")? - 1;
        let mut timings = Vec::with_capacity(tokens.len());
        for &width in &tokens {
            let inputs = vec![" z".repeat(width - overhead); pairs];
            ensure!(
                resident.pair_width(QUERY, &inputs[0])? == width,
                "gte diagnostic pair width differs"
            );
            let mut samples = Vec::with_capacity(runs);
            for _ in 0..=runs {
                let started = Instant::now();
                let scored = resident
                    .score(QUERY, &inputs, &options, far())
                    .map_err(|reason| anyhow::anyhow!("gte timing request refused: {reason:?}"))?;
                ensure!(
                    scored.logits.len() == pairs,
                    "gte timing request stopped early"
                );
                samples.push(started.elapsed().as_secs_f64() * 1000.0);
            }
            // The first request warms the arena and is not a sample.
            samples.remove(0);
            samples.sort_by(f64::total_cmp);
            timings.push(serde_json::json!({
                "tokens": width,
                "pairs": pairs,
                "runs": runs,
                "ms_min": samples[0],
                "ms_p50": samples[samples.len() / 2],
                "ms_p95": samples[(samples.len() * 95).div_ceil(100) - 1],
                "ms_max": samples[samples.len() - 1],
            }));
        }
        reports.push(serde_json::json!({
            "sessions": policy.sessions,
            "intra_threads": policy.intra_threads,
            "spinning": policy.spinning,
            "open_ms": open_ms,
            "witness_max_abs_error": witness_error,
            "witness_tolerance": INT8_TOLERANCE,
            "witness_passed": witness_error <= INT8_TOLERANCE,
            "requests": timings,
            "peak_resident_bytes_so_far": peak_rss_bytes(),
        }));
    }
    Ok(serde_json::json!({
        "logical_cpus": std::thread::available_parallelism().map_or(0, usize::from),
        "policies": reports,
    }))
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
            .map_err(|reason| anyhow::anyhow!("gte panel group {group} refused: {reason:?}"))?
            .logits;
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

// SPDX-License-Identifier: Apache-2.0
//! Standalone offline inference gate for a packaged service image.

use super::model::{self, Bundle, Resident};
use airk_core::workbench_scoring::{GTE_COLD_MS, GTE_GPU_COLD_MS, GteRoute, ReadRefusal};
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
        // This FP16 reference gate is the CUDA route's. The Core ML route has
        // its own FP32 admission gate and `--verify-workbench-scoring-gpu`.
        super::built_gpu_route()
            .filter(|route| *route == GteRoute::Cuda)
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
            GteRoute::CoreMl => anyhow::bail!("gte Core ML qualification uses its FP32 gate"),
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

/// Parse the diagnostic's Core ML variant arguments.
fn variant(args: &[String]) -> Result<model::CoreMlVariant> {
    let mut variant = model::CoreMlVariant::default();
    let mut dynamic = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--units" => match args.next().map(String::as_str) {
                Some("all") => variant.all_units = true,
                Some("cpu-gpu") => variant.all_units = false,
                _ => anyhow::bail!("--units takes all or cpu-gpu"),
            },
            "--static-widths" => {
                let list = args.next().context("--static-widths takes a list")?;
                variant.static_widths = list
                    .split(',')
                    .map(|width| width.parse::<usize>())
                    .collect::<Result<_, _>>()?;
                anyhow::ensure!(
                    !variant.static_widths.is_empty()
                        && variant
                            .static_widths
                            .iter()
                            .all(|width| (4..=512).contains(width)),
                    "static widths must be 4 to 512 tokens"
                );
                variant.static_widths.sort_unstable();
                variant.static_widths.dedup();
            }
            "--verbose" => variant.verbose = true,
            // Diagnostic only: the unshipped dynamic-shape session. It aborts
            // the process with the placement-rewritten graph on macOS 26.5.
            "--dynamic" => dynamic = true,
            "--graph" => {
                variant.graph = Some(args.next().context("--graph takes a path")?.into());
            }
            "--cpu-threads" => {
                let list = args.next().context("--cpu-threads takes a list")?;
                variant.cpu_threads = list
                    .split(',')
                    .map(|threads| threads.parse::<usize>())
                    .collect::<Result<_, _>>()?;
                anyhow::ensure!(
                    variant
                        .cpu_threads
                        .iter()
                        .all(|threads| (1..=16).contains(threads)),
                    "CPU threads must be 1 to 16"
                );
            }
            other => anyhow::bail!("unknown diagnostic option {other}"),
        }
    }
    anyhow::ensure!(
        !(dynamic && !variant.static_widths.is_empty()),
        "--dynamic and --static-widths are exclusive"
    );
    if !dynamic && variant.static_widths.is_empty() {
        // The shipped route's buckets.
        variant.static_widths = model::COREML_BUCKETS.to_vec();
    }
    Ok(variant)
}

/// Diagnostic evidence for the GPU route: admission, per-session load and
/// memory, the frozen panel against FP32 on GPU and CPU, and the pinned timing
/// plan. Variant options apply only here; the service keeps its default.
/// It never gates packaging.
pub(crate) fn run_gpu(args: &[String]) -> Result<serde_json::Value> {
    use airk_core::workbench_scoring::FallbackReason;

    // The pinned timing plan: the 30-pair frozen panel at natural widths,
    // one warm-up pass, then PANEL_PASSES timed passes (median reported).
    const PANEL_ROWS: usize = 30;
    const PANEL_PASSES: usize = 5;
    let variant = variant(args)?;
    let budget = Duration::from_secs(600);
    let deadline = Instant::now() + budget;
    let (finished, wait) = std::sync::mpsc::channel::<()>();
    let watchdog = std::thread::spawn(move || {
        if wait.recv_timeout(budget) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            eprintln!("Workbench GPU scoring diagnostic exceeded its deadline");
            std::process::exit(1);
        }
    });
    let os_version = super::coreml::os_version();
    let result = (|| {
        let executable = model::executable()
            .map_err(|reason| anyhow::anyhow!("gte executable refused: {reason:?}"))?;
        let options = RunOptions::new()?;
        let panel = |score: &mut dyn FnMut(usize) -> Result<Vec<model::PanelRow>, ReadRefusal>|
         -> Result<serde_json::Value> {
            let refused = |reason| anyhow::anyhow!("gte panel refused: {reason:?}");
            let first = score(PANEL_ROWS).map_err(refused)?;
            let errors: Vec<f32> = first
                .iter()
                .map(|row| (row.logit - row.reference).abs())
                .collect();
            // Groups of three passages share a query; compare each group's order.
            let order = |values: Vec<f32>| {
                let mut ranked: Vec<usize> = (0..values.len()).collect();
                ranked.sort_by(|&a, &b| values[b].total_cmp(&values[a]));
                ranked
            };
            let mut by_index: Vec<(usize, f32, f32)> = first
                .iter()
                .map(|row| (row.index, row.logit, row.reference))
                .collect();
            by_index.sort_by_key(|row| row.0);
            let groups_matching = by_index
                .chunks(3)
                .filter(|group| {
                    order(group.iter().map(|row| row.1).collect())
                        == order(group.iter().map(|row| row.2).collect())
                })
                .count();
            let total = |rows: &[model::PanelRow]| {
                rows.iter().map(|row| row.elapsed.as_secs_f64()).sum::<f64>() * 1000.0
            };
            let mut passes = Vec::with_capacity(PANEL_PASSES);
            for _ in 0..PANEL_PASSES {
                passes.push(total(&score(PANEL_ROWS).map_err(refused)?));
            }
            passes.sort_by(f64::total_cmp);
            let max_error = model::panel_error(&first);
            Ok(serde_json::json!({
                "panel_rows": PANEL_ROWS,
                "fp32_max_abs_error": max_error,
                "fp32_mean_abs_error": errors.iter().sum::<f32>() / errors.len() as f32,
                "fp32_gate_passed": max_error <= model::GPU_FP32_TOLERANCE,
                "groups": by_index.len() / 3,
                "groups_matching_fp32_order": groups_matching,
                "first_pass_ms": total(&first),
                "pass_ms_median": passes[PANEL_PASSES / 2],
                "pass_ms": passes,
            }))
        };
        let cpu = {
            let bundle = Bundle::load(&executable, GteRoute::Cpu, deadline)
                .map_err(|reason| anyhow::anyhow!("gte CPU payload refused: {reason:?}"))?;
            let started = Instant::now();
            let mut resident = Resident::open(bundle, GteRoute::Cpu, None, &options, deadline)
                .map_err(|reason| anyhow::anyhow!("gte CPU session refused: {reason:?}"))?;
            let load_ms = started.elapsed().as_secs_f64() * 1000.0;
            let cpu_panel = panel(&mut |rows| resident.score_panel(rows, &options))?;
            // One gte CPU arena registration at a time.
            drop(resident);
            let mut sweep = Vec::new();
            for &threads in &variant.cpu_threads {
                let bundle = Bundle::load(&executable, GteRoute::Cpu, deadline)
                    .map_err(|reason| anyhow::anyhow!("gte CPU payload refused: {reason:?}"))?;
                let mut resident = Resident::open_cpu_threads(bundle, threads)
                    .map_err(|reason| anyhow::anyhow!("gte CPU session refused: {reason:?}"))?;
                let swept = panel(&mut |rows| resident.score_panel(rows, &options))?;
                sweep.push(serde_json::json!({"intra_threads": threads, "panel": swept}));
            }
            serde_json::json!({"backend": GteRoute::Cpu.backend(), "load_ms": load_ms,
                "intra_threads": 4, "panel": cpu_panel, "thread_sweep": sweep})
        };
        // The diagnostic measures Core ML; CUDA has its own qualification.
        let built = super::built_gpu_route().filter(|route| *route == GteRoute::CoreMl);
        let gpu = match super::admit_gpu(built, true, os_version) {
            Err(reason) => serde_json::json!({"fallback_reason": reason}),
            Ok(route) => {
                let load = || Bundle::load(&executable, route, deadline);
                // The shipped admission, including the four-row FP32 gate.
                let admission = load().and_then(|bundle| {
                    let started = Instant::now();
                    let mut resident = Resident::open(bundle, route, None, &options, deadline)?;
                    let load_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let probe = bucket_probe(&mut resident, &options, deadline);
                    Ok((load_ms, probe))
                });
                let admission = match admission {
                    Ok((load_ms, probe)) => serde_json::json!({
                        "admitted": true, "load_ms": load_ms, "background_bucket": probe,
                    }),
                    Err(refusal) => serde_json::json!({
                        "admitted": false,
                        "fallback_reason": super::refusal_reason(refusal),
                    }),
                };
                let graph_override = match &variant.graph {
                    Some(path) => {
                        let bytes = std::fs::read(path)
                            .with_context(|| format!("diagnostic graph {}", path.display()))?;
                        Some((airk_core::workbench_scoring::raw_digest(&bytes), bytes))
                    }
                    None => None,
                };
                let measured = match &graph_override {
                    Some((_, bytes)) => model::VariantSet::open_graph(bytes, &variant),
                    None => load().and_then(|bundle| model::VariantSet::open(&bundle, &variant)),
                };
                match measured {
                    Err(refusal) => serde_json::json!({
                        "admission": admission,
                        "fallback_reason": super::refusal_reason(refusal),
                    }),
                    Ok(mut set) => {
                        let loads: Vec<_> = set
                            .loads
                            .iter()
                            .map(|(width, load_ms, growth)| {
                                serde_json::json!({
                                    "static_width": width, "load_ms": load_ms,
                                    "resident_growth_bytes": growth,
                                })
                            })
                            .collect();
                        let gpu_panel = panel(&mut |rows| set.score_panel(rows, &options));
                        serde_json::json!({
                            "backend": route.backend(), "vendor": route.vendor(),
                            "graph": graph_override.as_ref().map_or_else(
                                || serde_json::json!(route.graph()),
                                |(digest, bytes)| serde_json::json!({
                                    "override": variant.graph.as_ref().map(|path| path.display().to_string()),
                                    "sha256": digest, "bytes": bytes.len(),
                                }),
                            ),
                            "variant": {
                                "compute_units": if variant.all_units { "ALL" } else { "CPUAndGPU" },
                                "model_format": "MLProgram",
                                "static_widths": variant.static_widths,
                            },
                            "admission": admission,
                            "admission_rows": model::GPU_ADMISSION_ROWS,
                            "fp32_tolerance": model::GPU_FP32_TOLERANCE,
                            "sessions": loads,
                            "panel": gpu_panel.unwrap_or_else(|error| serde_json::json!({
                                "fallback_reason": FallbackReason::SessionFailed,
                                "error": format!("{error:#}"),
                            })),
                        })
                    }
                }
            }
        };
        let peak = peak_rss_bytes().context("gte peak resident memory unavailable")?;
        Ok(serde_json::json!({
            "os_version": os_version.map(|(major, minor)| format!("{major}.{minor}")),
            "cpu": cpu,
            "gpu": gpu,
            "peak_resident_bytes": peak,
        }))
    })();
    drop(finished);
    watchdog
        .join()
        .map_err(|_| anyhow::anyhow!("gte deadline watcher failed"))?;
    result
}

/// The shipped request path on a closed bucket: a pair of about 200 tokens
/// needs the 256 bucket, which admission does not open. The request must
/// score on CPU and name the bucket; the opener then compiles it on another
/// thread, it is installed, and the same pair scores on Core ML.
fn bucket_probe(
    resident: &mut Resident,
    options: &RunOptions,
    deadline: Instant,
) -> serde_json::Value {
    let passage =
        "The service loads the scoring graph once and returns one logit for each pair. ".repeat(12);
    let inputs = [passage];
    let score = |resident: &mut Resident| {
        let started = Instant::now();
        resident
            .score_routed(QUERY, &inputs, options, deadline)
            .map(|scored| (scored, started.elapsed().as_secs_f64() * 1000.0))
    };
    let (first, first_ms) = match score(resident) {
        Ok(scored) => scored,
        Err(reason) => return serde_json::json!({"error": format!("{reason:?}")}),
    };
    let Some(opener) = resident.bucket_opener(&first.pending) else {
        return serde_json::json!({
            "request_route": first.route.backend(), "pending": first.pending,
            "error": "no background opener",
        });
    };
    let started = Instant::now();
    let opened = std::thread::spawn(move || opener(&tokio_util::sync::CancellationToken::new()))
        .join()
        .unwrap_or(Err(ReadRefusal::Runtime));
    let open_ms = started.elapsed().as_secs_f64() * 1000.0;
    let install = match opened {
        Ok(install) => install,
        Err(reason) => {
            return serde_json::json!({
                "request_route": first.route.backend(), "pending": first.pending,
                "request_ms": first_ms, "open_error": format!("{reason:?}"),
            });
        }
    };
    install(resident);
    let second = score(resident);
    serde_json::json!({
        "request_route": first.route.backend(),
        "pending": first.pending,
        "request_ms": first_ms,
        "cpu_logit": first.logits.first(),
        "background_open_ms": open_ms,
        "after_route": second.as_ref().ok().map(|(scored, _)| scored.route.backend()),
        "after_pending": second.as_ref().ok().map(|(scored, _)| scored.pending.clone()),
        "after_ms": second.as_ref().ok().map(|(_, ms)| *ms),
        "core_ml_logit": second.as_ref().ok().and_then(|(scored, _)| scored.logits.first().copied()),
        "after_error": second.err().map(|reason| format!("{reason:?}")),
    })
}

/// The current resident size of this process, for per-session growth.
#[cfg(target_os = "macos")]
pub(super) fn resident_bytes() -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::zeroed();
    let size = std::mem::size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: the buffer is a writable proc_taskinfo of the passed size.
    let written = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    // SAFETY: proc_pidinfo filled the whole record when it returned its size.
    (written == size).then(|| unsafe { info.assume_init() }.pti_resident_size)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn resident_bytes() -> Option<u64> {
    None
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

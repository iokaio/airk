// SPDX-License-Identifier: Apache-2.0
//! Exercise the packaged classifier and grade its raw and public scores.

use super::{
    CATALOG,
    model::{Bundle, Resident, preferred_lanes},
    presentation,
};
use airk_core::workbench_scoring::{GTE_MODEL, GTE_REVISION, GteCatalog, GteRoute, raw_digest};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// How long the self-test may take to load the scorer and score its frozen
/// pair, on every platform. The self-test checks that the scorer loads and
/// scores correctly, not how fast, so a slow machine does not fail it
/// (decision 108, 13 December 2026). The service's own `GTE_COLD_MS` budget for
/// real loads is unchanged. This limit only ends a hung self-test before the
/// 120-second process timeout its callers apply.
const SELF_TEST_LIMIT: Duration = Duration::from_secs(110);
const LOGIT_TOLERANCE: f64 = 0.02;
const SCORE_TOLERANCE: f64 = 0.005;
const IDS: [i64; 28] = [
    50281, 3039, 1057, 253, 4310, 1501, 253, 10858, 2075, 483, 3522, 32, 50282, 52, 3592, 1338,
    3522, 27, 253, 3522, 253, 4310, 9319, 253, 2075, 483, 15, 50282,
];

#[derive(Deserialize)]
struct Group {
    query: String,
    passages: [String; 3],
    sources: [String; 3],
}

#[derive(Deserialize)]
struct Ranked {
    ordinary_rank: usize,
}

#[derive(Deserialize)]
struct Capture {
    ranked: [Ranked; 3],
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    logits: [f64; 3],
}

#[derive(Deserialize)]
struct Oracle {
    scores_in_panel_order: [f64; 30],
}

fn oracle() -> Result<[f64; 30]> {
    let oracle: Oracle = serde_json::from_slice(include_bytes!(
        "../../../../../scripts/workbench-scoring/gte-panel-fp32.json"
    ))?;
    Ok(oracle.scores_in_panel_order)
}

fn groups() -> Result<[Group; 10]> {
    Ok(serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/inference-reference/gte-inputs.json"
    ))?)
}

fn open(lanes: usize, deadline: Instant) -> Result<Resident> {
    let bundle = Bundle::load(deadline)
        .map_err(|reason| anyhow::anyhow!("gte asset verification refused: {reason:?}"))?;
    Resident::open(bundle, lanes, None)
        .map_err(|reason| anyhow::anyhow!("gte cold open refused: {reason:?}"))
}

pub(crate) fn run(timing: bool) -> Result<Value> {
    GteCatalog::decode(CATALOG)?;
    let catalog_digest = raw_digest(CATALOG);
    let inputs = groups()?;
    let fp32 = oracle()?;
    let start = Instant::now();
    let deadline = start + SELF_TEST_LIMIT;
    let lanes = preferred_lanes(
        std::thread::available_parallelism().map_or(1, usize::from),
        airk_core::service_resources::ResourcePreset::Balanced,
    );
    let resident = open(lanes, deadline)?;
    let load_ms = start.elapsed().as_secs_f64() * 1000.0;
    let logit = resident.qualify_pair(&inputs[0].query, &inputs[0].passages[0], &IDS, deadline)?;
    let error = (f64::from(logit) - fp32[0]).abs();
    ensure!(
        error <= LOGIT_TOLERANCE,
        "gte frozen row 0 error {error}, logit {logit}"
    );
    let mut report = json!({
        "backend": "cpu", "engine": "candle-cpu", "candle_version": "0.11.1",
        "model": GTE_MODEL, "revision": GTE_REVISION,
        "catalog_sha256": catalog_digest, "profile_sha256": GteRoute::Cpu.digest(catalog_digest),
        "logit": logit, "reference_logit": fp32[0], "tolerance": LOGIT_TOLERANCE,
        "tolerance_passed": true, "cold_load_ms": load_ms,
        "peak_resident_bytes": peak_rss_bytes().context("gte peak resident memory unavailable")?,
    });
    if timing {
        let passages: Vec<String> = inputs
            .iter()
            .flat_map(|group| group.passages.iter().cloned())
            .take(10)
            .collect();
        let before = Instant::now();
        let scored = resident
            .score(
                &inputs[0].query,
                &passages,
                &CancellationToken::new(),
                |_| before + Duration::from_secs(60),
            )
            .map_err(|reason| anyhow::anyhow!("ten-pair sample refused: {reason:?}"))?;
        ensure!(scored.logits.len() == 10, "ten-pair sample stopped early");
        report["timing"] = json!({
            "pairs": 10, "input": "gte-inputs.json query 0 and passages 0..9 in panel order",
            "elapsed_ms": before.elapsed().as_secs_f64() * 1000.0, "lanes": lanes,
            "candle_pool_threads": candle_core::utils::get_num_threads(),
        });
        report["panel"] = panel(&resident, &inputs, &fp32)?;
        report["peak_resident_bytes"] =
            json!(peak_rss_bytes().context("gte peak observation failed")?);
    }
    Ok(report)
}

fn panel(resident: &Resident, inputs: &[Group; 10], fp32: &[f64; 30]) -> Result<Value> {
    let native: [Capture; 10] = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/inference-reference/gte-scores.json"
    ))?;
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    let darwin = {
        #[derive(Deserialize)]
        struct Control {
            darwin_arm64_int8: [f64; 30],
        }
        serde_json::from_slice::<Control>(include_bytes!(
            "../../../../../fixtures/inference-reference/gte-precision-controls.json"
        ))?
        .darwin_arm64_int8
    };
    let mut rows = Vec::with_capacity(30);
    let mut order_mismatches = Vec::new();
    let mut failed_rows = Vec::new();
    let mut maximum = [(0.0_f64, 0usize); 4];
    for (group, input) in inputs.iter().enumerate() {
        let deadline = Instant::now() + Duration::from_secs(60);
        let result = resident
            .score(
                &input.query,
                &input.passages,
                &CancellationToken::new(),
                |_| deadline,
            )
            .map_err(|reason| anyhow::anyhow!("panel group {group} refused: {reason:?}"))?;
        ensure!(
            result.logits.len() == 3
                && result.query_tokens.is_none()
                && result.passage_tokens == [None; 3],
            "panel group {group} truncated"
        );
        let ranked = presentation::order(result.logits.clone());
        let order: Vec<_> = ranked.iter().map(|r| r.ordinary_rank).collect();
        let expected_order = native[group].ranked.each_ref().map(|r| r.ordinary_rank);
        if order != expected_order {
            order_mismatches
                .push(json!({"group":group, "actual":order, "expected":expected_order}));
        }
        for entry in ranked {
            let at = entry.ordinary_rank - 1;
            let index = group * 3 + at;
            let logit = f64::from(result.logits[at]);
            let score = f64::from(entry.score);
            let reference = fp32[index];
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            let (legacy, ceiling) = (darwin[index], 1.431);
            #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
            let (legacy, ceiling) = (native[group].logits[at], 1.217);
            let sigmoid = |x: f64| 1.0 / (1.0 + (-x).exp());
            let errors = [
                (logit - reference).abs(),
                (logit - legacy).abs(),
                (score - sigmoid(reference)).abs(),
                (score - sigmoid(logit)).abs(),
            ];
            let bounds = [
                LOGIT_TOLERANCE,
                ((reference - legacy).abs() + LOGIT_TOLERANCE).min(ceiling),
                SCORE_TOLERANCE,
                1e-6,
            ];
            for (worst, err) in maximum.iter_mut().zip(errors) {
                if err > worst.0 {
                    *worst = (err, index);
                }
            }
            if !errors.iter().zip(bounds).all(|(e, b)| *e <= b) {
                failed_rows.push(index);
            }
            rows.push(json!({"row":index,"group":group,"ordinary_rank":entry.ordinary_rank,"source":input.sources[at],
                "logit":logit,"public_score":score,"fp32_logit":reference,"legacy_logit":legacy,
                "logit_error":errors[0],"legacy_logit_error":errors[1],"legacy_logit_bound":bounds[1],
                "public_score_error":errors[2],"sigmoid_error":errors[3]}));
        }
    }
    rows.sort_by_key(|row| row["row"].as_u64());
    let result = json!({"pairs":30,"groups":10,"groups_matching_fp32_order":10-order_mismatches.len(),
        "order_mismatches":order_mismatches,"failed_rows":failed_rows,"rows":rows,
        "max_abs_error_vs_fp32":maximum[0].0,"worst_fp32_row":maximum[0].1,
        "max_legacy_error":maximum[1].0,"worst_legacy_row":maximum[1].1,
        "max_public_score_error":maximum[2].0,"worst_public_score_row":maximum[2].1,
        "max_sigmoid_error":maximum[3].0,"worst_sigmoid_row":maximum[3].1});
    ensure!(
        order_mismatches.is_empty() && failed_rows.is_empty(),
        "gte fidelity failed: {result}"
    );
    Ok(result)
}

// A single process uses one Candle pool. The measurement script launches a
// new diagnostic process for each distinct thread count.
pub(crate) fn run_threads(args: &[String]) -> Result<Value> {
    ensure!(
        args.is_empty(),
        "set the native pool size before launching this measurement"
    );
    run(true)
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

#[cfg(all(test, feature = "gte-model-tests"))]
mod tests {
    fn measure_peak(lanes: usize) -> anyhow::Result<()> {
        use super::*;
        let before = peak_rss_bytes().context("missing initial process memory")?;
        let resident = open(
            lanes,
            Instant::now() + Duration::from_millis(airk_core::workbench_scoring::GTE_COLD_MS),
        )?;
        let inputs = vec![" z".repeat(508); lanes];
        let run = || {
            let deadline = Instant::now() + Duration::from_secs(60);
            resident
                .score("Question", &inputs, &CancellationToken::new(), |_| deadline)
                .map_err(|r| anyhow::anyhow!("long pair refused: {r:?}"))
        };
        let scored = run()?;
        ensure!(
            scored.logits.len() == lanes && scored.passage_tokens == vec![None; lanes],
            "long-pair roster differs"
        );
        let repeated = run()?;
        ensure!(
            scored.logits == repeated.logits,
            "warm reuse changed logits"
        );
        let peak = peak_rss_bytes().context("missing peak process memory")?;
        let delta = peak.saturating_sub(before);
        let charge = super::super::model::FIRST_LANE_BYTES
            + (lanes as u64 - 1) * super::super::model::EXTRA_LANE_BYTES;
        eprintln!(
            "gte 512-token peak: lanes={lanes} initial_bytes={before} peak_bytes={peak} additional_bytes={delta} charge_bytes={charge}"
        );
        ensure!(
            delta <= charge,
            "observed peak grew by {delta} bytes against {charge} reserved"
        );
        Ok(())
    }

    #[test]
    #[ignore = "run once on an optimized build to measure the short and long request budgets"]
    fn gte_measure_ten_short_and_long_pairs() -> anyhow::Result<()> {
        use super::*;

        let lanes = preferred_lanes(
            std::thread::available_parallelism().map_or(1, usize::from),
            airk_core::service_resources::ResourcePreset::Balanced,
        );
        let resident = open(
            lanes,
            Instant::now() + Duration::from_millis(airk_core::workbench_scoring::GTE_COLD_MS),
        )?;
        for (label, passages, expected_budget) in [
            (
                "short",
                vec!["A local index stores source paths.".to_owned(); 10],
                Duration::from_secs(6),
            ),
            (
                "long",
                vec![
                    "The local index stores paths and collects evidence for each search request. "
                        .repeat(80);
                    10
                ],
                Duration::from_secs(12),
            ),
        ] {
            let started = Instant::now();
            let score = resident.score(
                "Where are the source paths?",
                &passages,
                &CancellationToken::new(),
                |budget| {
                    assert_eq!(budget, expected_budget);
                    started + budget
                },
            );
            let elapsed = started.elapsed();
            let count = match score {
                Ok(scored) => scored.logits.len(),
                Err(airk_core::workbench_scoring::ReadRefusal::TimedOut) => 0,
                Err(reason) => anyhow::bail!("{label} pair measurement failed: {reason:?}"),
            };
            if label == "short" {
                assert_eq!(count, 10);
            }
            println!(
                "10 {label} pairs: {:.3} s, {count} scored",
                elapsed.as_secs_f64()
            );
        }
        Ok(())
    }

    #[test]
    fn gte_one_lane_512_token_peak_and_warm_reuse() -> anyhow::Result<()> {
        measure_peak(1)
    }

    #[test]
    fn gte_two_lane_512_token_peak_and_warm_reuse() -> anyhow::Result<()> {
        measure_peak(2)
    }

    #[test]
    fn gte_native_panel_matches_frozen_logits_public_scores_and_all_ten_orders()
    -> anyhow::Result<()> {
        let reference: super::Oracle = serde_json::from_slice(include_bytes!(
            "../../../../../fixtures/inference-reference/gte-panel-fp32.json"
        ))?;
        assert_eq!(super::oracle()?, reference.scores_in_panel_order);
        let report = super::run_threads(&[])?;
        assert_eq!(report["model"], airk_core::workbench_scoring::GTE_MODEL);
        assert_eq!(
            report["revision"],
            airk_core::workbench_scoring::GTE_REVISION
        );
        assert_eq!(report["engine"], "candle-cpu");
        let catalog = airk_core::workbench_scoring::raw_digest(super::super::CATALOG);
        assert_eq!(report["catalog_sha256"], catalog.to_string());
        assert_eq!(
            report["profile_sha256"],
            airk_core::workbench_scoring::GteRoute::Cpu
                .digest(catalog)
                .to_string()
        );
        eprintln!("{}", report);
        assert_eq!(report["panel"]["rows"].as_array().unwrap().len(), 30);
        Ok(())
    }
}

#[cfg(test)]
mod self_test_limit {
    use super::SELF_TEST_LIMIT;
    use airk_core::workbench_scoring::GTE_COLD_MS;
    use std::time::Duration;

    #[test]
    fn the_self_test_limit_exceeds_the_product_budget_and_fits_the_process_timeout() {
        // A slow machine gets well beyond the service's cold budget before the
        // self-test gives up, and the self-test still ends before callers kill
        // the process at 120 seconds.
        assert!(SELF_TEST_LIMIT >= Duration::from_millis(GTE_COLD_MS) * 10);
        assert!(SELF_TEST_LIMIT < Duration::from_secs(120));
    }
}

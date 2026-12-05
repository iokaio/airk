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
const INT8_LOGIT: f32 = 3.270_627_3;
const INT8_TOLERANCE: f32 = 1e-4;

pub(crate) fn run() -> Result<serde_json::Value> {
    let route = GteRoute::Cpu;
    let budget = Duration::from_millis(GTE_COLD_MS);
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
        let mut resident = Resident::open(bundle, route)
            .map_err(|reason| anyhow::anyhow!("gte session refused: {reason:?}"))?;
        let options = RunOptions::new()?;
        let logit = resident.qualify_pair(QUERY, PASSAGE, &IDS, &options, deadline)?;
        let error = (logit - INT8_LOGIT).abs();
        ensure!(error <= INT8_TOLERANCE, "gte INT8 reference error {error}");
        let peak = peak_rss_bytes().context("gte peak resident memory unavailable")?;
        ensure!(
            peak < (2 << 30),
            "gte resident memory exceeded its bound: {peak}"
        );
        ensure!(Instant::now() < deadline, "gte qualification timed out");
        Ok(serde_json::json!({
            "backend": route.backend(),
            "logit": logit,
            "reference_logit": INT8_LOGIT,
            "tolerance": INT8_TOLERANCE,
            "tolerance_passed": true,
            "peak_resident_bytes": peak,
        }))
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

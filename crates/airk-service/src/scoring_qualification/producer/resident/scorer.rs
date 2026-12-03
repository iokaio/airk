// SPDX-License-Identifier: Apache-2.0
//! Run the exact Qwen graph in the service's Windows process.

use super::{
    batch::{cuda_batch, cuda_host_fit, sequential},
    memory::{Adapter, Snapshot},
};
use crate::scoring_qualification::image::HeldFile;
use airk_core::{
    arbiter::{Asset, AssetRole},
    identity::Sha256Digest,
    workbench_scoring::{AdapterFit, Backend, FilePin, Limits, MemoryClass, Profile, ReadRefusal},
};
use airk_process::directory::OpenedDirectory;
use airk_retrieval::arbiter::compiler::{Candidate, Compiler};
use anyhow::{Context, Result, ensure};
use ort::{
    execution_providers::{
        ArbitrarilyConfigurableExecutionProvider, ArenaExtendStrategy, CPUExecutionProvider,
        CUDAExecutionProvider, WebGPUExecutionProvider,
    },
    logging::LogLevel,
    session::{RunOptions, Session, builder::GraphOptimizationLevel},
    value::TensorRef,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc::{self, RecvTimeoutError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub(super) const WIDTH: usize = 1024;

pub(super) struct AssetSet {
    root: PathBuf,
    directory: OpenedDirectory,
    held: Vec<(PathBuf, HeldFile)>,
    compiler: Compiler,
    pub(super) tokenizer_sha256: Sha256Digest,
    disk_bytes: u64,
}

impl AssetSet {
    pub(super) fn admit(
        path: &Path,
        roster: &[Asset],
        development_compiler: Option<&[u8]>,
    ) -> Result<Self> {
        ensure!(
            (4..=128).contains(&roster.len()),
            "invalid scoring asset roster"
        );
        let directory = OpenedDirectory::open(path)?;
        let mut held = Vec::new();
        let mut compiler = development_compiler.map(<[u8]>::to_vec);
        let mut tokenizer = None;
        let mut graph = false;
        let mut disk_bytes = 0_u64;
        for asset in roster {
            let relative = PathBuf::from(&asset.name);
            ensure!(
                relative.components().count() == 1 && (1..=16_u64 << 30).contains(&asset.bytes),
                "invalid native asset path or byte limit"
            );
            let mut file = HeldFile::open(&directory, &relative, false)?;
            file.authenticate(
                &FilePin {
                    bytes: asset.bytes,
                    sha256: asset.sha256,
                },
                false,
            )?;
            disk_bytes = disk_bytes
                .checked_add(asset.bytes)
                .context("native scoring asset budget overflow")?;
            match asset.role {
                AssetRole::Tokenizer => {
                    ensure!(
                        tokenizer.is_none() && asset.name == "tokenizer.json",
                        "unexpected tokenizer asset"
                    );
                    tokenizer = Some(file.bytes(64 << 20)?);
                }
                AssetRole::Compiler => {
                    ensure!(
                        compiler.is_none(),
                        "unexpected second scoring compiler asset"
                    );
                    compiler = Some(file.bytes(64 << 10)?);
                }
                AssetRole::Model => {
                    ensure!(
                        !graph && asset.name == "model.onnx",
                        "invalid resident Qwen graph name"
                    );
                    graph = true;
                }
                AssetRole::Notice | AssetRole::ExternalWeights => {}
                _ => anyhow::bail!("asset role is outside the authenticated scoring export"),
            }
            held.push((relative, file));
        }
        ensure!(graph, "resident Qwen graph unavailable");
        let tokenizer = tokenizer.context("reviewed Qwen tokenizer is absent")?;
        let compiler = Compiler::from_verified(
            &compiler.context("compiled Qwen policy is absent")?,
            &tokenizer,
        )?;
        let admitted = Self {
            root: path.to_owned(),
            directory,
            held,
            compiler,
            tokenizer_sha256: airk_core::workbench_scoring::raw_digest(&tokenizer),
            disk_bytes,
        };
        admitted.recheck()?;
        Ok(admitted)
    }

    fn recheck(&self) -> Result<()> {
        let directory = OpenedDirectory::open(&self.root)?;
        ensure!(
            directory.identity()? == self.directory.identity()?,
            "scoring assets root changed"
        );
        for (path, file) in &self.held {
            file.recheck(&directory, path, false)?;
        }
        Ok(())
    }
}

pub(super) struct Prepared {
    width: usize,
    ids: Vec<i64>,
    mask: Vec<i64>,
    positions: Vec<i64>,
    pub(super) tensor_sha256: Vec<Sha256Digest>,
    pub(super) prompt_sha256: Vec<Sha256Digest>,
}

impl Prepared {
    fn rows(&self) -> usize {
        self.tensor_sha256.len()
    }
}

impl AssetSet {
    pub(super) fn compile(
        &self,
        query: &str,
        passages: &[Candidate],
        limits: &Limits,
    ) -> Result<Prepared> {
        ensure!(
            !passages.is_empty()
                && passages.len() <= usize::from(limits.max_candidates)
                && passages.len() * WIDTH <= usize::from(limits.max_total_tokens)
                && WIDTH == usize::from(limits.max_pair_tokens),
            "native scoring workload exceeds its reviewed tensor fit"
        );
        let mut prepared = Prepared {
            width: WIDTH,
            ids: Vec::with_capacity(passages.len() * WIDTH),
            mask: Vec::with_capacity(passages.len() * WIDTH),
            positions: Vec::with_capacity(passages.len() * WIDTH),
            tensor_sha256: Vec::with_capacity(passages.len()),
            prompt_sha256: Vec::with_capacity(passages.len()),
        };
        for passage in passages {
            let row = self
                .compiler
                .compile("", query, std::slice::from_ref(passage))?;
            ensure!(
                row.input_ids.len() == WIDTH
                    && row.attention_mask.len() == WIDTH
                    && row.position_ids.len() == WIDTH
                    && row.attention_mask.last() == Some(&1)
                    && row.candidate_positions == [2152, 9693],
                "native compiler differs from the Qwen prompt and readout ABI"
            );
            let mut digest = Sha256::new();
            for word in row
                .input_ids
                .iter()
                .chain(&row.attention_mask)
                .chain(&row.position_ids)
            {
                digest.update(word.to_le_bytes());
            }
            prepared
                .tensor_sha256
                .push(Sha256Digest::from_bytes(digest.finalize().into()));
            prepared
                .prompt_sha256
                .push(airk_core::workbench_scoring::raw_digest(
                    row.prompt.as_bytes(),
                ));
            prepared.ids.extend(row.input_ids);
            prepared.mask.extend(row.attention_mask);
            prepared.positions.extend(row.position_ids);
        }
        Ok(prepared)
    }
}

struct Monitor {
    stop: mpsc::Sender<()>,
    thread: Option<JoinHandle<Result<Vec<Snapshot>>>>,
}

impl Monitor {
    fn start(fit: AdapterFit) -> Result<Self> {
        let (stop, watch) = mpsc::channel();
        let (announce, ready) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("scoring-memory-observer".into())
            .spawn(move || {
                let adapter = Adapter::open(&fit)?;
                let first = adapter.snapshot()?;
                let mut samples = vec![first];
                announce
                    .send(())
                    .context("scoring memory observation consumer exited")?;
                loop {
                    match watch.recv_timeout(Duration::from_millis(20)) {
                        Ok(()) | Err(RecvTimeoutError::Disconnected) => break,
                        Err(RecvTimeoutError::Timeout) => {
                            ensure!(
                                samples.len() < 270_000,
                                "scoring memory observation deadline exceeded"
                            );
                            samples.push(adapter.snapshot()?);
                        }
                    }
                }
                samples.push(adapter.snapshot()?);
                Ok(samples)
            })?;
        let monitor = Self {
            stop,
            thread: Some(thread),
        };
        ready
            .recv_timeout(Duration::from_secs(5))
            .context("Windows memory sampling did not start")?;
        Ok(monitor)
    }

    fn finish(mut self) -> Result<Vec<Snapshot>> {
        let _ = self.stop.send(());
        self.thread
            .take()
            .context("scoring sampler already settled")?
            .join()
            .map_err(|_| anyhow::anyhow!("scoring memory sampler panicked"))?
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Serialize)]
pub(super) struct Resources {
    pub(super) before: Snapshot,
    pub(super) after: Snapshot,
    pub(super) peak_device_bytes: u64,
    pub(super) peak_shared_bytes: u64,
    pub(super) peak_host_bytes: u64,
    pub(super) minimum_shared_headroom_bytes: u64,
    pub(super) peak_disk_bytes: u64,
    pub(super) cuda_chunk_rows: Option<usize>,
    pub(super) cold_p95_ms: u32,
    pub(super) cold_samples_ms: Vec<u32>,
    pub(super) warm_samples_ms: Vec<u32>,
    pub(super) warm_p95_ms: u32,
    pub(super) sample_count: usize,
    pub(super) profiled_kernel_events: usize,
    pub(super) cancelled_native_call: bool,
    pub(super) release_observed: bool,
}

pub(super) struct ArmRun {
    #[cfg(all(test, feature = "workbench-scoring-smoke"))]
    pub(super) chunk_parity: Option<ChunkParity>,
    pub(super) logits: Vec<Vec<[f32; 2]>>,
    pub(super) tensors: Vec<Vec<Sha256Digest>>,
    pub(super) prompts: Vec<Vec<Sha256Digest>>,
    pub(super) resources: Resources,
}

fn rounded_ms(duration: Duration) -> u32 {
    u32::try_from(duration.as_millis().max(1)).unwrap_or(u32::MAX)
}

fn score(
    session: &mut Session,
    case: &Prepared,
    options: &RunOptions,
    chunk_rows: Option<std::num::NonZeroUsize>,
) -> Result<Vec<[f32; 2]>> {
    let rows = chunk_rows.unwrap_or_else(|| {
        std::num::NonZeroUsize::new(case.rows()).expect("prepared scoring cases have candidates")
    });
    sequential(case.rows(), rows, |range| {
        score_chunk(session, case, options, range)
    })
}

fn score_chunk(
    session: &mut Session,
    case: &Prepared,
    options: &RunOptions,
    range: std::ops::Range<usize>,
) -> Result<Vec<[f32; 2]>> {
    let shape = [range.len(), case.width];
    let input = range.start * case.width..range.end * case.width;
    let result = session.run_with_options(
        ort::inputs![
            "input_ids" => TensorRef::from_array_view((shape, &case.ids[input.clone()]))?,
            "attention_mask" => TensorRef::from_array_view((shape, &case.mask[input.clone()]))?,
            "position_ids" => TensorRef::from_array_view((shape, &case.positions[input]))?,
        ],
        options,
    )?;
    let (dimensions, values) = result
        .get("scores")
        .context("native Qwen readout missing")?
        .try_extract_tensor::<f32>()?;
    ensure!(
        dimensions[..] == [range.len() as i64, 2]
            && values.len() == range.len() * 2
            && values.iter().all(|value| value.is_finite()),
        "native Qwen readout shape or finiteness differs"
    );
    Ok(values.as_chunks::<2>().0.to_vec())
}

#[cfg(all(test, feature = "workbench-scoring-smoke"))]
#[derive(Serialize)]
pub(super) struct ChunkParity {
    split_request_rows: usize,
    split_request_chunk_rows: usize,
    maximum_request_rows: usize,
    maximum_request_chunk_rows: usize,
    maximum_logit_error: f32,
    split_logit_error: f32,
    absolute_logit_tolerance: f32,
    full_ranking_matches: bool,
}

#[cfg(all(test, feature = "workbench-scoring-smoke"))]
fn compare_cuda_chunks(
    session: &mut Session,
    maximum: &Prepared,
    options: &RunOptions,
    chunk_rows: std::num::NonZeroUsize,
) -> Result<ChunkParity> {
    // The two-row request uses identical tensors in one batch and two
    // one-row calls. The eight-row request compares actual production
    // chunks against independently requested full pairs, avoiding an
    // eight-row single call that exceeds the admitted arena.
    const TOLERANCE: f32 = 0.125;
    ensure!(maximum.rows() >= 2, "missing CUDA batch parity inputs");
    let pair = score_chunk(session, maximum, options, 0..2)?;
    let split = sequential(2, std::num::NonZeroUsize::MIN, |rows| {
        score_chunk(session, maximum, options, rows)
    })?;
    let bounded = score(session, maximum, options, Some(chunk_rows))?;
    let reference = sequential(
        maximum.rows(),
        std::num::NonZeroUsize::new(2).unwrap(),
        |rows| score_chunk(session, maximum, options, rows),
    )?;
    let compare = |actual: &[[f32; 2]], expected: &[[f32; 2]]| -> Result<f32> {
        ensure!(
            actual.len() == expected.len(),
            "CUDA score coverage differs"
        );
        let rank = |logits: &[[f32; 2]]| {
            let difference = |i: usize| f64::from(logits[i][1]) - f64::from(logits[i][0]);
            let mut order: Vec<_> = (0..logits.len()).collect();
            order.sort_by(|&a, &b| difference(b).total_cmp(&difference(a)).then(a.cmp(&b)));
            order
        };
        let error = actual
            .iter()
            .flatten()
            .zip(expected.iter().flatten())
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        ensure!(
            error <= TOLERANCE && rank(actual) == rank(expected),
            "CUDA split changes scores or ranking: error {error}, expected {expected:?}, actual {actual:?}"
        );
        Ok(error)
    };
    let split_logit_error = compare(&split, &pair)?;
    let maximum_logit_error = compare(&bounded, &reference)?;
    Ok(ChunkParity {
        split_request_rows: 2,
        split_request_chunk_rows: 1,
        maximum_request_rows: maximum.rows(),
        maximum_request_chunk_rows: chunk_rows.get(),
        maximum_logit_error,
        split_logit_error,
        absolute_logit_tolerance: TOLERANCE,
        full_ranking_matches: true,
    })
}

fn assignments(profile: &Path, expected: &str) -> Result<usize> {
    let mut file = File::open(profile)?;
    ensure!(
        file.metadata()?.len() <= 64 << 20,
        "native scoring trace exceeds its bound"
    );
    let mut trace = Vec::new();
    (&mut file).take((64 << 20) + 1).read_to_end(&mut trace)?;
    ensure!(
        trace.len() <= 64 << 20,
        "native scoring trace grew during observation"
    );
    let events: Vec<serde_json::Value> = serde_json::from_slice(&trace)?;
    let mut count = 0;
    for row in &events {
        if row["cat"] != "Node" {
            continue;
        }
        let Some(provider) = row["args"]["provider"].as_str() else {
            continue;
        };
        let op = row["args"]["op_name"].as_str().unwrap_or_default();
        if matches!(op, "MemcpyFromHost" | "MemcpyToHost") {
            continue;
        }
        ensure!(
            provider == expected,
            "unexpected provider assignment: {op} uses {provider}"
        );
        count += 1;
    }
    ensure!(
        count > 0,
        "native scorer recorded no GPU operator assignments"
    );
    Ok(count)
}

#[derive(Clone, Copy)]
pub(super) enum Selection {
    Fitted(Backend),
    #[cfg(all(test, feature = "workbench-scoring-smoke"))]
    CompareCudaChunks,
    #[cfg(all(test, feature = "workbench-scoring-smoke"))]
    ForceD3d12OnA6000,
}

struct Plan {
    backend: Backend,
    provider: ort::execution_providers::ExecutionProviderDispatch,
    provider_name: &'static str,
    trace_name: &'static str,
    chunk_rows: Option<std::num::NonZeroUsize>,
}

impl Plan {
    fn new(
        backend: Backend,
        d3d12_index: i32,
        adapter_fit: &AdapterFit,
        before: Snapshot,
        limits: &Limits,
    ) -> std::result::Result<Self, ReadRefusal> {
        let cuda = if backend == Backend::Cuda {
            if adapter_fit.memory_class() != MemoryClass::Discrete {
                return Err(ReadRefusal::InsufficientDiscreteMemory);
            }
            cuda_host_fit(before.available_host, limits.max_peak_host_bytes)?;
            Some(
                cuda_batch(before.available_device, limits.max_peak_device_bytes)
                    .ok_or(ReadRefusal::InsufficientDiscreteMemory)?,
            )
        } else {
            limits.memory_fit(
                adapter_fit.memory_class(),
                before.available_device,
                before.available_host,
                Some(before.available_shared),
            )?;
            None
        };
        let chunk_rows = cuda.as_ref().map(|plan| plan.rows);
        let (provider, provider_name, trace_name) = match backend {
            Backend::Cpu => (
                CPUExecutionProvider::default()
                    .with_arena_allocator(false)
                    .build(),
                "CPUExecutionProvider",
                "cpu",
            ),
            Backend::Cuda => (
                CUDAExecutionProvider::default()
                    .with_device_id(0)
                    .with_memory_limit(
                        cuda.ok_or(ReadRefusal::InsufficientDiscreteMemory)?.arena as usize,
                    )
                    .with_arena_extend_strategy(ArenaExtendStrategy::SameAsRequested)
                    .build(),
                "CUDAExecutionProvider",
                "cuda",
            ),
            Backend::D3d12 => (
                WebGPUExecutionProvider::default()
                    .with_arbitrary_config("dawnBackendType", "D3D12")
                    .with_arbitrary_config("powerPreference", "high-performance")
                    .with_arbitrary_config("enableInt64", "1")
                    .with_arbitrary_config("deviceId", d3d12_index.to_string())
                    .build(),
                "WebGpuExecutionProvider",
                "d3d12",
            ),
            _ => return Err(ReadRefusal::Unsupported),
        };
        Ok(Self {
            backend,
            provider,
            provider_name,
            trace_name,
            chunk_rows,
        })
    }

    fn open(&self, assets: &AssetSet, trace: Option<&Path>) -> Result<Session> {
        let mut builder = Session::builder()?
            .with_optimization_level(GraphOptimizationLevel::Disable)?
            .with_memory_pattern(matches!(self.backend, Backend::D3d12))?
            .with_execution_providers([self.provider.clone().error_on_failure()])?;
        if self.backend == Backend::Cpu {
            builder = builder.with_intra_threads(2)?.with_inter_threads(1)?;
        } else {
            builder = builder.with_config_entry("session.disable_cpu_ep_fallback", "1")?;
        }
        if self.backend == Backend::Cuda {
            // The CUDA upload disposes of its scoped initializer staging after
            // each transfer. Avoid retaining transient CPU allocations in an arena.
            builder = builder.with_config_entry("session.enable_cpu_mem_arena", "0")?;
        }
        if let Some(trace) = trace {
            builder = builder.with_profiling(trace)?;
        }
        Ok(builder.commit_from_file(assets.root.join("model.onnx"))?)
    }
}

/// Live model custody. The GPU session is released before the frozen assets.
pub(crate) struct Resident {
    session: Session,
    assets: AssetSet,
    chunk_rows: Option<std::num::NonZeroUsize>,
}

impl Resident {
    pub(crate) fn open(profile: &Profile, path: &Path) -> std::result::Result<Self, ReadRefusal> {
        let adapter = Adapter::open(&profile.fit).map_err(|_| ReadRefusal::Unsupported)?;
        let before = adapter.snapshot().map_err(|_| ReadRefusal::Runtime)?;
        let plan = Plan::new(
            profile.runtime.backend,
            adapter.ordinal,
            &profile.fit,
            before,
            &profile.limits,
        )?;
        let roster: Vec<_> = profile.assets.iter().map(|row| row.asset.clone()).collect();
        let assets = AssetSet::admit(path, &roster, None).map_err(|_| ReadRefusal::Integrity)?;
        let session = plan.open(&assets, None).map_err(|_| ReadRefusal::Runtime)?;
        Ok(Self {
            session,
            assets,
            chunk_rows: plan.chunk_rows,
        })
    }

    pub(crate) fn score(
        &mut self,
        query: &str,
        input: Vec<String>,
        limits: &Limits,
        options: &RunOptions,
    ) -> std::result::Result<Vec<[f32; 2]>, ReadRefusal> {
        self.assets.recheck().map_err(|_| ReadRefusal::Integrity)?;
        let candidates: Vec<_> = input
            .into_iter()
            .enumerate()
            .map(|(offset, text)| Candidate {
                id: offset.to_string(),
                text,
            })
            .collect();
        let batch = self
            .assets
            .compile(query, &candidates, limits)
            .map_err(|_| ReadRefusal::Budget)?;
        drop(candidates);
        let result = score(&mut self.session, &batch, options, self.chunk_rows)
            .map_err(|_| ReadRefusal::Runtime)?;
        self.assets.recheck().map_err(|_| ReadRefusal::Integrity)?;
        Ok(result)
    }
}

// Compare release against the peak of the same allocation counter. Host-wide
// free physical memory still contributes to the safety limit reported below.
fn allocation_witness(
    class: MemoryClass,
    before: Snapshot,
    after: Snapshot,
    samples: &[Snapshot],
) -> (bool, bool) {
    let allocated = |sample: Snapshot| match class {
        MemoryClass::Host => sample.host_commit.saturating_sub(before.host_commit),
        MemoryClass::Discrete => sample.used_device.saturating_sub(before.used_device),
        MemoryClass::Shared => sample.used_shared.saturating_sub(before.used_shared),
    };
    let peak = samples.iter().copied().map(allocated).max().unwrap_or(0);
    let released = allocated(after) < peak;
    let observed = peak > 0 && (class != MemoryClass::Shared || released);
    (observed, released)
}

pub(super) fn run(
    selection: Selection,
    fit: &AdapterFit,
    limits: &Limits,
    assets: &AssetSet,
    cases: &[Prepared],
    maximum: &Prepared,
    scratch: &Path,
) -> Result<ArmRun> {
    let adapter = Adapter::open(fit)?;
    let (backend, d3d12_index) = match selection {
        Selection::Fitted(backend) => (backend, adapter.ordinal),
        #[cfg(all(test, feature = "workbench-scoring-smoke"))]
        Selection::CompareCudaChunks => (Backend::Cuda, adapter.ordinal),
        #[cfg(all(test, feature = "workbench-scoring-smoke"))]
        Selection::ForceD3d12OnA6000 => (Backend::D3d12, 0),
    };
    let before = adapter.snapshot()?;
    let plan = Plan::new(backend, d3d12_index, fit, before, limits)
        .map_err(|reason| anyhow::anyhow!("native scoring fit refused: {reason:?}"))?;
    let chunk_rows = plan.chunk_rows;
    assets.recheck()?;
    ensure!(
        maximum.rows() == usize::from(limits.max_candidates) && !cases.is_empty(),
        "resource suite lacks the maximum batch or quality cases"
    );
    ort::environment::get_environment()?.set_log_level(LogLevel::Info);
    let monitor = Monitor::start(fit.clone())?;
    let load = |profiled: bool| -> Result<(Session, u32)> {
        let cold = Instant::now();
        let trace = profiled.then(|| scratch.join(format!("scorer-{}", plan.trace_name)));
        let mut session = plan.open(assets, trace.as_deref())?;
        score(&mut session, maximum, &RunOptions::new()?, chunk_rows)?;
        Ok((session, rounded_ms(cold.elapsed())))
    };
    let mut cold = Vec::new();
    for _ in 0..4 {
        let (session, first_batch_ms) = load(false)?;
        cold.push(first_batch_ms);
        drop(session);
    }
    let (mut session, first_batch_ms) = load(true)?;
    cold.push(first_batch_ms);
    let cold_p95_ms = cold
        .iter()
        .copied()
        .max()
        .context("no cold scoring observations")?;
    let options = RunOptions::new()?;
    // The first full batch proves placement. End profiling before measuring
    // warm execution on the same resident session.
    let trace = PathBuf::from(session.end_profiling()?);
    ensure!(
        trace.parent() == Some(scratch),
        "scoring trace is outside the held scratch directory"
    );
    let mut warm = Vec::new();
    for _ in 0..20 {
        let start = Instant::now();
        score(&mut session, maximum, &options, chunk_rows)?;
        warm.push(rounded_ms(start.elapsed()));
    }
    warm.sort_unstable();
    let warm_p95_ms = warm[18];
    let mut logits = Vec::new();
    let mut tensors = Vec::new();
    let mut prompts = Vec::new();
    for case in cases {
        logits.push(score(&mut session, case, &options, chunk_rows)?);
        tensors.push(case.tensor_sha256.clone());
        prompts.push(case.prompt_sha256.clone());
    }

    // A real run option is terminated, and ORT must refuse the next call
    // using it. This deliberately records pre-dispatch cancellation only.
    let cancellation = RunOptions::new()?;
    cancellation.terminate()?;
    let cancelled_native_call = score(&mut session, maximum, &cancellation, chunk_rows).is_err();

    #[cfg(all(test, feature = "workbench-scoring-smoke"))]
    let chunk_parity = match selection {
        Selection::CompareCudaChunks => Some(compare_cuda_chunks(
            &mut session,
            maximum,
            &options,
            chunk_rows.context("CUDA chunk plan absent")?,
        )?),
        _ => None,
    };
    drop(session);
    let after = adapter.snapshot()?;
    let samples = monitor.finish()?;
    // Profiling validation can allocate host memory of its own.
    let assigned = assignments(&trace, plan.provider_name)?;
    let peak_device_bytes = samples
        .iter()
        .map(|sample| sample.used_device.saturating_sub(before.used_device))
        .max()
        .unwrap_or(0);
    let peak_shared_bytes = samples
        .iter()
        .map(|sample| sample.used_shared.saturating_sub(before.used_shared))
        .max()
        .unwrap_or(0);
    let peak_host_bytes = samples
        .iter()
        .map(|sample| {
            sample
                .host_commit
                .saturating_sub(before.host_commit)
                .max(before.available_host.saturating_sub(sample.available_host))
        })
        .max()
        .unwrap_or(0);
    let minimum_shared_headroom_bytes = samples
        .iter()
        .map(|sample| sample.available_host.min(sample.available_shared))
        .min()
        .unwrap_or(0);
    let peak_disk_bytes = assets
        .disk_bytes
        .checked_add(std::fs::metadata(&trace)?.len())
        .context("qualification disk accounting overflow")?;
    let (allocation_observed, release_observed) =
        allocation_witness(fit.memory_class(), before, after, &samples);
    ensure!(
        allocation_observed,
        "no native allocation was observed on the admitted adapter"
    );
    assets.recheck()?;
    Ok(ArmRun {
        #[cfg(all(test, feature = "workbench-scoring-smoke"))]
        chunk_parity,
        logits,
        tensors,
        prompts,
        resources: Resources {
            before,
            after,
            peak_device_bytes,
            peak_shared_bytes,
            peak_host_bytes,
            minimum_shared_headroom_bytes,
            peak_disk_bytes,
            cuda_chunk_rows: chunk_rows.map(std::num::NonZeroUsize::get),
            cold_p95_ms,
            cold_samples_ms: cold,
            warm_samples_ms: warm,
            warm_p95_ms,
            sample_count: samples.len(),
            profiled_kernel_events: assigned,
            cancelled_native_call,
            release_observed,
        },
    })
}

#[cfg(test)]
mod memory_witness_tests {
    use super::*;

    #[test]
    fn resident_memory_witness_matches_each_allocation_class() {
        let before = Snapshot {
            available_device: 0,
            available_shared: 0,
            available_host: 1_000,
            used_device: 0,
            used_shared: 0,
            host_commit: 100,
        };
        let peak = Snapshot {
            host_commit: 250,
            used_device: 70,
            used_shared: 80,
            ..before
        };
        let host_only = Snapshot {
            host_commit: 250,
            ..before
        };
        let after = Snapshot {
            host_commit: 120,
            ..before
        };
        assert_eq!(
            allocation_witness(MemoryClass::Host, before, after, &[host_only]),
            (true, true),
        );
        assert_eq!(
            allocation_witness(MemoryClass::Host, before, host_only, &[host_only]),
            (true, false),
        );
        assert_eq!(
            allocation_witness(
                MemoryClass::Host,
                before,
                after,
                &[Snapshot {
                    available_host: 100,
                    ..before
                }],
            ),
            (false, false),
        );
        assert_eq!(
            allocation_witness(MemoryClass::Discrete, before, peak, &[peak]),
            (true, false),
        );
        assert_eq!(
            allocation_witness(MemoryClass::Discrete, before, after, &[peak]),
            (true, true),
        );
        assert_eq!(
            allocation_witness(MemoryClass::Shared, before, peak, &[peak]),
            (false, false),
        );
        assert_eq!(
            allocation_witness(MemoryClass::Shared, before, after, &[peak]),
            (true, true),
        );
        for class in [MemoryClass::Shared, MemoryClass::Discrete] {
            assert_eq!(
                allocation_witness(class, before, after, &[host_only]),
                (false, false)
            );
        }
    }
}

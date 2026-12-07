// SPDX-License-Identifier: Apache-2.0
//! Open the exact install-relative gte payload and run bounded scalar inference.

use airk_core::workbench_scoring::{
    GTE_INSTALL_DIR, GTE_TOKENIZER, GteCatalog, GteRoute, ReadRefusal, raw_digest,
};
use airk_process::directory::OpenedDirectory;
use airk_retrieval::workbench_scoring::{GteBatch, GteCompiler};
use ort::{
    execution_providers::CPUExecutionProvider,
    session::{
        RunOptions, Session,
        builder::{GraphOptimizationLevel, SessionBuilder},
    },
    value::TensorRef,
};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use super::CATALOG;

fn file_error(error: io::Error) -> ReadRefusal {
    if error.kind() == io::ErrorKind::NotFound {
        ReadRefusal::ModelAbsent
    } else {
        ReadRefusal::Integrity
    }
}

/// Resolve the model against the running service's signed payload.
pub(super) fn model_dir(executable: &Path) -> Result<PathBuf, ReadRefusal> {
    let image = executable.canonicalize().map_err(file_error)?;
    let bin = image.parent().ok_or(ReadRefusal::ModelAbsent)?;
    #[cfg(not(target_os = "macos"))]
    let root = bin.parent().ok_or(ReadRefusal::ModelAbsent)?.to_owned();
    #[cfg(target_os = "macos")]
    let root = {
        let contents = bin.parent().ok_or(ReadRefusal::ModelAbsent)?;
        if bin.file_name() != Some(OsStr::new("MacOS"))
            || contents.file_name() != Some(OsStr::new("Contents"))
            || contents.parent().and_then(Path::extension) != Some(OsStr::new("app"))
        {
            return Err(ReadRefusal::ModelAbsent);
        }
        contents.join("Resources")
    };
    let model = root.join(GTE_INSTALL_DIR);
    let resolved = model.canonicalize().map_err(file_error)?;
    if resolved != model || !resolved.starts_with(&root) {
        return Err(ReadRefusal::Integrity);
    }
    Ok(resolved)
}

pub(super) struct Bundle {
    graph: Vec<u8>,
    /// The INT8 graph beside Core ML's FP16 graph: requests whose bucket is
    /// still opening in the background score on it.
    cpu_graph: Vec<u8>,
    tokenizer: Vec<u8>,
}

impl Bundle {
    pub(super) fn load(
        executable: &Path,
        route: GteRoute,
        deadline: Instant,
    ) -> Result<Self, ReadRefusal> {
        let path = model_dir(executable)?;
        Self::read(&path, route, deadline)
    }

    fn read(path: &Path, route: GteRoute, deadline: Instant) -> Result<Self, ReadRefusal> {
        let catalog = GteCatalog::decode(CATALOG).map_err(|_| ReadRefusal::Integrity)?;
        let root = OpenedDirectory::open(path).map_err(file_error)?;
        let mut graph = Vec::new();
        let mut cpu_graph = Vec::new();
        let mut tokenizer = Vec::new();
        for row in catalog.files {
            if Instant::now() >= deadline {
                return Err(ReadRefusal::TimedOut);
            }
            let file = root
                .open_regular_file(OsStr::new(&row.path))
                .map_err(file_error)?;
            if file.metadata().map_err(file_error)?.len() != row.bytes {
                return Err(ReadRefusal::Integrity);
            }
            let mut input = file.take(row.bytes + 1);
            let selected = if row.path == route.graph() {
                Some(&mut graph)
            } else if route == GteRoute::CoreMl && row.path == GteRoute::Cpu.graph() {
                Some(&mut cpu_graph)
            } else if row.path == GTE_TOKENIZER {
                Some(&mut tokenizer)
            } else {
                None
            };
            let (length, digest) = if let Some(selected) = selected {
                selected
                    .try_reserve_exact(row.bytes as usize)
                    .map_err(|_| ReadRefusal::InsufficientHostMemory)?;
                let length = input.read_to_end(selected).map_err(file_error)? as u64;
                (length, raw_digest(selected))
            } else {
                let mut hash = Sha256::new();
                let length = io::copy(&mut input, &mut hash).map_err(file_error)?;
                (
                    length,
                    airk_core::identity::Sha256Digest::from_bytes(hash.finalize().into()),
                )
            };
            if length != row.bytes || digest != row.sha256 {
                return Err(ReadRefusal::Integrity);
            }
        }
        Ok(Self {
            graph,
            cpu_graph,
            tokenizer,
        })
    }
}

enum NativeSession {
    Cpu(Session),
    #[cfg(all(
        feature = "gte-cuda",
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    ))]
    Gpu(super::gpu::GpuSession),

    /// Lazily opened static Core ML buckets (decision 83).
    CoreMl(CoreMlBuckets),
}

impl NativeSession {
    /// Score one intact pair on a per-pair session. The CUDA session scores
    /// whole batches through `GpuSession::score` instead.
    fn run_pair(
        &mut self,
        route: GteRoute,
        ids: &[i64],
        mask: &[i64],
        options: &RunOptions,
    ) -> Result<f32, ReadRefusal> {
        match self {
            Self::Cpu(session) => run_pair(session, route, ids, mask, options),
            Self::CoreMl(buckets) => buckets.run(route, ids, mask, options),
            #[cfg(all(
                feature = "gte-cuda",
                target_arch = "x86_64",
                any(windows, all(target_os = "linux", target_env = "gnu"))
            ))]
            Self::Gpu(_) => Err(ReadRefusal::Runtime),
        }
    }
}

/// Static Core ML width buckets, batch 1. On the Neo, dynamic Core ML
/// sessions ran 25 times slower than INT8 CPU, and the placement-rewritten
/// graph aborts Core ML under dynamic shapes; static buckets passed the FP32
/// gate and ran faster than CPU.
pub(super) const COREML_BUCKETS: [usize; 5] = [32, 64, 128, 256, 512];

/// The smallest static bucket that holds a pair of this many tokens.
pub(super) fn bucket_for(tokens: usize) -> Option<usize> {
    COREML_BUCKETS.into_iter().find(|&width| width >= tokens)
}

struct CoreMlBuckets {
    /// Retained until every bucket is open, so a bucket opens when needed.
    graph: Arc<Vec<u8>>,
    sessions: Vec<(usize, Session)>,
    /// INT8 CPU session for a request whose bucket is not open yet.
    cpu: Session,
    /// Declared last and shared with background opens: purges Core ML's
    /// compiled cache after the last session closes.
    _purge: Arc<super::coreml_cache::PurgeOnDrop>,
}

impl CoreMlBuckets {
    fn is_open(&self, width: usize) -> bool {
        self.sessions.iter().any(|(bucket, _)| *bucket == width)
    }

    /// The closed buckets that pairs of these lengths need. Never compiles.
    fn closed(&self, lengths: impl IntoIterator<Item = usize>) -> Result<Vec<usize>, ReadRefusal> {
        let mut closed = Vec::new();
        for length in lengths {
            let width = bucket_for(length).ok_or(ReadRefusal::Budget)?;
            if !self.is_open(width) && !closed.contains(&width) {
                closed.push(width);
            }
        }
        closed.sort_unstable();
        Ok(closed)
    }

    /// Score one pair on its open bucket. A request never compiles: a
    /// closed bucket is a runtime error here, and callers check first.
    fn run(
        &mut self,
        route: GteRoute,
        ids: &[i64],
        mask: &[i64],
        options: &RunOptions,
    ) -> Result<f32, ReadRefusal> {
        full_pair(route, ids, mask)?;
        let width = bucket_for(ids.len()).ok_or(ReadRefusal::Budget)?;
        let session = self
            .sessions
            .iter_mut()
            .find(|(bucket, _)| *bucket == width)
            .map(|(_, session)| session)
            .ok_or(ReadRefusal::Runtime)?;
        run_padded(session, route, ids, mask, width, options)
    }

    /// Admission only (background warm-up): open one bucket now.
    fn open(&mut self, width: usize) -> Result<(), ReadRefusal> {
        if !self.is_open(width) {
            let session = open_bucket(&self.graph, width)?;
            self.install(width, session);
        }
        Ok(())
    }

    fn install(&mut self, width: usize, session: Session) {
        if !self.is_open(width) {
            self.sessions.push((width, session));
        }
        if self.sessions.len() == COREML_BUCKETS.len() {
            self.graph = Arc::new(Vec::new());
        }
    }
}

/// Compile one static Core ML bucket after scoring-local memory admission,
/// holding the process-wide compile lock. Only admission and the background
/// warm-up path call this.
fn open_bucket(graph: &[u8], width: usize) -> Result<Session, ReadRefusal> {
    super::coreml::admit_bucket(super::coreml::memory_reading())
        .map_err(|_| ReadRefusal::InsufficientHostMemory)?;
    let _lock = super::coreml_cache::lock();
    gpu_session_with(
        GteRoute::CoreMl,
        graph,
        &CoreMlVariant::default(),
        Some(width),
    )
    .map_err(|_| ReadRefusal::Runtime)
}

/// Buckets opened off the request path, waiting to be installed. Sessions
/// drop before the shared purge guard.
struct OpenedBuckets {
    sessions: Vec<(usize, Session)>,
    _purge: Arc<super::coreml_cache::PurgeOnDrop>,
}

/// A scored request and the route that actually scored it.
pub(super) struct Routed {
    pub(super) route: GteRoute,
    pub(super) logits: Vec<f32>,
    /// Core ML buckets the request needed but found closed.
    pub(super) pending: Vec<usize>,
}

pub(in crate::service_runtime) struct Resident {
    pub(super) route: GteRoute,
    session: NativeSession,
    compiler: GteCompiler,
    _arena: CpuArena,
}

impl Resident {
    pub(super) fn open(
        bundle: Bundle,
        route: GteRoute,
        _lease: Option<std::sync::Arc<airk_store::service::ServiceLease>>,
        _options: &RunOptions,
        _deadline: Instant,
    ) -> Result<Self, ReadRefusal> {
        let compiler =
            GteCompiler::from_verified(&bundle.tokenizer).map_err(|_| ReadRefusal::Integrity)?;
        // AIRK's owner must create the ORT environment before the arena or any
        // session builder does, or protected CUDA admission refuses later.
        airk_retrieval::ensure_runtime_environment().map_err(|_| ReadRefusal::Runtime)?;
        let arena = CpuArena::register().map_err(|_| ReadRefusal::InsufficientHostMemory)?;
        let builder = session_builder().map_err(|_| ReadRefusal::Runtime)?;
        let session = match route {
            GteRoute::Cpu => NativeSession::Cpu(
                cpu_session(builder, &bundle.graph).map_err(|_| ReadRefusal::Runtime)?,
            ),
            GteRoute::Cuda => {
                #[cfg(all(
                    feature = "gte-cuda",
                    target_arch = "x86_64",
                    any(windows, all(target_os = "linux", target_env = "gnu"))
                ))]
                return Ok(Self {
                    route,
                    session: NativeSession::Gpu(super::gpu::GpuSession::open(
                        builder,
                        &bundle.graph,
                        route,
                        _lease.ok_or(ReadRefusal::ProviderUnavailable)?,
                        _options,
                        _deadline,
                    )?),
                    compiler,
                    _arena: arena,
                });
                #[cfg(not(all(
                    feature = "gte-cuda",
                    target_arch = "x86_64",
                    any(windows, all(target_os = "linux", target_env = "gnu"))
                )))]
                return Err(ReadRefusal::ProviderUnavailable);
            }
            GteRoute::CoreMl => return Self::open_coreml(bundle, route, compiler, arena),
        };
        Ok(Self {
            route,
            session,
            compiler,
            _arena: arena,
        })
    }

    /// Diagnostic only: the INT8 CPU route with a chosen intra-op thread count.
    pub(super) fn open_cpu_threads(bundle: Bundle, threads: usize) -> Result<Self, ReadRefusal> {
        let compiler =
            GteCompiler::from_verified(&bundle.tokenizer).map_err(|_| ReadRefusal::Integrity)?;
        airk_retrieval::ensure_runtime_environment().map_err(|_| ReadRefusal::Runtime)?;
        let arena = CpuArena::register().map_err(|_| ReadRefusal::InsufficientHostMemory)?;
        let builder = session_builder_threads(threads).map_err(|_| ReadRefusal::Runtime)?;
        let session = cpu_session(builder, &bundle.graph).map_err(|_| ReadRefusal::Runtime)?;
        Ok(Self {
            route: GteRoute::Cpu,
            session: NativeSession::Cpu(session),
            compiler,
            _arena: arena,
        })
    }

    /// Open the FP16 graph on Core ML. Each refusal maps to its typed
    /// `fallback_reason` through the shared owner (`refusal_reason`):
    /// `Unsupported` no GPU route, `InsufficientHostMemory` insufficient
    /// memory, `ProviderUnavailable` provider load failure, `Integrity` the
    /// FP32 gate, and `Runtime` a session failure.
    fn open_coreml(
        bundle: Bundle,
        route: GteRoute,
        compiler: GteCompiler,
        arena: CpuArena,
    ) -> Result<Self, ReadRefusal> {
        if route != GteRoute::CoreMl || !cfg!(feature = "gpu-coreml") {
            return Err(ReadRefusal::Unsupported);
        }
        super::coreml::admit_bucket(super::coreml::memory_reading())
            .map_err(|_| ReadRefusal::InsufficientHostMemory)?;
        // Declared before the lock: on an early return the lock is released
        // first, then the cleanup takes it.
        let purge = super::coreml_cache::PurgeOnDrop::new();
        // No compiled model from another process may be reused: purge and
        // confirm an empty cache under the lock that also covers the compile.
        let lock = super::coreml_cache::lock();
        super::coreml_cache::prepare_first_compile(&lock).map_err(|_| ReadRefusal::Runtime)?;
        // The first bucket opens here, so a provider or session failure is
        // typed at admission; later buckets open on first use.
        let first = gpu_session_with(
            route,
            &bundle.graph,
            &CoreMlVariant::default(),
            Some(COREML_BUCKETS[0]),
        )?;
        // The admission rows below open their buckets here, on the
        // background warm-up path; each takes the lock.
        drop(lock);
        let cpu = cpu_session(
            session_builder().map_err(|_| ReadRefusal::Runtime)?,
            &bundle.cpu_graph,
        )
        .map_err(|_| ReadRefusal::Runtime)?;
        let mut resident = Self {
            route,
            session: NativeSession::CoreMl(CoreMlBuckets {
                graph: Arc::new(bundle.graph),
                sessions: vec![(COREML_BUCKETS[0], first)],
                cpu,
                _purge: Arc::new(purge),
            }),
            compiler,
            _arena: arena,
        };
        // Correctness admission (decision 83 amendment): the GPU route must
        // reproduce the frozen FP32 panel rows within the fixed tolerance.
        let options = RunOptions::new().map_err(|_| ReadRefusal::Runtime)?;
        let rows = resident
            .score_panel(GPU_ADMISSION_ROWS, &options)
            .map_err(|_| ReadRefusal::Runtime)?;
        if rows.len() != GPU_ADMISSION_ROWS || panel_error(&rows) > GPU_FP32_TOLERANCE {
            return Err(ReadRefusal::Integrity);
        }
        Ok(resident)
    }

    pub(super) fn placement_report(&self) -> Option<serde_json::Value> {
        match &self.session {
            NativeSession::Cpu(_) | NativeSession::CoreMl(_) => None,
            #[cfg(all(
                feature = "gte-cuda",
                target_arch = "x86_64",
                any(windows, all(target_os = "linux", target_env = "gnu"))
            ))]
            NativeSession::Gpu(session) => serde_json::to_value(session.placement()).ok(),
        }
    }

    pub(super) fn score(
        &mut self,
        query: &str,
        input: &[String],
        options: &RunOptions,
        deadline: Instant,
    ) -> Result<Vec<f32>, ReadRefusal> {
        let pairs = self
            .compiler
            .compile(query, input, self.route)
            .map_err(|_| ReadRefusal::Budget)?;
        Ok(self.score_batch(&pairs, options, deadline)?.logits)
    }

    /// Score and report the route that actually ran. On Core ML, a request
    /// whose bucket is closed scores on the resident's INT8 CPU session and
    /// names the closed buckets; it never compiles one.
    pub(super) fn score_routed(
        &mut self,
        query: &str,
        input: &[String],
        options: &RunOptions,
        deadline: Instant,
    ) -> Result<Routed, ReadRefusal> {
        let pairs = self
            .compiler
            .compile(query, input, self.route)
            .map_err(|_| ReadRefusal::Budget)?;
        self.score_batch(&pairs, options, deadline)
    }

    /// The background opener for closed Core ML buckets, or None.
    pub(super) fn bucket_opener(
        &self,
        widths: &[usize],
    ) -> Option<super::runtime::BucketOpen<Resident>> {
        let NativeSession::CoreMl(buckets) = &self.session else {
            return None;
        };
        let widths: Vec<usize> = widths
            .iter()
            .copied()
            .filter(|&width| !buckets.is_open(width))
            .collect();
        if widths.is_empty() {
            return None;
        }
        let graph = buckets.graph.clone();
        let purge = buckets._purge.clone();
        Some(Box::new(move |ticket| {
            let mut opened = OpenedBuckets {
                sessions: Vec::new(),
                _purge: purge,
            };
            for width in widths {
                if ticket.is_cancelled() {
                    return Err(ReadRefusal::ConfigurationChanged);
                }
                opened.sessions.push((width, open_bucket(&graph, width)?));
            }
            Ok(Box::new(move |resident: &mut Resident| {
                if let NativeSession::CoreMl(buckets) = &mut resident.session {
                    let OpenedBuckets { sessions, _purge } = opened;
                    for (width, session) in sessions {
                        buckets.install(width, session);
                    }
                }
            }))
        }))
    }

    pub(super) fn qualify_pair(
        &mut self,
        query: &str,
        passage: &str,
        expected_ids: &[i64],
        options: &RunOptions,
        deadline: Instant,
    ) -> anyhow::Result<f32> {
        let pairs = self.compiler.compile(query, &[passage], self.route)?;
        anyhow::ensure!(
            pairs.input_ids == expected_ids
                && pairs.width == expected_ids.len()
                && pairs.attention_mask.iter().all(|&value| value == 1),
            "gte qualification tokenizer differs from the frozen pair"
        );
        let values = self
            .score_batch(&pairs, options, deadline)
            .map_err(|reason| anyhow::anyhow!("gte qualification inference refused: {reason:?}"))?
            .logits;
        anyhow::ensure!(values.len() == 1, "gte qualification requires one logit");
        Ok(values[0])
    }

    fn score_batch(
        &mut self,
        pairs: &GteBatch,
        options: &RunOptions,
        deadline: Instant,
    ) -> Result<Routed, ReadRefusal> {
        #[cfg(all(
            feature = "gte-cuda",
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        if let NativeSession::Gpu(session) = &mut self.session {
            return Ok(Routed {
                route: self.route,
                logits: session.score(self.route, pairs, options, deadline)?,
                pending: Vec::new(),
            });
        }
        let lengths = pairs
            .attention_mask
            .chunks_exact(pairs.width)
            .map(|mask| mask.partition_point(|&value| value == 1));
        let pending = match &self.session {
            NativeSession::CoreMl(buckets) => buckets.closed(lengths)?,
            _ => Vec::new(),
        };
        let route = if pending.is_empty() {
            self.route
        } else {
            GteRoute::Cpu
        };
        let mut logits = Vec::with_capacity(pairs.rows);
        for (ids, mask) in pairs
            .input_ids
            .chunks_exact(pairs.width)
            .zip(pairs.attention_mask.chunks_exact(pairs.width))
        {
            if Instant::now() >= deadline {
                return Err(ReadRefusal::TimedOut);
            }
            // Keep the independent padded representation out of ORT. The
            // production path runs only natural-width single pairs.
            let actual = mask.partition_point(|&value| value == 1);
            if mask[actual..].iter().any(|&value| value != 0) {
                return Err(ReadRefusal::Budget);
            }
            let (ids, mask) = (&ids[..actual], &mask[..actual]);
            logits.push(match &mut self.session {
                NativeSession::CoreMl(buckets) if !pending.is_empty() => {
                    run_pair(&mut buckets.cpu, GteRoute::Cpu, ids, mask, options)?
                }
                session => session.run_pair(self.route, ids, mask, options)?,
            });
        }
        Ok(Routed {
            route,
            logits,
            pending,
        })
    }
}

// ORT sessions elsewhere in AIRK keep their default allocators. The gte
// sessions opt into this capped environment arena. A resident CPU session and
// a background GPU warm-up can coexist, so the registration is shared and
// released when the last gte session drops (decision 76 coordinator contract).
const CPU_ARENA_BYTES: usize = 1024 << 20;
static CPU_ARENA_USERS: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

struct CpuArena;

impl CpuArena {
    fn register() -> anyhow::Result<Self> {
        use ort::{AsPointer, environment::get_environment, error::status_to_result};

        let mut users = CPU_ARENA_USERS
            .lock()
            .map_err(|_| anyhow::anyhow!("gte CPU arena owner poisoned"))?;
        if *users > 0 {
            *users = users
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("gte CPU arena users"))?;
            return Ok(Self);
        }
        let env = get_environment()?;
        let api = ort::api();
        let info = cpu_memory_info()?;
        let mut config = std::ptr::null_mut();
        // SAFETY: The output pointer is valid. ORT owns the arena options
        // until release, and it copies their values during registration.
        unsafe {
            status_to_result((api.CreateArenaCfg)(
                CPU_ARENA_BYTES,
                1,
                -1,
                -1,
                &mut config,
            ))?;
            let status = (api.CreateAndRegisterAllocator)(env.ptr().cast_mut(), info.ptr(), config);
            (api.ReleaseArenaCfg)(config);
            status_to_result(status)?;
        }
        *users = 1;
        Ok(Self)
    }
}

impl Drop for CpuArena {
    fn drop(&mut self) {
        use ort::{AsPointer, environment::get_environment, error::status_to_result};

        let mut users = CPU_ARENA_USERS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *users > 1 {
            *users -= 1;
            return;
        }
        let (Ok(env), Ok(info)) = (get_environment(), cpu_memory_info()) else {
            return;
        };
        // SAFETY: Every owning Session dropped first and this was the last
        // registration holder; the registration and its descriptor are live.
        let status = unsafe {
            status_to_result((ort::api().UnregisterAllocator)(
                env.ptr().cast_mut(),
                info.ptr(),
            ))
        };
        if status.is_ok() {
            *users = 0;
        }
    }
}
fn cpu_memory_info() -> ort::Result<ort::memory::MemoryInfo> {
    use ort::memory::{AllocationDevice, AllocatorType, MemoryInfo, MemoryType};
    MemoryInfo::new(
        AllocationDevice::CPU,
        0,
        AllocatorType::Arena,
        MemoryType::Default,
    )
}

fn session_builder() -> ort::Result<SessionBuilder> {
    session_builder_threads(4)
}

fn session_builder_threads(threads: usize) -> ort::Result<SessionBuilder> {
    Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_intra_threads(threads)?
        .with_inter_threads(1)?
        .with_parallel_execution(false)?
        .with_memory_pattern(false)?
        .with_config_entry("session.use_env_allocators", "1")?
        .with_config_entry("session.intra_op.allow_spinning", "0")
}

fn cpu_session(builder: SessionBuilder, bytes: &[u8]) -> anyhow::Result<Session> {
    Ok(builder
        .with_execution_providers([CPUExecutionProvider::default()
            .with_arena_allocator(true)
            .build()
            .error_on_failure()])?
        .commit_from_memory(bytes)?)
}

/// Decision 83 amendment (user, 6 December 2026): a GPU route must match the
/// frozen FP32 panel reference within this absolute logit tolerance. The Neo
/// Core ML probe measured 0.0101 maximum and 0.00207 mean error on the panel.
pub(super) const GPU_FP32_TOLERANCE: f32 = 0.05;
/// Admission scores the first rows of the panel; the recorded Neo
/// qualification (`--verify-workbench-scoring-gpu`) scores all 30.
pub(super) const GPU_ADMISSION_ROWS: usize = 4;

#[derive(serde::Deserialize)]
struct PanelPair {
    indices: [usize; 1],
    width: usize,
    input_ids: Vec<i64>,
    attention_mask: Vec<i64>,
}

#[derive(serde::Deserialize)]
struct PanelReference {
    scores_in_panel_order: Vec<f32>,
}

/// One scored panel row: its index, the observed logit, the FP32 reference
/// and the inference time.
pub(super) struct PanelRow {
    pub(super) index: usize,
    pub(super) logit: f32,
    pub(super) reference: f32,
    pub(super) elapsed: std::time::Duration,
}

impl Resident {
    /// Score the first `rows` frozen panel pairs at their natural widths.
    pub(super) fn score_panel(
        &mut self,
        rows: usize,
        options: &RunOptions,
    ) -> Result<Vec<PanelRow>, ReadRefusal> {
        let route = self.route;
        panel_rows(rows, |pair| {
            // Core ML admission opens the buckets its rows need; it runs on
            // the background warm-up path, never on a request.
            if let NativeSession::CoreMl(buckets) = &mut self.session {
                buckets.open(bucket_for(pair.input_ids.len()).ok_or(ReadRefusal::Budget)?)?;
            }
            self.session
                .run_pair(route, &pair.input_ids, &pair.attention_mask, options)
        })
    }
}

/// Diagnostic Core ML sessions for one variant: a single dynamic session, or
/// one static session per width bucket. They share one CPU arena.
pub(super) struct VariantSet {
    sessions: Vec<(Option<usize>, Session)>,
    /// Per session: bucket width, load milliseconds, resident-size growth.
    pub(super) loads: Vec<(Option<usize>, f64, Option<i64>)>,
    _arena: CpuArena,
    _purge: super::coreml_cache::PurgeOnDrop,
}

impl VariantSet {
    pub(super) fn open(bundle: &Bundle, variant: &CoreMlVariant) -> Result<Self, ReadRefusal> {
        Self::open_graph(&bundle.graph, variant)
    }

    /// Diagnostic only: open the variant over explicit graph bytes, such as
    /// a rewritten graph that the caller has hashed and reported.
    pub(super) fn open_graph(graph: &[u8], variant: &CoreMlVariant) -> Result<Self, ReadRefusal> {
        let purge = super::coreml_cache::PurgeOnDrop::new();
        let lock = super::coreml_cache::lock();
        super::coreml_cache::prepare_first_compile(&lock).map_err(|_| ReadRefusal::Runtime)?;
        airk_retrieval::ensure_runtime_environment().map_err(|_| ReadRefusal::Runtime)?;
        let arena = CpuArena::register().map_err(|_| ReadRefusal::InsufficientHostMemory)?;
        let widths: Vec<Option<usize>> = if variant.static_widths.is_empty() {
            vec![None]
        } else {
            variant.static_widths.iter().copied().map(Some).collect()
        };
        let mut sessions = Vec::with_capacity(widths.len());
        let mut loads = Vec::with_capacity(widths.len());
        for width in widths {
            let before = super::qualification::resident_bytes();
            let started = Instant::now();
            let session = gpu_session_with(GteRoute::CoreMl, graph, variant, width)?;
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            let after = super::qualification::resident_bytes();
            let growth = before
                .zip(after)
                .map(|(before, after)| after as i64 - before as i64);
            loads.push((width, elapsed, growth));
            sessions.push((width, session));
        }
        drop(lock);
        Ok(Self {
            sessions,
            loads,
            _arena: arena,
            _purge: purge,
        })
    }

    /// Score panel rows, each on the smallest bucket that holds it.
    pub(super) fn score_panel(
        &mut self,
        rows: usize,
        options: &RunOptions,
    ) -> Result<Vec<PanelRow>, ReadRefusal> {
        let sessions = &mut self.sessions;
        panel_rows(rows, |pair| {
            let width = pair.input_ids.len();
            let (bucket, session) = sessions
                .iter_mut()
                .filter(|(bucket, _)| bucket.is_none_or(|bucket| bucket >= width))
                .min_by_key(|(bucket, _)| bucket.unwrap_or(usize::MAX))
                .ok_or(ReadRefusal::Budget)?;
            match bucket {
                None => run_pair(
                    session,
                    GteRoute::CoreMl,
                    &pair.input_ids,
                    &pair.attention_mask,
                    options,
                ),
                Some(bucket) => run_padded(
                    session,
                    GteRoute::CoreMl,
                    &pair.input_ids,
                    &pair.attention_mask,
                    *bucket,
                    options,
                ),
            }
        })
    }
}

fn panel_rows(
    rows: usize,
    mut score: impl FnMut(&PanelPair) -> Result<f32, ReadRefusal>,
) -> Result<Vec<PanelRow>, ReadRefusal> {
    let pairs: Vec<PanelPair> = serde_json::from_slice(include_bytes!(
        "../../../../../scripts/workbench-scoring/gte-panel-tensors.json"
    ))
    .map_err(|_| ReadRefusal::Integrity)?;
    let reference: PanelReference = serde_json::from_slice(include_bytes!(
        "../../../../../scripts/workbench-scoring/gte-panel-fp32.json"
    ))
    .map_err(|_| ReadRefusal::Integrity)?;
    if pairs.len() != reference.scores_in_panel_order.len() || rows > pairs.len() {
        return Err(ReadRefusal::Integrity);
    }
    let mut scored = Vec::with_capacity(rows);
    for pair in pairs.into_iter().take(rows) {
        let [index] = pair.indices;
        if pair.input_ids.len() != pair.width
            || pair.attention_mask.len() != pair.width
            || index >= reference.scores_in_panel_order.len()
        {
            return Err(ReadRefusal::Integrity);
        }
        let started = Instant::now();
        let logit = score(&pair)?;
        scored.push(PanelRow {
            index,
            logit,
            reference: reference.scores_in_panel_order[index],
            elapsed: started.elapsed(),
        });
    }
    Ok(scored)
}

/// The largest absolute logit error against the FP32 reference. A non-finite
/// error counts as infinite, so it can never pass the gate.
pub(super) fn panel_error(rows: &[PanelRow]) -> f32 {
    rows.iter()
        .map(|row| (row.logit - row.reference).abs())
        .map(|error| {
            if error.is_finite() {
                error
            } else {
                f32::INFINITY
            }
        })
        .fold(0.0, f32::max)
}

/// Core ML session options. The shipped route uses `Default`; other values
/// are reachable only through the `--verify-workbench-scoring-gpu` diagnostic.
#[derive(Clone, Debug, Default)]
pub(super) struct CoreMlVariant {
    /// computeUnits ALL (GPU and Neural Engine) instead of CPUAndGPU.
    pub(super) all_units: bool,
    /// Static input shapes: one session per width bucket, batch 1.
    pub(super) static_widths: Vec<usize>,
    /// Verbose ORT session logging, which prints Core ML partitioning.
    pub(super) verbose: bool,
    /// Diagnostic only: an unpinned graph file to measure instead of the
    /// catalog FP16 graph. Its SHA-256 is reported.
    pub(super) graph: Option<PathBuf>,
    /// Diagnostic only: INT8 CPU intra-op thread counts to sweep.
    pub(super) cpu_threads: Vec<usize>,
}

#[cfg(feature = "gpu-coreml")]
fn gpu_session_with(
    route: GteRoute,
    bytes: &[u8],
    variant: &CoreMlVariant,
    static_width: Option<usize>,
) -> Result<Session, ReadRefusal> {
    use ort::execution_providers::coreml::{
        CoreMLComputeUnits, CoreMLExecutionProvider, CoreMLModelFormat,
    };

    // The statically linked Core ML provider needs the system framework.
    #[cfg_attr(target_os = "macos", link(name = "CoreML", kind = "framework"))]
    unsafe extern "C" {}

    if route != GteRoute::CoreMl {
        return Err(ReadRefusal::Unsupported);
    }
    let builder = session_builder().map_err(|_| ReadRefusal::Runtime)?;
    let builder = match static_width {
        // Fixing the free dimensions lets ORT constant-fold the shape subgraph.
        Some(width) => builder
            .with_dimension_override("batch_size", 1)
            .and_then(|builder| builder.with_dimension_override("sequence_length", width as i64))
            .map_err(|_| ReadRefusal::Runtime)?,
        None => builder,
    };
    let builder = if variant.verbose {
        builder
            .with_log_level(ort::logging::LogLevel::Verbose)
            .map_err(|_| ReadRefusal::Runtime)?
    } else {
        builder
    };
    // MLProgram with CPUAndGPU is the route measured on the Mac Neo: it kept
    // every panel order and top hit against FP32 (decision 83).
    let units = if variant.all_units {
        CoreMLComputeUnits::All
    } else {
        CoreMLComputeUnits::CPUAndGPU
    };
    let builder = builder
        .with_execution_providers([CoreMLExecutionProvider::default()
            .with_model_format(CoreMLModelFormat::MLProgram)
            .with_compute_units(units)
            .with_static_input_shapes(static_width.is_some())
            .build()
            .error_on_failure()])
        .map_err(|_| ReadRefusal::ProviderUnavailable)?;
    builder
        .commit_from_memory(bytes)
        .map_err(|_| ReadRefusal::Runtime)
}

#[cfg(not(feature = "gpu-coreml"))]
fn gpu_session_with(
    _route: GteRoute,
    _bytes: &[u8],
    _variant: &CoreMlVariant,
    _static_width: Option<usize>,
) -> Result<Session, ReadRefusal> {
    Err(ReadRefusal::Unsupported)
}

fn full_pair(route: GteRoute, ids: &[i64], mask: &[i64]) -> Result<(), ReadRefusal> {
    if ids.len() != mask.len()
        || !(4..=route.max_pair_tokens()).contains(&ids.len())
        || mask.iter().any(|&value| value != 1)
    {
        return Err(ReadRefusal::Budget);
    }
    Ok(())
}

fn run_pair(
    session: &mut Session,
    route: GteRoute,
    ids: &[i64],
    mask: &[i64],
    options: &RunOptions,
) -> Result<f32, ReadRefusal> {
    full_pair(route, ids, mask)?;
    run_tensor(session, ids, mask, options)
}

/// The gte tokenizer's [PAD] id, bound by the compiler's special-token check.
const PAD_ID: i64 = 50283;

/// Right-pad an intact pair to a static bucket width with a zero mask.
fn run_padded(
    session: &mut Session,
    route: GteRoute,
    ids: &[i64],
    mask: &[i64],
    width: usize,
    options: &RunOptions,
) -> Result<f32, ReadRefusal> {
    full_pair(route, ids, mask)?;
    if width < ids.len() || width > route.max_pair_tokens() {
        return Err(ReadRefusal::Budget);
    }
    let mut padded_ids = ids.to_vec();
    let mut padded_mask = mask.to_vec();
    padded_ids.resize(width, PAD_ID);
    padded_mask.resize(width, 0);
    run_tensor(session, &padded_ids, &padded_mask, options)
}

fn run_tensor(
    session: &mut Session,
    ids: &[i64],
    mask: &[i64],
    options: &RunOptions,
) -> Result<f32, ReadRefusal> {
    let shape = [1, ids.len()];
    let tensor =
        |values| TensorRef::from_array_view((shape, values)).map_err(|_| ReadRefusal::Runtime);
    let outputs = session
        .run_with_options(
            ort::inputs!["input_ids" => tensor(ids)?, "attention_mask" => tensor(mask)?],
            options,
        )
        .map_err(|_| ReadRefusal::Runtime)?;
    let (shape, values) = outputs
        .get("logits")
        .ok_or(ReadRefusal::Runtime)?
        .try_extract_tensor::<f32>()
        .map_err(|_| ReadRefusal::Runtime)?;
    match (shape.as_ref(), values) {
        ([1, 1], [logit]) if logit.is_finite() => Ok(*logit),
        _ => Err(ReadRefusal::Runtime),
    }
}

pub(super) fn executable() -> Result<PathBuf, ReadRefusal> {
    std::env::current_exe().map_err(file_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_non_finite_panel_logit_never_passes_the_gate() {
        let row = |logit: f32| PanelRow {
            index: 0,
            logit,
            reference: 1.0,
            elapsed: std::time::Duration::ZERO,
        };
        // The largest of 0.01 and 0.02, within FP32 rounding.
        assert!((panel_error(&[row(1.01), row(0.98)]) - 0.02).abs() < 1e-6);
        assert!(panel_error(&[row(1.01), row(0.98)]) <= GPU_FP32_TOLERANCE);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(
                panel_error(&[row(1.0), row(bad)]) > GPU_FP32_TOLERANCE,
                "{bad}"
            );
        }
    }

    #[test]
    fn core_ml_pairs_use_the_smallest_static_bucket_that_holds_them() {
        for (tokens, bucket) in [
            (4, Some(32)),
            (32, Some(32)),
            (33, Some(64)),
            (111, Some(128)),
            (129, Some(256)),
            (512, Some(512)),
            (513, None),
        ] {
            assert_eq!(bucket_for(tokens), bucket, "{tokens} tokens");
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn gte_resolves_models_beside_installed_and_portable_executables() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let root_dir = root.path().canonicalize()?;
        let model = root_dir.join("models/workbench-scoring/gte-reranker-modernbert-base");
        std::fs::create_dir_all(&model)?;
        for image in ["service/airksvc", "runtime/airksvc"] {
            let executable = root_dir.join(image);
            std::fs::create_dir(executable.parent().unwrap())?;
            std::fs::write(&executable, b"disposable service image")?;
            assert_eq!(model_dir(&executable), Ok(model.clone()));
        }
        Ok(())
    }

    #[test]
    fn mixed_length_padded_input_cannot_enter_ort() {
        assert_eq!(
            full_pair(
                GteRoute::Cpu,
                &[50281, 100, 50282, 110, 50282, 50283],
                &[1, 1, 1, 1, 1, 0]
            ),
            Err(ReadRefusal::Budget)
        );
        assert_eq!(
            full_pair(
                GteRoute::Cpu,
                &[50281, 100, 50282, 110, 50282],
                &[1, 1, 1, 1, 1]
            ),
            Ok(())
        );
    }

    #[test]
    fn gte_bundle_refuses_missing_and_corrupt_payloads() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().canonicalize()?;
        let deadline = || Instant::now() + std::time::Duration::from_secs(2);
        assert!(matches!(
            Bundle::read(&path, GteRoute::Cpu, deadline()),
            Err(ReadRefusal::ModelAbsent)
        ));
        std::fs::write(path.join("model_int8.onnx"), b"wrong publisher bytes")?;
        assert!(matches!(
            Bundle::read(&path, GteRoute::Cpu, deadline()),
            Err(ReadRefusal::Integrity)
        ));
        Ok(())
    }

    #[test]
    fn gte_bundle_deadline_is_checked_before_reading_graph_bytes() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().canonicalize()?;
        assert!(matches!(
            Bundle::read(&path, GteRoute::Cpu, Instant::now()),
            Err(ReadRefusal::TimedOut)
        ));
        Ok(())
    }

    #[cfg(feature = "gte-model-tests")]
    #[derive(serde::Deserialize)]
    struct FrozenPair {
        indices: [usize; 1],
        width: usize,
        input_ids: Vec<i64>,
        attention_mask: Vec<i64>,
    }

    #[cfg(feature = "gte-model-tests")]
    #[derive(serde::Deserialize)]
    struct PanelScores {
        scores_in_panel_order: Vec<f32>,
    }

    #[test]
    #[cfg(feature = "gte-model-tests")]
    fn gte_cpu_smoke_matches_independent_logits_and_fp32_order() -> anyhow::Result<()> {
        use std::time::Duration;
        const TOLERANCE: f32 = 1e-4;
        const COUNT: usize = 30;
        let folder = std::env::var_os("AIRK_TEST_GTE_PAYLOAD").ok_or_else(|| {
            anyhow::anyhow!("set AIRK_TEST_GTE_PAYLOAD to the verified gte model directory")
        })?;
        let root = std::fs::canonicalize(Path::new(&folder))?;
        let route = GteRoute::Cpu;
        let started = Instant::now();
        let bundle = Bundle::read(&root, route, started + Duration::from_secs(10))
            .map_err(|reason| anyhow::anyhow!("model bundle refused: {reason:?}"))?;
        let options = RunOptions::new()?;
        let mut resident = Resident::open(
            bundle,
            route,
            None,
            &options,
            started + Duration::from_secs(10),
        )
        .map_err(|reason| anyhow::anyhow!("ort session refused: {reason:?}"))?;
        let cold = started.elapsed();
        assert!(
            cold < Duration::from_secs(10),
            "CPU cold load took {cold:?}"
        );

        let tensors: Vec<FrozenPair> = serde_json::from_slice(include_bytes!(
            "../../../../../scripts/workbench-scoring/gte-panel-tensors.json"
        ))?;
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        let expected = PanelScores {
            scores_in_panel_order: super::super::qualification::darwin_arm64_int8_witness()?
                .to_vec(),
        };
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        let expected: PanelScores = serde_json::from_slice(include_bytes!(
            "../../../../../scripts/workbench-scoring/gte-panel-int8.json"
        ))?;
        let fp32: PanelScores = serde_json::from_slice(include_bytes!(
            "../../../../../scripts/workbench-scoring/gte-panel-fp32.json"
        ))?;
        let panel = include_str!("../../../../../scripts/workbench-scoring/gte-panel.tsv");
        let passages: Vec<_> = panel
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| {
                let mut fields = line.splitn(4, '\t');
                let query = fields.next().unwrap();
                let _source = fields.next().unwrap();
                let _label = fields.next().unwrap();
                let passage = fields.next().unwrap().replace("\\n", "\n");
                (query, passage)
            })
            .collect();
        assert_eq!(tensors.len(), COUNT);
        assert_eq!(expected.scores_in_panel_order.len(), COUNT);
        assert_eq!(fp32.scores_in_panel_order.len(), COUNT);
        assert_eq!(passages.len(), COUNT);

        let mut actual = [f32::NAN; COUNT];
        let mut maximum_noise = 0.0_f32;
        let mut maximum_error = 0.0_f32;
        for tensor in tensors {
            let [index] = tensor.indices;
            let (query, passage) = &passages[index];
            let input = resident.compiler.compile(query, &[passage], route)?;
            assert_eq!(input.width, tensor.width);
            assert_eq!(
                input.input_ids, tensor.input_ids,
                "token IDs for row {index}"
            );
            assert_eq!(
                input.attention_mask, tensor.attention_mask,
                "mask for row {index}"
            );
            let score = |resident: &mut Resident| {
                let logits = resident
                    .score_batch(&input, &options, Instant::now() + Duration::from_secs(2))
                    .map_err(|reason| anyhow::anyhow!("row {index} refused: {reason:?}"))?
                    .logits;
                assert_eq!(logits.len(), 1);
                Ok::<_, anyhow::Error>(logits[0])
            };
            let observed = score(&mut resident)?;
            let repeated = score(&mut resident)?;
            maximum_noise = maximum_noise.max((observed - repeated).abs());
            maximum_error =
                maximum_error.max((observed - expected.scores_in_panel_order[index]).abs());
            actual[index] = observed;
        }
        assert!(
            maximum_noise <= TOLERANCE,
            "native run-to-run error {maximum_noise}"
        );
        assert!(
            maximum_error <= TOLERANCE,
            "independent INT8 reference error {maximum_error}"
        );
        for (group, (native, reference)) in actual
            .as_chunks::<3>()
            .0
            .iter()
            .zip(fp32.scores_in_panel_order.as_chunks::<3>().0.iter())
            .enumerate()
        {
            let order = |logits: &[f32]| {
                super::super::presentation::order(logits.to_vec())
                    .into_iter()
                    .map(|position| position.ordinary_rank)
                    .collect::<Vec<_>>()
            };
            assert_eq!(order(native), order(reference), "FP32 rank group {group}");
            let group_passages: Vec<String> = passages[group * 3..group * 3 + 3]
                .iter()
                .map(|(_, passage)| passage.clone())
                .collect();
            let deadline = Instant::now() + Duration::from_secs(2);
            let warm = resident
                .score(passages[group * 3].0, &group_passages, &options, deadline)
                .map_err(|reason| anyhow::anyhow!("warm group {group} refused: {reason:?}"))?;
            assert_eq!(
                order(&warm),
                order(reference),
                "production rank group {group}"
            );
        }
        let peak = super::super::qualification::peak_rss_bytes()
            .ok_or_else(|| anyhow::anyhow!("working-set observation failed"))?;
        assert!(peak < (2 << 30), "smoke peak {peak}");
        eprintln!("gte CPU smoke peak bytes: {peak}");
        eprintln!(
            "gte: 30 pairs, 10 groups, cold {cold:?}, noise {maximum_noise}, INT8 reference error {maximum_error}"
        );
        Ok(())
    }
}

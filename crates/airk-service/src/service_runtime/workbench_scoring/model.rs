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
        Ok(Self { graph, tokenizer })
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
        };
        Ok(Self {
            route,
            session,
            compiler,
            _arena: arena,
        })
    }

    pub(super) fn placement_report(&self) -> Option<serde_json::Value> {
        match &self.session {
            NativeSession::Cpu(_) => None,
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
        self.score_batch(&pairs, options, deadline)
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
            .map_err(|reason| anyhow::anyhow!("gte qualification inference refused: {reason:?}"))?;
        anyhow::ensure!(values.len() == 1, "gte qualification requires one logit");
        Ok(values[0])
    }

    fn score_batch(
        &mut self,
        pairs: &GteBatch,
        options: &RunOptions,
        deadline: Instant,
    ) -> Result<Vec<f32>, ReadRefusal> {
        #[cfg(all(
            feature = "gte-cuda",
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        ))]
        let session = match &mut self.session {
            NativeSession::Cpu(session) => session,
            NativeSession::Gpu(session) => {
                return session.score(self.route, pairs, options, deadline);
            }
        };
        #[cfg(not(all(
            feature = "gte-cuda",
            target_arch = "x86_64",
            any(windows, all(target_os = "linux", target_env = "gnu"))
        )))]
        let NativeSession::Cpu(session) = &mut self.session;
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
            logits.push(run_pair(
                session,
                self.route,
                &ids[..actual],
                &mask[..actual],
                options,
            )?);
        }
        Ok(logits)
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
    Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_intra_threads(4)?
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

pub(super) fn configured_gpu_route() -> Option<GteRoute> {
    #[cfg(all(
        feature = "gte-cuda",
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    ))]
    return Some(GteRoute::Cuda);
    #[cfg(not(all(
        feature = "gte-cuda",
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    )))]
    None
}

pub(super) fn executable() -> Result<PathBuf, ReadRefusal> {
    std::env::current_exe().map_err(file_error)
}

#[cfg(test)]
mod tests {
    use super::*;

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
                    .map_err(|reason| anyhow::anyhow!("row {index} refused: {reason:?}"))?;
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

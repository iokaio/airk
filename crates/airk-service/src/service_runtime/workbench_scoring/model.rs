// SPDX-License-Identifier: Apache-2.0
//! Open the exact install-relative gte payload and run bounded scalar inference.

use airk_core::workbench_scoring::{
    GTE_INSTALL_DIR, GTE_TOKENIZER, GteCatalog, GteRoute, ReadRefusal, raw_digest,
};
use airk_process::directory::OpenedDirectory;
use airk_retrieval::workbench_scoring::{GteCompiler, GtePair};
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

/// How the resident scorer uses the processor: `sessions` score pairs side
/// by side, each with `intra_threads` ORT intra-op threads (decision 86).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ThreadPolicy {
    pub(super) sessions: usize,
    pub(super) intra_threads: usize,
    /// Let idle intra-op threads spin instead of sleeping between nodes.
    pub(super) spinning: bool,
}

/// Service memory charged for the first scoring session: the INT8 graph,
/// its arena use and the tokenizer. The measured peak working set of a whole
/// diagnostic process with one session was 381 MiB on x64 and 528 MiB on the
/// Mac Neo.
pub(super) const FIRST_SESSION_BYTES: u64 = 512 << 20;
/// Charged for each further session. A second session added 168 MiB on x64
/// and 236 MiB on the Neo.
pub(super) const EXTRA_SESSION_BYTES: u64 = 256 << 20;

/// Charge the policy's sessions to the service resource reservation before
/// any of them opens. `reserve` asks the owning accounting for that many
/// bytes and returns the held charge, or nothing when the resource policy or
/// the observed free memory refuses it. When two sessions do not fit, scoring
/// opens one session with all of the policy's threads; when one does not fit
/// either, it refuses with the existing memory reason.
pub(super) fn admit_sessions<R>(
    policy: ThreadPolicy,
    mut reserve: impl FnMut(u64) -> Option<R>,
) -> Result<(ThreadPolicy, R), ReadRefusal> {
    let sessions = policy.sessions.max(1);
    let wanted = FIRST_SESSION_BYTES + EXTRA_SESSION_BYTES * (sessions as u64 - 1);
    if let Some(charge) = reserve(wanted) {
        return Ok((policy, charge));
    }
    if sessions > 1
        && let Some(charge) = reserve(FIRST_SESSION_BYTES)
    {
        let single = ThreadPolicy {
            sessions: 1,
            intra_threads: sessions * policy.intra_threads,
            spinning: policy.spinning,
        };
        return Ok((single, charge));
    }
    Err(ReadRefusal::InsufficientHostMemory)
}

impl ThreadPolicy {
    /// The policy before decision 86: one session with four threads.
    pub(super) const DEFAULT: Self = Self {
        sessions: 1,
        intra_threads: 4,
        spinning: false,
    };

    /// The policy for a host, from its logical processor count and the
    /// service resource preset alone (decision 86, item 4).
    ///
    /// Scoring takes at most half of the logical processors, or a quarter
    /// under the Responsive preset, and never more than eight threads, so
    /// indexing always keeps at least half. From four threads up, the
    /// threads are split across two sessions that score pairs side by side:
    /// measured on 7 December 2026, two sessions beat one session with the
    /// same total threads by 9 to 16 percent at 4, 8 and 32 cores.
    pub(super) fn for_host(
        logical_cpus: usize,
        preset: airk_core::service_resources::ResourcePreset,
    ) -> Self {
        use airk_core::service_resources::ResourcePreset;
        let share = match preset {
            ResourcePreset::Responsive => 4,
            ResourcePreset::Balanced | ResourcePreset::Throughput => 2,
        };
        let threads = (logical_cpus / share).clamp(1, 8);
        let sessions = if threads >= 4 { 2 } else { 1 };
        Self {
            sessions,
            intra_threads: threads / sessions,
            spinning: false,
        }
    }
}

pub(in crate::service_runtime) struct Resident {
    pub(super) route: GteRoute,
    /// One or more identical sessions over the same graph bytes.
    sessions: Vec<Session>,
    compiler: GteCompiler,
    _arena: CpuArena,
    /// The service memory charge for these sessions. Declared last, so it is
    /// released only after the sessions and the arena are gone.
    _reservation: Option<airk_kernel::service_resources::OptionalReservation>,
}

impl Resident {
    /// Open the policy's sessions. The service passes the reservation that
    /// charges them to its resource policy; diagnostics pass none.
    pub(super) fn open(
        bundle: Bundle,
        policy: ThreadPolicy,
        reservation: Option<airk_kernel::service_resources::OptionalReservation>,
    ) -> Result<Self, ReadRefusal> {
        let compiler =
            GteCompiler::from_verified(&bundle.tokenizer).map_err(|_| ReadRefusal::Integrity)?;
        airk_retrieval::ensure_runtime_environment().map_err(|_| ReadRefusal::Runtime)?;
        let arena = CpuArena::register().map_err(|_| ReadRefusal::InsufficientHostMemory)?;
        let sessions = (0..policy.sessions.max(1))
            .map(|_| cpu_session(session_builder(policy)?, &bundle.graph))
            .collect::<anyhow::Result<Vec<_>>>()
            .map_err(|_| ReadRefusal::Runtime)?;
        Ok(Self {
            route: GteRoute::Cpu,
            sessions,
            compiler,
            _arena: arena,
            _reservation: reservation,
        })
    }

    /// Score the candidates in ordinary rank order, one natural-width pair
    /// at a time, and keep the scored prefix when the deadline ends scoring
    /// (decision 86). A pair longer than the compiled width is scored on its
    /// leading tokens and says so.
    pub(super) fn score(
        &mut self,
        query: &str,
        input: &[String],
        options: &RunOptions,
        deadline: Instant,
    ) -> Result<Scored, ReadRefusal> {
        let query = self
            .compiler
            .query(query)
            .map_err(|_| ReadRefusal::Budget)?;
        // Every pair compiles before any inference, so a malformed candidate
        // refuses the request instead of ending the prefix early.
        let pairs = input
            .iter()
            .map(|passage| self.compiler.pair(&query, passage, self.route))
            .collect::<anyhow::Result<Vec<_>>>()
            .map_err(|_| ReadRefusal::Budget)?;
        let route = self.route;
        let logits = score_prefix(
            &pairs,
            || Instant::now() >= deadline,
            self.sessions
                .iter_mut()
                .map(|session| {
                    move |pair: &GtePair| run_pair(session, route, &pair.input_ids, options)
                })
                .collect(),
        )?;
        Ok(Scored {
            passage_tokens: pairs[..logits.len()]
                .iter()
                .map(|pair| pair.scored_passage_tokens)
                .collect(),
            query_tokens: query.scored_tokens,
            logits,
        })
    }

    /// Diagnostic only: the compiled token width of one pair.
    pub(super) fn pair_width(&self, query: &str, passage: &str) -> anyhow::Result<usize> {
        let query = self.compiler.query(query)?;
        Ok(self
            .compiler
            .pair(&query, passage, self.route)?
            .input_ids
            .len())
    }

    /// Diagnostic only: score frozen token ids on every session in turn.
    pub(super) fn score_ids(
        &mut self,
        ids: &[i64],
        options: &RunOptions,
    ) -> Result<Vec<f32>, ReadRefusal> {
        let route = self.route;
        self.sessions
            .iter_mut()
            .map(|session| run_pair(session, route, ids, options))
            .collect()
    }

    pub(super) fn qualify_pair(
        &mut self,
        query: &str,
        passage: &str,
        expected_ids: &[i64],
        options: &RunOptions,
    ) -> anyhow::Result<f32> {
        let query = self.compiler.query(query)?;
        let pair = self.compiler.pair(&query, passage, self.route)?;
        anyhow::ensure!(
            pair.input_ids == expected_ids
                && query.scored_tokens.is_none()
                && pair.scored_passage_tokens.is_none(),
            "gte qualification tokenizer differs from the frozen pair"
        );
        run_pair(&mut self.sessions[0], self.route, &pair.input_ids, options)
            .map_err(|reason| anyhow::anyhow!("gte qualification inference refused: {reason:?}"))
    }
}

/// The scored rank-order prefix of one request.
pub(super) struct Scored {
    pub(super) logits: Vec<f32>,
    /// For each scored pair: the leading passage tokens scored, when the
    /// passage was shortened.
    pub(super) passage_tokens: Vec<Option<u32>>,
    /// The leading query tokens scored, when the query was shortened.
    pub(super) query_tokens: Option<u32>,
}

/// Run `pairs` in rank order until `expired` reports the deadline, and
/// return the finished prefix. Each runner owns one session; they take the
/// next unstarted pair in turn, so several sessions score pairs side by side.
/// The deadline also terminates the pairs in flight, which then fail; those
/// are dropped, and the prefix is the leading run of finished pairs. A
/// failure before the deadline refuses the request, and no finished leading
/// pair is a timeout.
fn score_prefix<P, R>(
    pairs: &[P],
    expired: impl Fn() -> bool + Sync,
    runners: Vec<R>,
) -> Result<Vec<f32>, ReadRefusal>
where
    P: Sync,
    R: FnMut(&P) -> Result<f32, ReadRefusal> + Send,
{
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let slots: Vec<Mutex<Option<Result<f32, ReadRefusal>>>> =
        pairs.iter().map(|_| Mutex::new(None)).collect();
    let work = |mut run: R| {
        while !stop.load(Ordering::Acquire) && !expired() {
            let index = next.fetch_add(1, Ordering::AcqRel);
            let Some(pair) = pairs.get(index) else {
                break;
            };
            let outcome = run(pair);
            if matches!(outcome, Err(ReadRefusal::Runtime)) && expired() {
                break;
            }
            if outcome.is_err() {
                stop.store(true, Ordering::Release);
            }
            *slots[index]
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(outcome);
        }
    };
    let mut runners = runners.into_iter();
    let first = runners.next().ok_or(ReadRefusal::Runtime)?;
    std::thread::scope(|scope| {
        for run in runners {
            scope.spawn(|| work(run));
        }
        work(first);
    });
    let mut logits = Vec::with_capacity(pairs.len());
    for slot in slots {
        match slot
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            Some(Ok(logit)) => logits.push(logit),
            Some(Err(reason)) => return Err(reason),
            None => break,
        }
    }
    if logits.is_empty() {
        return Err(ReadRefusal::TimedOut);
    }
    Ok(logits)
}

// ORT sessions elsewhere in AIRK keep their default allocators. The gte
// sessions opt into this capped environment arena. The registration is
// shared and released when the last gte session drops.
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

fn session_builder(policy: ThreadPolicy) -> anyhow::Result<SessionBuilder> {
    Ok(Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        .with_intra_threads(policy.intra_threads.max(1))?
        .with_inter_threads(1)?
        .with_parallel_execution(false)?
        .with_memory_pattern(false)?
        .with_config_entry("session.use_env_allocators", "1")?
        .with_config_entry(
            "session.intra_op.allow_spinning",
            if policy.spinning { "1" } else { "0" },
        )?)
}

fn cpu_session(builder: SessionBuilder, bytes: &[u8]) -> anyhow::Result<Session> {
    Ok(builder
        .with_execution_providers([CPUExecutionProvider::default()
            .with_arena_allocator(true)
            .build()
            .error_on_failure()])?
        .commit_from_memory(bytes)?)
}

fn run_pair(
    session: &mut Session,
    route: GteRoute,
    ids: &[i64],
    options: &RunOptions,
) -> Result<f32, ReadRefusal> {
    // Only whole, natural-width pairs enter ORT; AIRK never pads.
    if !(4..=route.max_pair_tokens()).contains(&ids.len()) {
        return Err(ReadRefusal::Budget);
    }
    run_tensor(session, ids, &vec![1; ids.len()], options)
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

    /// The real service accounting with injected memory observations: a
    /// 16 GiB machine under the default preset, and `free` bytes observed
    /// free at the moment of each reservation.
    #[test]
    fn two_sessions_open_on_a_large_machine_and_one_on_a_tight_one() -> anyhow::Result<()> {
        use airk_core::{identity::Incarnation, service_resources::ResourceConfiguration};
        use airk_kernel::service_resources::Resources;

        let wanted = ThreadPolicy {
            sessions: 2,
            intra_threads: 2,
            spinning: false,
        };
        let admit = |free: u64| -> anyhow::Result<_> {
            let resources = Resources::new(ResourceConfiguration::default(), 8, Some(16 << 30))?;
            let before = resources.snapshot().memory_reserved_bytes;
            let mut next = 0_u8;
            let outcome = admit_sessions(wanted, |bytes| {
                next += 1;
                resources
                    .reserve_optional(Incarnation::from_bytes([next; 16]), bytes, Some(free))
                    .ok()
            });
            let charged = resources.snapshot().memory_reserved_bytes - before;
            Ok((outcome.map(|(policy, _charge)| policy), charged))
        };
        // 8 GiB free: both sessions are charged, 512 MiB and 256 MiB.
        assert_eq!(admit(8 << 30)?, (Ok(wanted), 768 << 20));
        // 800 MiB free: two sessions need 768 MiB plus the 256 MiB the
        // accounting keeps free, so one session opens with all four threads
        // and only its 512 MiB stay charged.
        let single = ThreadPolicy {
            sessions: 1,
            intra_threads: 4,
            spinning: false,
        };
        assert_eq!(admit(800 << 20)?, (Ok(single), 512 << 20));
        // 600 MiB free: not even one session fits, and nothing stays charged.
        assert_eq!(
            admit(600 << 20)?,
            (Err(ReadRefusal::InsufficientHostMemory), 0)
        );
        Ok(())
    }

    #[test]
    fn the_thread_policy_follows_the_processor_count_and_the_preset() {
        use airk_core::service_resources::ResourcePreset::{Balanced, Responsive, Throughput};
        // (logical processors, preset) -> (sessions, threads per session).
        for (cpus, preset, sessions, threads) in [
            (1, Balanced, 1, 1),
            (2, Balanced, 1, 1),
            (4, Balanced, 1, 2),
            (6, Balanced, 1, 3),
            (8, Balanced, 2, 2),
            (12, Balanced, 2, 3),
            (16, Balanced, 2, 4),
            (64, Balanced, 2, 4),
            (8, Throughput, 2, 2),
            (64, Throughput, 2, 4),
            (4, Responsive, 1, 1),
            (8, Responsive, 1, 2),
            (16, Responsive, 2, 2),
            (64, Responsive, 2, 4),
        ] {
            let policy = ThreadPolicy::for_host(cpus, preset);
            assert_eq!(
                (policy.sessions, policy.intra_threads, policy.spinning),
                (sessions, threads, false),
                "{cpus} processors, {preset:?}"
            );
            // Scoring never takes more than half of the processors.
            assert!(policy.sessions * policy.intra_threads <= (cpus / 2).max(1));
        }
    }

    #[test]
    fn the_deadline_keeps_the_scored_prefix_in_rank_order() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        // An injected clock: `ticks` counts deadline checks, and the deadline
        // passes at `expires_at`.
        let run = |expires_at: usize, fail_at: Option<usize>| {
            let ticks = AtomicUsize::new(0);
            let ran = AtomicUsize::new(0);
            let result = score_prefix(
                &[0.5_f32, 0.25, 0.75, 0.125],
                || ticks.fetch_add(1, Ordering::SeqCst) + 1 > expires_at,
                vec![|logit: &f32| {
                    if fail_at == Some(ran.fetch_add(1, Ordering::SeqCst) + 1) {
                        Err(ReadRefusal::Runtime)
                    } else {
                        Ok(*logit)
                    }
                }],
            );
            (result, ran.load(Ordering::SeqCst))
        };
        // No deadline: every pair, in the order offered.
        assert_eq!(run(usize::MAX, None), (Ok(vec![0.5, 0.25, 0.75, 0.125]), 4));
        // The deadline passes after two pairs: the third never starts.
        assert_eq!(run(2, None), (Ok(vec![0.5, 0.25]), 2));
        // The deadline terminates the third pair in flight: the prefix stands.
        assert_eq!(run(3, Some(3)), (Ok(vec![0.5, 0.25]), 3));
        // A failure before the deadline refuses the whole request.
        assert_eq!(run(usize::MAX, Some(2)), (Err(ReadRefusal::Runtime), 2));
        // Nothing finished before the deadline is a timeout, not a score.
        assert_eq!(run(0, None), (Err(ReadRefusal::TimedOut), 0));
        assert_eq!(run(1, Some(1)), (Err(ReadRefusal::TimedOut), 1));
    }

    #[test]
    fn side_by_side_sessions_keep_rank_order_and_only_the_leading_finished_pairs() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let pairs = [0.5_f32, 0.25, 0.75, 0.125, 0.625, 0.375, 0.875, 0.0625];
        // Three sessions, no deadline: the logits come back in rank order
        // whichever session scored each pair.
        let all = score_prefix(
            &pairs,
            || false,
            (0..3).map(|_| |logit: &f32| Ok(*logit)).collect(),
        );
        assert_eq!(all, Ok(pairs.to_vec()));
        // The deadline arrives while the second pair is in flight. Later
        // pairs that another session finished are not part of the prefix.
        let expired = AtomicBool::new(false);
        let prefix = score_prefix(
            &pairs,
            || expired.load(Ordering::SeqCst),
            (0..2)
                .map(|_| {
                    |logit: &f32| {
                        if *logit == 0.25 {
                            expired.store(true, Ordering::SeqCst);
                            Err(ReadRefusal::Runtime)
                        } else {
                            Ok(*logit)
                        }
                    }
                })
                .collect(),
        );
        assert_eq!(prefix, Ok(vec![0.5]));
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
        let mut resident = Resident::open(bundle, ThreadPolicy::DEFAULT, None)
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
            let compiled = resident.compiler.query(query)?;
            let input = resident.compiler.pair(&compiled, passage, route)?;
            assert_eq!(input.input_ids.len(), tensor.width);
            assert_eq!(
                input.input_ids, tensor.input_ids,
                "token IDs for row {index}"
            );
            // The frozen tensors are whole pairs: no padding, a mask of ones.
            assert_eq!(tensor.attention_mask, vec![1; tensor.width]);
            assert_eq!(input.scored_passage_tokens, None);
            let score = |resident: &mut Resident| {
                run_pair(&mut resident.sessions[0], route, &input.input_ids, &options)
                    .map_err(|reason| anyhow::anyhow!("row {index} refused: {reason:?}"))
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
            assert_eq!(warm.passage_tokens, [None, None, None]);
            assert_eq!(
                order(&warm.logits),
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

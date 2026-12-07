// SPDX-License-Identifier: Apache-2.0
//! Canonical settings, model verification and resident scoring observations.

use airk_core::{
    agent_assist::settings::{SettingsDocument, store},
    service::ControlResponse,
    workbench_scoring::{
        Availability, CONTEXT_KEY, ContextCandidate, ContextScoring, FallbackReason, GPU_KEY,
        GTE_MODEL, GTE_REVISION, GteRoute, ReadRefusal, Request, RouteStatus, SEARCH_KEY,
        STATUS_SCHEMA, ScoringUse, Status, Target, Verification, raw_digest,
    },
};
use std::sync::Arc;

mod coreml;
#[cfg(feature = "local-inference")]
mod coreml_cache;
#[cfg(all(
    feature = "gte-cuda",
    target_arch = "x86_64",
    any(windows, all(target_os = "linux", target_env = "gnu"))
))]
mod gpu;
#[cfg(feature = "local-inference")]
mod model;
pub(super) mod presentation;
#[cfg(feature = "local-inference")]
pub(super) mod qualification;
#[cfg(feature = "local-inference")]
pub(super) mod runtime;

#[cfg(not(target_os = "macos"))]
pub(crate) const CATALOG: &[u8] =
    include_bytes!("../../../../../scripts/workbench-scoring/gte-catalog.json");
/// macOS pins the Core ML placement rewrite in the model_fp16.onnx slot.
#[cfg(target_os = "macos")]
pub(crate) const CATALOG: &[u8] =
    include_bytes!("../../../../../scripts/workbench-scoring/gte-catalog-macos.json");

pub(super) fn enabled(settings: &SettingsDocument, key: &str) -> bool {
    settings
        .entries
        .iter()
        .find(|entry| entry.key == key)
        .and_then(|entry| entry.value.as_bool())
        .unwrap_or(false)
}

#[cfg(feature = "local-inference")]
pub(super) fn scoring_requested(settings: &SettingsDocument) -> bool {
    enabled(settings, SEARCH_KEY) || enabled(settings, CONTEXT_KEY)
}

/// The owner's GPU scoring switch. It is on unless the owner turns it off.
#[cfg(feature = "local-inference")]
pub(super) fn gpu_enabled() -> bool {
    store().is_none_or(|store| gpu_setting(&store.document("")))
}

fn gpu_setting(settings: &SettingsDocument) -> bool {
    settings
        .entries
        .iter()
        .find(|entry| entry.key == GPU_KEY)
        .and_then(|entry| entry.value.as_bool())
        .unwrap_or(true)
}

/// Map the GPU admission or session refusal onto the shared status reason.
/// The field is absent while the GPU route is active.
fn fallback_reason(
    settings: &SettingsDocument,
    active: Option<GteRoute>,
    gpu_refusal: Option<ReadRefusal>,
    gpu_warming: bool,
) -> Option<FallbackReason> {
    if active.is_some_and(GteRoute::is_gpu) {
        return None;
    }
    if let Err(reason) = gpu_admission(settings) {
        return Some(reason);
    }
    if gpu_warming && gpu_refusal.is_none() {
        return Some(FallbackReason::GpuWarming);
    }
    gpu_refusal.map(refusal_reason)
}

/// The GPU route compiled into this build for this host, if any: CUDA on
/// Windows and Linux x86-64 (decision 76), Core ML on Apple silicon
/// (decision 83).
pub(super) const fn built_gpu_route() -> Option<GteRoute> {
    if cfg!(all(
        feature = "gte-cuda",
        target_arch = "x86_64",
        any(windows, all(target_os = "linux", target_env = "gnu"))
    )) {
        Some(GteRoute::Cuda)
    } else if cfg!(all(
        feature = "gpu-coreml",
        target_os = "macos",
        target_arch = "aarch64"
    )) {
        Some(GteRoute::CoreMl)
    } else {
        None
    }
}

/// Decide the GPU route before any GPU session is opened, from the build's
/// route, the owner's `workbench.scoring.gpu` setting and the operating
/// system version. Pure, so tests inject each input.
pub(super) fn admit_gpu(
    built: Option<GteRoute>,
    gpu_setting: bool,
    os_version: Option<(u32, u32)>,
) -> Result<GteRoute, FallbackReason> {
    let route = built.ok_or(FallbackReason::NoGpuRoute)?;
    if !gpu_setting {
        return Err(FallbackReason::DisabledBySetting);
    }
    match route {
        GteRoute::Cuda => Ok(route),
        GteRoute::CoreMl => match os_version {
            Some(version) if version >= coreml::COREML_MIN_MACOS => Ok(route),
            _ => Err(FallbackReason::OsUnsupported),
        },
        GteRoute::Cpu => Err(FallbackReason::NoGpuRoute),
    }
}

/// The admitted GPU route for these settings on this host, or the typed
/// reason CPU carries scoring. A failed Core ML cache cleanup after its
/// sessions closed retires the route until the next scoring settings change.
fn gpu_admission(settings: &SettingsDocument) -> Result<GteRoute, FallbackReason> {
    gpu_admission_with(gpu_setting(settings))
}

fn gpu_admission_with(gpu_setting: bool) -> Result<GteRoute, FallbackReason> {
    let route = admit_gpu(built_gpu_route(), gpu_setting, coreml::os_version())?;
    #[cfg(feature = "local-inference")]
    if route == GteRoute::CoreMl && coreml_cache::cleanup_failed() {
        return Err(FallbackReason::SessionFailed);
    }
    Ok(route)
}

/// The admitted GPU route under the owner's current settings.
#[cfg(feature = "local-inference")]
pub(super) fn admitted_gpu_route() -> Option<GteRoute> {
    gpu_admission_with(gpu_enabled()).ok()
}

const fn refusal_reason(refusal: ReadRefusal) -> FallbackReason {
    match refusal {
        ReadRefusal::Unsupported => FallbackReason::NoGpuRoute,
        ReadRefusal::PrerequisiteMissing | ReadRefusal::UntrustedLibraryLocation => {
            FallbackReason::PrerequisiteMissing
        }
        ReadRefusal::PrerequisiteMismatch => FallbackReason::PrerequisiteMismatch,
        ReadRefusal::ProviderUnavailable => FallbackReason::ProviderLoadFailed,
        ReadRefusal::DriverMismatch => FallbackReason::DeviceUnavailable,
        ReadRefusal::ModelAbsent | ReadRefusal::Integrity => {
            FallbackReason::ModelVerificationFailed
        }
        ReadRefusal::InsufficientHostMemory
        | ReadRefusal::InsufficientDiscreteMemory
        | ReadRefusal::InsufficientSharedMemory
        | ReadRefusal::SharedBudgetUnavailable => FallbackReason::InsufficientMemory,
        ReadRefusal::ProviderPlacement
        | ReadRefusal::Budget
        | ReadRefusal::Busy
        | ReadRefusal::TimedOut
        | ReadRefusal::ConfigurationChanged
        | ReadRefusal::Runtime => FallbackReason::SessionFailed,
    }
}

pub(super) fn settings_match(revision: &str, purpose: ScoringUse) -> bool {
    store().is_some_and(|store| {
        let settings = store.document("");
        matching_document(&settings, revision, purpose)
    })
}

fn matching_document(settings: &SettingsDocument, revision: &str, purpose: ScoringUse) -> bool {
    settings.revision == revision && enabled(settings, purpose.key())
}

pub(super) fn busy(_state: &super::State) -> bool {
    #[cfg(feature = "local-inference")]
    return _state.scoring_runtime.busy();
    #[cfg(not(feature = "local-inference"))]
    false
}

fn status(_state: &super::State, settings: &SettingsDocument) -> Status {
    let (verification, active, gpu_refusal, gpu_warming) = {
        #[cfg(feature = "local-inference")]
        {
            let native = _state.scoring_runtime.observe();
            let verification = match (native.verified, native.model_refusal) {
                (true, _) => Verification::Verified,
                (false, Some(ReadRefusal::ModelAbsent)) => Verification::Missing,
                (false, Some(ReadRefusal::Integrity)) => Verification::IntegrityFailed,
                (false, _) => Verification::Unchecked,
            };
            (
                verification,
                native.active_route,
                native.gpu_refusal,
                native.gpu_warming,
            )
        }
        #[cfg(not(feature = "local-inference"))]
        (Verification::Unchecked, None, None, false)
    };
    Status {
        schema: STATUS_SCHEMA.into(),
        configuration_revision: settings.revision.clone(),
        search_enabled: enabled(settings, SEARCH_KEY),
        screen_context_enabled: enabled(settings, CONTEXT_KEY),
        target: Target::HOST,
        model: GTE_MODEL.into(),
        model_revision: GTE_REVISION.into(),
        catalog_sha256: raw_digest(CATALOG),
        verification,
        active_route: active.map(|route: GteRoute| RouteStatus {
            vendor: route.vendor(),
            backend: route.backend(),
            availability: Availability::Verified,
            // Core ML keeps this disclosure: its compute plan chooses devices
            // internally (scoring contract, Core ML route).
            detail: route.is_gpu().then(|| "shape helpers on CPU".into()),
        }),
        fallback_reason: fallback_reason(settings, active, gpu_refusal, gpu_warming),
        ordinary_retrieval: true,
    }
}

pub(super) async fn response(
    state: &Arc<super::State>,
    request: Request,
    owner_channel: bool,
) -> ControlResponse {
    if request.requires_owner() && !owner_channel {
        return ControlResponse::Failure {
            code: "scoring_owner_required".into(),
        };
    }
    let Some(store) = store() else {
        return ControlResponse::Failure {
            code: "agent_settings_unavailable".into(),
        };
    };
    let settings = store.document("");
    match request {
        Request::Status => ControlResponse::WorkbenchScoring {
            scoring: status(state, &settings),
        },
        Request::ScoreScreenContext {
            query,
            ordinary_count,
            candidates,
        } => {
            let scoring = if enabled(&settings, CONTEXT_KEY) {
                screen_context(state, settings.revision, query, ordinary_count, candidates).await
            } else {
                ContextScoring::Disabled
            };
            ControlResponse::WorkbenchContextScoring { scoring }
        }
    }
}

async fn screen_context(
    _state: &Arc<super::State>,
    _revision: String,
    _query: String,
    ordinary_count: usize,
    candidates: Vec<ContextCandidate>,
) -> ContextScoring {
    use airk_core::workbench_scoring::{GTE_MAX_PASSAGE_BYTES, GTE_MAX_QUERY_BYTES};
    if candidates.len() < 2 {
        return ContextScoring::Disabled;
    }
    let mut ids = std::collections::BTreeSet::new();
    if ordinary_count > 128
        || ordinary_count < candidates.len()
        || candidates.len() > GteRoute::MAX_PAIRS
        || _query.len() > GTE_MAX_QUERY_BYTES
        || candidates.iter().any(|candidate| {
            candidate.text.len() > GTE_MAX_PASSAGE_BYTES
                || candidate.item_id.as_bytes() == &[0; 16]
                || !ids.insert(candidate.item_id)
        })
    {
        return ContextScoring::Ordinary {
            reason: ReadRefusal::Budget,
        };
    }
    #[cfg(feature = "local-inference")]
    {
        use std::time::{Duration, Instant};

        let started = Instant::now();
        let context = airk_mcp::read_attempt::ReadAttemptContext::new(
            started + Duration::from_millis(airk_core::workbench_scoring::GTE_COLD_MS),
            tokio_util::sync::CancellationToken::new(),
        );
        let job = runtime::Job {
            owner: Arc::downgrade(_state),
            started,
            route: runtime::preferred_route(_state),
            purpose: ScoringUse::ScreenContext,
            expected_revision: _revision.clone(),
            ticket: _state.scoring_runtime.ticket(),
            query: _query,
            inputs: candidates.iter().map(|item| item.text.clone()).collect(),
        };
        match _state.scoring_runtime.score(job, &context).await {
            Ok(score) if settings_match(&_revision, ScoringUse::ScreenContext) => {
                ContextScoring::Scored {
                    profile_sha256: score.route.digest(raw_digest(CATALOG)),
                    ranked_item_ids: presentation::order(score.logits)
                        .into_iter()
                        .map(|row| candidates[row.ordinary_rank - 1].item_id)
                        .collect(),
                    ordinary_count,
                }
            }
            Ok(_) => ContextScoring::Ordinary {
                reason: ReadRefusal::ConfigurationChanged,
            },
            Err(reason) => ContextScoring::Ordinary { reason },
        }
    }
    #[cfg(not(feature = "local-inference"))]
    ContextScoring::Ordinary {
        reason: ReadRefusal::Unsupported,
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    #[test]
    fn background_gpu_deadlines_and_prerequisites_map_to_their_reasons() {
        // Independent literals: a second warm-up deadline hit is a session failure.
        assert_eq!(
            refusal_reason(ReadRefusal::TimedOut).as_str(),
            "session_failed"
        );
        assert_eq!(
            refusal_reason(ReadRefusal::PrerequisiteMissing).as_str(),
            "prerequisite_missing"
        );
        assert_eq!(
            refusal_reason(ReadRefusal::PrerequisiteMismatch).as_str(),
            "prerequisite_mismatch"
        );
        assert_eq!(FallbackReason::GpuWarming.as_str(), "gpu_warming");
    }

    const COREML: Option<GteRoute> = Some(GteRoute::CoreMl);

    #[test]
    fn core_ml_is_admitted_from_macos_15_with_the_setting_on() {
        for version in [(15, 0), (15, 6), (26, 5)] {
            assert_eq!(admit_gpu(COREML, true, Some(version)), Ok(GteRoute::CoreMl));
        }
    }

    #[test]
    fn older_or_unknown_macos_falls_back_with_os_unsupported() {
        for version in [Some((13, 3)), Some((14, 4)), Some((14, 99)), None] {
            assert_eq!(
                admit_gpu(COREML, true, version),
                Err(FallbackReason::OsUnsupported),
                "{version:?}"
            );
        }
    }

    #[test]
    fn cuda_admission_does_not_read_the_os_version() {
        assert_eq!(
            admit_gpu(Some(GteRoute::Cuda), true, None),
            Ok(GteRoute::Cuda)
        );
    }

    #[test]
    fn the_setting_turns_the_gpu_route_off() {
        for route in [COREML, Some(GteRoute::Cuda)] {
            assert_eq!(
                admit_gpu(route, false, Some((26, 5))),
                Err(FallbackReason::DisabledBySetting)
            );
        }
    }

    #[test]
    fn a_build_without_a_gpu_route_reports_no_gpu_route_first() {
        for setting in [true, false] {
            assert_eq!(
                admit_gpu(None, setting, Some((26, 5))),
                Err(FallbackReason::NoGpuRoute)
            );
        }
    }

    #[test]
    fn core_ml_failures_map_to_their_typed_reasons() {
        // Independent literals for the refusals the Core ML open returns.
        for (refusal, reason) in [
            (ReadRefusal::Integrity, "model_verification_failed"),
            (ReadRefusal::ModelAbsent, "model_verification_failed"),
            (ReadRefusal::InsufficientHostMemory, "insufficient_memory"),
            (ReadRefusal::ProviderUnavailable, "provider_load_failed"),
            (ReadRefusal::Runtime, "session_failed"),
            (ReadRefusal::Unsupported, "no_gpu_route"),
        ] {
            assert_eq!(refusal_reason(refusal).as_str(), reason, "{refusal:?}");
        }
    }
}

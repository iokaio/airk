// SPDX-License-Identifier: Apache-2.0
//! Canonical settings, model verification and resident scoring observations.

use airk_core::{
    agent_assist::settings::{SettingsDocument, store},
    service::ControlResponse,
    workbench_scoring::{
        Availability, CONTEXT_KEY, ContextCandidate, ContextScoring, GTE_MODEL, GTE_REVISION,
        GteRoute, ReadRefusal, Request, RouteStatus, SEARCH_KEY, STATUS_SCHEMA, ScoringUse, Status,
        Target, Verification, raw_digest,
    },
};
use std::sync::Arc;

#[cfg(feature = "local-inference")]
mod model;
pub(super) mod presentation;
#[cfg(feature = "local-inference")]
pub(super) mod qualification;
#[cfg(feature = "local-inference")]
pub(super) mod runtime;

/// The build-pinned gte catalog, one roster for every platform.
pub(crate) const CATALOG: &[u8] =
    include_bytes!("../../../../../scripts/workbench-scoring/gte-catalog.json");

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
    let (verification, active) = {
        #[cfg(feature = "local-inference")]
        {
            let native = _state.scoring_runtime.observe();
            let verification = match (native.verified, native.model_refusal) {
                (true, _) => Verification::Verified,
                (false, Some(ReadRefusal::ModelAbsent)) => Verification::Missing,
                (false, Some(ReadRefusal::Integrity)) => Verification::IntegrityFailed,
                (false, _) => Verification::Unchecked,
            };
            (verification, native.active_route)
        }
        #[cfg(not(feature = "local-inference"))]
        (Verification::Unchecked, None)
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
        }),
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
    use airk_core::workbench_scoring::GTE_MAX_QUERY_BYTES;
    if candidates.len() < 2 {
        return ContextScoring::Disabled;
    }
    let mut ids = std::collections::BTreeSet::new();
    if ordinary_count > 128
        || ordinary_count < candidates.len()
        || candidates.len() > GteRoute::MAX_PAIRS
        || _query.len() > GTE_MAX_QUERY_BYTES
        || candidates.iter().any(|candidate| {
            candidate.item_id.as_bytes() == &[0; 16] || !ids.insert(candidate.item_id)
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
            purpose: ScoringUse::ScreenContext,
            expected_revision: _revision.clone(),
            ticket: _state.scoring_runtime.ticket(),
            query: _query,
            inputs: candidates.iter().map(|item| item.text.clone()).collect(),
        };
        match _state.scoring_runtime.score(job, &context).await {
            Ok(score) if settings_match(&_revision, ScoringUse::ScreenContext) => {
                ContextScoring::Scored {
                    profile_sha256: GteRoute::Cpu.digest(raw_digest(CATALOG)),
                    truncated: score
                        .passage_tokens
                        .iter()
                        .zip(&candidates)
                        .filter_map(|(tokens, candidate)| {
                            Some(airk_core::workbench_scoring::ContextTruncation {
                                item_id: candidate.item_id,
                                scored_passage_tokens: (*tokens)?,
                            })
                        })
                        .collect(),
                    ranked_item_ids: presentation::order(score.logits)
                        .into_iter()
                        .map(|row| candidates[row.ordinary_rank - 1].item_id)
                        .collect(),
                    ordinary_count,
                    eligible_count: score.eligible,
                    scored_query_tokens: score.query_tokens,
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

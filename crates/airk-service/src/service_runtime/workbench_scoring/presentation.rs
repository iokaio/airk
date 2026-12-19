// SPDX-License-Identifier: Apache-2.0
//! Annotate a frozen search result under its original live selection.

use crate::service_runtime::{
    scope_grant::SCOPE_UNAVAILABLE,
    tools_call::{SelectionRead, require_live},
};
use airk_core::{
    Hit,
    agent_assist::settings::store,
    combined_reads::{SelectedScopeObservation, materialize_ranked_origin, shared_values},
    index_catalog::{IndexId, QueryProjectId},
    scoped_reads::{ScopeObservation, ScopeReadRefused, SelectionScopeRef},
    service::ToolResponseMode,
    workbench_scoring::{ReadRefusal, SEARCH_KEY, SEARCH_SCORING_META, ScoringUse, SearchScoring},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value};
use std::{borrow::Cow, task::Poll};

pub(in crate::service_runtime) struct Search {
    scope: SelectionScopeRef,
    indexes: Vec<IndexId>,
    projects: Option<Vec<QueryProjectId>>,
    query: String,
    code: bool,
    revision: String,
    #[cfg(feature = "local-inference")]
    ticket: tokio_util::sync::CancellationToken,
}

impl Search {
    pub(in crate::service_runtime) fn capture(
        scope: SelectionScopeRef,
        indexes: &[IndexId],
        tool: &str,
        args: &Map<String, Value>,
        mode: ToolResponseMode,
        human_search: bool,
        _state: &super::super::State,
    ) -> Option<Self> {
        let operation = airk_core::tool_names::operation(tool);
        // Passage Search delivers the canonical native order during Trim.
        if !human_search
            || operation != "find_code"
            || (mode != ToolResponseMode::Full
                && args.get("response_mode").and_then(Value::as_str) != Some("full"))
        {
            return None;
        }
        let settings = store()?.document("");
        if !super::enabled(&settings, SEARCH_KEY) {
            return None;
        }
        let requested = match args.get("index_ids") {
            Some(value) => Vec::<IndexId>::deserialize(value).ok()?,
            None => indexes.to_vec(),
        };
        if requested.is_empty() || !requested.iter().all(|index| indexes.contains(index)) {
            return None;
        }
        let projects = match args.get("project_ids") {
            Some(value) => Some(Vec::<QueryProjectId>::deserialize(value).ok()?),
            None => None,
        };
        // A project-only override can narrow the canonical roster. Without
        // the requested index subset, leave optional scoring off for this read.
        if projects.is_some() && !args.contains_key("index_ids") && indexes.len() > 1 {
            return None;
        }
        Some(Self {
            scope,
            indexes: requested,
            projects,
            query: args.get("query")?.as_str()?.to_owned(),
            code: true,
            revision: settings.revision,
            #[cfg(feature = "local-inference")]
            ticket: _state.scoring_runtime.ticket(),
        })
    }

    pub(in crate::service_runtime) async fn apply(
        self,
        state: &std::sync::Arc<super::super::State>,
        context: &ReadAttemptContext,
        result: &mut Value,
    ) -> std::result::Result<(), SelectionRead> {
        if result["isError"] == true {
            return Ok(());
        }
        self.require_scope_live(context)?;
        let Some((count, passages)) = self.passages(result) else {
            return Err(SelectionRead::Refused(SCOPE_UNAVAILABLE));
        };
        if count == 0 {
            return Ok(());
        }
        let scored = self.evaluate(state, context, count, passages).await;
        self.require_scope_live(context)?;
        let current = super::settings_match(&self.revision, ScoringUse::Search);
        #[cfg(feature = "local-inference")]
        let current = current && !self.ticket.is_cancelled();
        self.deliver(result, scored, current);
        Ok(())
    }

    fn deliver(
        &self,
        result: &mut Value,
        scored: Result<SearchScoring, ReadRefusal>,
        current: bool,
    ) {
        let scope = self.scope.observation();
        let annotation = match (current, scored) {
            (false, _) => SearchScoring::Ordinary {
                scope,
                reason: ReadRefusal::ConfigurationChanged,
            },
            (true, Err(reason)) => SearchScoring::Ordinary { scope, reason },
            (true, Ok(scoring)) => scoring,
        };
        if !attach(result, annotation) {
            attach(
                result,
                SearchScoring::Ordinary {
                    scope,
                    reason: ReadRefusal::Budget,
                },
            );
        }
    }

    fn require_scope_live(
        &self,
        context: &ReadAttemptContext,
    ) -> std::result::Result<(), SelectionRead> {
        require_live(context).map_err(SelectionRead::Failed)?;
        if !context.has_source_delivery()
            || !matches!(
                context.poll_source_delivery(&mut || Poll::Ready(Ok(0))),
                Poll::Ready(Ok(0))
            )
        {
            return Err(SelectionRead::Refused(SCOPE_UNAVAILABLE));
        }
        Ok(())
    }

    fn passages(&self, result: &Value) -> Option<(usize, Vec<String>)> {
        let limit = airk_core::workbench_scoring::GteRoute::MAX_PAIRS;
        let body = canonical_body(result)?;
        if body["schema"] == airk_core::combined_reads::COMBINED_READ_SCHEMA {
            self.combined_passages(&body, limit).ok()
        } else {
            let observed = self.member_scope(&body)?;
            if self.indexes.len() != 1 || observed.members[0].index_id != self.indexes[0] {
                return None;
            }
            let hits = body
                .get(if self.code { "results" } else { "hits" })?
                .as_array()?;
            Some((
                hits.len(),
                hits.iter()
                    .take(limit)
                    .map(|hit| passage(hit, self.code))
                    .collect::<Result<_>>()
                    .ok()?,
            ))
        }
    }

    fn member_scope(&self, body: &Value) -> Option<ScopeObservation> {
        let observation = ScopeObservation::deserialize(body.get("scope_observation")?).ok()?;
        if observation.validate().is_err()
            || observation.selection != self.scope.observation()
            || observation.members.len() != 1
        {
            return None;
        }
        Some(observation)
    }

    fn combined_passages(&self, body: &Value, limit: usize) -> Result<(usize, Vec<String>)> {
        let observed = SelectedScopeObservation::deserialize(&body["selection"])?;
        ensure!(
            observed.selection == self.scope.observation()
                && same_ids(&observed.index_ids, &self.indexes)
                && self
                    .projects
                    .as_ref()
                    .is_none_or(|ids| same_ids(ids, &observed.project_ids)),
            ScopeReadRefused
        );
        let ranking = body["ranking"].as_array().context(ScopeReadRefused)?;
        ensure!(ranking.len() <= 100, ScopeReadRefused);
        let members = body["members"].as_array().context(ScopeReadRefused)?;
        let members_ids: Vec<IndexId> = members
            .iter()
            .map(|member| IndexId::deserialize(&member["index_id"]))
            .collect::<Result<_, _>>()?;
        ensure!(same_ids(&members_ids, &self.indexes), ScopeReadRefused);
        let mut observed = std::collections::BTreeMap::new();
        let mut pointers = std::collections::BTreeSet::new();
        let mut passages = Vec::new();
        for row in ranking.iter().take(limit) {
            let origin = materialize_ranked_origin(body, row)?;
            let pointer = row["result_pointer"].as_str().context(ScopeReadRefused)?;
            let index = members_ids
                .iter()
                .position(|index| *index == origin.index_id)
                .context(ScopeReadRefused)?;
            let base = format!("/members/{index}/result");
            let field = if self.code { "results" } else { "hits" };
            let candidate = pointer
                .strip_prefix(&base)
                .and_then(|suffix| {
                    suffix
                        .strip_prefix("/structuredContent/")
                        .or_else(|| suffix.strip_prefix('/'))
                        .and_then(|suffix| suffix.strip_prefix(field)?.strip_prefix('/'))
                })
                .context(ScopeReadRefused)?;
            ensure!(
                !candidate.is_empty()
                    && candidate.bytes().all(|byte| byte.is_ascii_digit())
                    && pointers.insert(pointer)
                    && members[index]["is_error"] != true,
                ScopeReadRefused
            );
            let scope = match observed.entry(origin.index_id) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let member =
                        shared_values::materialize_combined_member_result(body, origin.index_id)?;
                    let payload = canonical_body(&member).unwrap_or(Cow::Borrowed(&member));
                    let observation = self.member_scope(&payload).context(ScopeReadRefused)?;
                    entry.insert(observation)
                }
            };
            let member = &scope.members[0];
            ensure!(
                member.index_id == origin.index_id
                    && member.source_root_ids.contains(&origin.source_root_id)
                    && origin.project_ids.iter().all(|id| member
                        .memberships
                        .iter()
                        .any(|membership| membership.project_id == *id)),
                ScopeReadRefused
            );
            passages.push(passage(
                body.pointer(pointer).context(ScopeReadRefused)?,
                self.code,
            )?);
        }
        Ok((ranking.len(), passages))
    }

    async fn evaluate(
        &self,
        _state: &std::sync::Arc<super::super::State>,
        _context: &ReadAttemptContext,
        _count: usize,
        passages: Vec<String>,
    ) -> std::result::Result<SearchScoring, ReadRefusal> {
        if self.query.is_empty()
            || self.query.len() > airk_core::workbench_scoring::GTE_MAX_QUERY_BYTES
            || passages.iter().any(String::is_empty)
        {
            return Err(ReadRefusal::Budget);
        }
        #[cfg(feature = "local-inference")]
        {
            let job = super::runtime::Job {
                owner: std::sync::Arc::downgrade(_state),
                started: std::time::Instant::now(),
                purpose: ScoringUse::Search,
                expected_revision: self.revision.clone(),
                ticket: self.ticket.clone(),
                query: self.query.clone(),
                inputs: passages,
                startup_diagnostics: false,
            };
            let score = _state.scoring_runtime.score(job, _context).await?;
            Ok(SearchScoring::Scored {
                scope: self.scope.observation(),
                availability: airk_core::workbench_scoring::Availability::Verified,
                profile_sha256: airk_core::workbench_scoring::GteRoute::Cpu
                    .digest(airk_core::workbench_scoring::raw_digest(super::CATALOG)),
                ordinary_count: _count,
                eligible_count: score.eligible,
                scored_query_tokens: score.query_tokens,
                scored: order_prefix(score.logits, &score.passage_tokens),
            })
        }
        #[cfg(not(feature = "local-inference"))]
        Err(ReadRefusal::Unsupported)
    }
}

use serde::Deserialize;

fn canonical_body(result: &Value) -> Option<Cow<'_, Value>> {
    if let Some(body) = result
        .get("structuredContent")
        .filter(|body| body.is_object())
    {
        Some(Cow::Borrowed(body))
    } else {
        let text = result.pointer("/content/0/text").and_then(Value::as_str)?;
        serde_json::from_str(text).ok().map(Cow::Owned)
    }
}

fn same_ids<T: Ord + Copy>(left: &[T], right: &[T]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == left.len()
        && right
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            == right.len()
        && left.iter().all(|id| right.contains(id))
}

fn passage(value: &Value, code: bool) -> Result<String> {
    if !code {
        return Ok(Hit::deserialize(value)?.text);
    }
    let hit = airk_core::agent_assist::tools::FindResult::deserialize(value)?;
    airk_core::index_catalog::relative_path(&hit.path, false)?;
    let name = hit.name.as_deref().unwrap_or(&hit.path);
    let signature = hit.signature.as_deref().unwrap_or_default();
    Ok(format!("{name}\n{signature}\n"))
}

/// Order the scored prefix and mark each hit that was scored on a shortened
/// passage. `passage_tokens` is in ordinary rank order, like `logits`.
#[cfg(any(test, feature = "local-inference"))]
pub(super) fn order_prefix(
    logits: Vec<f32>,
    passage_tokens: &[Option<u32>],
) -> Vec<airk_core::workbench_scoring::ScoredSearchPosition> {
    let mut rows = order(logits);
    for row in &mut rows {
        row.scored_passage_tokens = passage_tokens.get(row.ordinary_rank - 1).copied().flatten();
    }
    rows
}

#[cfg(any(test, feature = "local-inference"))]
pub(super) fn order(logits: Vec<f32>) -> Vec<airk_core::workbench_scoring::ScoredSearchPosition> {
    use airk_core::workbench_scoring::ScoredSearchPosition;

    let mut rows: Vec<_> = logits.into_iter().enumerate().collect();
    rows.sort_by(|a, b| {
        // Finite logits reaching presentation are guaranteed by the native
        // scalar ABI. Treat positive and negative zero as ordinary ties.
        b.1.partial_cmp(&a.1)
            .expect("verified finite logits")
            .then(a.0.cmp(&b.0))
    });
    rows.into_iter()
        .map(|(offset, logit)| {
            let tail = (-f64::from(logit).abs()).exp();
            let score = if logit < 0.0 {
                tail / (1.0 + tail)
            } else {
                1.0 / (1.0 + tail)
            };
            ScoredSearchPosition {
                ordinary_rank: offset + 1,
                score: score as f32,
                scored_passage_tokens: None,
            }
        })
        .collect()
}

fn attach(result: &mut Value, annotation: SearchScoring) -> bool {
    let Ok(encoded) = serde_json::to_value(annotation) else {
        return false;
    };
    let Some(result_map) = result.as_object_mut() else {
        return false;
    };
    let old = result_map.remove("_meta");
    let mut meta = match &old {
        Some(Value::Object(meta)) => meta.clone(),
        None => Map::new(),
        Some(_) => {
            result_map.extend(old.map(|value| ("_meta".into(), value)));
            return false;
        }
    };
    if meta.contains_key(SEARCH_SCORING_META) {
        result_map.extend(old.map(|value| ("_meta".into(), value)));
        return false;
    }
    meta.insert(SEARCH_SCORING_META.into(), encoded);
    result_map.insert("_meta".into(), Value::Object(meta));
    if airk_frontend::combined_frontend::check_public_reply(result).is_ok() {
        return true;
    }
    let result_map = result
        .as_object_mut()
        .expect("tool result remains an object");
    result_map.remove("_meta");
    result_map.extend(old.map(|value| ("_meta".into(), value)));
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{
        identity::{Incarnation, Sha256Digest},
        index_catalog::CatalogRevision,
        scoped_reads::SelectionOwnerKind,
    };
    use serde_json::json;

    fn search() -> Search {
        Search {
            scope: SelectionScopeRef {
                owner: SelectionOwnerKind::Window,
                grant_nonce: Incarnation::from_bytes([1; 16]),
                service_instance: Incarnation::from_bytes([2; 16]),
                scope_identity: Sha256Digest::from_bytes([3; 32]),
                catalog_revision: CatalogRevision::INITIAL,
            },
            indexes: vec![IndexId::from_identity(Incarnation::from_bytes([4; 16]))],
            projects: None,
            query: "queue".into(),
            code: false,
            revision: "settings-revision".into(),
            #[cfg(feature = "local-inference")]
            ticket: tokio_util::sync::CancellationToken::new(),
        }
    }

    fn member_scope(search: &Search) -> Value {
        json!({
            "schema":1, "qualifier":"selected_subset", "fingerprint":"01".repeat(32),
            "selection": search.scope.observation(),
            "members": [{
                "index_id":search.indexes[0], "source_root_ids":[],
                "memberships":[{"project_id":QueryProjectId::from_identity(Incarnation::from_bytes([5;16])),
                    "membership_revision":CatalogRevision::INITIAL}],
                "source_revision":CatalogRevision::INITIAL, "policy_epoch":0, "policy_digest":null
            }]
        })
    }

    #[test]
    fn gte_search_offers_only_the_first_ten_of_twelve_results() {
        let mut search = search();
        search.code = true;
        let hits: Vec<_> = (1..=12)
            .map(|rank| {
                json!({
                    "path": format!("src/item{rank}.rs"), "name": format!("item{rank}"),
                    "line": rank, "kind": "definition", "role": "source", "live": "unchecked",
                    "first_uses": [], "tests": []
                })
            })
            .collect();
        let result =
            json!({"structuredContent":{"scope_observation":member_scope(&search),"results":hits}});
        let (ordinary, passages) = search.passages(&result).unwrap();
        assert_eq!(ordinary, 12);
        assert_eq!(
            passages,
            (1..=10)
                .map(|rank| format!("item{rank}\n\n"))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn scope_absence_and_crossed_window_reply_refuse_scoring() {
        let search = search();
        let mut result = json!({"structuredContent":{"hits":[]}});
        assert!(search.passages(&result).is_none());
        result["structuredContent"]["scope_observation"] = member_scope(&search);
        assert_eq!(search.passages(&result), Some((0, Vec::new())));
        result["structuredContent"]["scope_observation"]["selection"]["scope_identity"] =
            json!("af".repeat(32));
        assert!(search.passages(&result).is_none());
    }

    #[test]
    fn host_memory_reason_and_original_body_survive_the_tool_envelope() {
        let contents = json!({"hits":[{"text":"source text","citation":{"path":"src/queue.rs"}}],"generation":7});
        let mut result = json!({"structuredContent":contents, "content":[{"type":"text","text":contents.to_string()}]});
        let before = result.clone();
        let reason = ReadRefusal::InsufficientHostMemory;
        let observation = SearchScoring::Ordinary {
            scope: search().scope.observation(),
            reason,
        };
        assert!(attach(&mut result, observation.clone()));
        assert_eq!(
            result["_meta"][SEARCH_SCORING_META]["reason"],
            "insufficient_host_memory"
        );
        assert_eq!(SearchScoring::from_tool_result(&result), Some(observation));
        result.as_object_mut().unwrap().remove("_meta");
        assert_eq!(result, before);
    }

    #[cfg(feature = "local-inference")]
    #[test]
    fn revocation_at_delivery_discards_completed_scores_and_keeps_the_ordinary_result() {
        use airk_core::workbench_scoring::{Availability, ScoredSearchPosition};

        let search = search();
        let scope = search.scope.observation();
        let ordinary = json!({"hits":[{"text":"unchanged passage"}]});
        let scored = SearchScoring::Scored {
            scope,
            availability: Availability::Unverified,
            profile_sha256: Sha256Digest::from_bytes([1; 32]),
            ordinary_count: 1,
            scored: vec![ScoredSearchPosition {
                ordinary_rank: 1,
                score: 0.8,
                scored_passage_tokens: None,
            }],
            eligible_count: 1,
            scored_query_tokens: None,
        };
        assert!(!search.ticket.is_cancelled());
        {
            search.ticket.cancel();
            let mut result = json!({"structuredContent": ordinary.clone()});
            search.deliver(
                &mut result,
                Ok(scored.clone()),
                !search.ticket.is_cancelled(),
            );
            assert_eq!(result["structuredContent"], ordinary);
            assert_eq!(
                SearchScoring::from_tool_result(&result),
                Some(SearchScoring::Ordinary {
                    scope,
                    reason: ReadRefusal::ConfigurationChanged
                }),
            );
        }
    }

    #[test]
    fn delivery_requires_both_the_captured_settings_revision_and_enabled_search() {
        let search = search();
        let owner = airk_host::test_support::tempdir().unwrap();
        let path = owner.path().join("airk-scoring-settings.conf");
        let mut document = airk_core::agent_assist::settings::Store::new(path).document("");
        document.revision = search.revision.clone();
        let setting = document
            .entries
            .iter()
            .position(|entry| entry.key == SEARCH_KEY)
            .unwrap();
        assert_eq!(document.entries[setting].value, true);
        document.entries[setting].value = json!(false);
        assert!(!super::super::matching_document(
            &document,
            &search.revision,
            ScoringUse::Search
        ));
        document.entries[setting].value = json!(true);
        assert!(super::super::matching_document(
            &document,
            &search.revision,
            ScoringUse::Search
        ));

        let scope = search.scope.observation();
        let scores = SearchScoring::Scored {
            scope,
            availability: airk_core::workbench_scoring::Availability::Unverified,
            profile_sha256: Sha256Digest::from_bytes([1; 32]),
            ordinary_count: 1,
            scored: vec![airk_core::workbench_scoring::ScoredSearchPosition {
                ordinary_rank: 1,
                score: 0.8,
                scored_passage_tokens: None,
            }],
            eligible_count: 1,
            scored_query_tokens: None,
        };
        document.revision = "later-settings".into();
        let mut result = json!({"structuredContent":{"hits":[{"text":"ordinary passage"}]}});
        search.deliver(
            &mut result,
            Ok(scores),
            super::super::matching_document(&document, &search.revision, ScoringUse::Search),
        );
        assert_eq!(
            SearchScoring::from_tool_result(&result),
            Some(SearchScoring::Ordinary {
                scope,
                reason: ReadRefusal::ConfigurationChanged
            }),
        );
        assert_eq!(
            result["structuredContent"]["hits"][0]["text"],
            "ordinary passage"
        );
    }

    #[test]
    fn final_encoded_envelope_limit_includes_optional_scoring() {
        let mut result =
            json!({"structuredContent":{"hits":[]},"_meta":{"existing":"x".repeat(200_600)}});
        let encoded = airk_core::MAX_RESPONSE_BYTES * 3 + 4096;
        let initial = serde_json::to_vec(&result).unwrap().len();
        assert!(initial < encoded);
        let before = result.clone();
        assert!(!attach(
            &mut result,
            SearchScoring::Ordinary {
                scope: search().scope.observation(),
                reason: ReadRefusal::InsufficientHostMemory,
            }
        ));
        assert_eq!(result, before);
    }

    #[test]
    fn a_shortened_passage_stays_marked_on_its_own_hit_after_reordering() {
        // Ordinary ranks 1..3; only rank 2 was scored on a shortened passage.
        let rows = order_prefix(vec![0.0, -2.0, 3.0], &[None, Some(480), None]);
        assert_eq!(
            rows.iter()
                .map(|row| (row.ordinary_rank, row.scored_passage_tokens))
                .collect::<Vec<_>>(),
            [(3, None), (1, None), (2, Some(480))]
        );
        let wire = serde_json::to_value(&rows).unwrap();
        assert!(wire[0].get("scored_passage_tokens").is_none());
        assert_eq!(wire[2]["scored_passage_tokens"], 480);
    }

    #[test]
    fn scored_prefix_preserves_native_ties_and_rank_positions() {
        let zeros = order(vec![-0.0, 0.0]);
        assert_eq!(
            zeros
                .iter()
                .map(|row| (row.ordinary_rank, row.score))
                .collect::<Vec<_>>(),
            [(1, 0.5), (2, 0.5)]
        );
        let result = order(vec![-1.0, 1.0, 1.0]);
        assert_eq!(
            result
                .iter()
                .map(|row| row.ordinary_rank)
                .collect::<Vec<_>>(),
            [2, 3, 1]
        );
        assert_eq!(result[0].score, result[1].score);
        assert!(result[1].score > result[2].score);
    }
}

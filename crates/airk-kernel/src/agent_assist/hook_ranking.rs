// SPDX-License-Identifier: Apache-2.0
//! Resident-only Focus over the complete, previously verified set of hook recommendations.
use super::*;
use airk_core::agent_assist::{HookRanking, RankedHookCandidate};
use airk_core::arbiter::FocusObservation;

const MAX_HINTS: usize = 16;
const MAX_HINT_BYTES: usize = 2048;

impl Kernel {
    /// Optional work on the pre-tool read. An unavailable scorer leaves the canonical reply intact.
    pub fn rank_hook_tests(&self, reply: &mut CoveringTests, clues: &str) {
        if !matches!(caller(), Caller::Hook { model: true })
            || !assist().model_hook
            || assist().prompt_ranking != "qwen"
            || clues.trim().is_empty()
            || clues.len() > 512
        {
            return;
        }
        reply.hook_ranking = self.try_rank_hook_tests(reply, clues).ok().flatten();
    }

    fn try_rank_hook_tests(
        &self,
        reply: &CoveringTests,
        clues: &str,
    ) -> Result<Option<HookRanking>> {
        let read = self.current_reader()?;
        let publication = crate::current::runtime::envelope(&read)?;
        let token = publication.token.to_string();
        if reply.hook_publication.as_deref() != Some(token.as_str())
            || self.arbiter_context.is_none()
        {
            return Ok(None);
        }
        let mut candidates = Vec::new();
        let mut hits = Vec::new();
        let mut seen = BTreeSet::new();
        let mut source_member = None;
        for link in &reply.links {
            if link.verified_references.is_empty() {
                continue;
            }
            let Some(file) = read.artifact(&link.path)? else {
                return Ok(None);
            };
            if link.content_hash.as_deref() != Some(file.content_hash.as_str()) {
                return Ok(None);
            }
            let Some(source) = retained_text(&read, &file)? else {
                return Ok(None);
            };
            let lines: Vec<_> = source.split_inclusive('\n').collect();
            let artifact = self.current_artifact(&read, &link.path, false)?;
            for item in &link.verified_references {
                let member = (&item.symbol, item.source_start, item.source_end);
                if source_member.is_some_and(|previous| previous != member) {
                    return Ok(None);
                }
                source_member = Some(member);
                if !seen.insert((&link.path, &item.test, &item.symbol)) {
                    continue;
                }
                if seen.len() > MAX_HINTS {
                    return Ok(None);
                }
                let mut owners = artifact.facts.iter().filter(|f| {
                    f.kind == "definition"
                        && f.name == item.test
                        && f.start_line <= item.line
                        && item.line <= f.end_line
                });
                let Some(owner) = owners.next() else {
                    return Ok(None);
                };
                if owners.next().is_some() {
                    return Ok(None);
                }
                let Some(window) = owner
                    .start_line
                    .checked_sub(1)
                    .and_then(|start| lines.get(start..owner.end_line))
                else {
                    return Ok(None);
                };
                if window.iter().map(|line| line.len()).sum::<usize>() > MAX_HINT_BYTES {
                    return Ok(None);
                }
                hits.push(Hit {
                    citation: Citation {
                        path: link.path.clone(),
                        content_hash: file.content_hash.clone(),
                        start_line: owner.start_line,
                        end_line: owner.end_line,
                        location: owner.location.clone(),
                    },
                    text: window.concat(),
                    truncated: false,
                });
                candidates.push(RankedHookCandidate {
                    path: link.path.clone(),
                    test: item.test.clone(),
                    symbol: item.symbol.clone(),
                    line: item.line,
                    test_hash: file.content_hash.clone(),
                });
            }
        }
        if hits.len() < 2 {
            return Ok(None);
        }
        let query = SearchQuery {
            text: clues.to_owned(),
            path_prefix: None,
            limit: hits.len(),
            max_bytes: MAX_HINT_BYTES * hits.len(),
        };
        let response = SearchResponse {
            hits,
            focus: None,
            execution: None,
            publication: Some(publication),
            semantic_readiness: None,
            discovery_readiness: None,
            generation: read.head().sequence,
            collection: read.head().scope.collection.clone(),
            truncated: false,
        };
        let response = self.focus_verified_hooks(&query, response)?;
        let Some(FocusObservation::Receipt { receipt }) = response.focus else {
            return Ok(None);
        };
        if !receipt.applied
            || receipt.scored_count != candidates.len()
            || receipt.original_order.len() != candidates.len()
            || receipt.ranked_order.len() != candidates.len()
            || receipt.scope.publication.token.to_string() != token
        {
            return Ok(None);
        }
        let Some(inference_us) = receipt.work.inference_us.filter(|us| *us > 0) else {
            return Ok(None);
        };
        let Some(identity) = receipt.identity else {
            return Ok(None);
        };
        let mut scores: Vec<_> = receipt.scores.iter().map(|s| s.relevance).collect();
        scores.sort_by(f32::total_cmp);
        if !distinct_scores(&scores) {
            return Ok(None);
        }
        let Some(ranked) = receipt
            .ranked_order
            .iter()
            .map(|id| receipt.original_order.iter().position(|v| v == id))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        Ok(Some(HookRanking {
            candidates,
            ranked,
            identity,
            input_digest: receipt.input_digest,
            native_original_order: receipt.original_order,
            native_ranked_order: receipt.ranked_order,
            inference_us,
            publication: token,
            scope: receipt.scope,
        }))
    }
}

fn distinct_scores(sorted: &[f32]) -> bool {
    sorted.len() >= 2
        && sorted.iter().all(|n| n.is_finite())
        && sorted
            .windows(2)
            .all(|pair| pair[1] - pair[0] > f32::EPSILON)
}

#[cfg(test)]
mod tests {
    use super::distinct_scores;

    #[test]
    fn incomplete_nonfinite_and_tied_focus_scores_cannot_rank_hints() {
        assert!(!distinct_scores(&[]));
        assert!(!distinct_scores(&[0.1]));
        assert!(!distinct_scores(&[0.2, 0.2]));
        assert!(!distinct_scores(&[0.2, f32::NAN]));
        assert!(distinct_scores(&[0.2, 0.9]));
    }
}

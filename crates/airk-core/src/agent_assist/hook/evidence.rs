// SPDX-License-Identifier: Apache-2.0
//! Content-free candidates from successful tool replies and explicit prompt paths.

use super::{HookClient, MAX_EVENT_PATHS, MAX_OBSERVED_LINES, Observation, ToolKind};
use crate::{
    identity::{RevisionToken, Sha256Digest},
    index_catalog::{IndexId, SourceRootId, relative_path},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceSource {
    ClaudeRead,
    Grep,
    Glob,
    AirkSearch,
    AirkRead,
    PromptPath,
}

/// Exact source-byte identity reported by AIRK, along with the originating publication.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexedObservation {
    pub observation: Observation,
    pub revision: IndexedRevision,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexedRevision {
    pub index: IndexId,
    /// Required for combined results. A singleton may identify its sole source by index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_root: Option<SourceRootId>,
    pub publication: RevisionToken,
    pub content_hash: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolEvidence {
    pub source: EvidenceSource,
    /// Native Read/Grep/Glob use the event's existing observations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub indexed: Vec<IndexedObservation>,
}

impl ToolEvidence {
    pub(super) fn valid(&self, client: HookClient, tool: ToolKind, native: &[Observation]) -> bool {
        match self.source {
            EvidenceSource::ClaudeRead => {
                client == HookClient::ClaudeCode
                    && tool == ToolKind::Read
                    && !native.is_empty()
                    && native.iter().all(|item| item.first_line.is_some())
                    && self.indexed.is_empty()
            }
            EvidenceSource::Grep | EvidenceSource::Glob => {
                client != HookClient::Codex
                    && tool == ToolKind::Search
                    && !native.is_empty()
                    && self.indexed.is_empty()
                    && (self.source == EvidenceSource::Grep
                        || native.iter().all(|item| item.first_line.is_none()))
            }
            EvidenceSource::AirkSearch | EvidenceSource::AirkRead => {
                let expected = if self.source == EvidenceSource::AirkSearch {
                    ToolKind::Search
                } else {
                    ToolKind::Read
                };
                tool == expected
                    && native.is_empty()
                    && (1..=MAX_EVENT_PATHS).contains(&self.indexed.len())
                    && self.indexed.iter().all(|item| {
                        let observation = &item.observation;
                        observation.valid()
                            && observation.first_line.is_some()
                            && relative_path(&observation.path, false).is_ok()
                    })
                    && self
                        .indexed
                        .iter()
                        .map(|item| item.observation.line_sha256.len())
                        .sum::<usize>()
                        <= MAX_OBSERVED_LINES
            }
            EvidenceSource::PromptPath => false,
        }
    }
}

/// A root-relative candidate retained in one session's working memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceCandidate {
    pub source: EvidenceSource,
    pub observation: Observation,
    pub indexed: Option<IndexedRevision>,
}

impl EvidenceCandidate {
    pub fn path(&self) -> &str {
        &self.observation.path
    }
}

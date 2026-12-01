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
    GrepLines,
    GrepFiles,
    Glob,
    /// A scoped location returned by public AIRK code navigation.
    AirkLocations,
    AirkSearch,
    AirkRead,
    PromptPath,
}

/// The scope and revision reported by the response. A separate live read verifies bytes.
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<Sha256Digest>,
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
            EvidenceSource::GrepLines | EvidenceSource::GrepFiles | EvidenceSource::Glob => {
                client != HookClient::Codex
                    && tool == ToolKind::Search
                    && !native.is_empty()
                    && self.indexed.is_empty()
                    && native.iter().all(|item| {
                        item.first_line.is_some() == (self.source == EvidenceSource::GrepLines)
                    })
            }
            EvidenceSource::AirkSearch
            | EvidenceSource::AirkRead
            | EvidenceSource::AirkLocations => {
                let expected = if self.source == EvidenceSource::AirkRead {
                    ToolKind::Read
                } else {
                    ToolKind::Search
                };
                let ranged = self.source != EvidenceSource::AirkLocations;
                tool == expected
                    && native.is_empty()
                    && (1..=MAX_EVENT_PATHS).contains(&self.indexed.len())
                    && self.indexed.iter().all(|item| {
                        let observation = &item.observation;
                        observation.valid()
                            && observation.first_line.is_some() == ranged
                            && item.revision.content_hash.is_some() == ranged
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

// SPDX-License-Identifier: Apache-2.0
//! Durable, canonical semantic work shared by the current reader and writer.

use super::{MAX_PENDING_INPUTS, resources::ResourceChange};
use crate::{FileStore, WriterLock, quota::Reservation};
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    readiness::{DefaultSearchPolicy, SemanticReadiness, SemanticState},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub const SEMANTIC_WORK_RESOURCE: &str = "semantic-work";

#[derive(Clone, Copy, Debug)]
pub struct StaleVectorRegeneration;

impl std::fmt::Display for StaleVectorRegeneration {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the active vector regeneration publication or source binding changed")
    }
}

impl std::error::Error for StaleVectorRegeneration {}

pub const STALE_VECTOR_REGENERATION_CODE: &str = "vector_regeneration_stale";

const INCOMPLETE_PREFIX: &str = "repair incomplete for ";
const INCOMPLETE_SUFFIX: &str = " shared items outside the current selection";

pub fn incomplete_regeneration_message(count: usize) -> String {
    format!("{INCOMPLETE_PREFIX}{count}{INCOMPLETE_SUFFIX}")
}

pub fn incomplete_regeneration_count(message: &str) -> Option<usize> {
    let count: usize = message
        .strip_prefix(INCOMPLETE_PREFIX)?
        .strip_suffix(INCOMPLETE_SUFFIX)?
        .parse()
        .ok()?;
    (count > 0 && incomplete_regeneration_message(count) == message).then_some(count)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingArtifact {
    pub path: String,
    pub source_hash: Sha256Digest,
    pub extraction_object: Sha256Digest,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecomputeBoundary {
    pub graph: airk_core::identity::Incarnation,
    pub first_id: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SemanticWork {
    pub version: u32,
    pub selection_digest: Sha256Digest,
    pub pipeline_digest: Sha256Digest,
    pub selected_artifacts: u64,
    pub completed_artifacts: u64,
    pub selected_units: Option<u64>,
    pub completed_units: u64,
    pub all_units_countable: bool,
    pub force_recompute: bool,
    pub first_ready_unix_ms: u64,
    pub fully_ready_unix_ms: Option<u64>,
    pub pending: Vec<PendingArtifact>,
    pub failure: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regeneration_job: Option<Sha256Digest>,
    /// Authenticated append-only graph boundary for this forced work chain.
    /// Earlier nodes and embedding-cache entries remain ineligible for reuse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recompute_boundary: Option<RecomputeBoundary>,
}

impl SemanticWork {
    pub fn readiness(&self, default_search_policy: DefaultSearchPolicy) -> SemanticReadiness {
        let state = if self.failure.is_some() {
            SemanticState::Failed
        } else if self.pending.is_empty() {
            SemanticState::Ready
        } else if self.completed_artifacts > 0 {
            SemanticState::Partial
        } else {
            SemanticState::Pending
        };
        SemanticReadiness {
            version: 1,
            state,
            default_search_policy,
            selected_artifacts: self.selected_artifacts,
            completed_artifacts: self.completed_artifacts,
            selected_units: self.selected_units,
            completed_units: self.completed_units,
            first_ready_unix_ms: Some(self.first_ready_unix_ms),
            fully_ready_unix_ms: self.fully_ready_unix_ms,
            selection_digest: Some(self.selection_digest),
            pipeline_digest: Some(self.pipeline_digest),
            failure: self.failure.clone(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "unsupported semantic work version");
        ensure!(
            self.pending.len() <= MAX_PENDING_INPUTS
                && self.selected_artifacts >= self.completed_artifacts
                && self.selected_artifacts - self.completed_artifacts == self.pending.len() as u64
                && self
                    .selected_units
                    .is_none_or(|n| n >= self.completed_units)
                && (self.pending.is_empty() == self.fully_ready_unix_ms.is_some())
                && self.first_ready_unix_ms > 0
                && self
                    .fully_ready_unix_ms
                    .is_none_or(|n| n >= self.first_ready_unix_ms)
                && self.failure.as_ref().is_none_or(|s| s.len() <= 4096),
            "invalid semantic work coverage"
        );
        ensure!(
            self.pending
                .windows(2)
                .all(|pair| pair[0].path < pair[1].path),
            "semantic work paths are unsorted or repeated"
        );
        for item in &self.pending {
            ensure!(
                !item.path.is_empty()
                    && item.path.len() <= 32_768
                    && !item.path.contains('\\')
                    && !item.path.contains('\0')
                    && item
                        .path
                        .split('/')
                        .all(|part| !part.is_empty() && part != "." && part != ".."),
                "invalid semantic work path"
            );
        }
        ensure!(
            self.recompute_boundary.as_ref().is_none_or(
                |boundary| self.force_recompute && boundary.first_id <= u64::from(u32::MAX) + 1
            ),
            "invalid forced semantic work boundary"
        );
        Ok(())
    }

    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        self.validate()?;
        Ok(serde_json::to_vec(self)?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let work: Self = serde_json::from_slice(bytes)?;
        ensure!(
            work.canonical_bytes()? == bytes,
            "noncanonical semantic work"
        );
        Ok(work)
    }

    pub fn resource_change(
        &self,
        store: &FileStore,
        writer: &WriterLock,
        reservation: &Reservation,
    ) -> Result<ResourceChange> {
        let reference =
            store.retain_current_resource_owned(writer, &self.canonical_bytes()?, reservation)?;
        Ok(ResourceChange {
            key: SEMANTIC_WORK_RESOURCE.into(),
            reference: Some(reference),
        })
    }
}

impl RecomputeBoundary {
    /// Plain vectors use a numbered file generation in place of the
    /// predecessor graph instance. The row boundary survives partial turns.
    pub fn plain(generation: u64, first_id: u64) -> Self {
        let mut instance = *b"plainvec00000000";
        instance[8..].copy_from_slice(&generation.to_be_bytes());
        Self {
            graph: Incarnation::from_bytes(instance),
            first_id,
        }
    }
}

impl SemanticWork {
    pub(crate) fn authorizes(&self, path: &str, source_hash: &[u8]) -> bool {
        self.pending
            .binary_search_by(|item| item.path.as_str().cmp(path))
            .ok()
            .is_some_and(|index| self.pending[index].source_hash.as_bytes() == source_hash)
    }

    pub fn regeneration_boundary(
        &self,
        generation: u64,
        committed: u64,
    ) -> Result<&RecomputeBoundary> {
        let boundary = self
            .recompute_boundary
            .as_ref()
            .ok_or(StaleVectorRegeneration)?;
        ensure!(
            self.regeneration_job.is_some()
                && self.force_recompute
                && boundary.graph == RecomputeBoundary::plain(generation, 0).graph
                && boundary.first_id <= committed,
            StaleVectorRegeneration
        );
        Ok(boundary)
    }
}

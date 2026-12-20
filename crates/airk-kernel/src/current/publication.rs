// SPDX-License-Identifier: Apache-2.0
//! Current publication for explicit producer transactions.
use super::CurrentUpdater;
use crate::Kernel;
use airk_core::Snapshot;
use airk_store::{
    WriterLock,
    current::{
        ArtifactChange, CapturedInput, analysis::AnalysisEvidence, resources::ResourceChange,
    },
    quota::Reservation,
};
use anyhow::{Context, Result, ensure};

impl Kernel {
    pub(crate) fn publish_current_projection(
        &self,
        writer: &WriterLock,
        snapshot: &Snapshot,
        reservation: &Reservation,
    ) -> Result<u64> {
        let read = self.current_reader()?;
        ensure!(
            snapshot.root == self.root_id() && snapshot.collection == self.collection,
            "foreign current publication"
        );
        let previous = self.current_scan_projection(&read)?;
        let configuration = read
            .collection_state()?
            .context("current configuration missing")?
            .configuration;
        let mut changes = std::collections::BTreeMap::new();
        for (path, artifact) in &snapshot.artifacts {
            if previous
                .artifacts
                .get(path)
                .map(serde_json::to_vec)
                .transpose()?
                != Some(serde_json::to_vec(artifact)?)
            {
                changes.insert(
                    path.clone(),
                    ArtifactChange::Upsert(Box::new(CapturedInput::new(artifact.clone()))),
                );
            }
        }
        for path in previous
            .artifacts
            .keys()
            .filter(|path| !snapshot.artifacts.contains_key(*path))
        {
            changes.insert(path.clone(), ArtifactChange::Delete(path.clone()));
        }
        let reference = if let Some(manifest) = &snapshot.analysis {
            ensure!(
                manifest.source_hashes == airk_ingest::semantic::source_inventory(snapshot),
                "producer inventory differs from current artifacts"
            );
            let analysis = AnalysisEvidence {
                manifest: manifest.clone(),
                facts: snapshot.imported_facts.clone(),
                relationships: snapshot.imported_relationships.clone(),
            };
            Some(self.store.retain_current_resource_owned(
                writer,
                &analysis.canonical_bytes()?,
                reservation,
            )?)
        } else {
            None
        };
        let scope = read.head().scope.clone();
        drop(read);
        let quota = self.collection_quota()?;
        let result = CurrentUpdater {
            store: &self.store,
            quota: &quota,
            scope: &scope,
            writer,
            reservation,
            configuration: Some(&configuration),
        }
        .apply_with_resources(
            &changes.into_values().collect::<Vec<_>>(),
            &[ResourceChange {
                key: "analysis".into(),
                reference,
            }],
        )?;
        Ok(result.commit.token.sequence)
    }
}

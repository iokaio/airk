// SPDX-License-Identifier: Apache-2.0
//! Explicit local extraction transactions; original sources remain read-only.
use crate::Kernel;
use airk_ingest::providers::LiveRequest;
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

impl Kernel {
    pub fn run_provider(&self, adapter: &str, request: &LiveRequest) -> Result<Value> {
        ensure!(
            matches!(adapter, "lsp" | "ctags"),
            "unknown live provider adapter"
        );
        let writer = self.store.lock()?;
        let baseline = self.load()?;
        let source = airk_store::blobs::RetainedSource {
            store: &self.store,
            snapshot: &baseline,
        };
        let mut retained_analysis = None;
        self.with_pressure_retry(&writer, || {
            let mut snapshot = baseline.clone();
            let current = self.verify_source_inventory(&snapshot)?;
            ensure!(
                airk_ingest::semantic::source_inventory(&current)
                    == airk_ingest::semantic::source_inventory(&snapshot)
                    && snapshot.extractor_version == airk_core::EXTRACTOR_VERSION,
                "source changed; reindex before running provider"
            );
            let reservation = self.publication_reservation()?;
            // Provider copies/output have a separate hard bound. Charge that temporary
            // allowance even though the subprocess sandbox resides in OS temporary storage.
            reservation.charge(160 * 1024 * 1024)?;
            if retained_analysis.is_none() {
                retained_analysis = Some(match adapter {
                    "lsp" => airk_ingest::providers::run_lsp(
                        &self.root,
                        &snapshot,
                        &source,
                        request,
                        &self.remembered_folders(),
                    )?,
                    _ => airk_ingest::providers::run_ctags(
                        &self.root,
                        &snapshot,
                        &source,
                        request,
                        &self.remembered_folders(),
                    )?,
                });
            }
            let analysis = retained_analysis
                .as_ref()
                .context("provider output missing")?;
            let current = self.verify_source_inventory(&snapshot)?;
            ensure!(
                airk_ingest::semantic::source_inventory(&current)
                    == airk_ingest::semantic::source_inventory(&snapshot),
                "source inventory changed while provider ran; previous generation retained"
            );
            airk_ingest::providers::apply(
                &mut snapshot,
                analysis,
                &source,
                &self.remembered_folders(),
            )?;
            snapshot.generation = snapshot
                .generation
                .checked_add(1)
                .context("generation overflow")?;
            snapshot.persistent_indexes = true;
            snapshot.storage_format = 1;
            snapshot.embedding_model = None;
            self.publish_v2(
                &writer,
                &snapshot,
                reservation,
                if adapter == "lsp" {
                    airk_core::changes::PublicationReason::Lsp
                } else {
                    airk_core::changes::PublicationReason::Ctags
                },
            )?;
            Ok(())
        })?;
        Ok(
            json!({"status":self.status()?,"provider":adapter,"coverage":retained_analysis.context("provider output missing")?.coverage}),
        )
    }
}

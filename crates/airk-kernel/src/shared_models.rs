// SPDX-License-Identifier: Apache-2.0
//! Read-only decoder context for explicitly bound predecessor model metadata.
use crate::Kernel;
use airk_core::model_objects::ModelObjectSet;
use airk_store::FileStore;
use anyhow::{Result, ensure};
use std::{path::Path, sync::Arc};

impl Kernel {
    pub fn with_service_models(mut self, runtime: &Path, default: ModelObjectSet) -> Result<Self> {
        ensure!(
            self.service_collection.is_some(),
            "shared model binding requires a service collection"
        );
        let runtime = runtime.canonicalize()?;
        let data = self.data_root.canonicalize()?;
        ensure!(
            !data.starts_with(&runtime)
                && !runtime.starts_with(&data)
                && !self.root.starts_with(&runtime)
                && !runtime.starts_with(&self.root),
            "shared model runtime must be disjoint from project source/data"
        );
        self.store = self.store.with_service_models(&runtime, default)?;
        self.observe_retained_source_policy()?;
        Ok(self)
    }
    /// The native adapter supplies authenticated embedded assets. This binding
    /// permits metadata reads and delegates computation to the native owner.
    pub fn with_embedded_service_models(
        self,
        runtime: &Path,
        default: ModelObjectSet,
        source: Arc<dyn airk_core::model_objects::ModelAssetSource + Send + Sync>,
    ) -> Result<Self> {
        let mut kernel = self.with_service_models(runtime, default.clone())?;
        kernel.store = kernel
            .store
            .with_embedded_service_models(runtime, default, source)?;
        Ok(kernel)
    }
    pub(crate) fn inherit_shared_models(&self, store: FileStore) -> Result<FileStore> {
        let store = match (
            self.store.shared_model_runtime(),
            self.store.shared_model_default(),
        ) {
            (Some(runtime), Some(default)) => match self.store.embedded_model_binding() {
                Some(binding) => {
                    store.with_embedded_service_models(runtime, default.clone(), binding.source())
                }
                None => store.with_service_models(runtime, default.clone()),
            },
            (None, None) => Ok(store),
            _ => anyhow::bail!("incomplete service model binding"),
        }?;
        Ok(store)
    }
}

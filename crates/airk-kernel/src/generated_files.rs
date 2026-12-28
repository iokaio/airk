// SPDX-License-Identifier: Apache-2.0
//! Whether this index leaves out generated files (Decision 201). Every scan,
//! count and status of the kernel asks here.
use crate::{Kernel, current::examination::source_id};
use airk_core::{
    generated_files::{
        GeneratedFilesDefault, GeneratedFilesSetting, GeneratedFilesStatus, JudgedRoot,
    },
    source_policy::SourcePolicy,
};
use airk_ingest::generated_files::SourceRules;
use airk_store::current::{CurrentRead, collection::CollectionConfiguration};
use anyhow::Result;

impl Kernel {
    pub(crate) fn generated_files_default(&self) -> Result<Option<GeneratedFilesDefault>> {
        airk_store::generated_files::load(self.store.directory())
    }

    /// For a rebuilt index: the default of the index that it replaces.
    pub fn restore_generated_files_default(
        &self,
        default: Option<GeneratedFilesDefault>,
    ) -> Result<()> {
        airk_store::service::collection::restore_generated_files_setting(&self.store, default)
    }

    /// The setting that the next complete scan runs with.
    pub fn generated_files_setting(&self) -> Result<GeneratedFilesSetting> {
        let policy = self.source_policy_for_work()?;
        Ok(self.source_rules(policy.as_deref())?.setting())
    }

    /// `policy` with the default of this index for generated files.
    pub(crate) fn source_rules<'a>(
        &self,
        policy: Option<&'a SourcePolicy>,
    ) -> Result<SourceRules<'a>> {
        Ok(SourceRules {
            policy,
            generated_files: self.generated_files_default()?,
            remembered: self.remembered_folders(),
        })
    }

    /// Whether generated files can be missing in this publication. It looks only
    /// at settings. If the present one cannot be read, or if no scan ran with it
    /// yet, the one of the last scan is not known, and files can be missing.
    pub(crate) fn may_leave_out_generated_files(&self, read: &CurrentRead) -> Result<bool> {
        let state = read.collection_state()?;
        let Some(published) = state.and_then(|state| state.configuration.generated_files_digest)
        else {
            return Ok(false);
        };
        Ok(match self.generated_files_setting() {
            Ok(setting) => setting.is_on() || setting.digest()? != Some(published),
            Err(_) => true,
        })
    }

    /// What a status says about generated files. It names folders, so only a
    /// reader of the whole index gets it. A stored result that cannot be read
    /// gives no number, and the next complete scan replaces it.
    pub(crate) fn generated_files_status(
        &self,
        read: &CurrentRead,
        published: &CollectionConfiguration,
    ) -> Result<Option<GeneratedFilesStatus>> {
        let policy = self.source_policy_for_work()?;
        let policy = policy.as_deref();
        let setting = self.source_rules(policy)?.setting();
        let stored = if published.generated_files_digest == setting.digest()?
            && !read.examinations_are_older()?
        {
            read.generated_files().ok()
        } else {
            None
        };
        let catalog = self.catalog_sources();
        let sources = self.scoped_sources().unwrap_or(&catalog);
        let primary = self.root_id();
        let roots = std::iter::once(("", &primary))
            .chain(
                published
                    .roots
                    .iter()
                    .map(|(alias, root)| (alias.as_str(), root)),
            )
            .filter_map(|(alias, root)| {
                let id = source_id(root, sources, policy)?;
                Some(JudgedRoot { id, alias })
            })
            .collect::<Vec<_>>();
        let judged = stored.as_ref().map(|stored| {
            roots
                .iter()
                .filter_map(|root| Some((*root, stored.get(&root.id)?)))
                .collect::<Vec<_>>()
        });
        GeneratedFilesStatus::of(&setting, &roots, judged.as_deref())
    }
}

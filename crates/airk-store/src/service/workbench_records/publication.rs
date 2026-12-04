// SPDX-License-Identifier: Apache-2.0
//! Hold the selected slot and current publication through a disposition transaction.
use super::CitationUnavailable;
use crate::{
    ExistingWriterExclusion,
    current::{CurrentRead, CurrentScope},
    service::collection::{Collection, ExistingSelection},
};
use airk_core::{
    identity::RevisionToken, service::ProjectRegistration, workbench_records::SourceLocator,
};
use anyhow::{Context, Result};
use std::{path::Path, sync::Arc};

pub struct DispositionPublication {
    read: Arc<CurrentRead>,
    _writer: ExistingWriterExclusion,
    selection: ExistingSelection,
    token: RevisionToken,
}

impl DispositionPublication {
    /// The service supplies the immutable backing registration from the admitted catalog.
    pub fn open(backing: &ProjectRegistration) -> Result<Self> {
        let collection = Collection::existing(
            Path::new(&backing.data_root),
            &backing.root,
            &backing.collection,
        )?;
        let selection = collection.select_existing_locked()?;
        let writer = selection.store.existing_writer_exclusion()?;
        let incarnation = selection
            .store
            .service_incarnation()?
            .context("publication incarnation unavailable")?;
        let read = selection.store.current_read(&CurrentScope {
            root: backing.root.clone(),
            collection: backing.collection.clone(),
            incarnation,
        })?;
        let current = read.token()?;
        let token = RevisionToken {
            incarnation: current.incarnation,
            generation: current.sequence,
            revision: current.digest,
        };
        Ok(Self {
            read,
            _writer: writer,
            selection,
            token,
        })
    }

    /// The caller has checked this exact root and relative path against the live project.
    pub fn check(
        &self,
        virtual_path: &str,
        root: &str,
        source: &SourceLocator,
    ) -> Result<(), CitationUnavailable> {
        if source.publication != self.token {
            return Err(CitationUnavailable::StalePublication);
        }
        let file = self
            .read
            .file_metadata(&self.selection.store, virtual_path)
            .map_err(|_| CitationUnavailable::PublicationUnavailable)?
            .ok_or(CitationUnavailable::Missing)?;
        if file.state.root != root || file.state.path != source.source_relative_path {
            return Err(CitationUnavailable::OutOfScope);
        }
        if source
            .content_sha256
            .is_some_and(|hash| hash != file.state.source_hash)
            || source.lines.is_some_and(|range| {
                range.first == 0
                    || range.last < range.first
                    || range.last as usize > file.indexed_lines
            })
        {
            return Err(CitationUnavailable::StalePublication);
        }
        Ok(())
    }
}

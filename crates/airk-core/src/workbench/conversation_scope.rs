// SPDX-License-Identifier: Apache-2.0
//! An in-memory conversation binding. Editor observations carry no authority.
use crate::{
    agent_workspace::validate_path, combined_reads::SelectedScopeObservation,
    scoped_reads::ScopeReadRefused,
};

#[derive(Clone, Debug)]
pub struct ConversationScope {
    read: SelectedScopeObservation,
    intended_write_folder: String,
    active_file: Option<String>,
}

impl ConversationScope {
    /// The host supplies the already admitted read and separately chosen folder.
    pub fn capture(
        read: SelectedScopeObservation,
        intended_write_folder: String,
    ) -> anyhow::Result<Self> {
        validate_path(&intended_write_folder)?;
        Ok(Self {
            read,
            intended_write_folder,
            active_file: None,
        })
    }

    pub fn require_read_scope(
        &self,
        current: &SelectedScopeObservation,
    ) -> Result<(), ScopeReadRefused> {
        if &self.read == current {
            Ok(())
        } else {
            Err(ScopeReadRefused)
        }
    }

    pub fn observe_active_file(&mut self, path: Option<String>) -> anyhow::Result<()> {
        if let Some(path) = &path {
            validate_path(path)?;
        }
        self.active_file = path;
        Ok(())
    }

    pub fn active_file(&self) -> Option<&str> {
        self.active_file.as_deref()
    }

    pub fn read_scope_id(&self) -> crate::identity::Sha256Digest {
        self.read.selection.scope_identity
    }

    pub fn intended_write_folder(&self) -> &str {
        &self.intended_write_folder
    }
}

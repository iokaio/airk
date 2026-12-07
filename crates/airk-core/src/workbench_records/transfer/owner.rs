// SPDX-License-Identifier: Apache-2.0
//! Explicit operations on the owner-authenticated Workbench records channel.

use super::{Key, RecordClass, WorkbenchId};
use crate::workbench_records::trail_management::TrailSessionsQuery;
use crate::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::{IndexId, SourceRootId},
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Export {
        source: ExportSource,
        classes: Vec<RecordClass>,
        output: PathBuf,
    },
    PreviewImport {
        input: PathBuf,
        classes: Vec<RecordClass>,
    },
    ApplyImport {
        input: PathBuf,
        review: Incarnation,
    },
    ReopenImport {
        key: Key,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mapping: Option<DestinationMapping>,
    },
    RemoveImport {
        key: Key,
    },
    TrailSessions {
        scope: NativeScope,
        query: TrailSessionsQuery,
    },
    PreviewTrailRemoval {
        scope: NativeScope,
        session_id: WorkbenchId,
    },
    ApplyTrailRemoval {
        scope: NativeScope,
        session_id: WorkbenchId,
        review: Incarnation,
    },
    Recipe {
        scope: NativeScope,
        request: super::super::RecipeMutation,
    },
    ProjectTransfer {
        scope: ProjectTransferScope,
        request: Box<ProjectTransfer>,
    },
    ProjectDisposition {
        project: crate::index_catalog::QueryProjectId,
        request: Box<crate::workbench_records::ProjectDispositionRequest>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<DispositionWindow>,
    },
    SaveReport {
        scope: NativeScope,
        id: super::WorkbenchId,
        input: PathBuf,
    },
    ReopenReport {
        scope: NativeScope,
        id: super::WorkbenchId,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ExportSource {
    Native {
        scope: NativeScope,
        workspace: String,
    },
    Archive {
        origin_scope: Sha256Digest,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeScope {
    pub index_id: IndexId,
    pub roots: Vec<SourceRootId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DestinationMapping {
    pub scope: NativeScope,
    pub roots: Vec<RootMapping>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootMapping {
    pub root_scope: Sha256Digest,
    pub source_root_id: SourceRootId,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DispositionWindow {
    pub id: Incarnation,
    pub lease: crate::scope_records::WindowLease,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectTransferScope {
    pub project: crate::index_catalog::QueryProjectId,
    pub selection: crate::scope_records::WindowScopeSelection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<DispositionWindow>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectTransfer {
    PreviewExport {
        class: RecordClass,
    },
    Export {
        classes: Vec<RecordClass>,
        output: PathBuf,
        #[serde(default)]
        record: Option<TransferRecord>,
        #[serde(default)]
        archive_origin: Option<Sha256Digest>,
    },
    PreviewImport {
        input: PathBuf,
        classes: Vec<RecordClass>,
        #[serde(default)]
        mappings: Vec<ProjectRootMapping>,
    },
    ApplyImport {
        input: PathBuf,
        review: Incarnation,
        #[serde(default)]
        mappings: Vec<ProjectRootMapping>,
    },
    ReopenImport {
        key: Key,
        #[serde(default)]
        mappings: Vec<ProjectRootMapping>,
    },
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransferRecord {
    pub index_id: IndexId,
    pub class: RecordClass,
    pub id: WorkbenchId,
    pub snapshot: Sha256Digest,
    pub kind: super::Kind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRootMapping {
    pub origin_scope: Sha256Digest,
    pub root_scope: Sha256Digest,
    pub index_id: IndexId,
    pub source_root_id: SourceRootId,
}

impl Request {
    pub fn native_scope(&self) -> Option<&NativeScope> {
        match self {
            Self::Export {
                source: ExportSource::Native { scope, .. },
                ..
            }
            | Self::Recipe { scope, .. }
            | Self::SaveReport { scope, .. }
            | Self::ReopenReport { scope, .. }
            | Self::TrailSessions { scope, .. }
            | Self::PreviewTrailRemoval { scope, .. }
            | Self::ApplyTrailRemoval { scope, .. } => Some(scope),
            Self::ReopenImport { mapping, .. } => mapping.as_ref().map(|mapping| &mapping.scope),
            _ => None,
        }
    }
}

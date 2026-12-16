// SPDX-License-Identifier: Apache-2.0
//! Project record-list selectors, scope checks and wire results.

use super::*;
use crate::index_catalog::{QueryProjectId, ScopeAtom};
use std::collections::BTreeSet;

pub const READ_WORK_LIST_SCHEMA: &str = "airk.workbench.read-work-list/1";
pub const PROJECT_WORK_LIST_SCHEMA: &str = "airk.workbench.read-work-list/2";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ReadWorkRequest {
    List(WorkList),
    Record(ReadWork),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ReadWorkResponse {
    List(WorkListResult),
    Record(ReadWorkResult),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum NativeReadWorkRequest {
    ProjectList(ProjectWorkList),
    Legacy(ReadWorkRequest),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum NativeReadWorkResponse {
    ProjectList(ProjectWorkListResult),
    Legacy(ReadWorkResponse),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum WorkListView {
    List,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkList {
    pub view: WorkListView,
    #[schemars(with = "String")]
    pub project_id: QueryProjectId,
    pub classes: Option<Vec<WorkReadClass>>,
    pub retention: Option<super::super::RetentionMode>,
    pub limit: Option<u16>,
    pub max_bytes: Option<u32>,
    pub cursor: Option<String>,
}

impl WorkList {
    pub fn validate(&self) -> Result<ReadBounds> {
        if let Some(classes) = &self.classes {
            let distinct: BTreeSet<_> = classes.iter().collect();
            ensure!(
                !classes.is_empty()
                    && distinct.len() == classes.len()
                    && classes.len() <= WorkReadClass::ALL.len(),
                "invalid Workbench list classes",
            );
        }
        ReadBounds::resolve(self.limit, self.max_bytes, self.cursor.as_deref())
    }

    pub fn selector_fingerprint(&self) -> Result<Sha256Digest> {
        let bounds = self.validate()?;
        let mut args = self.clone();
        args.cursor = None;
        args.limit = Some(bounds.limit);
        args.max_bytes = Some(bounds.max_bytes);
        let classes = args
            .classes
            .get_or_insert_with(|| WorkReadClass::ALL.to_vec());
        classes.sort_unstable();
        fingerprint(b"airk.workbench.read-work-list-selector/1", &args)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkListResult {
    schema: WorkListVersion,
    pub result: WorkListOutcome,
}

impl WorkListResult {
    pub fn page(page: WorkListPage) -> Self {
        Self {
            schema: WorkListVersion::V1,
            result: WorkListOutcome::Page(page),
        }
    }

    pub fn refused(refusal: ReadRefusal) -> Self {
        Self {
            schema: WorkListVersion::V1,
            result: WorkListOutcome::Refused(refusal),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WorkListOutcome {
    Page(WorkListPage),
    Refused(ReadRefusal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum WorkListVersion {
    #[serde(rename = "airk.workbench.read-work-list/1")]
    V1,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkListPage {
    #[schemars(with = "String")]
    pub project_id: QueryProjectId,
    pub index_id: IndexId,
    pub disclosure: WorkDisclosureLevel,
    pub records: Vec<WorkListItem>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WorkListItem {
    #[serde(rename = "ref")]
    pub reference: WorkReadRef,
    pub status: ListedStatus,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub owner: Option<String>,
    pub record: SavedWorkRecord,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ListedStatus {
    Found,
}

/// The project-wide view uses the same selectors as the original one-index read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProjectWorkListView {
    ProjectList,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectWorkList {
    pub view: ProjectWorkListView,
    #[schemars(with = "String")]
    pub project_id: QueryProjectId,
    pub classes: Option<Vec<WorkReadClass>>,
    pub retention: Option<super::super::RetentionMode>,
    pub limit: Option<u16>,
    pub max_bytes: Option<u32>,
    pub cursor: Option<String>,
}

impl From<ProjectWorkList> for WorkList {
    fn from(request: ProjectWorkList) -> Self {
        Self {
            view: WorkListView::List,
            project_id: request.project_id,
            classes: request.classes,
            retention: request.retention,
            limit: request.limit,
            max_bytes: request.max_bytes,
            cursor: request.cursor,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectWorkListResult {
    schema: ProjectWorkListVersion,
    pub result: ProjectWorkListOutcome,
}

impl ProjectWorkListResult {
    pub fn page(page: ProjectWorkListPage) -> Self {
        Self {
            schema: ProjectWorkListVersion::V2,
            result: ProjectWorkListOutcome::Page(page),
        }
    }

    pub fn refused(refusal: ReadRefusal) -> Self {
        Self {
            schema: ProjectWorkListVersion::V2,
            result: ProjectWorkListOutcome::Refused(refusal),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
enum ProjectWorkListVersion {
    #[serde(rename = "airk.workbench.read-work-list/2")]
    V2,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ProjectWorkListOutcome {
    Page(ProjectWorkListPage),
    Refused(ReadRefusal),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectWorkListPage {
    #[schemars(with = "String")]
    pub project_id: QueryProjectId,
    pub disclosure: WorkDisclosureLevel,
    pub records: Vec<ProjectWorkListItem>,
    #[serde(deserialize_with = "nullable")]
    #[schemars(required, schema_with = "nullable_schema::<String>")]
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectWorkListItem {
    Found {
        index_id: IndexId,
        #[serde(rename = "ref")]
        reference: WorkReadRef,
        #[serde(deserialize_with = "nullable")]
        #[schemars(required, schema_with = "nullable_schema::<String>")]
        owner: Option<String>,
        // Decision 156: only this list, which MCP cannot ask for, gives the time without the full text.
        /// When the record was saved, in Unix milliseconds.
        saved_at_ms: u64,
        record: Box<SavedWorkRecord>,
    },
    Omitted {
        reason: ProjectWorkOmission,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProjectWorkOmission {
    OutsideScope,
    ScopeUnverifiable,
}

pub fn check_project_list_row(
    row: &super::super::WorkRecord,
    whole_index: bool,
    mut includes: impl FnMut(&SourceLocator) -> bool,
) -> Result<(), ProjectWorkOmission> {
    let mut located = false;
    for locator in projection::record_locators(&row.body) {
        if !includes(locator) {
            return Err(ProjectWorkOmission::OutsideScope);
        }
        located |= locator.index_id == row.index_id;
    }
    if whole_index || located {
        Ok(())
    } else {
        Err(ProjectWorkOmission::ScopeUnverifiable)
    }
}

/// The service constructs this from one live catalog observation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WorkListProject {
    pub project_id: QueryProjectId,
    pub catalog_revision: crate::index_catalog::CatalogRevision,
    pub atoms: Vec<ScopeAtom>,
    pub whole_index: bool,
}

impl WorkListProject {
    pub fn includes(&self, row: &super::super::WorkRecord) -> bool {
        check_project_list_row(row, self.whole_index, |locator| {
            locator.index_id == row.index_id && self.includes_locator(locator)
        })
        .is_ok()
    }

    pub fn includes_locator(&self, locator: &SourceLocator) -> bool {
        self.atoms.iter().any(|atom| {
            atom.matches_canonical(locator.source_root_id, &locator.source_relative_path)
        })
    }
}

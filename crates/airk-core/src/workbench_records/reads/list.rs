// SPDX-License-Identifier: Apache-2.0
//! Project record-list selectors, scope checks and wire results.

use super::*;
use crate::index_catalog::{QueryProjectId, ScopeAtom};
use std::collections::BTreeSet;

pub const READ_WORK_LIST_SCHEMA: &str = "airk.workbench.read-work-list/1";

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
        let mut qualified = false;
        for locator in projection::record_locators(&row.body) {
            if locator.index_id != row.index_id
                || !self.atoms.iter().any(|atom| {
                    atom.matches_canonical(locator.source_root_id, &locator.source_relative_path)
                })
            {
                return false;
            }
            qualified = true;
        }
        self.whole_index || qualified
    }
}

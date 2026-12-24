// SPDX-License-Identifier: Apache-2.0
//! Index and index-set descriptions. Only a description write touches them.
use super::*;

/// The described catalog entity kind, persisted as `index` or `project`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DescriptionKind {
    Index,
    Project,
}
impl DescriptionKind {
    fn column(self) -> &'static str {
        match self {
            Self::Index => "index",
            Self::Project => "project",
        }
    }
}

/// The stored description, if any.
pub(super) fn load(db: &Connection, kind: DescriptionKind, id: &str) -> Result<Option<String>> {
    let value: Option<Vec<u8>> = db
        .query_row(
            "SELECT substr(CAST(description AS BLOB),1,1025) FROM catalog_descriptions WHERE kind=?1 AND id=?2",
            rusqlite::params![kind.column(), id],
            |row| row.get(0),
        )
        .optional()?;
    value
        .map(|bytes| {
            ensure!(
                bytes.len() <= airk_core::index_catalog::MAX_DESCRIPTION_BYTES,
                "catalog description exceeds byte bound"
            );
            Ok(String::from_utf8(bytes)?)
        })
        .transpose()
}

/// Set (`Some`) or clear (`None`) one description. The caller has fenced the definition.
pub(super) fn store(
    db: &Connection,
    kind: DescriptionKind,
    id: &str,
    description: Option<&str>,
) -> Result<()> {
    airk_core::index_catalog::description(description)?;
    match description {
        Some(text) => {
            ensure!(
                markers(db)?.0 == 1,
                "catalog descriptions require index authority one"
            );
            db.execute(
                "INSERT INTO catalog_descriptions(kind,id,description) VALUES(?1,?2,?3) ON CONFLICT(kind,id) DO UPDATE SET description=excluded.description",
                rusqlite::params![kind.column(), id, text],
            )?;
        }
        None => {
            db.execute(
                "DELETE FROM catalog_descriptions WHERE kind=?1 AND id=?2",
                rusqlite::params![kind.column(), id],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

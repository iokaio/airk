// SPDX-License-Identifier: Apache-2.0
//! Saved group rules and agent access of a stopped fixture registry. They pass
//! through the product's own writer, so each holds the identity of its real
//! root.
use airk_core::{
    group_rules::{GroupRuleDraft, RuleMode},
    index_catalog::{IndexId, QueryProjectId},
    location_selection::Location,
};
use airk_store::service::registry::catalog::{save_agent_access, save_group_rules};
use anyhow::{Context, Result, ensure};
use rusqlite::Connection;

fn saved(db: &Connection, group: QueryProjectId) -> Result<Vec<GroupRuleDraft>> {
    let mut query = db.prepare(
        "SELECT index_id,source_id,path,mode FROM group_rules WHERE project_id=?1 ORDER BY id",
    )?;
    let rows = query.query_map([group.to_string()], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    rows.map(|row| {
        let (index, source, path, mode) = row?;
        Ok(GroupRuleDraft {
            at: Location {
                index_id: index.parse()?,
                source_root_id: source.parse()?,
                path,
            },
            mode: mode.parse()?,
        })
    })
    .collect()
}

/// Add the subtree `path` of the one source root of `index` to the group.
pub fn add_subtree(
    db: &Connection,
    group: QueryProjectId,
    index: IndexId,
    path: &str,
) -> Result<()> {
    let source: String = db
        .query_row(
            "SELECT id FROM index_sources WHERE index_id=?1 AND owner=1",
            [index.to_string()],
            |row| row.get(0),
        )
        .context("fixture folder has no source root")?;
    let mut rules = saved(db, group)?;
    rules.push(GroupRuleDraft {
        at: Location {
            index_id: index,
            source_root_id: source.parse()?,
            path: path.into(),
        },
        mode: RuleMode::Subtree,
    });
    save_group_rules(db, group, &rules)
}

/// Turn agent access on for the whole folder. Without its owner's record, an
/// agent reads nothing of it.
pub fn let_agents_read(db: &Connection, index: IndexId) -> Result<()> {
    save_agent_access(db, index)
}

/// Widen every rule of the group in `indexes` to its whole source root.
pub fn take_whole_roots(db: &Connection, group: QueryProjectId, indexes: &[IndexId]) -> Result<()> {
    let mut rules = saved(db, group)?;
    let mut widened = 0;
    for rule in &mut rules {
        if indexes.contains(&rule.at.index_id) {
            rule.at.path.clear();
            widened += 1;
        }
    }
    ensure!(
        widened == indexes.len(),
        "fixture group has {widened} rules in {} folders",
        indexes.len()
    );
    save_group_rules(db, group, &rules)
}

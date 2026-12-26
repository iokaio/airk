// SPDX-License-Identifier: Apache-2.0
//! Storage, review and edits of saved group rules. One revision covers the
//! whole rule set of a group.
use super::{
    look::{Disk, Wanted},
    root_witness::{Observer, Registered, RosterUnavailable, registered},
    *,
};
use airk_core::{
    catalog_management::MAX_PAGE_BYTES,
    group_rules::{
        GroupMember, GroupRule, GroupRuleDraft, GroupSummary, MAX_GROUP_RULES, RootObservation,
        RootWitness, RuleId, RuleMode, RuleReviewReason, review, review_live_place, reviewed_rules,
    },
    index_catalog::{QueryProject, QueryProjectId},
    location_selection::Location,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

type Row = (
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
);

fn rule(row: Row) -> Result<GroupRule> {
    let (id, index, source, mode, path, witness, review) = row;
    let rule = GroupRule {
        id: RuleId::try_from(id)?,
        at: Location {
            index_id: index.parse()?,
            source_root_id: source.parse()?,
            path,
        },
        mode: mode.parse()?,
        reviewed_root: witness.parse::<RootWitness>()?,
        review: review
            .map(|reason| reason.parse::<RuleReviewReason>())
            .transpose()?,
    };
    airk_core::index_catalog::relative_path(&rule.at.path, true)?;
    Ok(rule)
}

/// The rules of one group in position order, or only those of one folder.
pub(super) fn rules(db: &Connection, group: &str, index: Option<&str>) -> Result<Vec<GroupRule>> {
    let mut statement = db.prepare(
        "SELECT id,index_id,source_id,mode,substr(path,1,4097),witness,review FROM group_rules WHERE project_id=?1 AND (?2 IS NULL OR index_id=?2) ORDER BY index_id,source_id,path,mode LIMIT 129",
    )?;
    let rows = statement
        .query_map(params![group, index], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<Row>>>()?;
    ensure!(
        rows.len() <= MAX_GROUP_RULES,
        "group exceeds its rule bound"
    );
    rows.into_iter().map(rule).collect()
}

/// The stored rules that name one folder. A folder without a rule has no row.
pub(super) fn member(db: &Connection, group: &str, index: &str) -> Result<GroupMember> {
    let revision: i64 = db.query_row(
        "SELECT scope_revision FROM query_projects WHERE id=?1 AND EXISTS(SELECT 1 FROM group_rules WHERE project_id=?1 AND index_id=?2)",
        params![group, index],
        |row| row.get(0),
    )?;
    let member = GroupMember {
        project_id: group.parse()?,
        index_id: index.parse()?,
        revision: u64::try_from(revision)?.try_into()?,
        rules: rules(db, group, Some(index))?,
    };
    member.validate()?;
    airk_core::index_catalog::encoded_size(&member, MAX_PAGE_BYTES)?;
    Ok(member)
}

pub(super) fn summary(db: &Connection, group: &str) -> Result<GroupSummary> {
    Ok(GroupSummary::of(&rules(db, group, None)?))
}

/// Live reasons for rules that have no stored review. The caller provides a
/// look before entering the registry and the reply transaction checks it.
pub(super) fn live_places(
    db: &Connection,
    disk: Disk<'_>,
    group: QueryProjectId,
    index: Option<IndexId>,
) -> Result<(BTreeMap<RuleId, RuleReviewReason>, bool)> {
    let index = index.map(|id| id.to_string());
    let rules = rules(db, &group.to_string(), index.as_deref())?;
    let mut wanted = Wanted::default();
    let places = rules
        .iter()
        .filter(|rule| rule.review.is_none())
        .map(|rule| {
            let place = registered(db, rule.at.index_id, rule.at.source_root_id)?;
            if let Registered::At(root) = &place {
                wanted.below(Path::new(root), &rule.at.path);
            }
            Ok((rule, place))
        })
        .collect::<Result<Vec<_>>>()?;
    disk.expect(&wanted)?;
    let mut reviews = BTreeMap::new();
    for (rule, place) in places {
        let (root, exists) = match place {
            Registered::Pending => continue,
            Registered::Removed => (RootObservation::Removed, false),
            Registered::At(root) => {
                let root = Path::new(&root);
                match disk.witness(root)? {
                    None => (RootObservation::Unproven, false),
                    Some(witness) => (
                        RootObservation::Present {
                            witness,
                            boundaries: None,
                        },
                        disk.directory(root, &rule.at.path)?,
                    ),
                }
            }
        };
        if let Some(reason) = review_live_place(rule, &root, exists) {
            reviews.insert(rule.id, reason);
        }
    }
    let has_exclusions = rules.iter().any(|rule| rule.mode == RuleMode::Exclude);
    Ok((reviews, has_exclusions))
}

/// The groups with a rule in one folder.
pub(super) fn groups_of(db: &Connection, index: IndexId) -> Result<Vec<QueryProjectId>> {
    let mut statement = db.prepare(
        "SELECT DISTINCT project_id FROM group_rules WHERE index_id=?1 ORDER BY project_id LIMIT 1025",
    )?;
    let groups = statement
        .query_map([index.to_string()], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    ensure!(groups.len() <= 1024, "group census exceeds bound");
    groups.iter().map(|id| id.parse()).collect()
}

/// Write the complete reviewed rule set of a group. The caller has fenced the
/// scope revision. Every rule is observed in this transaction.
pub(super) fn replace(
    db: &Connection,
    group: QueryProjectId,
    drafts: &[GroupRuleDraft],
) -> Result<()> {
    let mut observer = Observer::new(db, Disk::Now);
    let rules = reviewed_rules(group, drafts, |draft| {
        observer
            .observe(draft)?
            .context("index source metadata unavailable")
    })?;
    db.execute(
        "DELETE FROM group_rules WHERE project_id=?1",
        [group.to_string()],
    )?;
    for rule in rules {
        db.execute(
            "INSERT INTO group_rules VALUES(?1,?2,?3,?4,?5,?6,?7,NULL)",
            params![
                group.to_string(),
                rule.id.to_string(),
                rule.at.index_id.to_string(),
                rule.at.source_root_id.to_string(),
                rule.mode.as_str(),
                rule.at.path,
                rule.reviewed_root.to_string()
            ],
        )?;
    }
    drop_unbacked_defaults(db, group)
}

/// A group default and a window default name a folder that the group, or a group
/// of the window, still includes.
fn drop_unbacked_defaults(db: &Connection, group: QueryProjectId) -> Result<()> {
    let removed = db.execute(
        "DELETE FROM project_default_indexes WHERE project_id=?1 AND NOT EXISTS(SELECT 1 FROM group_rules r WHERE r.project_id=project_default_indexes.project_id AND r.index_id=project_default_indexes.index_id AND r.mode<>'exclude')",
        [group.to_string()],
    )?;
    if removed != 0 {
        ensure!(
            db.execute("UPDATE query_projects SET defaults_revision=defaults_revision+1 WHERE id=?1 AND defaults_revision<9223372036854775807",[group.to_string()])? == 1,
            "group defaults revision exhausted"
        );
    }
    drop_unbacked_context_defaults(db)
}

/// A window default needs a selected group that includes the folder.
pub(super) fn drop_unbacked_context_defaults(db: &Connection) -> Result<()> {
    const UNBACKED: &str = "NOT EXISTS(SELECT 1 FROM context_projects cp JOIN group_rules r ON r.project_id=cp.project_id WHERE cp.context_id=context_default_indexes.context_id AND r.index_id=context_default_indexes.index_id AND r.mode<>'exclude')";
    let affected: i64 = db.query_row(
        &format!("SELECT count(DISTINCT context_id) FROM context_default_indexes WHERE {UNBACKED}"),
        [],
        |row| row.get(0),
    )?;
    if affected == 0 {
        return Ok(());
    }
    let advanced = db.execute(
        &format!("UPDATE index_contexts SET revision=revision+1 WHERE revision<9223372036854775807 AND id IN(SELECT context_id FROM context_default_indexes WHERE {UNBACKED})"),
        [],
    )?;
    ensure!(
        i64::try_from(advanced)? == affected,
        "context revision exhausted"
    );
    db.execute(
        &format!("DELETE FROM context_default_indexes WHERE {UNBACKED}"),
        [],
    )?;
    Ok(())
}

/// Whether the group takes anything from the folder.
pub(super) fn includes(db: &Connection, group: QueryProjectId, index: IndexId) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM group_rules WHERE project_id=?1 AND index_id=?2 AND mode<>'exclude')",
        params![group.to_string(), index.to_string()],
        |row| row.get(0),
    )?)
}

fn advance_scope(db: &Connection, group: QueryProjectId) -> Result<()> {
    ensure!(
        db.execute("UPDATE query_projects SET scope_revision=scope_revision+1 WHERE id=?1 AND scope_revision<9223372036854775807",[group.to_string()])? == 1,
        "group revision exhausted"
    );
    Ok(())
}

/// The folder left the library. Its rules stay, as evidence that the group needs
/// its owner, and nothing starts in the folder any more.
pub(super) fn folder_removed(db: &Connection, index: IndexId) -> Result<()> {
    for group in groups_of(db, index)? {
        db.execute("UPDATE group_rules SET review='folder_removed' WHERE project_id=?1 AND index_id=?2 AND review IS NOT 'folder_removed'",params![group.to_string(),index.to_string()])?;
        advance_scope(db, group)?;
    }
    for group in strings(
        db,
        "SELECT project_id FROM project_default_indexes WHERE index_id=?1",
        index,
    )? {
        ensure!(
            db.execute("UPDATE query_projects SET defaults_revision=defaults_revision+1 WHERE id=?1 AND defaults_revision<9223372036854775807",[&group])? == 1,
            "group defaults revision exhausted"
        );
    }
    db.execute(
        "DELETE FROM project_default_indexes WHERE index_id=?1",
        [index.to_string()],
    )?;
    for context in strings(
        db,
        "SELECT context_id FROM context_default_indexes WHERE index_id=?1",
        index,
    )? {
        ensure!(
            db.execute("UPDATE index_contexts SET revision=revision+1 WHERE id=?1 AND revision<9223372036854775807",[&context])? == 1,
            "context revision exhausted"
        );
    }
    db.execute(
        "DELETE FROM context_default_indexes WHERE index_id=?1",
        [index.to_string()],
    )?;
    Ok(())
}

fn strings(db: &Connection, sql: &str, index: IndexId) -> Result<Vec<String>> {
    Ok(db
        .prepare(sql)?
        .query_map([index.to_string()], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?)
}

/// What the rules need now, as `(rule, reason)`. A stored reason stays.
fn findings(
    observer: &mut Observer<'_>,
    rules: &[GroupRule],
) -> Result<Vec<(RuleId, RuleReviewReason)>> {
    let mut found = Vec::new();
    for rule in rules.iter().filter(|rule| rule.review.is_none()) {
        let draft = GroupRuleDraft {
            at: rule.at.clone(),
            mode: rule.mode,
        };
        // While the sources change, the folder itself is not ready to read.
        let Some((root, exists)) = observer.observe(&draft)? else {
            continue;
        };
        if let Some(reason) = review(
            rule.mode,
            &rule.at.path,
            Some(rule.reviewed_root),
            &root,
            exists,
        ) {
            found.push((rule.id, reason));
        }
    }
    Ok(found)
}

/// The findings worth storing. A repository stays open until a scan of the
/// registered directories settles it, so that a changed source list does not
/// put every repository rule in review. A read refuses it meanwhile.
fn lasting(
    observer: &mut Observer<'_>,
    rules: &[GroupRule],
    index: IndexId,
) -> Result<Vec<(RuleId, RuleReviewReason)>> {
    let mut found = findings(observer, rules)?;
    if observer.awaits_scan(index) {
        found.retain(|(_, reason)| *reason != RuleReviewReason::BoundaryUncertain);
    }
    Ok(found)
}

/// Record why rules in one folder need review. Nothing is ever cleared here.
/// Returns whether a group changed.
pub(super) fn record_reviews(db: &Connection, index: IndexId) -> Result<bool> {
    let mut observer = Observer::new(db, Disk::Now);
    let mut changed = false;
    for group in groups_of(db, index)? {
        let stored = rules(db, &group.to_string(), Some(&index.to_string()))?;
        let found = match lasting(&mut observer, &stored, index) {
            Err(error) if error.is::<RosterUnavailable>() => continue,
            found => found?,
        };
        for (rule, reason) in &found {
            db.execute(
                "UPDATE group_rules SET review=?1 WHERE project_id=?2 AND id=?3 AND review IS NULL",
                params![reason.as_str(), group.to_string(), rule.to_string()],
            )?;
        }
        if !found.is_empty() {
            advance_scope(db, group)?;
            changed = true;
        }
    }
    Ok(changed)
}

impl ServiceRegistry {
    /// One group as a reader may use it: its record, its folders at the same
    /// revision, and every reason that holds now. A read checks the directories
    /// and refuses, but writes nothing.
    pub fn catalog_group(
        &self,
        group: QueryProjectId,
        expected: Option<CatalogRevision>,
    ) -> Result<(QueryProject, Vec<GroupMember>)> {
        let read = self.read_transaction()?;
        let current = operations::ready(&read)?;
        ensure!(
            expected.is_none_or(|revision| revision == current.revision),
            airk_core::catalog_management::CatalogRevisionChanged
        );
        let id = group.to_string();
        let mut project = operations::project_record(&read, &id)?;
        let mut stored = rules(&read, &id, None)?;
        let disk = Disk::of(self.look());
        disk.expect(&root_witness::wanted(&read, &stored)?)?;
        let found = findings(&mut Observer::new(&read, disk), &stored)?;
        for (id, reason) in found {
            if let Some(rule) = stored.iter_mut().find(|rule| rule.id == id) {
                rule.review = Some(reason);
            }
        }
        project.group = GroupSummary::of(&stored);
        let folders: BTreeSet<_> = stored.iter().map(|rule| rule.at.index_id).collect();
        let members = folders
            .into_iter()
            .map(|index_id| GroupMember {
                project_id: group,
                index_id,
                revision: project.scope_revision,
                rules: stored
                    .iter()
                    .filter(|rule| rule.at.index_id == index_id)
                    .cloned()
                    .collect(),
            })
            .collect();
        read.commit()?;
        Ok((project, members))
    }

    /// Under a look: that it holds everything that one read of these groups asks
    /// about directories, for an agent also what the shared limit asks. The
    /// reads themselves check again; this only collects their questions, so that
    /// one more look answers all of them.
    pub fn require_look(&self, groups: &[QueryProjectId], agent: bool) -> Result<()> {
        let Some(look) = self.look() else {
            return Ok(());
        };
        let read = self.read_transaction()?;
        operations::ready(&read)?;
        let mut wanted = super::look::Wanted::default();
        for group in groups {
            let rules = rules(&read, &group.to_string(), None)?;
            wanted.merge(root_witness::wanted(&read, &rules)?);
        }
        if agent {
            wanted.merge(super::availability::wanted(&read)?);
        }
        look.require(&wanted)
    }

    /// After a full scan of a folder was published: record what its groups and
    /// its availability need. The first pass takes no write lock.
    pub fn record_location_reviews(&mut self, binding: ProjectBinding) -> Result<bool> {
        let Some(index) = review_target(&self.connection, binding)? else {
            return Ok(false);
        };
        {
            let read = self.read_transaction()?;
            let mut observer = Observer::new(&read, Disk::Now);
            let mut due = super::availability::due_review(&read, index)?.is_some()
                || super::availability::holds_retired(&read, index)?;
            for group in groups_of(&read, index)? {
                due |= !lasting(
                    &mut observer,
                    &rules(&read, &group.to_string(), Some(&index.to_string()))?,
                    index,
                )?
                .is_empty();
            }
            if !due {
                return Ok(false);
            }
        }
        let tx = crate::service::registry::RegistryWrite::begin(
            &mut self.connection,
            "record_location_reviews",
        )?;
        // A pending change has reviewed this exact revision. Its own apply
        // records the reasons, and every read checks for itself until then.
        if review_target(&tx, binding)? != Some(index) || operations::pending_change(&tx)? {
            return Ok(false);
        }
        let groups = record_reviews(&tx, index)?;
        let availability = super::availability::record_review(&tx, index)?;
        let retired = super::availability::release_retired(&tx, index)?;
        if !(groups || availability || retired.released) {
            // A baseline changes nothing that is read or reviewed.
            if retired.observed {
                tx.commit()?;
            }
            return Ok(false);
        }
        ensure!(
            tx.execute("UPDATE index_catalog_meta SET revision=revision+1 WHERE id=1 AND revision<9223372036854775807",[])? == 1,
            "catalog revision exhausted"
        );
        tx.commit()?;
        Ok(true)
    }
}

/// The live folder of a registration, unless its sources are changing.
fn review_target(db: &Connection, binding: ProjectBinding) -> Result<Option<IndexId>> {
    if !admitted(db)? || !state(db)?.activated {
        return Ok(None);
    }
    let row: Option<(String, Option<String>)> = db
        .query_row(
            "SELECT i.id,(SELECT s.id FROM index_sources s WHERE s.index_id=i.id AND s.enabled=1 ORDER BY s.id LIMIT 1) FROM index_definitions i WHERE i.active_registration=?1 AND i.tombstone=0",
            [binding.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((index, Some(source))) = row else {
        return Ok(None);
    };
    let index: IndexId = index.parse()?;
    Ok(matches!(registered(db, index, source.parse()?)?, Registered::At(_)).then_some(index))
}

#[cfg(test)]
mod tests;

// SPDX-License-Identifier: Apache-2.0
//! Scoped archive SQL and byte integrity checks.

use super::*;
use airk_core::workbench_records::transfer::Root;
use rusqlite::{OptionalExtension, params};

pub(super) fn origin(db: &Connection, scope: Sha256Digest) -> Result<Option<Origin>> {
    let labels = db
        .query_row(
            "SELECT workspace, index_name FROM wb_import_origin WHERE origin_scope=?1",
            [scope.to_string()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((workspace, index)) = labels else {
        return Ok(None);
    };
    ensure!(
        transfer::valid_label(&workspace) && transfer::valid_label(&index),
        "invalid archive origin labels"
    );
    let mut statement = db.prepare_cached(
        "SELECT root_scope, root_name FROM wb_import_root WHERE origin_scope=?1 ORDER BY root_scope",
    )?;
    let mut selected = statement.query([scope.to_string()])?;
    let mut roots = Vec::new();
    while let Some(row) = selected.next()? {
        let digest: String = row.get(0)?;
        let name: String = row.get(1)?;
        ensure!(transfer::valid_label(&name), "invalid archive root label");
        roots.push(Root {
            root_scope: digest.parse()?,
            name,
        });
    }
    Ok(Some(Origin {
        origin_scope: scope,
        workspace,
        index,
        roots,
    }))
}

pub(super) fn removed(db: &Connection, key: Key) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM wb_import_removed WHERE origin_scope=?1 AND kind=?2 AND id=?3)",
        params![key.origin_scope.to_string(), key.kind.code(), key.id.to_string()],
        |row| row.get(0),
    ).map_err(Into::into)
}

pub(super) fn item(db: &Connection, key: Key) -> Result<Option<(Origin, Item, ItemFacts)>> {
    let stored = db
        .query_row(
            "SELECT class, expires_at_ms, payload_json, payload_sha256 FROM wb_import_item
         WHERE origin_scope=?1 AND kind=?2 AND id=?3",
            params![
                key.origin_scope.to_string(),
                key.kind.code(),
                key.id.to_string()
            ],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((class, expiry, bytes, digest)) = stored else {
        return Ok(None);
    };
    ensure!(
        transfer::raw_digest(&bytes).as_bytes().as_slice() == digest,
        "archive payload digest mismatch"
    );
    let origin = origin(db, key.origin_scope)?.context("missing archive origin")?;
    let (item, facts) = Item::decode_stored(&bytes)?;
    if item.is_multi_index() {
        let version = db.query_row(FORMAT.marker_query, [], |row| row.get::<_, String>(0))?;
        ensure!(
            version == MULTI_INDEX_ARCHIVE,
            database::UnsupportedStoreVersion
        );
    }
    let cited = cited_origins(db, key.origin_scope, &facts)?;
    for locator in &facts.locators {
        let citation = locator.origin(key.origin_scope);
        let origin = if citation == key.origin_scope {
            &origin
        } else {
            cited
                .iter()
                .find(|entry| entry.origin_scope == citation)
                .context("missing archive citation origin")?
        };
        ensure!(
            origin
                .roots
                .iter()
                .any(|root| root.root_scope == locator.root_scope),
            "missing archive citation root"
        );
    }
    let expiry = expiry.map(u64::try_from).transpose()?;
    ensure!(
        item.key() == key && facts.class.code() == class && facts.retention.expires_at_ms == expiry,
        "archive payload row mismatch",
    );
    Ok(Some((origin, item, facts)))
}

pub(super) fn cited_origins(
    db: &Connection,
    owner: Sha256Digest,
    facts: &ItemFacts,
) -> Result<Vec<Origin>> {
    facts
        .locators
        .iter()
        .filter_map(|locator| locator.origin_scope)
        .filter(|origin| *origin != owner)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|scope| origin(db, scope)?.context("missing archive citation origin"))
        .collect()
}

fn insert_origin(
    db: &Connection,
    origin: &Origin,
    owner: Sha256Digest,
    facts: &ItemFacts,
) -> Result<()> {
    let scope = origin.origin_scope.to_string();
    db.execute(
        "INSERT INTO wb_import_origin(origin_scope,workspace,index_name) VALUES(?1,?2,?3)
         ON CONFLICT(origin_scope) DO NOTHING",
        params![scope, origin.workspace, origin.index],
    )?;
    for root in origin.roots.iter().filter(|root| {
        facts.locators.iter().any(|locator| {
            locator.origin(owner) == origin.origin_scope && locator.root_scope == root.root_scope
        })
    }) {
        db.execute(
            "INSERT INTO wb_import_root(origin_scope,root_scope,root_name) VALUES(?1,?2,?3)
             ON CONFLICT(origin_scope,root_scope) DO NOTHING",
            params![scope, root.root_scope.to_string(), root.name],
        )?;
    }
    Ok(())
}

pub(super) fn insert(
    db: &Connection,
    origins: &BTreeMap<Sha256Digest, &Origin>,
    item: &Item,
    facts: &ItemFacts,
) -> Result<()> {
    let key = item.key();
    let scope = key.origin_scope.to_string();
    if item.is_multi_index() {
        db.execute(
            "UPDATE wb_import_format SET version=?1 WHERE singleton=1 AND version=?2",
            [MULTI_INDEX_ARCHIVE, FORMAT.version],
        )?;
    }
    let used = std::iter::once(key.origin_scope)
        .chain(
            facts
                .locators
                .iter()
                .map(|locator| locator.origin(key.origin_scope)),
        )
        .collect::<std::collections::BTreeSet<_>>();
    for origin in used {
        insert_origin(db, origins[&origin], key.origin_scope, facts)?;
    }
    let bytes = item.bytes()?;
    let digest = transfer::raw_digest(&bytes);
    db.execute(
        "INSERT INTO wb_import_item(origin_scope,kind,id,class,expires_at_ms,payload_json,payload_sha256)
         VALUES(?1,?2,?3,?4,?5,?6,?7)",
        params![scope, key.kind.code(), key.id.to_string(), facts.class.code(),
                facts.retention.expires_at_ms.map(i64::try_from).transpose()?, bytes, digest.as_bytes().as_slice()],
    )?;
    Ok(())
}

pub(super) fn visit_keys(
    db: &Connection,
    scope: Sha256Digest,
    mut visit: impl FnMut(Key) -> Result<()>,
) -> Result<()> {
    let mut statement = db.prepare_cached(
        "SELECT kind,id FROM wb_import_item WHERE origin_scope=?1 ORDER BY kind,id",
    )?;
    let mut keys = statement.query([scope.to_string()])?;
    while let Some(key) = keys.next()? {
        let kind: String = key.get(0)?;
        let id: String = key.get(1)?;
        let kind = match kind.as_str() {
            "record" => Kind::Record,
            "trail_event" => Kind::TrailEvent,
            _ => anyhow::bail!("invalid archive item kind"),
        };
        visit(Key {
            origin_scope: scope,
            kind,
            id: id.parse()?,
        })?;
    }
    Ok(())
}

pub(super) fn remove(db: &Connection, key: Key) -> Result<bool> {
    let Some((_, _, facts)) = item(db, key)? else {
        return Ok(false);
    };
    let scope = key.origin_scope.to_string();
    let id = key.id.to_string();
    let changed = db.execute(
        "DELETE FROM wb_import_item WHERE origin_scope=?1 AND kind=?2 AND id=?3",
        params![scope, key.kind.code(), id],
    )?;
    if changed == 0 {
        return Ok(false);
    }
    db.execute(
        "INSERT INTO wb_import_removed(origin_scope,kind,id) VALUES(?1,?2,?3)",
        params![scope, key.kind.code(), id],
    )?;
    let mut origins = std::collections::BTreeSet::from([key.origin_scope]);
    let roots = facts
        .locators
        .iter()
        .map(|locator| (locator.origin(key.origin_scope), locator.root_scope))
        .collect::<std::collections::BTreeSet<_>>();
    for (origin, root) in roots {
        origins.insert(origin);
        db.execute(
            "DELETE FROM wb_import_root WHERE origin_scope=?1 AND root_scope=?2
             AND NOT EXISTS (
                 SELECT 1 FROM wb_import_item AS i, json_tree(CAST(i.payload_json AS TEXT)) AS part
                 WHERE CASE WHEN part.type='object' THEN
                     json_extract(part.value,'$.root_scope')=?2
                     AND coalesce(json_extract(part.value,'$.origin_scope'),i.origin_scope)=?1
                 ELSE false END
             )",
            params![origin.to_string(), root.to_string()],
        )?;
    }
    for origin in origins {
        db.execute(
            "DELETE FROM wb_import_origin WHERE origin_scope=?1
             AND NOT EXISTS (SELECT 1 FROM wb_import_item WHERE origin_scope=?1)
             AND NOT EXISTS (SELECT 1 FROM wb_import_root WHERE origin_scope=?1)",
            [origin.to_string()],
        )?;
    }
    Ok(true)
}

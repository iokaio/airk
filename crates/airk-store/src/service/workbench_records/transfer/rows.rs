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
    let (item, facts) = Item::decode_stored(&bytes, &origin)?;
    let expiry = expiry.map(u64::try_from).transpose()?;
    ensure!(
        item.key() == key && facts.class.code() == class && facts.retention.expires_at_ms == expiry,
        "archive payload row mismatch",
    );
    Ok(Some((origin, item, facts)))
}

pub(super) fn insert(
    db: &Connection,
    origin: &Origin,
    item: &Item,
    facts: &ItemFacts,
) -> Result<()> {
    let scope = origin.origin_scope.to_string();
    db.execute(
        "INSERT INTO wb_import_origin(origin_scope,workspace,index_name) VALUES(?1,?2,?3)
         ON CONFLICT(origin_scope) DO NOTHING",
        params![scope, origin.workspace, origin.index],
    )?;
    for root in origin.roots.iter().filter(|root| {
        facts
            .locators
            .iter()
            .any(|locator| locator.root_scope == root.root_scope)
    }) {
        db.execute(
            "INSERT INTO wb_import_root(origin_scope,root_scope,root_name) VALUES(?1,?2,?3)
             ON CONFLICT(origin_scope,root_scope) DO NOTHING",
            params![scope, root.root_scope.to_string(), root.name],
        )?;
    }
    let key = item.key();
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
    let origin = origin(db, key.origin_scope)?.context("missing archive origin")?;
    let mut roots = std::collections::BTreeSet::new();
    let mut retained = false;
    visit_keys(db, key.origin_scope, |candidate| {
        let (_, _, facts) = item(db, candidate)?.context("missing archive item")?;
        retained = true;
        roots.extend(facts.locators.into_iter().map(|locator| locator.root_scope));
        Ok(())
    })?;
    for root in &origin.roots {
        if !roots.contains(&root.root_scope) {
            db.execute(
                "DELETE FROM wb_import_root WHERE origin_scope=?1 AND root_scope=?2",
                params![scope, root.root_scope.to_string()],
            )?;
        }
    }
    if !retained {
        db.execute(
            "DELETE FROM wb_import_origin WHERE origin_scope=?1",
            [scope],
        )?;
    }
    Ok(true)
}

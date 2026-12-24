// SPDX-License-Identifier: Apache-2.0
//! The fingerprint and integrity check of the registry rows that owned setup
//! and its recovery compare. AIRK takes no backup of a registry.
use airk_core::identity::Sha256Digest;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, types::ValueRef};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

const MAX_BYTES: u64 = super::super::MAX_DATABASE_BYTES;

pub(in crate::service::registry) fn integrity(connection: &Connection) -> Result<()> {
    let check: String = connection.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
    ensure!(check == "ok", "registry integrity check failed");
    let foreign: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_foreign_key_check LIMIT 1)",
        [],
        |row| row.get(0),
    )?;
    ensure!(!foreign, "registry contains a broken foreign key");
    Ok(())
}

/// Fingerprint every registry row except the catalog admission record, which
/// setup itself writes. Owned setup and its recovery compare it.
pub(super) fn data_digest(connection: &Connection) -> Result<Sha256Digest> {
    fn part(hash: &mut Sha256, bytes: &[u8]) {
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
    let deadline = Instant::now() + Duration::from_secs(120);
    let mut hash = Sha256::new();
    part(&mut hash, b"airk/registry-rows/3");
    let mut total = 0u64;
    for table in super::tables()?.filter(|table| *table != "index_catalog_meta") {
        ensure!(
            table.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            "invalid compiled registry table"
        );
        part(&mut hash, table.as_bytes());
        let mut info = connection.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
        let columns = info
            .query_map([], |row| {
                Ok((row.get::<_, String>(1)?, row.get::<_, i64>(5)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut primary = columns
            .iter()
            .filter(|(_, key)| *key > 0)
            .collect::<Vec<_>>();
        primary.sort_by_key(|(_, key)| *key);
        let names = if primary.is_empty() {
            columns.iter().collect::<Vec<_>>()
        } else {
            primary
        };
        ensure!(
            names.iter().all(|(name, _)| name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')),
            "invalid compiled registry column"
        );
        let order = names
            .iter()
            .map(|(name, _)| format!("\"{name}\""))
            .collect::<Vec<_>>()
            .join(",");
        let mut query =
            connection.prepare(&format!("SELECT * FROM \"{table}\" ORDER BY {order}"))?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            ensure!(
                Instant::now() < deadline,
                "registry fingerprint deadline exceeded"
            );
            hash.update([1]);
            for column in 0..columns.len() {
                let value = row.get_ref(column)?;
                let encoded = match value {
                    ValueRef::Null => {
                        hash.update([0]);
                        0
                    }
                    ValueRef::Integer(number) => {
                        hash.update([1]);
                        part(&mut hash, &number.to_be_bytes());
                        8
                    }
                    ValueRef::Real(number) => {
                        hash.update([2]);
                        part(&mut hash, &number.to_bits().to_be_bytes());
                        8
                    }
                    ValueRef::Text(bytes) => {
                        hash.update([3]);
                        part(&mut hash, bytes);
                        bytes.len() as u64
                    }
                    ValueRef::Blob(bytes) => {
                        hash.update([4]);
                        part(&mut hash, bytes);
                        bytes.len() as u64
                    }
                };
                total = total
                    .checked_add(encoded)
                    .context("registry fingerprint size overflow")?;
                ensure!(
                    total <= MAX_BYTES * 16,
                    "registry fingerprint exceeds byte budget"
                );
            }
        }
        hash.update([0]);
    }
    Ok(Sha256Digest::from_bytes(hash.finalize().into()))
}

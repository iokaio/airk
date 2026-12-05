// SPDX-License-Identifier: Apache-2.0
//! Authority for physical vector rows no longer mapped by the current index.

use super::{MAX_RESOURCE_BYTES, schema, vectors, writer};
use crate::current::PrivateIntegrityFailure;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub(super) const KEY: &str = "vector-retired-slots";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RetiredSlots {
    version: u32,
    generation: u64,
    slots: Vec<u64>,
}

fn read(connection: &Connection, generation: Option<u64>, committed: u64) -> Result<Vec<u64>> {
    let mut query = connection.prepare_cached("SELECT body FROM resources WHERE key=?1")?;
    let mut rows = query.query([KEY])?;
    let Some(row) = rows.next()? else {
        return Ok(Vec::new());
    };
    let bytes = row.get_ref(0)?.as_blob()?;
    ensure!(bytes.len() <= MAX_RESOURCE_BYTES, PrivateIntegrityFailure);
    let witness: RetiredSlots = serde_json::from_slice(bytes).context(PrivateIntegrityFailure)?;
    ensure!(
        witness.version == 1
            && Some(witness.generation) == generation
            && !witness.slots.is_empty()
            && witness.slots.windows(2).all(|pair| pair[0] < pair[1])
            && witness.slots.last().is_some_and(|slot| *slot < committed)
            && serde_json::to_vec(&witness)? == bytes,
        PrivateIntegrityFailure
    );
    Ok(witness.slots)
}

pub(super) fn record(
    transaction: &Transaction<'_>,
    generation: u64,
    committed: u64,
    mut retired: Vec<u64>,
) -> Result<()> {
    if retired.is_empty() {
        return Ok(());
    }
    retired.extend(read(transaction, Some(generation), committed)?);
    retired.sort_unstable();
    ensure!(
        retired.windows(2).all(|pair| pair[0] < pair[1]),
        PrivateIntegrityFailure
    );
    let bytes = serde_json::to_vec(&RetiredSlots {
        version: 1,
        generation,
        slots: retired,
    })?;
    ensure!(
        bytes.len() <= MAX_RESOURCE_BYTES,
        "retired vector witness exceeds resource limit"
    );
    transaction.execute(
        "INSERT INTO resources(key,body) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET body=excluded.body",
        params![KEY, bytes],
    )?;
    Ok(())
}

pub(super) fn verify(
    connection: &Connection,
    generation: Option<u64>,
    committed: u64,
) -> Result<Vec<u64>> {
    let retired = read(connection, generation, committed)?;
    let mapped: i64 = connection.query_row(
        "SELECT count(*) FROM vector_rows WHERE row>=0 AND row<?1",
        [i64::try_from(committed)?],
        |row| row.get(0),
    )?;
    let all: i64 =
        connection.query_row("SELECT count(*) FROM vector_rows", [], |row| row.get(0))?;
    ensure!(
        all == mapped
            && u64::try_from(mapped)?.checked_add(retired.len() as u64) == Some(committed),
        PrivateIntegrityFailure
    );
    let mut occupied = connection.prepare_cached("SELECT 1 FROM vector_rows WHERE row=?1")?;
    for slot in &retired {
        ensure!(
            !occupied.exists([i64::try_from(*slot)?])?,
            PrivateIntegrityFailure
        );
    }
    Ok(retired)
}

fn obsolete_generations(directory: &Path, keep: Option<u64>) -> Result<Vec<std::path::PathBuf>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        if let Some(generation) = vectors::generation_of(&name.to_string_lossy())
            && Some(generation) != keep
            && name == vectors::file_name(generation).as_str()
        {
            files.push(entry.path());
        }
    }
    Ok(files)
}

pub(super) fn needed(connection: &Connection, directory: &Path) -> Result<bool> {
    let witness = connection
        .prepare_cached("SELECT 1 FROM resources WHERE key=?1")?
        .exists([KEY])?;
    Ok(witness
        || !obsolete_generations(
            directory,
            writer::vector_setup(connection)?.map(|(_, generation, _)| generation),
        )?
        .is_empty())
}

fn reap(directory: &Path, keep: Option<u64>) -> Result<super::VectorSweep> {
    let mut report = super::VectorSweep::default();
    for path in obsolete_generations(directory, keep)? {
        let meta = std::fs::symlink_metadata(&path)?;
        ensure!(
            meta.is_file() && !meta.file_type().is_symlink(),
            "invalid retired vector generation"
        );
        std::fs::remove_file(&path)
            .with_context(|| format!("remove retired vector generation {}", path.display()))?;
        report.removed_files += 1;
        report.removed_bytes = report.removed_bytes.saturating_add(meta.len());
    }
    if report.removed_files > 0 {
        crate::store_fs::sync_parent(directory)?;
    }
    Ok(report)
}

/// Requires the current collection's exclusive reader gate and writer lock.
/// Keep the previous extent until the replacement generation is committed.
pub(super) fn reclaim(connection: &mut Connection, directory: &Path) -> Result<super::VectorSweep> {
    let transaction = connection.transaction()?;
    let Some((setup, generation, committed)) = writer::vector_setup(&transaction)? else {
        ensure!(
            read(&transaction, None, 0)?.is_empty(),
            PrivateIntegrityFailure
        );
        return reap(directory, None);
    };
    let mut report = reap(directory, Some(generation))?;
    let retired = read(&transaction, Some(generation), committed)?;
    if retired.is_empty() {
        return Ok(report);
    }
    // A resumed repair must keep the physical generation and row boundary
    // authorized by its manifest until it reaches its terminal publication.
    let manifest: Option<Vec<u8>> = transaction
        .query_row(
            "SELECT body FROM resources WHERE key=?1",
            [crate::current::semantic_work::SEMANTIC_WORK_RESOURCE],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(bytes) = manifest {
        let work = crate::current::semantic_work::SemanticWork::from_bytes(&bytes)?;
        if work.regeneration_job.is_some() && !work.pending.is_empty() {
            report.pending = true;
            return Ok(report);
        }
    }
    verify(&transaction, Some(generation), committed)
        .context("verify retired vector slots before compaction")?;
    vectors::verify_committed_extent(directory, generation, &setup, committed)?;
    let remaining = committed - retired.len() as u64;
    let next_generation = generation
        .checked_add(1)
        .context("vector generation overflow")?;
    let previous = directory.join(vectors::file_name(generation));
    let previous_bytes = std::fs::metadata(&previous)?.len();
    vectors::copy_without_retired(
        directory,
        generation,
        next_generation,
        &setup,
        committed,
        &retired,
    )?;

    transaction.execute_batch(
        "CREATE TEMP TABLE vector_repack(embedding_key BLOB PRIMARY KEY, row INTEGER UNIQUE);
         INSERT INTO vector_repack SELECT embedding_key,row_number() OVER(ORDER BY row)-1 FROM vector_rows;
         DELETE FROM vector_rows;
         INSERT INTO vector_rows SELECT embedding_key,row FROM vector_repack;
         DROP TABLE vector_repack;",
    )?;
    transaction.execute("DELETE FROM resources WHERE key=?1", [KEY])?;
    schema::set_meta(
        &transaction,
        "vector_generation",
        i64::try_from(next_generation)?,
    )?;
    schema::set_meta(&transaction, "vector_rows", i64::try_from(remaining)?)?;
    let next = writer::sequence(&transaction)?
        .checked_add(1)
        .context("index sequence overflow")?;
    schema::set_meta(&transaction, "sequence", i64::try_from(next)?)?;
    transaction.commit()?;

    let compacted = reap(directory, Some(next_generation))?;
    let current_bytes =
        std::fs::metadata(directory.join(vectors::file_name(next_generation)))?.len();
    report.removed_files += compacted.removed_files;
    report.removed_bytes = report
        .removed_bytes
        .saturating_add(previous_bytes.saturating_sub(current_bytes));
    Ok(report)
}

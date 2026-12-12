// SPDX-License-Identifier: Apache-2.0
//! SQL rows and verified native payloads for the repository.

use super::ClassPolicy;
use airk_core::{
    index_catalog::{IndexId, encoded_size},
    workbench_records::{
        Capture, MAX_EVENT_BYTES, MAX_RECORD_BYTES, RECORD_SCHEMA, RecordClass, RetentionMode,
        TrailEvent, WorkRecord, WorkbenchId, payload_digest,
    },
};
use anyhow::{Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

pub(super) fn policy(db: &Connection, class: RecordClass) -> Result<ClassPolicy> {
    let existing = db
        .query_row(
            "SELECT enabled, retention_mode, capture FROM wb_class_policy WHERE class=?1",
            [class.code()],
            |row| {
                Ok((
                    row.get::<_, bool>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((enabled, retention, capture)) = existing else {
        return Ok(ClassPolicy::default_for(class));
    };
    Ok(ClassPolicy {
        enabled,
        retention: match retention.as_str() {
            "days_90" => RetentionMode::Days90,
            "until_removed" => RetentionMode::UntilRemoved,
            _ => bail!("invalid Workbench retention policy"),
        },
        capture: match capture.as_deref() {
            Some("outline") => Some(Capture::Outline),
            Some("full_text") => Some(Capture::FullText),
            None => None,
            _ => bail!("invalid Workbench capture policy"),
        },
    })
}

pub(super) fn set_policy(db: &Connection, class: RecordClass, policy: ClassPolicy) -> Result<()> {
    db.execute(
        "INSERT INTO wb_class_policy (class, enabled, retention_mode, capture)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(class) DO UPDATE SET enabled=excluded.enabled,
            retention_mode=excluded.retention_mode, capture=excluded.capture",
        params![
            class.code(),
            policy.enabled,
            policy.retention.code(),
            policy.capture.map(Capture::code)
        ],
    )?;
    Ok(())
}

pub(super) fn next_sequence(db: &Connection, index: IndexId, session: WorkbenchId) -> Result<u64> {
    let sequence: i64 = db.query_row(
        "INSERT INTO wb_sequence_head(index_id, session_id, last_sequence) VALUES (?1, ?2, 1)
         ON CONFLICT(index_id, session_id) DO UPDATE SET last_sequence=last_sequence+1
         RETURNING last_sequence",
        params![index.to_string(), session.to_string()],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(sequence)?)
}

fn encode(row: &impl Serialize, limit: usize) -> Result<Vec<u8>> {
    encoded_size(row, limit)?;
    Ok(serde_json::to_vec(row)?)
}

fn verify(bytes: &[u8], digest: &[u8], schema: &str) -> Result<()> {
    ensure!(
        payload_digest(schema, bytes).as_bytes() == digest,
        "Workbench payload digest mismatch"
    );
    Ok(())
}

pub(super) fn insert_event(db: &Connection, row: &TrailEvent) -> Result<()> {
    let bytes = encode(row, MAX_EVENT_BYTES)?;
    let digest = payload_digest(row.schema(), &bytes);
    db.execute(
        "INSERT INTO wb_trail_event (index_id, id, session_id, sequence, payload_json, payload_sha256)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            row.index_id.to_string(), row.id.to_string(), row.session_id.to_string(),
            i64::try_from(row.sequence)?, bytes, digest.as_bytes().as_slice(),
        ],
    )?;
    Ok(())
}

pub(super) fn event(
    db: &Connection,
    index: IndexId,
    id: WorkbenchId,
) -> Result<Option<TrailEvent>> {
    event_with(db, index, id, decode_event)
}

pub(super) fn project_event(
    db: &Connection,
    index: IndexId,
    id: WorkbenchId,
) -> Result<Option<TrailEvent>> {
    event_with(db, index, id, decode_project_event)
}

fn event_with(
    db: &Connection,
    index: IndexId,
    id: WorkbenchId,
    decode: impl FnOnce(&[u8], &[u8]) -> Result<TrailEvent>,
) -> Result<Option<TrailEvent>> {
    let found = db
        .query_row(
            "SELECT session_id, sequence, payload_json, payload_sha256 FROM wb_trail_event
         WHERE index_id=?1 AND id=?2",
            params![index.to_string(), id.to_string()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                    r.get::<_, Vec<u8>>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((session, sequence, bytes, digest)) = found else {
        return Ok(None);
    };
    let row = decode(&bytes, &digest)?;
    ensure!(
        row.index_id == index
            && row.id == id
            && row.session_id == session.parse()?
            && row.sequence == u64::try_from(sequence)?,
        "Workbench trail storage key mismatch"
    );
    Ok(Some(row))
}

pub(super) fn decode_event(bytes: &[u8], digest: &[u8]) -> Result<TrailEvent> {
    let row = TrailEvent::decode(bytes)?;
    verify(bytes, digest, row.schema())?;
    Ok(row)
}

pub(super) fn decode_project_event(bytes: &[u8], digest: &[u8]) -> Result<TrailEvent> {
    let row = TrailEvent::decode_project(bytes)?;
    verify(bytes, digest, row.schema())?;
    Ok(row)
}

pub(super) fn insert_record(db: &Connection, row: &WorkRecord) -> Result<()> {
    let bytes = encode(row, MAX_RECORD_BYTES)?;
    let digest = payload_digest(RECORD_SCHEMA, &bytes);
    db.execute(
        "INSERT INTO wb_record (index_id, id, class, payload_json, payload_sha256) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            row.index_id.to_string(), row.id.to_string(), row.body.class().code(),
            bytes, digest.as_bytes().as_slice(),
        ],
    )?;
    Ok(())
}

pub(super) fn record(
    db: &Connection,
    index: IndexId,
    id: WorkbenchId,
) -> Result<Option<WorkRecord>> {
    record_with(db, index, id, decode_record)
}

pub(super) fn project_disposition(
    db: &Connection,
    index: IndexId,
    id: WorkbenchId,
) -> Result<Option<WorkRecord>> {
    record_with(db, index, id, |bytes, digest| {
        verify(bytes, digest, RECORD_SCHEMA)?;
        Ok(WorkRecord::decode_project_disposition(bytes)?)
    })
}

/// Batch enumeration must be able to advance past a valid project-only row.
pub(super) fn enumerated_record(
    db: &Connection,
    index: IndexId,
    id: WorkbenchId,
) -> Result<Option<WorkRecord>> {
    record_with(db, index, id, decode_enumerated_record)
}

pub(super) fn decode_enumerated_record(bytes: &[u8], digest: &[u8]) -> Result<WorkRecord> {
    verify(bytes, digest, RECORD_SCHEMA)?;
    match WorkRecord::decode(bytes) {
        Ok(row) => Ok(row),
        Err(error) => {
            let row = WorkRecord::decode_project_disposition(bytes)?;
            ensure!(row.is_multi_index_disposition(), error);
            Ok(row)
        }
    }
}

fn record_with(
    db: &Connection,
    index: IndexId,
    id: WorkbenchId,
    decode: impl FnOnce(&[u8], &[u8]) -> Result<WorkRecord>,
) -> Result<Option<WorkRecord>> {
    let found = db
        .query_row(
            "SELECT class, payload_json, payload_sha256 FROM wb_record WHERE index_id=?1 AND id=?2",
            params![index.to_string(), id.to_string()],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, Vec<u8>>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((class, bytes, digest)) = found else {
        return Ok(None);
    };
    let row = decode(&bytes, &digest)?;
    ensure!(
        row.index_id == index && row.id == id && row.body.class().code() == class,
        "Workbench record storage key mismatch"
    );
    Ok(Some(row))
}

pub(super) fn decode_record(bytes: &[u8], digest: &[u8]) -> Result<WorkRecord> {
    verify(bytes, digest, RECORD_SCHEMA)?;
    Ok(WorkRecord::decode(bytes)?)
}

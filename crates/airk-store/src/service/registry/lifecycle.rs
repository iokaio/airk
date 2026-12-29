// SPDX-License-Identifier: Apache-2.0
//! Registry-bound lifecycle receipts and persistent explicit-stop policy.
use super::ServiceRegistry;
use airk_core::{
    identity::{Sha256Digest, framed_digest},
    service_lifecycle::{
        KeepRunningChange, LifecycleAction, LifecyclePhase, LifecycleRecord, LifecycleRequest,
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, TransactionBehavior, params};

/// Existing lifecycle writes have no general registry, schema or SQL authority.
/// The native caller retains its installation lock and concrete instance fence.
pub struct ExistingLifecycleLedger {
    registry: ServiceRegistry,
}
impl ExistingLifecycleLedger {
    pub fn begin_lifecycle(&mut self, request: &LifecycleRequest) -> Result<LifecycleRecord> {
        self.registry.begin_lifecycle(request)
    }
    pub fn advance_lifecycle(
        &mut self,
        record: &LifecycleRecord,
        next: LifecyclePhase,
    ) -> Result<LifecycleRecord> {
        ensure!(
            record.request.key.namespace == self.registry.incarnation()?,
            "lifecycle record namespace changed"
        );
        self.registry.advance_lifecycle(record, next)
    }
    pub fn clear_service_stop(&mut self) -> Result<()> {
        self.registry.clear_service_stop()
    }
    pub fn set_keep_running(&mut self, change: KeepRunningChange) -> Result<()> {
        self.registry.set_keep_running(change)
    }
}

impl ServiceRegistry {
    /// The caller holds the installation lock. Opens an authenticated existing
    /// registry only. Opening never creates, migrates or prunes state.
    /// A live service owner remains held while its exact Stop intent is accepted.
    pub fn with_existing_lifecycle<T>(
        root: &std::path::Path,
        expected_namespace: airk_core::identity::Incarnation,
        action: impl FnOnce(&mut ExistingLifecycleLedger) -> Result<T>,
    ) -> Result<T> {
        let registry = Self::open_existing(
            root,
            None,
            Some(super::ExistingWrite::Lifecycle(expected_namespace)),
        )?;
        action(&mut ExistingLifecycleLedger { registry })
    }
}

#[cfg(test)]
mod existing_tests;

fn id(request: &LifecycleRequest) -> Sha256Digest {
    framed_digest(
        b"airk/lifecycle-request/1",
        &[
            request.key.namespace.as_bytes(),
            &request.key.epoch.to_be_bytes(),
            request.key.nonce.as_bytes(),
            request.caller.as_bytes(),
        ],
    )
}
fn decode(id: Sha256Digest, bytes: Vec<u8>, phase: String) -> Result<LifecycleRecord> {
    ensure!(bytes.len() <= 2048, "lifecycle record exceeds budget");
    let request: LifecycleRequest = serde_json::from_slice(&bytes)?;
    ensure!(
        self::id(&request) == id,
        "lifecycle record identity mismatch"
    );
    let phase = match phase.as_str() {
        "draining" => LifecyclePhase::Draining,
        "starting" => LifecyclePhase::Starting,
        "complete" => LifecyclePhase::Complete,
        "abandoned" => LifecyclePhase::Abandoned,
        _ => anyhow::bail!("invalid lifecycle phase"),
    };
    Ok(LifecycleRecord { id, request, phase })
}

/// A registry without its saved stop policy is damaged. Opened anyway, a Stop
/// would change no row, and nobody would learn that it was not saved.
pub(super) fn require_policy(connection: &rusqlite::Connection) -> Result<()> {
    let saved: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM service_lifecycle_state WHERE id=1)",
        [],
        |row| row.get(0),
    )?;
    ensure!(saved, "the service registry lost its saved stop policy");
    Ok(())
}

/// Change the saved stop policy. Changing no row would report as saved what
/// nobody saved, so that is an error.
fn update_policy(
    connection: &rusqlite::Connection,
    sql: &str,
    values: impl rusqlite::Params,
) -> Result<()> {
    ensure!(
        connection.execute(sql, values)? == 1,
        "the service registry lost its saved stop policy"
    );
    Ok(())
}

/// Upgrade admission must not bypass a saved Stop or interrupted lifecycle.
/// Keep this predicate beside the canonical lifecycle schema and transitions.
pub(super) fn require_catalog_admission(connection: &rusqlite::Connection) -> Result<()> {
    let stopped: bool = connection.query_row(
        "SELECT stopped FROM service_lifecycle_state WHERE id=1",
        [],
        |row| row.get(0),
    )?;
    ensure!(!stopped, "service_explicitly_stopped");
    let pending: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM service_lifecycle WHERE phase NOT IN('complete','abandoned'))",
        [],
        |row| row.get(0),
    )?;
    ensure!(!pending, "resume_or_abandon_pending_lifecycle_first");
    Ok(())
}
impl ServiceRegistry {
    /// Accepted lifecycle watermark survives receipt pruning. A newly accepted
    /// Stop remains distinguishable even if the saved stopped flag was true.
    pub fn lifecycle_sequence(&self) -> Result<u64> {
        let sequence: i64 = self.connection.query_row(
            "SELECT coalesce((SELECT seq FROM sqlite_sequence WHERE name='service_lifecycle'),0)",
            [],
            |row| row.get(0),
        )?;
        u64::try_from(sequence).context("invalid accepted lifecycle watermark")
    }

    pub fn lifecycle_by_id(&self, identity: Sha256Digest) -> Result<Option<LifecycleRecord>> {
        self.connection
            .query_row(
                "SELECT request,phase FROM service_lifecycle WHERE id=?1",
                [identity.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .map(|(bytes, phase)| decode(identity, bytes, phase))
            .transpose()
    }
    pub fn record_service_instance(
        &mut self,
        lease: &crate::service::ServiceLease,
        instance: airk_core::identity::Incarnation,
    ) -> Result<()> {
        let _ = self.record_service_instance_with_audit_diagnostics(lease, instance)?;
        Ok(())
    }
    /// Record the running service instance and clear stale automatic-check
    /// suspensions across healthy projects. Reports unreadable audit schedules
    /// and source waits for startup diagnostics. Unreadable source
    /// waits get a fresh failure observation.
    pub fn record_service_instance_with_audit_diagnostics(
        &mut self,
        lease: &crate::service::ServiceLease,
        instance: airk_core::identity::Incarnation,
    ) -> Result<Vec<(String, String)>> {
        ensure!(
            lease.root() == self.root,
            "service instance ownership differs"
        );
        ensure!(
            !self.service_explicitly_stopped()?,
            "service_explicitly_stopped"
        );
        update_policy(
            &self.connection,
            "UPDATE service_lifecycle_state SET instance=?1 WHERE id=1",
            [instance.to_string()],
        )?;
        let now_ms = super::maintenance::clock_ms()?;
        let mut damaged =
            super::background::audit::automatic::clear_all_suspensions(&self.connection, now_ms)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        damaged.extend(super::recovery::repair_source_backoffs(
            &transaction,
            now_ms,
        )?);
        transaction.commit()?;
        Ok(damaged)
    }
    pub fn recorded_service_instance(&self) -> Result<Option<airk_core::identity::Incarnation>> {
        let value: Option<String> = self.connection.query_row(
            "SELECT instance FROM service_lifecycle_state WHERE id=1",
            [],
            |row| row.get(0),
        )?;
        value.map(|text| text.parse()).transpose()
    }
    pub fn lifecycle_record(&self, request: &LifecycleRequest) -> Result<Option<LifecycleRecord>> {
        let identity = id(request);
        let row = self
            .connection
            .query_row(
                "SELECT request,phase FROM service_lifecycle WHERE id=?1",
                [identity.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        row.map(|(bytes, phase)| {
            let record = decode(identity, bytes, phase)?;
            ensure!(record.request == *request, "lifecycle_request_key_conflict");
            Ok(record)
        })
        .transpose()
    }
    pub fn pending_lifecycle(&self) -> Result<Option<LifecycleRecord>> {
        let row = self
            .connection
            .query_row(
                "SELECT id,request,phase FROM service_lifecycle WHERE phase NOT IN('complete','abandoned')",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        row.map(|(identity, bytes, phase)| decode(identity.parse()?, bytes, phase))
            .transpose()
    }
    /// The caller holds the installation lock and has checked the concrete native instance.
    pub fn begin_lifecycle(&mut self, request: &LifecycleRequest) -> Result<LifecycleRecord> {
        let identity = id(request);
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((bytes, phase)) = transaction
            .query_row(
                "SELECT request,phase FROM service_lifecycle WHERE id=?1",
                [identity.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
        {
            let record = decode(identity, bytes, phase)?;
            ensure!(record.request == *request, "lifecycle_request_key_conflict");
            return Ok(record);
        }
        let (namespace, epoch): (String, i64) = transaction.query_row(
            "SELECT incarnation,request_epoch FROM service_meta WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        ensure!(
            namespace == request.key.namespace.to_string()
                && u64::try_from(epoch)? == request.key.epoch,
            "lifecycle_request_key_expired"
        );
        let active: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM service_lifecycle WHERE phase NOT IN('complete','abandoned'))",
            [],
            |row| row.get(0),
        )?;
        ensure!(!active, "another_lifecycle_request_is_pending");
        let count: i64 =
            transaction.query_row("SELECT count(*) FROM service_lifecycle", [], |row| {
                row.get(0)
            })?;
        if count >= 64 {
            transaction.execute("DELETE FROM service_lifecycle WHERE seq IN(SELECT seq FROM service_lifecycle WHERE phase IN('complete','abandoned') ORDER BY seq LIMIT 32)",[])?;
            transaction.execute(
                "UPDATE service_meta SET request_epoch=?1 WHERE id=1",
                [epoch
                    .checked_add(1)
                    .context("service request epoch exhausted")?],
            )?;
        }
        let bytes = serde_json::to_vec(request)?;
        ensure!(bytes.len() <= 2048, "lifecycle request exceeds budget");
        transaction.execute(
            "INSERT INTO service_lifecycle(id,request,phase) VALUES(?1,?2,'draining')",
            params![identity.to_string(), bytes],
        )?;
        update_policy(
            &transaction,
            "UPDATE service_lifecycle_state SET stopped=1 WHERE id=1",
            [],
        )?;
        transaction.commit()?;
        Ok(LifecycleRecord {
            id: identity,
            request: request.clone(),
            phase: LifecyclePhase::Draining,
        })
    }
    pub fn advance_lifecycle(
        &mut self,
        record: &LifecycleRecord,
        next: LifecyclePhase,
    ) -> Result<LifecycleRecord> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (bytes, phase) = transaction.query_row(
            "SELECT request,phase FROM service_lifecycle WHERE id=?1",
            [record.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let current = decode(record.id, bytes, phase)?;
        ensure!(
            current.request == record.request,
            "lifecycle request changed"
        );
        if current.phase == next {
            return Ok(current);
        }
        ensure!(current.phase == record.phase, "lifecycle phase changed");
        let valid = matches!(
            (current.request.action, current.phase, next),
            (
                LifecycleAction::Stop,
                LifecyclePhase::Draining,
                LifecyclePhase::Complete
            ) | (
                LifecycleAction::Restart,
                LifecyclePhase::Draining,
                LifecyclePhase::Starting
            ) | (
                LifecycleAction::Restart,
                LifecyclePhase::Starting,
                LifecyclePhase::Complete
            )
        );
        let abandon = next == LifecyclePhase::Abandoned
            && matches!(
                current.phase,
                LifecyclePhase::Draining | LifecyclePhase::Starting
            );
        ensure!(valid || abandon, "invalid lifecycle transition");
        let phase = match next {
            LifecyclePhase::Starting => "starting",
            LifecyclePhase::Abandoned => "abandoned",
            _ => "complete",
        };
        transaction.execute(
            "UPDATE service_lifecycle SET phase=?1 WHERE id=?2",
            params![phase, record.id.to_string()],
        )?;
        if abandon {
            update_policy(
                &transaction,
                "UPDATE service_lifecycle_state SET stopped=1 WHERE id=1",
                [],
            )?;
        } else if current.request.action == LifecycleAction::Restart {
            update_policy(
                &transaction,
                "UPDATE service_lifecycle_state SET stopped=0 WHERE id=1",
                [],
            )?;
        }
        transaction.commit()?;
        Ok(LifecycleRecord {
            phase: next,
            ..current
        })
    }
    pub fn service_explicitly_stopped(&self) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT stopped FROM service_lifecycle_state WHERE id=1",
            [],
            |row| row.get(0),
        )?)
    }
    /// Whether the service stays running while nothing needs it.
    pub fn keep_running(&self) -> Result<bool> {
        Ok(self.connection.query_row(
            "SELECT keep_running FROM service_lifecycle_state WHERE id=1",
            [],
            |row| row.get(0),
        )?)
    }
    /// The saved Stop is another setting: this neither sets nor clears it.
    pub fn set_keep_running(&mut self, change: KeepRunningChange) -> Result<()> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let saved: bool = transaction.query_row(
            "SELECT keep_running FROM service_lifecycle_state WHERE id=1",
            [],
            |row| row.get(0),
        )?;
        ensure!(saved == change.from, "settings_changed");
        update_policy(
            &transaction,
            "UPDATE service_lifecycle_state SET keep_running=?1 WHERE id=1",
            [change.to],
        )?;
        transaction.commit()?;
        Ok(())
    }
    pub fn clear_service_stop(&mut self) -> Result<()> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let active: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM service_lifecycle WHERE phase NOT IN('complete','abandoned'))",
            [],
            |row| row.get(0),
        )?;
        ensure!(!active, "resume pending lifecycle before explicit start");
        update_policy(
            &transaction,
            "UPDATE service_lifecycle_state SET stopped=0 WHERE id=1",
            [],
        )?;
        transaction.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{identity::Incarnation, service::RequestKey};
    fn request(
        registry: &mut ServiceRegistry,
        nonce: u8,
        action: LifecycleAction,
    ) -> Result<LifecycleRequest> {
        let (namespace, epoch) = registry.request_epoch()?;
        Ok(LifecycleRequest {
            caller: Incarnation::from_bytes([2; 16]),
            key: RequestKey {
                namespace,
                epoch,
                nonce: Incarnation::from_bytes([nonce; 16]),
            },
            action,
            expected_instance: Incarnation::from_bytes([3; 16]),
            runtime: Sha256Digest::from_bytes([4; 32]),
            manager: false,
        })
    }
    #[test]
    fn clean_break_lifecycle_watermark_detects_new_stop_and_survives_receipt_pruning() -> Result<()>
    {
        let owner = tempfile::tempdir()?;
        let mut registry = ServiceRegistry::open(owner.path(), Incarnation::from_bytes([71; 16]))?;
        assert_eq!(registry.lifecycle_sequence()?, 0);
        let first = request(&mut registry, 72, LifecycleAction::Stop)?;
        let accepted = registry.begin_lifecycle(&first)?;
        let saved = registry.lifecycle_sequence()?;
        assert!(saved > 0 && registry.service_explicitly_stopped()?);
        registry.begin_lifecycle(&first)?;
        assert_eq!(
            registry.lifecycle_sequence()?,
            saved,
            "exact request replay is not a new Stop"
        );
        registry.advance_lifecycle(&accepted, LifecyclePhase::Complete)?;
        let second = request(&mut registry, 73, LifecycleAction::Stop)?;
        let accepted = registry.begin_lifecycle(&second)?;
        assert!(registry.service_explicitly_stopped()?);
        assert!(
            registry.lifecycle_sequence()? > saved,
            "new Stop must win while old stopped state remains true"
        );
        registry.advance_lifecycle(&accepted, LifecyclePhase::Complete)?;
        let sequence = registry.lifecycle_sequence()?;
        registry
            .connection
            .execute("DELETE FROM service_lifecycle WHERE phase='complete'", [])?;
        assert_eq!(
            registry.lifecycle_sequence()?,
            sequence,
            "bounded receipt retirement cannot rewind admission watermark"
        );
        Ok(())
    }
    #[test]
    fn accepted_stop_survives_reopen_replays_exactly_and_blocks_automatic_start() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let instance = Incarnation::from_bytes([1; 16]);
        let mut registry = ServiceRegistry::open(directory.path(), instance)?;
        let input = request(&mut registry, 1, LifecycleAction::Stop)?;
        let record = registry.begin_lifecycle(&input)?;
        assert!(registry.service_explicitly_stopped()?);
        assert_eq!(registry.begin_lifecycle(&input)?.id, record.id);
        let mut conflicting = input.clone();
        conflicting.action = LifecycleAction::Restart;
        assert!(registry.begin_lifecycle(&conflicting).is_err());
        assert!(
            registry
                .advance_lifecycle(&record, LifecyclePhase::Starting)
                .is_err()
        );
        assert!(registry.clear_service_stop().is_err());
        drop(registry);
        let mut registry =
            ServiceRegistry::open(directory.path(), Incarnation::from_bytes([9; 16]))?;
        let pending = registry.pending_lifecycle()?.unwrap();
        assert_eq!(pending.id, record.id);
        let completed = registry.advance_lifecycle(&pending, LifecyclePhase::Complete)?;
        assert_eq!(
            registry.begin_lifecycle(&input)?.phase,
            LifecyclePhase::Complete
        );
        assert_eq!(
            registry
                .advance_lifecycle(&completed, LifecyclePhase::Complete)?
                .id,
            record.id
        );
        assert!(registry.service_explicitly_stopped()?);
        registry.clear_service_stop()?;
        assert!(!registry.service_explicitly_stopped()?);
        Ok(())
    }
    /// The two settings are separate: a Stop and a start keep the choice, and
    /// the choice neither stops nor starts.
    #[test]
    fn keep_running_is_on_until_changed_and_is_independent_of_a_saved_stop() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let open =
            |byte| ServiceRegistry::open(directory.path(), Incarnation::from_bytes([byte; 16]));
        let mut registry = open(1)?;
        assert!(registry.keep_running()?);
        let off = KeepRunningChange {
            from: true,
            to: false,
        };
        registry.set_keep_running(off)?;
        assert!(!registry.keep_running()? && !registry.service_explicitly_stopped()?);
        assert_eq!(
            registry.set_keep_running(off).unwrap_err().to_string(),
            "settings_changed"
        );
        let stop = request(&mut registry, 1, LifecycleAction::Stop)?;
        let record = registry.begin_lifecycle(&stop)?;
        registry.advance_lifecycle(&record, LifecyclePhase::Complete)?;
        drop(registry);
        let mut registry = open(2)?;
        assert!(!registry.keep_running()? && registry.service_explicitly_stopped()?);
        registry.set_keep_running(KeepRunningChange {
            from: false,
            to: true,
        })?;
        assert!(registry.keep_running()? && registry.service_explicitly_stopped()?);
        registry.clear_service_stop()?;
        assert!(registry.keep_running()?);
        Ok(())
    }
    #[test]
    fn restart_phase_recovery_preserves_owner_and_prevents_overlapping_requests() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut registry =
            ServiceRegistry::open(directory.path(), Incarnation::from_bytes([1; 16]))?;
        let input = request(&mut registry, 1, LifecycleAction::Restart)?;
        let other = request(&mut registry, 2, LifecycleAction::Stop)?;
        let record = registry.begin_lifecycle(&input)?;
        assert!(registry.begin_lifecycle(&other).is_err());
        assert!(
            registry
                .advance_lifecycle(&record, LifecyclePhase::Complete)
                .is_err()
        );
        let starting = registry.advance_lifecycle(&record, LifecyclePhase::Starting)?;
        assert!(!registry.service_explicitly_stopped()?);
        drop(registry);
        let mut registry =
            ServiceRegistry::open(directory.path(), Incarnation::from_bytes([2; 16]))?;
        assert_eq!(
            registry.pending_lifecycle()?.unwrap().phase,
            LifecyclePhase::Starting
        );
        registry.advance_lifecycle(&starting, LifecyclePhase::Complete)?;
        registry.begin_lifecycle(&other)?;
        Ok(())
    }
    #[test]
    fn retired_lifecycle_keys_expire_without_repeating_old_work() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut registry =
            ServiceRegistry::open(directory.path(), Incarnation::from_bytes([1; 16]))?;
        let first = request(&mut registry, 0, LifecycleAction::Stop)?;
        for nonce in 0..70 {
            let input = request(&mut registry, nonce, LifecycleAction::Stop)?;
            let record = registry.begin_lifecycle(&input)?;
            registry.advance_lifecycle(&record, LifecyclePhase::Complete)?;
        }
        assert!(registry.lifecycle_record(&first)?.is_none());
        assert!(registry.begin_lifecycle(&first).is_err());
        let count: i64 =
            registry
                .connection
                .query_row("SELECT count(*) FROM service_lifecycle", [], |row| {
                    row.get(0)
                })?;
        assert!(count <= 64);
        Ok(())
    }
    #[test]
    fn missing_lifecycle_table_or_policy_row_is_not_recreated() -> Result<()> {
        for sql in [
            "DROP TABLE service_lifecycle",
            "DELETE FROM service_lifecycle_state",
        ] {
            let directory = tempfile::tempdir()?;
            let instance = Incarnation::from_bytes([1; 16]);
            let registry = ServiceRegistry::open(directory.path(), instance)?;
            registry.connection.execute_batch(sql)?;
            drop(registry);
            assert!(ServiceRegistry::open(directory.path(), instance).is_err());
        }
        Ok(())
    }
    /// The row can also vanish while the registry is open. No change of the stop
    /// policy may then report success, and the request leaves no receipt.
    #[test]
    fn a_policy_change_that_reaches_no_row_is_an_error() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let instance = Incarnation::from_bytes([1; 16]);
        let mut registry = ServiceRegistry::open(directory.path(), instance)?;
        let stop = request(&mut registry, 1, LifecycleAction::Stop)?;
        let restart = request(&mut registry, 2, LifecycleAction::Restart)?;
        registry
            .connection
            .execute("DELETE FROM service_lifecycle_state", [])?;
        assert!(registry.begin_lifecycle(&stop).is_err());
        assert!(registry.begin_lifecycle(&restart).is_err());
        assert!(registry.clear_service_stop().is_err());
        let receipts: i64 = (registry.connection).query_row(
            "SELECT count(*) FROM service_lifecycle",
            [],
            |row| row.get(0),
        )?;
        assert_eq!(receipts, 0);
        Ok(())
    }
    #[test]
    fn abandoning_recovery_preserves_stop_policy_and_never_replays_the_request() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut registry =
            ServiceRegistry::open(directory.path(), Incarnation::from_bytes([1; 16]))?;
        let input = request(&mut registry, 1, LifecycleAction::Restart)?;
        let record = registry.begin_lifecycle(&input)?;
        let starting = registry.advance_lifecycle(&record, LifecyclePhase::Starting)?;
        let abandoned = registry.advance_lifecycle(&starting, LifecyclePhase::Abandoned)?;
        assert!(registry.service_explicitly_stopped()?);
        assert!(registry.pending_lifecycle()?.is_none());
        assert_eq!(
            registry.begin_lifecycle(&input)?.phase,
            LifecyclePhase::Abandoned
        );
        assert!(
            registry
                .advance_lifecycle(&abandoned, LifecyclePhase::Starting)
                .is_err()
        );
        registry.clear_service_stop()?;
        assert!(!registry.service_explicitly_stopped()?);
        Ok(())
    }
}

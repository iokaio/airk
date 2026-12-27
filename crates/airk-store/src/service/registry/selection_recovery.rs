// SPDX-License-Identifier: Apache-2.0
//! Verify the same binding's catalog, job and inspection before repairing its selection.
use super::{ServiceRegistry, catalog, configuration, jobs, maintenance};
use crate::service::{
    ProjectLease,
    collection::{
        Collection, RecoveryPreferences, SelectionSettingsUnverified, empty_settings_digest,
    },
};
use airk_core::{
    identity::{Incarnation, Sha256Digest, framed_digest},
    service::{JobKind, JobOutcome, JobRecord, JobState, ProjectBinding, ProjectRegistration},
    service_configuration::ProjectConfiguration,
    service_inspection::{IndexState, InspectionFailure, InspectionObservation},
    service_maintenance::{ItemPhase, PlanError, PlanItem, PlanPhase, RepairOperation},
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;

#[derive(Debug)]
pub struct RebuildStorageMissing;
impl std::fmt::Display for RebuildStorageMissing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The stored index of this folder is missing, so AIRK did not rebuild it. Remove the folder, then add it again with a new name.")
    }
}
impl std::error::Error for RebuildStorageMissing {}

const REVIEW_PREFIX: &str = "rebuild_review_";

pub(super) fn is_review_witness(code: Option<&str>) -> bool {
    code.is_some_and(|code| code.starts_with(REVIEW_PREFIX))
}

fn recovery_slot(job: Sha256Digest) -> Incarnation {
    let digest = framed_digest(b"airk-rebuild-empty-slot/1", &[job.as_bytes()]);
    let mut slot = [0; 16];
    slot.copy_from_slice(&digest.as_bytes()[..16]);
    Incarnation::from_bytes(slot)
}

fn collection_path(registration: &ProjectRegistration) -> std::path::PathBuf {
    Path::new(&registration.data_root)
        .join("collections-1.4")
        .join(&registration.collection)
}

fn owned_plan_rebuild(
    db: &Connection,
    job: &JobRecord,
    engine: Sha256Digest,
) -> Result<Option<PlanItem>> {
    if job.kind != JobKind::Repair {
        return Ok(None);
    }
    let owners = maintenance::linked_items(db, job.id)?;
    let [(id, project, maintenance::PlanStep::Action)] = owners.as_slice() else {
        return Ok(None);
    };
    let plan = maintenance::plan(db, *id)?;
    let item = maintenance::item(db, *id, *project)?;
    Ok((plan.operation == RepairOperation::Rebuild
        && !plan.all_registered
        && plan.counts.selected == 1
        && plan.phase == PlanPhase::Running
        && !plan.paused
        && plan.engine == engine
        && *project == job.project
        && item.action == Some(RepairOperation::Rebuild)
        && matches!(item.phase, ItemPhase::ActionQueued | ItemPhase::Running)
        && item.action_job == Some(job.id)
        && is_review_witness(item.code.as_deref()))
    .then_some(item))
}

/// The preview commits to a saved inspection and current catalog settings.
/// Keep both evidence identities in the existing bounded plan item code so a
/// worker that resumes its own empty copy can still verify the source settings.
fn review_record_identity(
    db: &Connection,
    registration: &ProjectRegistration,
    observed: &InspectionObservation,
) -> Result<Incarnation> {
    let (roots, policy) = catalog::repair_selection_sources(db, registration.binding)?;
    let policy_id = policy
        .as_ref()
        .map(|policy| policy.policy.identity())
        .transpose()?;
    let inputs = serde_json::to_vec(&(
        observed.job,
        observed.snapshot.incarnation,
        observed.snapshot.publication,
        observed.snapshot.settings_digest,
        observed.snapshot.quota_policy_digest,
        roots,
        policy_id,
        latest_limits(db, registration.binding).map_err(|_| ()),
    ))?;
    let digest = framed_digest(b"airk-damaged-rebuild-review/1", &[&inputs]);
    digest.to_string()[..32].parse()
}

fn review_code(
    db: &Connection,
    registration: &ProjectRegistration,
    (kind, damage): (&str, Sha256Digest),
    observed: &InspectionObservation,
) -> Result<String> {
    let records = review_record_identity(db, registration, observed)?;
    Ok(format!(
        "{REVIEW_PREFIX}{kind}_{}_{records}",
        &damage.to_string()[..32]
    ))
}

fn has_waiting_configuration(db: &Connection, project: ProjectBinding) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM service_jobs WHERE project=?1
         AND state IN('pending','running') AND kind='configure')",
        [project.to_string()],
        |row| row.get(0),
    )
    .map_err(Into::into)
}

fn prove_missing_rebuild_settings(
    db: &Connection,
    registration: &ProjectRegistration,
    observed: &InspectionObservation,
    collection: Option<&Collection>,
) -> Result<()> {
    let (roots, policy) = catalog::repair_selection_sources(db, registration.binding)
        .context(RebuildStorageMissing)?;
    ensure!(
        observed.snapshot.settings_digest == Some(empty_settings_digest())
            && policy.is_none()
            && collection.is_none_or(|collection| collection.required_source_policy().is_none())
            && matches!(roots.as_slice(), [root] if root.owner && root.canonical_path == registration.root && root.aliases.is_empty())
            && latest_limits(db, registration.binding).is_ok_and(|limits| limits.is_none()),
        RebuildStorageMissing
    );
    Ok(())
}

impl ServiceRegistry {
    /// Setup labels a missing index rebuildable only with the same proof as
    /// the worker. This observation claims no job and touches no saved files.
    pub(super) fn can_restore_missing_index(&self, registration: &ProjectRegistration) -> bool {
        (|| -> Result<()> {
            ensure!(
                !has_waiting_configuration(&self.connection, registration.binding)?,
                SelectionSettingsUnverified("waiting folder change")
            );
            let observed = self
                .inspection(registration.binding)?
                .context(RebuildStorageMissing)?;
            let directory = collection_path(registration);
            let collection = crate::store_fs::exists(&directory.join("service-owner.json"))?
                .then(|| {
                    Collection::existing(
                        Path::new(&registration.data_root),
                        &registration.root,
                        &registration.collection,
                    )
                })
                .transpose()?;
            prove_missing_rebuild_settings(
                &self.connection,
                registration,
                &observed,
                collection.as_ref(),
            )
        })()
        .is_ok()
    }

    /// Owner status can describe the newest rebuild's saved outcome when its
    /// index cannot be opened. The source wait owns no failure receipt.
    pub fn rebuild_status_reason(&self, project: ProjectBinding) -> Result<Option<(String, bool)>> {
        let waiting: bool = self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM service_job_recovery r
             JOIN service_jobs j ON j.id=r.job JOIN projects p ON p.binding=j.project
             WHERE j.project=?1 AND p.registered=1 AND p.paused=0 AND j.kind IN('rebuild','repair')
               AND j.state='pending' AND r.waiting=1 AND r.reason='source_unavailable')",
            [project.to_string()],
            |row| row.get(0),
        )?;
        if waiting {
            return Ok(Some(("source_unavailable".into(), true)));
        }
        let outcome: Option<Vec<u8>> = self.connection.query_row(
            "SELECT substr(j.outcome,1,2049) FROM service_jobs j
             JOIN projects p ON p.binding=j.project
             WHERE j.project=?1 AND p.registered=1 AND j.kind IN('index','reconcile','rebuild','repair')
             ORDER BY j.seq DESC LIMIT 1",
            [project.to_string()],
            |row| row.get::<_, Option<Vec<u8>>>(0),
        ).optional()?.flatten();
        let Some(bytes) = outcome else {
            return Ok(None);
        };
        ensure!(bytes.len() <= 2048, "oversized rebuild outcome");
        let JobOutcome::Failed { code } = serde_json::from_slice(&bytes)? else {
            return Ok(None);
        };
        Ok(airk_core::service::rebuild_failure_message(&code)
            .is_some()
            .then_some((code, false)))
    }

    /// Resolve only a selected, explicit Rebuild's preview from recorded
    /// evidence of damage. Ordinary PlanInspect dispatch still opens its index.
    pub(super) fn preview_damaged_rebuild(
        &mut self,
        plan: Sha256Digest,
        mut member: PlanItem,
        now_ms: u64,
    ) -> Result<bool> {
        if self
            .catalog_state()?
            .is_none_or(|state| state.authority_contract != 1)
        {
            return Ok(false);
        }
        let Some(index) = self.catalog_index_for_binding(member.project)? else {
            return Ok(false);
        };
        let Some(mut observed) = self.inspection(member.project)? else {
            return Ok(false);
        };
        if observed.snapshot.settings_digest.is_none() {
            return Ok(false);
        }
        let registration = index.backing;
        let damage = if Collection::missing_rebuild_storage(&registration)? {
            ("storage_missing", registration.binding)
        } else {
            let collection = Collection::existing(
                Path::new(&registration.data_root),
                &registration.root,
                &registration.collection,
            )?;
            let observed = collection.selection_damage_witness(None);
            match observed {
                Ok(Some(damage)) => damage,
                Err(error)
                    if error
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|cause| cause.kind() == std::io::ErrorKind::NotFound)
                        && collection
                            .incomplete_empty_initialization(None)
                            .unwrap_or(false) =>
                {
                    ("storage_missing", registration.binding)
                }
                // Healthy, held and other formats use the existing plan path.
                Ok(None) | Err(_) => return Ok(false),
            }
        };
        let tx = super::RegistryWrite::begin(&mut self.connection, "preview_damaged_rebuild")?;
        let current = maintenance::plan(&tx, plan)?;
        if current.phase != PlanPhase::Planning
            || current.paused
            || maintenance::item(&tx, plan, member.project)?.phase != ItemPhase::Unobserved
        {
            return Ok(false);
        }
        let code = match review_code(&tx, &registration, damage, &observed) {
            Ok(code) => code,
            Err(error) => match error.downcast_ref::<SelectionSettingsUnverified>() {
                Some(settings) => {
                    member.phase = ItemPhase::Skipped;
                    member.code = Some(settings_refusal_code(settings).into());
                    maintenance::save_item(&tx, plan, &member)?;
                    maintenance::finalize_preview(&tx, plan, now_ms)?;
                    tx.commit()?;
                    return Ok(true);
                }
                None => return Err(error),
            },
        };
        observed.snapshot.index_state = IndexState::Unavailable;
        observed.snapshot.failure = Some(InspectionFailure::IndexObservationFailed);
        observed.snapshot.indexed_files = None;
        observed.snapshot.storage = None;
        member.inspection = Some(observed);
        member.action = Some(RepairOperation::Rebuild);
        member.availability = RepairOperation::Rebuild.availability();
        member.phase = ItemPhase::Ready;
        member.code = Some(code);
        maintenance::save_item(&tx, plan, &member)?;
        maintenance::finalize_preview(&tx, plan, now_ms)?;
        tx.commit()?;
        Ok(true)
    }

    /// Give a live owner's first accepted rebuild attempt to the startup
    /// recovery gate. The claimed attempt stays counted to bound this handoff.
    pub fn requeue_damaged_selection_rebuild(
        &mut self,
        lease: &ProjectLease,
        id: Sha256Digest,
        service: Incarnation,
        engine: Sha256Digest,
    ) -> Result<bool> {
        let tx =
            super::RegistryWrite::begin(&mut self.connection, "requeue_damaged_selection_rebuild")?;
        let epoch = jobs::worker_epoch(&tx, &self.root, lease)?;
        let job = jobs::record(&tx, id)?;
        if job.project != lease.binding
            || job.fencing_generation != epoch
            || job.state != JobState::Running
            || job.attempts != 1
        {
            return Ok(false);
        }
        let explicit = job.kind == JobKind::Rebuild
            && tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM service_requests WHERE job=?1 AND caller<>?2)",
                params![id.to_string(), service.to_string()],
                |row| row.get::<_, bool>(0),
            )?;
        if !explicit && owned_plan_rebuild(&tx, &job, engine)?.is_none() {
            return Ok(false);
        }
        let queued = tx.execute(
            "UPDATE service_jobs SET state='pending'
             WHERE id=?1 AND state='running'
               AND NOT EXISTS(SELECT 1 FROM service_job_cancellation WHERE job=?1)
               AND EXISTS(SELECT 1 FROM projects WHERE binding=?2 AND registered=1 AND paused=0)",
            params![id.to_string(), lease.binding.to_string()],
        )? == 1;
        tx.commit()?;
        Ok(queued)
    }

    /// A later startup can retry the ordinary opening after a successful repair.
    /// The transaction fences concurrent saved source/settings changes through
    /// the bounded metadata replacement. No source or index scan runs here.
    pub fn recover_waiting_rebuild_selection(
        &mut self,
        lease: &ProjectLease,
        registration: &ProjectRegistration,
        service: Incarnation,
        engine: Sha256Digest,
        encode_limits: impl FnOnce(&ProjectRegistration, serde_json::Value) -> Result<Vec<u8>>,
    ) -> Result<Option<(Sha256Digest, Incarnation)>> {
        let mut selected = None;
        for job in self.waiting_rebuild_jobs(registration.binding)? {
            let planned = owned_plan_rebuild(&self.connection, &job, engine)?;
            let explicit =
                job.kind == JobKind::Rebuild && self.explicitly_requested(job.id, service)?;
            if explicit || planned.is_some() {
                selected = Some((job, planned));
                break;
            }
        }
        let Some((job, planned)) = selected else {
            return Ok(None);
        };
        let data_root = Path::new(&registration.data_root);
        let directory = collection_path(registration);
        let observed = self.inspection(registration.binding)?;
        let fresh_slot = recovery_slot(job.id);
        let empty_storage = Collection::missing_rebuild_storage(registration)?;
        let collection = crate::store_fs::exists(&directory.join("service-owner.json"))?
            .then(|| Collection::existing(data_root, &registration.root, &registration.collection))
            .transpose()?;
        let incomplete = if empty_storage {
            true
        } else {
            collection
                .as_ref()
                .context("service collection owner missing")?
                .incomplete_empty_initialization(Some(fresh_slot))?
        };
        if incomplete {
            if planned.is_none()
                && observed
                    .as_ref()
                    .is_none_or(|seen| seen.snapshot.publication.is_none())
            {
                return Ok(None);
            }
            let restored = (|| -> Result<Option<(Sha256Digest, Incarnation)>> {
                let tx = self
                    .connection
                    .transaction_with_behavior(TransactionBehavior::Immediate)?;
                jobs::worker_epoch(&tx, &self.root, lease)?;
                ensure!(
                    current_rebuild(&tx, lease, &job, service, engine)?,
                    PlanError::Stale
                );
                let observed = observed.as_ref().context(RebuildStorageMissing)?;
                ensure!(
                    !has_waiting_configuration(&tx, registration.binding)?,
                    SelectionSettingsUnverified("waiting folder change")
                );
                if let Some(planned) = &planned {
                    let damage = ("storage_missing", registration.binding);
                    ensure!(
                        planned.code.as_deref()
                            == Some(&review_code(&tx, registration, damage, observed)?),
                        PlanError::Stale
                    );
                }
                prove_missing_rebuild_settings(&tx, registration, observed, collection.as_ref())?;
                // No preferences need to be written after initialization in
                // this case. A restart may use the same empty copy.
                let initialize = if empty_storage {
                    Collection::initialize_missing_rebuild
                } else {
                    Collection::initialize
                };
                initialize(
                    data_root,
                    &registration.root,
                    &registration.collection,
                    fresh_slot,
                )?;
                tx.commit()?;
                Ok(Some((job.id, fresh_slot)))
            })();
            if let Err(error) = &restored {
                let code = if error.is::<PlanError>() {
                    "maintenance_plan_stale"
                } else if let Some(settings) = error.downcast_ref::<SelectionSettingsUnverified>() {
                    settings_refusal_code(settings)
                } else if error.is::<RebuildStorageMissing>() {
                    "rebuild_index_storage_missing"
                } else {
                    return restored;
                };
                self.refuse_rebuild_start(lease, &job, code)?;
            }
            return restored;
        }
        let collection = collection.context("collection disappeared during rebuild admission")?;
        let damage = collection.selection_damage_witness(Some(fresh_slot))?;
        if damage.is_none() && planned.is_none() {
            let prepared = if let Some(expected) = observed
                .as_ref()
                .and_then(|seen| seen.snapshot.settings_digest)
            {
                collection.recovered_selection_matches(fresh_slot, expected)?
            } else {
                false
            };
            return Ok(prepared.then_some((job.id, fresh_slot)));
        }
        let attempted = (|| -> Result<Option<(Sha256Digest, Incarnation)>> {
            let tx = self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)?;
            jobs::worker_epoch(&tx, &self.root, lease)?;
            ensure!(
                lease.binding == registration.binding
                    && current_rebuild(&tx, lease, &job, service, engine)?,
                "explicit rebuild is no longer eligible"
            );
            let observed = observed.ok_or(SelectionSettingsUnverified("inspection record"))?;
            let expected = observed
                .snapshot
                .settings_digest
                .ok_or(SelectionSettingsUnverified("saved settings checksum"))?;

            ensure!(
                !has_waiting_configuration(&tx, registration.binding)?,
                SelectionSettingsUnverified("waiting folder change")
            );
            let (roots, policy) = catalog::repair_selection_sources(&tx, registration.binding)?;
            let capsule = crate::current::policy_capsule::PolicyCapsule::load(&directory)
                .map_err(|_| SelectionSettingsUnverified("exclusions"))?;
            let consistent = match (policy, capsule) {
                (Some(policy), Some(capsule)) => {
                    capsule
                        .validate_registration(registration)
                        .map_err(|_| SelectionSettingsUnverified("exclusions"))?;
                    matches!((&policy.application, &capsule.application), (Some(saved), Some(retained))
                        if saved.operation_id == retained.operation_id && saved.policy_digest == retained.policy_digest)
                        && capsule.policy == policy.policy
                        && capsule.operation_id == policy.operation_id
                        && collection
                            .required_source_policy()
                            .is_some_and(|reference| {
                                policy
                                    .policy
                                    .identity()
                                    .is_ok_and(|digest| reference.digest == digest)
                            })
                }
                (None, None) => collection.required_source_policy().is_none(),
                _ => false,
            };
            ensure!(consistent, SelectionSettingsUnverified("exclusions"));

            let aliases: std::collections::BTreeMap<_, _> = roots
                .into_iter()
                .flat_map(|root| {
                    root.aliases
                        .into_iter()
                        .map(move |alias| (alias, root.canonical_path.clone()))
                })
                .collect();
            let roots = crate::roots::RootConfig::initial_saved_adoption_bytes(
                &registration.root,
                &aliases,
            )?;
            if let Some(planned) = &planned {
                let guard = planned
                    .code
                    .as_deref()
                    .context("missing rebuild review witness")?;
                if let Some(damage) = damage {
                    ensure!(
                        review_code(&tx, registration, damage, &observed)? == guard,
                        PlanError::Stale
                    );
                } else {
                    let reviewed = planned
                        .inspection
                        .as_ref()
                        .context("missing rebuild inspection")?;
                    let records = review_record_identity(&tx, registration, reviewed)?;
                    let saved = reviewed
                        .snapshot
                        .settings_digest
                        .context("missing reviewed settings")?;
                    ensure!(
                        guard.ends_with(&format!("_{records}"))
                            && collection.recovered_selection_matches(fresh_slot, saved)?,
                        PlanError::Stale
                    );
                    tx.commit()?;
                    return Ok(Some((job.id, fresh_slot)));
                }
            }
            collection.repair_damaged_selection(
                fresh_slot,
                observed.snapshot.incarnation,
                expected,
                Some(&roots),
                || {
                    let limits = latest_limits(&tx, registration.binding)
                        .and_then(|limits| {
                            limits
                                .map(|value| encode_limits(registration, value))
                                .transpose()
                        })
                        .map_err(|_| SelectionSettingsUnverified("scan limits"))?;
                    let preferences = RecoveryPreferences {
                        roots: Some(roots.clone()),
                        scan_limits: limits,
                        generated_files: None,
                    };
                    Ok(Some(
                        preferences
                            .recognize_saved_encoding(&collection, expected, aliases.is_empty())
                            .map_err(|_| SelectionSettingsUnverified("the saved settings files"))?,
                    ))
                },
            )?;
            tx.commit()?;
            Ok(Some((job.id, fresh_slot)))
        })();
        if let Err(error) = &attempted {
            if let Some(settings) = error.downcast_ref::<SelectionSettingsUnverified>() {
                self.refuse_rebuild_start(lease, &job, settings_refusal_code(settings))?;
            } else if error.is::<PlanError>() {
                self.refuse_rebuild_start(lease, &job, "maintenance_plan_stale")?;
            }
        }
        attempted
    }

    fn refuse_rebuild_start(
        &mut self,
        lease: &ProjectLease,
        job: &JobRecord,
        code: &str,
    ) -> Result<()> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        jobs::worker_epoch(&tx, &self.root, lease)?;
        let encoded = serde_json::to_vec(&JobOutcome::Failed { code: code.into() })?;
        tx.execute(
            "UPDATE service_jobs SET state='failed',outcome=?1
             WHERE id=?2 AND project=?3 AND kind=?4 AND state='pending'",
            params![
                encoded,
                job.id.to_string(),
                lease.binding.to_string(),
                job.kind.code()
            ],
        )?;
        if job.kind == JobKind::Repair {
            maintenance::job_completed(&tx, job.id, maintenance::clock_ms()?, None)?;
        }
        tx.commit()?;
        Ok(())
    }
}

fn current_rebuild(
    db: &Connection,
    lease: &ProjectLease,
    candidate: &JobRecord,
    service: Incarnation,
    engine: Sha256Digest,
) -> Result<bool> {
    let job = jobs::record(db, candidate.id)?;
    if job.project != lease.binding || job.state != JobState::Pending {
        return Ok(false);
    }
    let allowed = db.query_row(
        "SELECT registered=1 AND paused=0 FROM projects WHERE binding=?1",
        [lease.binding.to_string()],
        |row| row.get::<_, bool>(0),
    )?;
    Ok(allowed
        && match job.kind {
            JobKind::Repair => owned_plan_rebuild(db, &job, engine)?.is_some(),
            JobKind::Rebuild => db.query_row(
                "SELECT EXISTS(SELECT 1 FROM service_requests WHERE job=?1 AND caller<>?2)",
                params![job.id.to_string(), service.to_string()],
                |row| row.get(0),
            )?,
            _ => false,
        })
}

fn settings_refusal_code(settings: &SelectionSettingsUnverified) -> &'static str {
    match settings.0 {
        "source folders" => "rebuild_source_folders_unverified",
        "exclusions" => "rebuild_exclusions_unverified",
        "waiting folder change" => "rebuild_folder_change_unverified",
        "scan limits" => "rebuild_scan_limits_unverified",
        "inspection record" | "saved settings checksum" => "rebuild_inspection_unverified",
        _ => "rebuild_settings_unverified",
    }
}

fn latest_limits(db: &Connection, project: ProjectBinding) -> Result<Option<serde_json::Value>> {
    let id: Option<String> = db
        .query_row(
            "SELECT j.id FROM service_jobs j JOIN service_configuration c ON c.job=j.id
         WHERE j.project=?1 AND j.kind='configure' AND j.state='succeeded'
           AND json_extract(CAST(c.payload AS TEXT),'$.request.configuration.operation')
                IN ('scan_limits','reset_scan_limits')
         ORDER BY j.seq DESC LIMIT 1",
            [project.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let Some(id) = id else { return Ok(None) };
    let id = id.parse()?;
    let work = configuration::work(db, id)?.context("saved limits request disappeared")?;
    match work.request.configuration {
        ProjectConfiguration::ScanLimits { .. } => Ok(Some(
            configuration::result(db, id)?.ok_or(SelectionSettingsUnverified("scan limits"))?,
        )),
        ProjectConfiguration::ResetScanLimits => Ok(None),
        _ => Err(SelectionSettingsUnverified("scan limits").into()),
    }
}

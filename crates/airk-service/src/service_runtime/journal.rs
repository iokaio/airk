// SPDX-License-Identifier: Apache-2.0
//! M5-M8 (split step 3c.3b; contracts §2.4): the request journal behind the
//! service. The journal's owner, `airk_host::request_journal`, keeps its file
//! format, lock and limits; these handlers only answer over I1.
use airk_core::{
    identity::Incarnation,
    service::{ControlMethod, ControlResponse, PendingClientRequest, RequestKey},
};
use std::path::Path;

fn unavailable(code: &str) -> ControlResponse {
    ControlResponse::Failure { code: code.into() }
}

pub(super) fn prepare(
    control: &Path,
    caller: Incarnation,
    key: RequestKey,
    request: ControlMethod,
) -> ControlResponse {
    airk_host::request_journal::prepare_keyed(control, caller, &key, request)
        .unwrap_or_else(|_| unavailable("client_request_journal_unavailable"))
}

pub(super) fn list(control: &Path) -> ControlResponse {
    match airk_host::request_journal::list(control) {
        Ok(pending) => ControlResponse::ClientRequests {
            pending: pending
                .into_iter()
                .map(|entry| PendingClientRequest {
                    nonce: entry.nonce,
                    project: entry.project,
                    kind: entry.kind,
                })
                .collect(),
            capacity: airk_host::request_journal::CAPACITY,
        },
        Err(_) => unavailable("client_request_journal_unavailable"),
    }
}

/// M7: the saved request with its exact key, sent as `airk` sent it.
async fn send_saved_with<F, Fut>(
    control: &Path,
    nonce: Incarnation,
    dispatch: F,
) -> anyhow::Result<ControlResponse>
where
    F: FnOnce(std::path::PathBuf, ControlMethod) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<ControlResponse>>,
{
    let (control, request, project, kind) = airk_host::request_journal::saved(control, nonce)?;
    let response = dispatch(control, request).await?;
    airk_host::request_journal::check_receipt(&response, project, kind)?;
    Ok(response)
}

async fn submit_with<F, Fut>(control: &Path, nonce: Incarnation, dispatch: F) -> ControlResponse
where
    F: FnOnce(std::path::PathBuf, ControlMethod) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<ControlResponse>>,
{
    match send_saved_with(control, nonce, dispatch).await {
        Ok(response @ (ControlResponse::Job { .. } | ControlResponse::Failure { .. })) => response,
        Ok(_) => unavailable("service_request_outcome_unknown"),
        Err(_) => unavailable("client_request_unavailable"),
    }
}

pub(super) async fn submit(control: &Path, nonce: Incarnation) -> ControlResponse {
    submit_with(control, nonce, |control, request| async move {
        airk_frontend::console_client::request(&control, request).await
    })
    .await
}

pub(super) fn forget(control: &Path, nonce: Incarnation) -> ControlResponse {
    match airk_host::request_journal::forget_existed(control, nonce) {
        Ok(existed) => ControlResponse::ClientRequestForgotten { nonce, existed },
        Err(_) => unavailable("client_request_journal_unavailable"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service_management::Management;
    use airk_core::{
        catalog_fences::{FencePlan, FencePreparation, WorkerDrainObligation},
        catalog_management::{CatalogOperation, CatalogRequest, catalog_operation_id},
        catalog_policy::SourcePolicyApplyReport,
        identity::{RevisionToken, Sha256Digest},
        index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, ScopeAtom},
        service::{JobKind, JobOutcome, JobRecord, JobState, ProjectRegistration},
        service_configuration::{ConfigurationRequest, ProjectConfiguration},
        service_progress::JobWork,
        source_policy::{PolicyChange, SourcePolicy, SourceRoot},
    };
    use airk_store::service::{
        ProjectLease, ServiceLease,
        registry::{CommittedScan, ServiceRegistry},
    };
    use std::sync::Arc;

    fn start_management(
        control: &Path,
        instance: Incarnation,
    ) -> anyhow::Result<(
        Management,
        airk_supervisor::source_supervisor::SourceSupervisor,
    )> {
        let lease = Arc::new(ServiceLease::acquire(control)?);
        let (log, _logs) = airk_host::service_logs::Log::start(control.to_path_buf(), instance);
        let sources = airk_supervisor::source_supervisor::SourceSupervisor::start(
            control.to_path_buf(),
            instance,
            log.clone(),
        )?;
        let management = Management::start_with_catalog(
            control.to_path_buf(),
            instance,
            sources.wake_handle(),
            log,
            lease,
            None,
            None,
        )?;
        Ok((management, sources))
    }

    fn apply_policy(
        registry: &mut ServiceRegistry,
        index_id: IndexId,
        binding: Sha256Digest,
        request: &CatalogRequest,
        fence_seed: u8,
    ) -> anyhow::Result<()> {
        let digest = registry.catalog_preview(request)?.identity()?;
        let plan = FencePlan::new(Incarnation::from_bytes([fence_seed; 16]), 1, vec![])?
            .with_worker_obligation(WorkerDrainObligation {
                index_id,
                backing: binding,
                workers: vec![],
                providers: vec![],
            })?;
        let FencePreparation::Prepared(intent) =
            registry.catalog_prepare_fence(request, digest, &plan)?
        else {
            anyhow::bail!("expected prepared fence");
        };
        registry.catalog_record_fence_confirmations(
            request.caller,
            &request.key,
            intent.prepared_digest,
            &[],
        )?;
        registry.catalog_apply_fenced(request, digest, intent.prepared_digest)?;
        Ok(())
    }

    fn fail_policy_job_three_times(
        control: &Path,
        registry: &mut ServiceRegistry,
        binding: Sha256Digest,
        job_id: Sha256Digest,
    ) -> anyhow::Result<()> {
        for _ in 1..=3 {
            let mut lease = ProjectLease::acquire(control, binding)?;
            registry.admit_worker(&mut lease)?;
            registry
                .claim_job_id(&lease, job_id)?
                .ok_or_else(|| anyhow::anyhow!("expected to claim policy job"))?;
            drop(lease);
            let mut next = ProjectLease::acquire(control, binding)?;
            registry.admit_worker(&mut next)?;
            registry.recover_committed_jobs(&next, None, CommittedScan::Read(None))?;
        }
        assert_eq!(registry.job(job_id)?.state, JobState::Failed);
        Ok(())
    }

    #[tokio::test]
    async fn refresh_journal_resumes_failed_exclusion_for_trim_and_last_rule_unblock_and_replays_across_reopen()
    -> anyhow::Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let base = owner.path().canonicalize()?;
        let control = base.join("control");
        let source = base.join("source");
        let data = base.join("data");
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&data)?;
        std::fs::write(source.join("private.rs"), "pub struct Secret;\n")?;
        crate::local_ipc::prepare_root(&control)?;

        let instance = Incarnation::from_bytes([210; 16]);
        drop(airk_host::catalog_test_fixture::authority_one(
            &control, instance,
        )?);
        let (index_id, binding, ns, epoch, trim_policy, rule_id, source_revision) = {
            let lease = ServiceLease::acquire(&control)?;
            let mut registry = ServiceRegistry::open_for_service(&lease, instance)?;
            registry.record_service_instance(&lease, instance)?;
            let folder = airk_host::catalog_test_fixture::empty_folder(&mut registry, &base, 81)?;
            let index_id = folder.index_id;
            let root_id = folder.source_ids[0];
            let sql = rusqlite::Connection::open(control.join("service-1.4.sqlite3"))?;
            let (binding_str, collection, source_rev_u64): (String, String, u64) = sql.query_row(
                "SELECT active_registration, collection, source_revision FROM index_definitions WHERE id=?1",
                [index_id.to_string()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get::<_, i64>(2)? as u64)),
            )?;
            let source_revision = CatalogRevision::try_from(source_rev_u64)?;
            let binding: airk_core::service::ProjectBinding = binding_str.parse()?;
            let root_str = registry.get(binding)?.registration.root;
            std::fs::write(
                std::path::Path::new(&root_str).join("private.rs"),
                "pub struct Secret;\n",
            )?;
            let rule_id = DenyId::from_identity(Incarnation::from_bytes([213; 16]));
            let selector = ScopeAtom {
                source_root_id: root_id,
                kind: PathScope::Exact,
                path: "private.rs".into(),
            };
            let (ns, epoch) = registry.saved_request_epoch()?;
            let catalog_rev = registry.catalog_state()?.unwrap().revision;
            let caller = Incarnation::from_bytes([214; 16]);
            let key = RequestKey {
                namespace: ns,
                epoch,
                nonce: Incarnation::from_bytes([215; 16]),
            };
            let op_id = catalog_operation_id(caller, &key)?;
            let policy = SourcePolicy {
                schema: airk_core::source_policy::POLICY_SCHEMA.into(),
                index_id,
                owner_binding: binding,
                namespace: "collections-1.4".into(),
                collection,
                epoch: CatalogRevision::INITIAL,
                roots: vec![SourceRoot {
                    id: root_id,
                    canonical_path: root_str,
                    aliases: Vec::new(),
                    owner: true,
                }],
                positive_includes: None,
                denies: vec![airk_core::source_policy::DenyRule {
                    rule_id,
                    source_root_id: root_id,
                    kind: PathScope::Exact,
                    path: "private.rs".into(),
                    reason: airk_core::source_policy::DenyReason::Trim,
                    created_epoch: CatalogRevision::INITIAL,
                    size: None,
                }],
                generated_files: None,
            };
            let req = CatalogRequest {
                caller,
                key,
                expected_catalog_revision: catalog_rev,
                operation: CatalogOperation::ChangeIndexPolicy {
                    id: index_id,
                    expected_source_revision: source_revision,
                    expected_policy_epoch: 0,
                    expected_policy_digest: None,
                    change: PolicyChange::Trim { rule_id, selector },
                    engine_identity: Sha256Digest::from_bytes([216; 32]),
                    configuration: Box::new(ConfigurationRequest {
                        prepare: false,
                        incarnation: ns,
                        settings: binding,
                        configuration: ProjectConfiguration::ApplySourcePolicy {
                            policy: Box::new(policy.clone()),
                            operation_id: op_id,
                        },
                    }),
                },
            };
            apply_policy(&mut registry, index_id, binding, &req, 217)?;
            let failed_job = registry.catalog_policy_status(index_id)?.unwrap().job;
            fail_policy_job_three_times(&control, &mut registry, binding, failed_job)?;
            (
                index_id,
                binding,
                ns,
                epoch,
                policy,
                rule_id,
                source_revision,
            )
        };

        // --- Case 1: Listed exclusion (Trim), saved Index request through journal ---
        let caller1 = Incarnation::from_bytes([220; 16]);
        let key1 = RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([221; 16]),
        };
        let prep1 = prepare(
            &control,
            caller1,
            key1.clone(),
            ControlMethod::Enqueue {
                project: binding,
                caller: caller1,
                key: key1.clone(),
                kind: JobKind::Index,
            },
        );
        assert!(
            matches!(prep1, ControlResponse::ClientRequestPrepared { nonce, kind: JobKind::Index, duplicate: false, .. } if nonce == key1.nonce),
            "prepare Index failed: {}",
            serde_json::to_string(&prep1)?
        );

        let first_job = {
            let (management, _sources) = start_management(&control, instance)?;
            let resp = submit_with(&control, key1.nonce, |_ctrl, req| async {
                Ok(management.request(req).await)
            })
            .await;
            let ControlResponse::Job { job } = resp else {
                panic!(
                    "expected resumed Configure exclusion job receipt from journal submit, got {}",
                    serde_json::to_string(&resp)?
                );
            };
            assert_eq!(job.project, binding);
            assert_eq!(job.kind, JobKind::Configure);
            assert_eq!(job.work, Some(JobWork::ApplyingExclusion));
            assert_eq!(job.can_stop, Some(false));
            assert_eq!(job.state, JobState::Pending);
            job
        };

        // First reply lost -> reopen service -> submit same nonce again -> same single job!
        let (management, _sources) = start_management(&control, instance)?;
        let replayed = submit_with(&control, key1.nonce, |_ctrl, req| async {
            Ok(management.request(req).await)
        })
        .await;
        let ControlResponse::Job { job: replayed_job } = replayed else {
            panic!(
                "expected same resumed job on replay after reopen, got {}",
                serde_json::to_string(&replayed)?
            );
        };
        assert_eq!(replayed_job.id, first_job.id);
        assert_eq!(replayed_job.kind, JobKind::Configure);
        assert_eq!(replayed_job.work, Some(JobWork::ApplyingExclusion));
        assert!(matches!(
            forget(&control, key1.nonce),
            ControlResponse::ClientRequestForgotten { existed: true, .. }
        ));

        // Second caller with another key while retry is WAITING -> refused, no second job.
        let caller2 = Incarnation::from_bytes([222; 16]);
        let key2 = RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([223; 16]),
        };
        assert!(matches!(
            prepare(
                &control,
                caller2,
                key2.clone(),
                ControlMethod::Enqueue {
                    project: binding,
                    caller: caller2,
                    key: key2.clone(),
                    kind: JobKind::Index,
                },
            ),
            ControlResponse::ClientRequestPrepared { .. }
        ));
        let while_waiting = submit_with(&control, key2.nonce, |_ctrl, req| async {
            Ok(management.request(req).await)
        })
        .await;
        assert!(
            matches!(&while_waiting, ControlResponse::Failure { code } if code == "invalid_registry_request"),
            "second caller while exclusion retry waits must be refused, got {}",
            serde_json::to_string(&while_waiting)?
        );
        let _ = forget(&control, key2.nonce);
        assert_eq!(
            ServiceRegistry::open_saved(&control)?
                .catalog_policy_status(index_id)?
                .unwrap()
                .job,
            first_job.id
        );

        // Claim the resumed job so it is RUNNING -> another caller is also refused, no second job.
        let mut running_lease = ProjectLease::acquire(&control, binding)?;
        {
            let mut reg = ServiceRegistry::open(&control, instance)?;
            reg.admit_worker(&mut running_lease)?;
            assert!(reg.claim_job_id(&running_lease, first_job.id)?.is_some());
        }
        let caller3 = Incarnation::from_bytes([224; 16]);
        let key3 = RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([225; 16]),
        };
        assert!(matches!(
            prepare(
                &control,
                caller3,
                key3.clone(),
                ControlMethod::Enqueue {
                    project: binding,
                    caller: caller3,
                    key: key3.clone(),
                    kind: JobKind::Index,
                },
            ),
            ControlResponse::ClientRequestPrepared { .. }
        ));
        let while_running = submit_with(&control, key3.nonce, |_ctrl, req| async {
            Ok(management.request(req).await)
        })
        .await;
        assert!(
            matches!(&while_running, ControlResponse::Failure { code } if code == "invalid_registry_request"),
            "second caller while exclusion retry runs must be refused, got {}",
            serde_json::to_string(&while_running)?
        );
        let _ = forget(&control, key3.nonce);

        // Apply the resumed Trim exclusion -> ordinary Index refresh succeeds!
        {
            let mut reg = ServiceRegistry::open(&control, instance)?;
            let snap = reg.catalog_policy_status(index_id)?.unwrap();
            let report = SourcePolicyApplyReport {
                observed_unix_ms: 100,
                policy_digest: snap.policy.identity()?,
                operation_id: snap.operation_id,
                no_index: false,
                removal_publication: Some(RevisionToken {
                    incarnation: Incarnation::from_bytes([226; 16]),
                    generation: 1,
                    revision: Sha256Digest::from_bytes([227; 32]),
                }),
                removed_artifacts: 1,
                physical_cleanup_pending: false,
                reclaimed_files: 1,
                reclaimed_bytes: Some(20),
                cleanup_error: None,
                retired_components: Vec::new(),
            };
            reg.record_configuration_result(
                &running_lease,
                first_job.id,
                &serde_json::to_value(&report)?,
            )?;
            reg.complete_job(
                &running_lease,
                first_job.id,
                JobOutcome::Succeeded { revision: None },
            )?;
            reg.catalog_record_policy_job(index_id, snap.operation_id)?;
        }
        drop(running_lease);

        let caller4 = Incarnation::from_bytes([228; 16]);
        let key4 = RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([229; 16]),
        };
        assert!(matches!(
            prepare(
                &control,
                caller4,
                key4.clone(),
                ControlMethod::Enqueue {
                    project: binding,
                    caller: caller4,
                    key: key4.clone(),
                    kind: JobKind::Index,
                },
            ),
            ControlResponse::ClientRequestPrepared { .. }
        ));
        let after_applied = submit_with(&control, key4.nonce, |_ctrl, req| async {
            Ok(management.request(req).await)
        })
        .await;
        let ControlResponse::Job { job: ordinary } = after_applied else {
            panic!(
                "expected ordinary Index job after exclusion applied, got {}",
                serde_json::to_string(&after_applied)?
            );
        };
        assert_eq!(ordinary.kind, JobKind::Index);
        assert_eq!(ordinary.work, Some(JobWork::Indexing));
        let _ = forget(&control, key4.nonce);
        // Cancel the ordinary Index job so Case 2 starts clean.
        let _ = management
            .request(ControlMethod::CancelPending { id: ordinary.id })
            .await;
        drop(management);
        drop(_sources);

        // --- Case 2: Removal of the last exclusion (Unblock), saved Reconcile request ---
        {
            let mut reg = ServiceRegistry::open(&control, instance)?;
            let current = reg.catalog_policy_status(index_id)?.unwrap();
            let catalog_rev = reg.catalog_state()?.unwrap().revision;
            let unblock_policy = trim_policy
                .preview_change(
                    current.policy.identity()?,
                    PolicyChange::Unblock { rule_id },
                )?
                .after;
            assert!(unblock_policy.denies.is_empty());
            let caller = Incarnation::from_bytes([230; 16]);
            let key = RequestKey {
                namespace: ns,
                epoch,
                nonce: Incarnation::from_bytes([231; 16]),
            };
            let op_id = catalog_operation_id(caller, &key)?;
            let req = CatalogRequest {
                caller,
                key,
                expected_catalog_revision: catalog_rev,
                operation: CatalogOperation::ChangeIndexPolicy {
                    id: index_id,
                    expected_source_revision: source_revision,
                    expected_policy_epoch: current.policy.epoch.get(),
                    expected_policy_digest: Some(current.policy.identity()?),
                    change: PolicyChange::Unblock { rule_id },
                    engine_identity: Sha256Digest::from_bytes([232; 32]),
                    configuration: Box::new(ConfigurationRequest {
                        prepare: false,
                        incarnation: ns,
                        settings: binding,
                        configuration: ProjectConfiguration::ApplySourcePolicy {
                            policy: Box::new(unblock_policy),
                            operation_id: op_id,
                        },
                    }),
                },
            };
            apply_policy(&mut reg, index_id, binding, &req, 233)?;
            let failed_unblock = reg.catalog_policy_status(index_id)?.unwrap().job;
            fail_policy_job_three_times(&control, &mut reg, binding, failed_unblock)?;
        }

        let caller5 = Incarnation::from_bytes([234; 16]);
        let key5 = RequestKey {
            namespace: ns,
            epoch,
            nonce: Incarnation::from_bytes([235; 16]),
        };
        assert!(matches!(
            prepare(
                &control,
                caller5,
                key5.clone(),
                ControlMethod::Enqueue {
                    project: binding,
                    caller: caller5,
                    key: key5.clone(),
                    kind: JobKind::Reconcile,
                },
            ),
            ControlResponse::ClientRequestPrepared {
                kind: JobKind::Reconcile,
                ..
            }
        ));
        let unblock_job = {
            let (management, _sources) = start_management(&control, instance)?;
            let resp = submit_with(&control, key5.nonce, |_ctrl, req| async {
                Ok(management.request(req).await)
            })
            .await;
            let ControlResponse::Job { job } = resp else {
                panic!(
                    "expected resumed Configure job for failed last-rule Unblock, got {}",
                    serde_json::to_string(&resp)?
                );
            };
            assert_eq!(job.kind, JobKind::Configure);
            assert_eq!(job.work, Some(JobWork::ApplyingExclusion));
            assert_eq!(job.can_stop, Some(false));
            job
        };
        // Reopen and resubmit the same nonce -> exact same single job.
        let (management, _sources) = start_management(&control, instance)?;
        let unblock_replayed = submit_with(&control, key5.nonce, |_ctrl, req| async {
            Ok(management.request(req).await)
        })
        .await;
        let ControlResponse::Job { job: again } = unblock_replayed else {
            panic!("expected same Unblock job after reopen");
        };
        assert_eq!(again.id, unblock_job.id);
        assert!(matches!(
            forget(&control, key5.nonce),
            ControlResponse::ClientRequestForgotten { existed: true, .. }
        ));
        Ok(())
    }

    #[tokio::test]
    async fn journal_still_refuses_other_configure_and_crossed_receipts() -> anyhow::Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let base = owner.path().canonicalize()?;
        let control = base.join("control");
        let source = base.join("source");
        let data = base.join("data");
        std::fs::create_dir(&source)?;
        std::fs::create_dir(&data)?;
        crate::local_ipc::prepare_root(&control)?;

        let instance = Incarnation::from_bytes([240; 16]);
        let registration = ProjectRegistration::new(
            source.to_str().unwrap().into(),
            data.to_str().unwrap().into(),
            "journal-crossed".into(),
        )?;
        let binding = registration.binding;
        let other_project = Sha256Digest::from_bytes([241; 32]);
        let (ns, epoch) = {
            let mut registry = ServiceRegistry::open(&control, instance)?;
            registry.register(&registration)?;
            registry.saved_request_epoch()?
        };

        let make_job = |project, kind, work| JobRecord {
            id: Sha256Digest::from_bytes([242; 32]),
            project,
            kind,
            state: JobState::Pending,
            attempts: 0,
            fencing_generation: 0,
            outcome: None,
            work,
            can_stop: Some(work != Some(JobWork::ApplyingExclusion)),
            retry: None,
        };

        // Saved Index request must still refuse Configure(FolderSettings), Configure(None),
        // wrong-project Configure(ApplyingExclusion), and Verify.
        let cases: Vec<(u8, JobKind, JobRecord)> = vec![
            (
                1,
                JobKind::Index,
                make_job(binding, JobKind::Configure, Some(JobWork::FolderSettings)),
            ),
            (
                2,
                JobKind::Index,
                make_job(binding, JobKind::Configure, None),
            ),
            (
                3,
                JobKind::Index,
                make_job(
                    other_project,
                    JobKind::Configure,
                    Some(JobWork::ApplyingExclusion),
                ),
            ),
            (
                4,
                JobKind::Inspect,
                make_job(
                    binding,
                    JobKind::Configure,
                    Some(JobWork::ApplyingExclusion),
                ),
            ),
            (
                5,
                JobKind::Index,
                make_job(binding, JobKind::Verify, Some(JobWork::Checking)),
            ),
        ];

        for (seed, saved_kind, returned_job) in cases {
            let caller = Incarnation::from_bytes([243; 16]);
            let key = RequestKey {
                namespace: ns,
                epoch,
                nonce: Incarnation::from_bytes([seed; 16]),
            };
            assert!(matches!(
                prepare(
                    &control,
                    caller,
                    key.clone(),
                    ControlMethod::Enqueue {
                        project: binding,
                        caller,
                        key: key.clone(),
                        kind: saved_kind,
                    },
                ),
                ControlResponse::ClientRequestPrepared { .. }
            ));
            let resp = submit_with(&control, key.nonce, |_ctrl, _req| async move {
                Ok(ControlResponse::Job { job: returned_job })
            })
            .await;
            assert!(
                matches!(&resp, ControlResponse::Failure { code } if code == "client_request_unavailable"),
                "case {seed}: crossed receipt must be refused with client_request_unavailable, got {}",
                serde_json::to_string(&resp)?
            );
            let _ = forget(&control, key.nonce);
        }
        Ok(())
    }
}

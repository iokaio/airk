// SPDX-License-Identifier: Apache-2.0
//! Saved bootstrap/project metadata remains usable without executing a damaged payload.
use super::*;
use airk_core::service::ProjectBinding;
use airk_store::service::registry::ServiceRegistry;

fn configuration_results(
    registry: &ServiceRegistry,
    page: &airk_core::service_console::ConsolePage,
) -> Result<(Vec<serde_json::Value>, bool)> {
    let mut results = Vec::new();
    for row in &page.projects {
        let Some(job) = &row.configuration else {
            continue;
        };
        let result = registry.configuration_result(job.id);
        let unavailable = result.is_err();
        results.push(serde_json::json!({"project":row.project.registration.binding,"job":job.id,"result":result.ok().flatten(),"unavailable":unavailable}));
        if serde_json::to_vec_pretty(&results)?.len() > 64 * 1024 {
            results.pop();
            return Ok((results, true));
        }
    }
    Ok((results, false))
}

pub(super) struct SavedRuntime {
    pub selection: Selection,
    pub executable: PathBuf,
    pub approval: Approval,
    pub executable_sha256: String,
}
pub(super) fn identity(root: &Path) -> Result<SavedRuntime> {
    ensure!(root.is_dir(), "runtime installation is missing");
    if let Some(saved) = payload_repair::saved_identity(root)? {
        return Ok(saved);
    }
    let selection = selection_record(root)?;
    if let Some(policy) = managed::saved_policy_for_lifecycle(root)? {
        ensure!(
            selection.active == policy.approval.manifest_sha256,
            "managed selection differs from its saved approval"
        );
        return Ok(SavedRuntime {
            selection,
            executable: policy.saved_executable()?,
            approval: policy.approval.clone(),
            executable_sha256: policy.saved_executable_sha256().into(),
        });
    }
    let manifest = payload_path(
        root,
        &format!("runtimes/{}/airk-install.json", selection.active),
    )?;
    let directory = manifest
        .parent()
        .context("snapshot runtime parent missing")?;
    let (approval, executable_sha256, service_path) =
        saved_payload_identity(directory, &selection.active)?;
    let executable = payload_path(
        root,
        &format!("runtimes/{}/{service_path}", selection.active),
    )?;
    Ok(SavedRuntime {
        selection,
        executable,
        approval,
        executable_sha256,
    })
}

pub fn read(
    root: &Path,
    after: Option<ProjectBinding>,
    revision: Option<u64>,
    limit: usize,
) -> Result<serde_json::Value> {
    ensure!((1..=32).contains(&limit), "invalid snapshot page limit");
    let saved = identity(root)?;
    let policy = managed::read(root)?;
    let control = layout::control(root);
    let state_error = control
        .as_ref()
        .err()
        .map(|_| "control_binding_unavailable");
    let mut namespace = None;
    let mut epoch = None;
    let mut lifecycle = None;
    let mut console = None;
    let mut registry_error = None;
    let mut configuration = (Vec::new(), false);
    if let Ok(control) = &control {
        if control.join("service-1.4.sqlite3").try_exists()? {
            let observed = (|| -> Result<_> {
                let mut registry = ServiceRegistry::open_saved(control)?;
                let (identity, current_epoch) = registry.saved_request_epoch()?;
                let lifecycle = serde_json::json!({"explicitly_stopped":registry.service_explicitly_stopped()?,"pending":registry.pending_lifecycle()?,
                    "recorded_instance":registry.recorded_service_instance()?,"namespace":identity,"epoch":current_epoch});
                let page = airk_catalog_control::registry_console::console_page(
                    &mut registry,
                    after,
                    revision,
                    limit,
                    unix_ms()?,
                );
                let configuration = match &page {
                    Ok(page) => configuration_results(&registry, page)?,
                    Err(_) => (Vec::new(), false),
                };
                Ok((identity, current_epoch, lifecycle, page, configuration))
            })();
            match observed {
                Ok((identity, current_epoch, observed, page, results)) => {
                    configuration = results;
                    namespace = Some(identity);
                    epoch = Some(current_epoch);
                    lifecycle = Some(observed);
                    match page {
                        Ok(page) => console = Some(page),
                        Err(_) => {
                            registry_error = Some("cached_registry_unavailable_or_cursor_expired")
                        }
                    }
                }
                Err(_) => registry_error = Some("cached_registry_unavailable_or_cursor_expired"),
            }
        } else if after.is_some() || revision.is_some() {
            registry_error = Some("cached_registry_unavailable_or_cursor_expired");
        }
    }
    let startup_manager = if policy.is_some() {
        serde_json::json!({"mode":"managed_policy"})
    } else {
        match crate::service_manager::ServiceManager::for_runtime(root)
            .and_then(|manager| manager.status())
        {
            Ok(status) => {
                serde_json::json!({"mode":"user","id":status.id,"platform":status.platform,"installed":status.installed,
                "loaded":status.loaded,"running":status.running,"registered_definition_matches":status.registered_definition_matches,
                "verification_failed":status.registration_verification_error.is_some()})
            }
            Err(_) => serde_json::json!({"mode":"unavailable"}),
        }
    };
    let mut startup_manager = startup_manager;
    startup_manager["user_opted_out"] = login_opt_out_report(root);
    let log_control = airk_host::install_layout::saved_control(root).ok();
    let logs = log_control
        .as_ref()
        .and_then(|control| airk_host::service_logs::recent(control, 32).ok());
    let launcher = launcher_path(root)
        .try_exists()?
        .then(|| launcher_path(root));
    let (rebuild, rebuild_error) = rebuild_report(root);
    let mut value = serde_json::json!({"schema":1,"metadata_only":true,"payload_verified":false,"observed_unix_ms":unix_ms()?,
        "selection":saved.selection,"executable":saved.executable,"approval":saved.approval,"executable_sha256":saved.executable_sha256,
        "managed_policy":policy,"launcher":launcher,"control_dir":control.ok(),"state_error":state_error,
        "registry_namespace":namespace,"request_epoch":epoch,"lifecycle":lifecycle,"registry_error":registry_error,
        "console":console,"startup_manager":startup_manager,"logs":logs,"log_control_dir":log_control,
        "configuration_results":configuration.0,"configuration_results_omitted":configuration.1,
        "rebuild":rebuild,"rebuild_error":rebuild_error,
        "payload_repair":payload_repair::status(root).unwrap_or_else(|_|serde_json::json!({"phase":"unavailable"}))});
    for _ in 0..32 {
        if serde_json::to_vec_pretty(&value)?.len() < 256 * 1024 {
            break;
        }
        let results = value["configuration_results"]
            .as_array_mut()
            .context("invalid saved configuration results")?;
        if results.pop().is_none() {
            break;
        }
        value["configuration_results_omitted"] = true.into();
    }
    ensure!(
        serde_json::to_vec_pretty(&value)?.len() < 256 * 1024,
        "bootstrap snapshot exceeds budget"
    );
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_configuration_results_have_an_independent_budget_without_losing_project_rows()
    -> Result<()> {
        use airk_core::{
            identity::{Incarnation, Sha256Digest},
            service::{JobOutcome, ProjectRegistration, RequestKey},
            service_configuration::{ConfigurationRequest, ProjectConfiguration},
        };
        let owner = airk_host::test_support::tempdir()?;
        let caller = Incarnation::from_bytes([1; 16]);
        let control = owner.path().join("control");
        local_ipc::prepare_root(&control)?;
        let mut registry = ServiceRegistry::open(&control, caller)?;
        for index in 0..5u8 {
            let project = ProjectRegistration::new(
                owner
                    .path()
                    .join(format!("source-{index}"))
                    .to_str()
                    .unwrap()
                    .into(),
                owner
                    .path()
                    .join(format!("data-{index}"))
                    .to_str()
                    .unwrap()
                    .into(),
                format!("configuration-{index}"),
            )?;
            registry.register(&project)?;
            let (namespace, epoch) = registry.request_epoch()?;
            let job = registry.enqueue_configuration(
                project.binding,
                caller,
                &RequestKey {
                    namespace,
                    epoch,
                    nonce: Incarnation::from_bytes([index + 1; 16]),
                },
                &ConfigurationRequest {
                    prepare: false,
                    incarnation: caller,
                    settings: Sha256Digest::from_bytes([2; 32]),
                    configuration: ProjectConfiguration::Usage {
                        mode: airk_core::usage::RecordingMode::Disabled,
                    },
                },
                Sha256Digest::from_bytes([3; 32]),
            )?;
            let mut lease = airk_store::service::ProjectLease::acquire(&control, project.binding)?;
            registry.admit_worker(&mut lease)?;
            registry.claim_job_id(&lease, job.id)?.unwrap();
            registry.record_configuration_result(
                &lease,
                job.id,
                &serde_json::json!({"metadata":"x".repeat(16_000)}),
            )?;
            registry.complete_job(&lease, job.id, JobOutcome::Succeeded { revision: None })?;
        }
        let page =
            airk_catalog_control::registry_console::console_page(&mut registry, None, None, 16, 1)?;
        assert_eq!(page.projects.len(), 5);
        let (results, omitted) = configuration_results(&registry, &page)?;
        assert!(omitted);
        assert!(!results.is_empty());
        assert!(results.len() < page.projects.len());
        assert!(serde_json::to_vec_pretty(&results)?.len() <= 64 * 1024);
        assert_eq!(page.projects.len(), 5);
        Ok(())
    }
    #[test]
    fn saved_snapshot_survives_missing_payload_and_does_not_open_project_data() -> Result<()> {
        let owner = airk_host::test_support::tempdir()?;
        let base = owner.path().canonicalize()?;
        let root = base.join("install");
        local_ipc::prepare_root(&root)?;
        layout::initialize(&root, Some(&base.join("state")), RuntimeChannel::Stable)?;
        let source = base.join("fixture-payload");
        let digest = super::super::tests::fixture(&source)?;
        let slot = root.join("runtimes").join(&digest);
        ensure!(
            super::super::tests::fixture(&slot)? == digest,
            "fixture inventory is not deterministic"
        );
        let approval = Approval {
            schema: 1,
            manifest_sha256: digest.clone(),
            version: env!("CARGO_PKG_VERSION").into(),
            verification_basis: VerificationBasis::TrustedDistribution,
        };
        fs::write(slot.join("approval.json"), serde_json::to_vec(&approval)?)?;
        replace_json(
            &root,
            "selected.json",
            &Selection {
                schema: 1,
                active: digest.clone(),
                previous: None,
            },
        )?;
        let control = layout::control(&root)?;
        local_ipc::prepare_root(&control)?;
        let lease = airk_store::service::ServiceLease::acquire(&control)?;
        airk_host::install_layout::record_control(&lease)?;
        let mut registry =
            ServiceRegistry::open(&control, airk_kernel::service_broker::new_instance_id()?)?;
        let source_root = base.join("unavailable-originals");
        let data = base.join("unopened-project-data");
        let project = airk_core::service::ProjectRegistration::new(
            source_root.to_str().unwrap().into(),
            data.to_str().unwrap().into(),
            "snapshot-fixture".into(),
        )?;
        registry.register(&project)?;
        let namespace = registry.incarnation()?;
        registry
            .record_service_instance(&lease, airk_kernel::service_broker::new_instance_id()?)?;
        airk_host::install_layout::record_registry(&lease, namespace)?;
        drop(registry);
        assert!(
            !slot.join(helper_name()).exists(),
            "current fixture must not invent a helper"
        );
        fs::remove_file(slot.join(main_name()))?;
        assert!(selected(&root).is_err());
        let snapshot = read(&root, None, None, 16)?;
        assert_eq!(snapshot["metadata_only"], true);
        assert_eq!(snapshot["payload_verified"], false);
        assert_eq!(snapshot["selection"]["active"], digest);
        assert_eq!(snapshot["registry_namespace"], namespace.to_string());
        assert_eq!(
            snapshot["console"]["projects"][0]["project"]["registration"]["binding"],
            project.binding.to_string()
        );
        assert!(snapshot["lifecycle"]["recorded_instance"].is_string());
        let expired = read(&root, Some(project.binding), Some(u64::MAX), 16)?;
        assert!(expired["console"].is_null());
        assert!(expired["registry_error"].is_string());
        assert_eq!(expired["registry_namespace"], namespace.to_string());
        assert!(expired["lifecycle"]["recorded_instance"].is_string());
        assert!(!source_root.exists());
        assert!(!data.exists());
        assert!(!slot.join(main_name()).exists());
        assert!(!slot.join(helper_name()).exists());
        let cached = identity(&root)?;
        assert_eq!(cached.approval, approval);
        let expected = cached.executable_sha256;
        fs::write(
            slot.join(main_name()),
            b"Preserve a modified original fixture image.",
        )?;
        assert_eq!(identity(&root)?.executable_sha256, expected);
        assert_eq!(
            fs::read(slot.join(main_name()))?,
            b"Preserve a modified original fixture image."
        );
        assert!(read(&root, None, None, 33).is_err());
        Ok(())
    }
}

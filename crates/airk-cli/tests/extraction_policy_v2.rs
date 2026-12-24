// SPDX-License-Identifier: Apache-2.0
//! Native configuration validates selected files and publishes through source jobs.
mod common;
use airk_core::service::{
    ControlMethod as Method, ControlResponse as Response, JobOutcome, JobState,
};
use anyhow::{Context, Result, ensure};
use serde_json::json;
use std::fs;

#[test]
fn selected_policy_preview_is_read_only_and_guarded_configuration_requests_publication()
-> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let input = tempfile::tempdir()?;
    let source = root.path().join("original.rs");
    let original = b"pub fn original_fixture() -> u32 { 7 }\n";
    fs::write(&source, original)?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    service.index()?;
    let before = service.settings("extraction_policy")?;
    let policy = input.path().join("policy.json");
    fs::write(&policy, json!({"version":1,"rules":[{"selector":{"kind":"exact","path":"original.rs"},"case_sensitive":true,"adapter_id":"text"}]}).to_string())?;
    let preview = service.preview_settings("extraction_policy", &policy)?;
    assert_eq!(preview["origin"], "preview");
    assert_eq!(
        service.settings("extraction_policy")?["digest"],
        before["digest"]
    );
    let configured =
        service.try_configure(&json!({"operation":"extraction_policy","path":policy}))?;
    assert!(matches!(
        configured.outcome,
        Some(JobOutcome::Succeeded { .. })
    ));
    service.index()?;
    let applied = service.settings("extraction_policy")?;
    assert_eq!(applied["digest"], preview["digest"]);
    assert_eq!(applied["applied_digest"], preview["digest"]);
    assert_eq!(applied["pending_reindex"], false);
    assert_eq!(fs::read(source)?, original);
    Ok(())
}

fn foreign_settings_request() -> Result<Method> {
    Ok(Method::NativeRead {
        project: serde_json::from_value(json!("ef".repeat(32)))?,
        request: airk_core::native_reads::NativeRead::Settings {
            view: serde_json::from_value(json!("extraction_policy"))?,
            cursor: None,
            max_bytes: 20 << 10,
        },
        usage_client: airk_core::usage::ClientFamily::Cli,
    })
}

#[test]
fn foreign_settings_binding_returns_permanent_scope_refusal() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    fs::write(root.path().join("original.rs"), "fn original() {}\n")?;
    let service = common::Service::reviewed(root.path(), state.path(), "foreign_settings");
    // Observe the owner's first reply without the fixture's rebind settlement.
    let reply = common::block_on(airk_cli::service_runtime::request(
        &service.control,
        foreign_settings_request()?,
    ))?;
    let Response::Failure { code } = reply else {
        anyhow::bail!("foreign settings should return a scoped refusal");
    };
    assert_eq!(code, "scoped_read_unavailable");
    Ok(())
}

#[test]
fn invalid_bounded_policy_files_and_foreign_bindings_preserve_configuration() -> Result<()> {
    let root = tempfile::tempdir()?;
    let state = tempfile::tempdir()?;
    let input = tempfile::tempdir()?;
    fs::write(root.path().join("original.rs"), "fn original() {}\n")?;
    let service = common::Service::reviewed(root.path(), state.path(), "default");
    service.index()?;
    let before = service.settings("extraction_policy")?;
    let policy = input.path().join("policy.json");
    for invalid in [
        r#"{"version":99,"rules":[]}"#,
        r#"{"version":1,"rules":[],"unknown":true}"#,
        r#"{"version":1,"rules":[{"selector":{"kind":"exact","path":"../outside"},"case_sensitive":true,"adapter_id":"text"}]}"#,
        "{",
        "[]",
    ] {
        fs::write(&policy, invalid)?;
        assert!(
            service
                .preview_settings("extraction_policy", &policy)
                .is_err()
        );
        let failed =
            service.try_configure(&json!({"operation":"extraction_policy","path":policy}))?;
        assert_eq!(failed.state, JobState::Failed);
        assert_eq!(
            service.settings("extraction_policy")?["digest"],
            before["digest"]
        );
    }
    fs::write(&policy, vec![b' '; 131_073])?;
    assert!(
        service
            .try_configure(&json!({"operation":"extraction_policy","path":policy}))
            .is_err()
    );
    // Another folder's binding never reads this configuration.
    let foreign = service.request(foreign_settings_request()?);
    let Response::Failure { code } = foreign else {
        anyhow::bail!("foreign settings should return a scoped refusal");
    };
    assert_eq!(code, "scoped_read_unavailable");
    assert_eq!(
        fs::read_to_string(root.path().join("original.rs"))?,
        "fn original() {}\n"
    );
    Ok(())
}

#[test]
fn foreign_admin_client_preserves_native_settings_preflight_refusal() -> Result<()> {
    let root = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    let source = root.path().join("original.txt");
    let original = b"Retain source bytes across refused admin preflight.
";
    fs::write(&source, original)?;
    let service = common::Service::reviewed(root.path(), data.path(), "settings");
    service.index()?;
    let Response::Health { observation } = service.request(Method::Health) else {
        anyhow::bail!("native service health unavailable");
    };
    ensure!(
        airk_cli::runtime_pair::digest_file(&std::env::current_exe()?)?
            != observation.executable_sha256,
        "regression requires a genuinely foreign test executable",
    );
    let error = common::block_on(airk_cli::usage_client::settings(
        &service.control,
        service.project.binding,
        airk_mcp::local::SettingsView::QuotaPolicy,
    ))
    .err()
    .context("foreign executable unexpectedly passed admin preflight")?;
    let refusal = error
        .downcast_ref::<airk_cli::usage_client::NativeReadFailure>()
        .context("native preflight refusal lost its complete typed response")?;
    assert_eq!(
        refusal.body(),
        &serde_json::to_value(Response::Failure {
            code: "service_rebind_required".into(),
        })?
    );

    let settings = service.settings("quota_policy")?;
    assert!(settings["collections"].is_object(), "{settings}");
    assert_eq!(fs::read(source)?, original);
    Ok(())
}

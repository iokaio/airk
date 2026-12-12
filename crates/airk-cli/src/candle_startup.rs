// SPDX-License-Identifier: Apache-2.0
//! Initialize Candle's process-wide CPU settings before the service starts a thread.
use airk_cli::role_admission::{self, RoleRequest};
use airk_host::service_resource_policy::{InvalidStoredResourceConfiguration, load_stored};
use anyhow::Result;
use std::path::PathBuf;

/// # Safety
/// The process must still be single-threaded. Call only at entry to main.
pub(super) unsafe fn configure() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    let root = match role_admission::parse(&args) {
        Some(Ok(
            RoleRequest::ServiceDetached { runtime_dir, .. }
            | RoleRequest::ServiceForeground { runtime_dir, .. },
        )) => Some(runtime_dir),
        #[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
        Some(Ok(
            RoleRequest::ServiceI4Fixture { runtime_dir, .. }
            | RoleRequest::PortableFixtureDetached { runtime_dir, .. },
        )) => Some(runtime_dir),
        Some(Ok(RoleRequest::ServiceLogin { .. } | RoleRequest::ServiceLoginCurrent)) => {
            airk_cli::setup_role::installed_locations()?
                .map(|locations| PathBuf::from(locations.state))
        }
        None if args.get(1).and_then(|s| s.to_str()).is_some_and(|s| {
            matches!(
                s,
                "--verify-model-smoke"
                    | "--verify-workbench-scoring-runtime"
                    | "--verify-workbench-scoring-threads"
            )
        }) =>
        {
            None
        }
        _ => return Ok(()),
    };
    let mut settings = Default::default();
    if let Some(root) = root
        && root.try_exists()?
    {
        airk_cli::local_ipc::require_existing_root(&root)?;
        match load_stored(&root) {
            Ok(stored) => settings = stored,
            Err(error) if error.is::<InvalidStoredResourceConfiguration>() => {
                eprintln!(
                    "Using default Candle CPU pool sizing while the saved resource configuration is invalid"
                );
            }
            Err(error) => return Err(error),
        }
    }
    let budget = airk_kernel::service_resources::Resources::detect(settings)?
        .snapshot()
        .inference_threads_limit;
    for name in ["RAYON_NUM_THREADS", "CANDLE_NUM_THREADS"] {
        if let Some(value) = std::env::var_os(name) {
            eprintln!("Service CPU pool uses existing {name}={value:?}");
        } else {
            // SAFETY: configure's caller guarantees this runs before any threads or native runtime.
            unsafe { std::env::set_var(name, budget.to_string()) };
        }
    }
    Ok(())
}

#[cfg(all(test, windows, feature = "gte-model-tests"))]
mod tests {
    use anyhow::{Context, Result, ensure};
    use std::sync::Arc;

    fn threads() -> Result<usize> {
        // Read this process from a separate observer so the measurement itself
        // does not initialize another Rust or numerical pool in the service.
        let result = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "(Get-Process -Id {}).Threads.Count",
                std::process::id()
            ))
            .output()?;
        ensure!(
            result.status.success(),
            "could not read Windows thread count"
        );
        Ok(std::str::from_utf8(&result.stdout)?.trim().parse()?)
    }

    #[test]
    #[ignore = "native Windows measurement with both authenticated checkpoints and fixed pool settings"]
    fn measure_threads_with_both_embedded_models() -> Result<()> {
        use airk_host::bundled_assets::EmbeddedAssets;
        let rayon = std::env::var("RAYON_NUM_THREADS")?;
        let barrier = std::env::var("CANDLE_NUM_THREADS")?;
        let fixture = tempfile::tempdir()?;
        let runtime = fixture.path().join("runtime");
        airk_cli::local_ipc::prepare_root(&runtime)?;
        let lease = Arc::new(airk_store::service::ServiceLease::acquire(&runtime)?);
        airk_kernel::inference_owner::run_service_inference(lease, || -> Result<()> {
            let before = threads()?;
            let encoder = airk_retrieval::model::EmbeddingModel::open_native_assets(
                &EmbeddedAssets,
                &EmbeddedAssets::plan()?,
            )?;
            let original = encoder
                .embed_text("cobalt harbor")?
                .context("empty vector")?;
            let after_encoder = threads()?;
            let scorer = airk_service::scoring_qualification::verify_runtime(false)?;
            let after_scorer = threads()?;
            ensure!(scorer["tolerance_passed"] == true && scorer["engine"] == "candle-cpu");
            ensure!(encoder.embed_text("cobalt harbor")?.as_ref() == Some(&original));
            eprintln!(
                "Candle pools rayon={rayon} barrier={barrier} threads_before={before} after_minilm={after_encoder} after_gte={after_scorer} both_models_peak_rss_bytes={}",
                scorer["peak_resident_bytes"]
            );
            Ok(())
        })??;
        Ok(())
    }
}

// SPDX-License-Identifier: Apache-2.0
use super::terminal::{self, Failure};
use airk_core::{identity::Incarnation, service_logs::LogKind};
use airk_host::service_logs::{self, Log};
use anyhow::{Context, Result};

#[test]
fn each_fatal_runtime_category_writes_a_terminal_record_and_preserves_the_error() -> Result<()> {
    for (failure, expected) in [
        (None, "service_runtime_start"),
        (Some(Failure::ControlBind), "service_control_bind"),
        (Some(Failure::HttpStart), "service_http_start"),
        (Some(Failure::HttpMaintenance), "service_http_maintenance"),
        (Some(Failure::HttpOwner), "service_http_owner_exit"),
        (Some(Failure::ControlAccept), "service_control_accept"),
        (Some(Failure::Signal), "service_signal_wait"),
        (Some(Failure::Drain), "service_shutdown_failed"),
    ] {
        let owner = tempfile::tempdir()?;
        let root = owner.path().join("control");
        crate::local_ipc::prepare_root(&root)?;
        let instance = Incarnation::from_bytes([0xc1; 16]);
        let (log, writer) = Log::start_resident(root.clone(), instance);
        drop(writer);
        let error = std::io::Error::other("private error detail");
        let original = match failure {
            Some(failure) => Err(error).context(failure),
            None => Err(error.into()),
        };
        let returned = terminal::record(&log, original).unwrap_err();
        assert_eq!(
            returned
                .downcast_ref::<std::io::Error>()
                .context("original cause lost")?
                .to_string(),
            "private error detail"
        );
        let page = service_logs::recent(&root, 32)?;
        let terminal = page.records.last().context("terminal record absent")?;
        assert_eq!(terminal.kind, LogKind::ServiceFailed);
        assert_eq!(terminal.instance, instance);
        assert_eq!(
            terminal.process.context("PID absent")?.process_id,
            std::process::id()
        );
        assert_eq!(terminal.code.as_deref(), Some(expected));
        let message = terminal.message.as_deref().context("message absent")?;
        assert!(!message.is_empty() && message.len() <= 160);
        assert!(!message.contains("private error detail"));
        assert!(terminal.observed_unix_ms > 0);
        let (next, writer) = Log::start_resident(root, Incarnation::from_bytes([0xc2; 16]));
        assert_eq!(
            next.previous_exit(),
            None,
            "fatal exit was already recorded"
        );
        drop(writer);
    }
    Ok(())
}

#[test]
fn terminal_write_failure_does_not_replace_the_service_error() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let root = owner.path().join("control");
    crate::local_ipc::prepare_root(&root)?;
    let (log, writer) = Log::start_resident(root.clone(), Incarnation::from_bytes([0xb1; 16]));
    drop(writer);
    let current = root
        .join(airk_core::service_logs::LOG_DIRECTORY)
        .join("current.jsonl");
    std::fs::remove_file(&current)?;
    std::fs::create_dir(&current)?;
    let original = std::io::Error::other("original service failure");
    let error = terminal::record(&log, Err(original.into())).unwrap_err();
    assert_eq!(
        error
            .downcast_ref::<std::io::Error>()
            .context("original cause lost")?
            .to_string(),
        "original service failure"
    );
    Ok(())
}

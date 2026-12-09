// SPDX-License-Identifier: Apache-2.0
//! Durable resident markers in the owner-wide diagnostic ring.
use super::{Sink, make_record, recent};
use airk_core::{
    identity::Incarnation,
    service_logs::{LogKind, LogRecord, PreviousServiceExit, ResidentProcess},
};
use anyhow::Result;
use std::path::Path;

pub(super) fn current_process() -> ResidentProcess {
    ResidentProcess {
        process_id: std::process::id(),
        #[cfg(windows)]
        windows_created: airk_process::detached::current_creation_time().map(|created| {
            airk_core::service_logs::WindowsCreationTime {
                high: (created >> 32) as u32,
                low: created as u32,
            }
        }),
        #[cfg(not(windows))]
        windows_created: None,
    }
}

fn exit_code(process: ResidentProcess) -> Option<u32> {
    #[cfg(windows)]
    {
        let created = process.windows_created?;
        let stamp = (u64::from(created.high) << 32) | u64::from(created.low);
        airk_process::detached::observed_exit_code(process.process_id, stamp)
    }
    #[cfg(not(windows))]
    {
        let _ = process;
        None
    }
}

pub(super) fn begin(
    root: &Path,
    instance: Incarnation,
    process: ResidentProcess,
) -> Result<Option<PreviousServiceExit>> {
    let mut sink = Sink::open(root)?;
    // Only the resident writer adds process identities. A previous recovery
    // entry can be newest when a process died between recording it and starting.
    let latest = recent(root, 32)?
        .records
        .into_iter()
        .rev()
        .find(|record| record.process.is_some() || record.previous_exit.is_some());
    let mut previous = latest.as_ref().and_then(|record| record.previous_exit);
    if let Some(record) = latest
        && !matches!(
            record.kind,
            LogKind::ServiceStopped | LogKind::ServiceFailed
        )
        && let Some(owner) = record.process
    {
        let exit = PreviousServiceExit {
            instance: record.instance,
            process_id: owner.process_id,
            last_log_unix_ms: record.observed_unix_ms,
            exit_status: exit_code(owner),
        };
        sink.append(&LogRecord {
            previous_exit: Some(exit),
            ..make_record(
                instance,
                LogKind::PreviousInstanceEndedWithoutRecord,
                None,
                None,
                1,
            )
        })?;
        previous = Some(exit);
    }
    sink.append(&LogRecord {
        process: Some(process),
        ..make_record(instance, LogKind::ServiceStarted, None, None, 1)
    })?;
    Ok(previous)
}

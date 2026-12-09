// SPDX-License-Identifier: Apache-2.0
//! Durable resident markers in the owner-wide diagnostic ring.
use super::{DIRECTORY, OWNER, Sink, exists, make_record, recent};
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

pub(super) fn recover(root: &Path, instance: Incarnation) -> Result<Option<PreviousServiceExit>> {
    let parent = crate::service_locations::log_parent(root)?;
    if !exists(&parent.join(OWNER))? && !exists(&parent.join(DIRECTORY))? {
        return Ok(None);
    }

    // External client errors use the separate raw ring. The owner-wide
    // summary includes legacy resident rows without a PID.
    let page = recent(root, 32)?;
    let Some(latest) = page.records.last() else {
        return Ok(None);
    };
    if let Some(previous) = latest.previous_exit {
        // A launch can stop after recording recovery and before admission.
        return Ok(Some(previous));
    }
    if page.records.iter().rev().any(|record| {
        record.instance == latest.instance
            && matches!(
                record.kind,
                LogKind::ServiceStopped | LogKind::ServiceFailed
            )
    }) {
        return Ok(None);
    }

    let exit = PreviousServiceExit {
        instance: latest.instance,
        process_id: latest.process.map(|owner| owner.process_id),
        last_log_unix_ms: latest.observed_unix_ms,
        exit_status: latest.process.and_then(exit_code),
    };
    Sink::open(root)?.append(&LogRecord {
        previous_exit: Some(exit),
        ..make_record(
            instance,
            LogKind::PreviousInstanceEndedWithoutRecord,
            None,
            None,
            1,
        )
    })?;
    Ok(Some(exit))
}

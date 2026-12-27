// SPDX-License-Identifier: Apache-2.0
//! Names written by the installer wrappers and native setup, including v1.10.2.
//! Keep the recovery field names bound to their writer's parser.

use super::{Host, Layout, OUTCOME, RELAY_LOG, REQUEST};
use airk_core::identity::Incarnation;
use std::path::Path;

const MAC_BUNDLE_FILES: &str = include_str!("../../../../../installers/macos/bundle-files.txt");

fn operation_directory(host: Host, name: &str) -> bool {
    if host == Host::Windows {
        name.strip_prefix("airk-setup-")
            .is_some_and(|id| id.parse::<Incarnation>().is_ok())
    } else {
        name.strip_prefix("operation-").is_some_and(|id| {
            id.parse::<u32>()
                .is_ok_and(|n| n != 0 && n.to_string() == id)
        })
    }
}

pub(super) fn directory(
    host: Host,
    layout: Layout,
    path: &Path,
    name: &str,
    retiring: bool,
) -> Option<Layout> {
    match layout {
        Layout::Root if operation_directory(host, name) => Some(Layout::Operation),
        Layout::Root if host == Host::Windows && name == "recovery-projection" => {
            Some(Layout::Projection)
        }
        Layout::Root
            if !retiring
                && host == Host::Macos
                && matches!(name, "AIRK.app" | "previous-AIRK.app") =>
        {
            Some(Layout::Bundle)
        }
        Layout::Operation
            if !retiring && host != Host::Windows && name == "retained-replacement" =>
        {
            Some(Layout::RetainedReplacement)
        }
        Layout::Bundle if !retiring && bundle_entry(path, true) => Some(Layout::Bundle),
        _ => None,
    }
}

pub(super) fn file(host: Host, layout: Layout, path: &Path, name: &str, retiring: bool) -> bool {
    if retiring {
        return match layout {
            Layout::Root => host == Host::Windows && matches!(name, OUTCOME | "airk-setup.exe"),
            Layout::Operation | Layout::Projection => name == REQUEST,
            _ => false,
        };
    }
    match layout {
        Layout::CleanupStage => host == Host::Windows && name == "airk-setup.exe",
        Layout::Root => match host {
            Host::Windows => {
                matches!(
                    name,
                    "airk-setup.exe" | OUTCOME | "headless-setup.exe" | RELAY_LOG
                ) || completion_staging(name)
            }
            Host::Linux => matches!(
                name,
                "airk-setup" | "setup.out" | "setup.err" | "report.err"
            ),
            Host::Macos => matches!(name, "setup.out" | "setup.err" | "report.err"),
        },
        Layout::Projection => {
            recovery_field(name) || matches!(name, REQUEST | "payload-inventory.json" | "error.txt")
        }
        Layout::RetainedReplacement => matches!(name, REQUEST | "payload-inventory.json"),
        Layout::Bundle => bundle_entry(path, false),
        Layout::Operation => {
            recovery_field(name)
                || operation_file(name)
                || host != Host::Windows && name == "wrapper-started"
        }
    }
}

/// Exact private-record staging name. The name is only a candidate; its
/// contents and completed operation are checked by the cleanup scan.
pub(super) fn completion_staging(name: &str) -> bool {
    let Some(fields) = name
        .strip_prefix(".airk-private-")
        .and_then(|name| name.strip_suffix(".tmp"))
    else {
        return false;
    };
    let mut fields = fields.split('-');
    let (Some(pid), Some(stamp), Some(counter), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    pid.parse::<u32>()
        .is_ok_and(|n| n > 0 && n.to_string() == pid)
        && stamp
            .parse::<u128>()
            .is_ok_and(|n| n > 0 && n.to_string() == stamp)
        && counter
            .parse::<u64>()
            .is_ok_and(|n| n.to_string() == counter)
}

fn bundle_entry(path: &Path, directory: bool) -> bool {
    let suffix = path.iter().skip(1).collect::<std::path::PathBuf>();
    MAC_BUNDLE_FILES.lines().map(Path::new).any(|file| {
        if directory {
            file != suffix && file.starts_with(&suffix)
        } else {
            file == suffix
        }
    })
}

fn recovery_field(name: &str) -> bool {
    name.strip_prefix("recovery-")
        .and_then(|value| value.strip_suffix(".txt"))
        .is_some_and(|field| field.parse::<super::super::RecoveryField>().is_ok())
}

fn operation_file(name: &str) -> bool {
    matches!(
        name,
        REQUEST
            | "operation.json"
            | "operation-preview.json"
            | "payload-inventory.json"
            | "plan.json"
            | "plan.txt"
            | "plan-action.txt"
            | "plan-operation-id.txt"
            | "plan-kind.txt"
            | "plan-transition.txt"
            | "plan-install-id.txt"
            | "plan-storage.txt"
            | "plan-prior-record-sha256.txt"
            | "plan-has-location-problems.txt"
            | "plan-has-blockers.txt"
            | "plan-needs-predecessor-acknowledgement.txt"
            | "plan-needs-state-reset-confirmation.txt"
            | "plan-settings-review-sha256.txt"
            | "settings-reset-review.json"
            | "plan-location-program.txt"
            | "plan-location-data.txt"
            | "plan-location-state.txt"
            | "plan-location-cache.txt"
            | "plan-location-logs.txt"
            | "plan-base-data.txt"
            | "plan-base-state.txt"
            | "plan-base-cache.txt"
            | "plan-base-logs.txt"
            | "installed-location-program.txt"
            | "installed-location-data.txt"
            | "installed-location-state.txt"
            | "installed-location-cache.txt"
            | "installed-location-logs.txt"
            | "orphaned-pointer.json"
            | "plan-program-review.json"
            | "settled-predecessor.txt"
            | "stays-stopped.txt"
            | "cli-alias-probe.txt"
            | "cli-alias-intent.json"
            | "retired-registration-program.txt"
            | "retired-uninstaller.txt"
            | "wrapper-handoff.json"
            | "installer-result.json"
            | "error.txt"
            | "failure.txt"
            | "leftovers.txt"
            | "leftovers-summary.txt"
    )
}

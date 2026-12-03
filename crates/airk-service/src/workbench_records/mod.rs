// SPDX-License-Identifier: Apache-2.0
//! Resident service admission for the Store-owned Workbench repository.

pub mod binding;
mod policy;
pub(crate) mod reads;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub(crate) mod recording_admission;

use airk_core::workbench_records::{Capture, RetentionMode};
use airk_ipc::{
    endpoint::{create_root_at, require_private_directory_handle, require_protected_parent_handle},
    private_record::private_file,
};
use airk_process::directory::OpenedDirectory;
use airk_store::service::workbench_records::{self as store, RepositoryAdmission};
use anyhow::{Result, ensure};
use std::{
    ffi::OsStr,
    fs::File,
    io::ErrorKind,
    path::{Path, PathBuf},
};

pub use store::{
    ClassPolicy, DispositionReceipt, Lookup, RecordReceipt, RecordScope, ReopenedDisposition,
    ReopenedEvidence, TrailReceipt, UnsupportedStoreVersion, WriteResult,
};

pub type RecordRepository = store::RecordRepository<NativeAdmission>;

/// Bind the database API to an existing admitted installation control directory.
pub fn bind(control: &Path) -> Result<RecordRepository> {
    store::RecordRepository::bind(control, admit(control)?)
}

fn admit(control: &Path) -> Result<NativeAdmission> {
    let control_pin = OpenedDirectory::open(control)?;
    require_protected_parent_handle(control_pin.as_file())?;
    Ok(NativeAdmission {
        control_path: control.to_owned(),
        control_pin,
    })
}

pub struct NativeAdmission {
    control_path: PathBuf,
    control_pin: OpenedDirectory,
}

impl NativeAdmission {
    fn open_private_child(&self, name: &OsStr, create: bool) -> Result<Option<OpenedDirectory>> {
        let directory = match self.control_pin.open_child(name) {
            Ok(pin) => pin,
            Err(e) if e.kind() == ErrorKind::NotFound && !create => return Ok(None),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                match create_root_at(&self.control_pin, name) {
                    Ok(pin) => pin,
                    Err(error) => {
                        // Concurrent bootstrap can win directory creation on either platform.
                        let pin = self.control_pin.open_child(name).map_err(|_| error)?;
                        require_private_directory_handle(pin.as_file())?;
                        self.control_pin.sync_all()?;
                        pin
                    }
                }
            }
            Err(e) => return Err(e.into()),
        };
        require_private_directory_handle(directory.as_file())?;
        ensure!(
            OpenedDirectory::open(&self.control_path.join(name))?.identity()?
                == directory.identity()?,
            "Workbench store root changed"
        );
        Ok(Some(directory))
    }
}

impl RepositoryAdmission for NativeAdmission {
    fn open_directory(&self, name: &OsStr, create: bool) -> Result<Option<File>> {
        self.open_private_child(name, create)?
            .map(|directory| directory.as_file().try_clone().map_err(Into::into))
            .transpose()
    }

    fn require_private_file(&self, path: &Path) -> Result<()> {
        private_file(path)
    }

    fn record_settings(&self) -> Option<store::RecordSettings> {
        let settings = airk_core::agent_assist::settings::store()?;
        if settings.path().parent() != Some(self.control_path.as_path()) {
            return None;
        }
        let resolved = settings.resolve(Some(""), None);
        let settings = &resolved.settings;
        let capture = |value: &str| {
            if value == "full_text" {
                Capture::FullText
            } else {
                Capture::Outline
            }
        };
        let retention = |value: &str| {
            if value == "until_removed" {
                RetentionMode::UntilRemoved
            } else {
                RetentionMode::Days90
            }
        };
        Some(store::RecordSettings {
            conversation_capture: capture(&settings.workbench_records_conversation_capture),
            activity_capture: capture(&settings.workbench_records_activity_capture),
            conversation_retention: retention(&settings.workbench_records_conversation_retention),
            brief_retention: retention(&settings.workbench_records_brief_retention),
            decision_retention: retention(&settings.workbench_records_decision_retention),
            selected_evidence_retention: retention(
                &settings.workbench_records_selected_evidence_retention,
            ),
            change_report_retention: retention(&settings.workbench_records_change_report_retention),
            review_note_retention: retention(&settings.workbench_records_review_note_retention),
            saved_query_capture: capture(&settings.workbench_records_saved_query_capture),
            saved_query_retention: retention(&settings.workbench_records_saved_query_retention),
            reusable_read_plan_capture: capture(
                &settings.workbench_records_reusable_read_plan_capture,
            ),
            reusable_read_plan_retention: retention(
                &settings.workbench_records_reusable_read_plan_retention,
            ),
            activity_retention: retention(&settings.workbench_records_activity_retention),
        })
    }
}

#[cfg(test)]
mod tests;

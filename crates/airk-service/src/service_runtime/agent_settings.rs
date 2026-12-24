// SPDX-License-Identifier: Apache-2.0
//! `AgentSettings` and its changes: the agent settings file in the control
//! folder, read and written owner-private like the other records there
//! (`airk-core/src/agent_assist/CONTRACT.md` decision A14).
use airk_core::{
    agent_assist::settings::{
        MAX_FILE_BYTES, SETTINGS_FILE, SettingsApply, SettingsIo, Stamp, Store, install, store,
    },
    service::ControlResponse,
};
use airk_ipc::private_record::{read_private, write_private};
use std::path::{Path, PathBuf};

pub(super) struct PrivateSettingsIo {
    pub(super) root: PathBuf,
}

impl SettingsIo for PrivateSettingsIo {
    fn stamp(&self, path: &Path) -> Stamp {
        let meta = std::fs::symlink_metadata(path).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    fn read(&self, _: &Path) -> std::io::Result<Option<Vec<u8>>> {
        read_private(&self.root, SETTINGS_FILE, MAX_FILE_BYTES)
            .map_err(|error| std::io::Error::other(format!("{error:#}")))
    }

    fn write(&self, _: &Path, bytes: &[u8]) -> std::io::Result<()> {
        write_private(&self.root, SETTINGS_FILE, bytes, MAX_FILE_BYTES, true)
            .map_err(|error| std::io::Error::other(format!("{error:#}")))
    }
}

/// Install the settings store of this service's control folder for the whole process.
pub(super) fn install_settings(control: &Path) {
    install(std::sync::Arc::new(Store::with_io(
        control.join(SETTINGS_FILE),
        Box::new(PrivateSettingsIo {
            root: control.to_path_buf(),
        }),
    )));
}

fn unavailable() -> ControlResponse {
    ControlResponse::Failure {
        code: "agent_settings_unavailable".into(),
    }
}

pub(super) fn read(section: &str) -> ControlResponse {
    match store() {
        Some(store) => ControlResponse::AgentSettings {
            document: store.document(section),
        },
        None => unavailable(),
    }
}

pub(super) fn apply(request: &SettingsApply, owner: bool) -> ControlResponse {
    let Some(store) = store() else {
        return unavailable();
    };
    let result = if owner {
        store.apply_owner(request)
    } else {
        store.apply(request)
    };
    match result {
        Ok(document) => ControlResponse::AgentSettings { document },
        Err((code, _)) => ControlResponse::Failure { code },
    }
}

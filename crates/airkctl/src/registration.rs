// SPDX-License-Identifier: Apache-2.0
//! Plan canonical registration and prepare storage for a reviewed project.
use crate::{
    contract::{ErrorLine, ExitClass},
    service::Target,
};
use airk_core::service::{
    ControlMethod, ControlResponse, ProjectBinding, ProjectRegistration, RegistrationStorage,
};
use std::path::Path;

/// A refusal with `airk`'s `operation_failed` message.
pub fn failed(message: &str) -> ErrorLine {
    ErrorLine::new(ExitClass::Refused, "operation_failed", false, message)
}

fn refused(response: &ControlResponse) -> ErrorLine {
    match response {
        ControlResponse::RegistrationRefused { message } => {
            let mut line = failed(message);
            line.native = serde_json::to_value(response).ok();
            line
        }
        other => crate::service::refusal(other),
    }
}

/// The absolute UTF-8 form of a path in this process's working folder; the
/// service's working folder is not the caller's.
pub fn absolute(path: &Path) -> Option<String> {
    std::path::absolute(path)
        .ok()
        .and_then(|path| path.to_str().map(str::to_owned))
}

/// M4a: the canonical registration for a root, data root and collection.
pub fn plan<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    root: &Path,
    data: &Path,
    collection: &str,
    storage: RegistrationStorage,
) -> Result<ProjectRegistration, ErrorLine> {
    let (Some(root), Some(data_root)) = (absolute(root), absolute(data)) else {
        return Err(ErrorLine::new(
            ExitClass::Usage,
            "usage",
            false,
            "--root and --data-dir must be UTF-8 paths",
        ));
    };
    let method = ControlMethod::PlanRegistration {
        root,
        data_root,
        collection: collection.into(),
        storage,
    };
    match crate::service::request(control, method, version)? {
        ControlResponse::RegistrationPlan { registration } => Ok(registration),
        other => Err(refused(&other)),
    }
}

/// M4b: create the storage the registry reserved for the project.
pub fn prepare_storage<'a>(
    control: impl Into<Target<'a>>,
    version: &str,
    project: ProjectBinding,
) -> Result<ProjectRegistration, ErrorLine> {
    match crate::service::request(control, ControlMethod::PrepareStorage { project }, version)? {
        ControlResponse::StoragePrepared { registration } => Ok(registration),
        other => Err(refused(&other)),
    }
}

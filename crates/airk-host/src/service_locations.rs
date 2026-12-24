// SPDX-License-Identifier: Apache-2.0
//! The locations an installed service uses (split U39, U89): when the service
//! runs for an installation, its log rings live in the install record's
//! `locations.logs` instead of the pre-split layout (`install_layout::log_parent`).
//!
//! Only the roles that start or serve an installation adopt its record, once
//! per process and before any log is opened: `service-detached` whose control
//! root is the record's `locations.state`, `service-login` (always the
//! record's state) and `record-error` for that control root. The
//! `service-foreground` role (tests, development, an explicit control folder)
//! resolves logs from its explicit control location.
//!
//! State is the control root itself (`airk service start` and
//! `service-login` start the service at `locations.state`). Index data roots
//! are chosen per registration by the client, which defaults them to
//! `locations.data`; the service derives no data or cache folder of its own.
//! The service records all five locations in its registry, so that no source
//! can overlap one of them.
use airk_core::install_record::Locations;
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[cfg(test)]
mod tests;

/// An adopted installation's locations, normalized.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub(crate) program: PathBuf,
    pub(crate) data: PathBuf,
    pub(crate) state: PathBuf,
    pub(crate) cache: PathBuf,
    pub(crate) logs: PathBuf,
}

impl Installed {
    /// Program, data, state, cache and logs: what a source must not overlap.
    pub fn paths(&self) -> [&Path; 5] {
        [
            &self.program,
            &self.data,
            &self.state,
            &self.cache,
            &self.logs,
        ]
    }
}

static ADOPTED: OnceLock<Installed> = OnceLock::new();

/// The comparable form of a location: absolute, the existing prefix resolved
/// (the same normalization `airk` applies to the record).
fn normal(path: &Path) -> Result<PathBuf> {
    crate::user_paths::canonical_location(&std::path::absolute(path)?)
}

/// The record's locations, normalized.
pub fn installed(locations: &Locations) -> Result<Installed> {
    let location = |path: &str, context: &'static str| normal(Path::new(path)).context(context);
    Ok(Installed {
        program: location(&locations.program, "install record program location")?,
        data: location(&locations.data, "install record data location")?,
        state: location(&locations.state, "install record state location")?,
        cache: location(&locations.cache, "install record cache location")?,
        logs: location(&locations.logs, "install record logs location")?,
    })
}

/// The installation that this process adopted for `control`, if any.
pub fn adopted(control: &Path) -> Result<Option<&'static Installed>> {
    let control = normal(control)?;
    Ok(ADOPTED.get().filter(|installed| installed.state == control))
}

/// Pure: the installation a control root belongs to, if any.
pub(crate) fn belongs(control: &Path, installed: Installed) -> Option<Installed> {
    (installed.state == control).then_some(installed)
}

/// Pure: the log folder of `control`: the adopted installation's `logs` when
/// `control` is its state folder, else `None`.
pub(crate) fn logs_for(control: &Path, adopted: Option<&Installed>) -> Option<PathBuf> {
    adopted
        .filter(|installed| installed.state == control)
        .map(|installed| installed.logs.clone())
}

/// Adopt `installed` for this process. A second adoption must be the same.
pub fn adopt(installed: Installed) -> Result<()> {
    let current = ADOPTED.get_or_init(|| installed.clone());
    ensure!(
        *current == installed,
        "service locations were already adopted for another installation"
    );
    Ok(())
}

/// Adopt this user's installation (`setup_role::installed_locations`, read by
/// the caller) when its state folder is `control` (`service-detached`,
/// `record-error`). Other control roots keep their explicit location. The caller
/// handles unreadable installation metadata.
pub fn adopt_for_control(control: &Path, installation: Option<Locations>) -> Result<bool> {
    let Some(locations) = installation else {
        return Ok(false);
    };
    match belongs(&normal(control)?, installed(&locations)?) {
        Some(installed) => {
            adopt(installed)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

/// The folder holding the log rings of `control`: the adopted installation's
/// `locations.logs`, otherwise `install_layout::log_parent`.
pub(crate) fn log_parent(control: &Path) -> Result<PathBuf> {
    if let Some(adopted) = ADOPTED.get()
        && let Some(logs) = logs_for(&normal(control)?, Some(adopted))
    {
        return Ok(logs);
    }
    crate::install_layout::log_parent(control)
}

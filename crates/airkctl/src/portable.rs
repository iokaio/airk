// SPDX-License-Identifier: Apache-2.0
//! Client admission from the extracted package's own launcher.
use crate::contract::{ErrorLine, ExitClass};
use anyhow::ensure;
use std::path::PathBuf;

pub(crate) const SERVICE_CONFLICT: &str = "portable_service_conflict";

pub(crate) fn extracted() -> Result<airk_ipc::portable::Package, ErrorLine> {
    let package = (|| {
        let package = airk_ipc::portable::Package::verify(
            &std::env::current_exe()?,
            airk_ipc::portable::Image::Client,
            env!("CARGO_PKG_VERSION"),
        )?;
        ensure!(
            package.i2_contract() == crate::contract::I2_CONTRACT,
            "portable client contract is incompatible"
        );
        Ok::<_, anyhow::Error>(package)
    })();
    package.map_err(|error| {
        ErrorLine::new(
            ExitClass::InstallationUnverified,
            "portable_package_unverified",
            false,
            &format!("{error:#}"),
        )
    })
}

pub(crate) fn existing_control(
    package: &airk_ipc::portable::Package,
) -> Result<Option<PathBuf>, ErrorLine> {
    package.existing_control().map_err(|error| {
        ErrorLine::new(
            ExitClass::Refused,
            "portable_storage_unverified",
            false,
            &format!("{error:#}"),
        )
    })
}

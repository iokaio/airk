// SPDX-License-Identifier: Apache-2.0
//! Installed Windows libtest peers for the disposable editor recording journey.
use crate::install::{Discovery, Verified};
use anyhow::{Context, Result, ensure};
use std::{
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

#[derive(Clone)]
pub(crate) struct PinnedFixture {
    root: PathBuf,
    control: PathBuf,
}

impl PinnedFixture {
    pub(crate) fn admit(control: &Path) -> Result<Self> {
        let control = control.canonicalize()?;
        ensure!(
            control.starts_with(std::env::temp_dir().canonicalize()?)
                && control.ends_with("i4/state"),
            "editor recording requires a disposable state under test TEMP"
        );
        let parent = control.parent().context("missing fixture installation")?;
        airk_process::user_folders::select_i4_fixture_root(parent, |root| {
            let fixture = Self {
                root: root.to_owned(),
                control: control.clone(),
            };
            fixture.verified()?;
            Ok(fixture)
        })
    }

    pub(crate) fn control(&self) -> &Path {
        &self.control
    }

    pub(crate) fn verified(&self) -> Result<Box<Verified>> {
        let pointer = self.root.join("install-pointer/current.json");
        let Discovery::Verified(install) = crate::install::read(&pointer, |signing, images| {
            airk_ipc::install_reader::verify_i4_fixture_images(&self.root, signing, images)
                .map_err(|error| ("installation_unverified".into(), error.to_string()))
        }) else {
            anyhow::bail!("unverified editor recording fixture");
        };
        ensure!(
            install.airkctl.canonicalize()? == std::env::current_exe()?.canonicalize()?
                && Path::new(&install.record.locations.state).canonicalize()? == self.control,
            "editor recording requires its pinned I4 helper and state"
        );
        Ok(install)
    }

    pub(crate) fn require_launcher(
        &self,
        handle: std::os::windows::io::BorrowedHandle<'_>,
    ) -> Result<()> {
        use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
        use windows_sys::Win32::System::Threading::QueryFullProcessImageNameW;
        let mut path = vec![0u16; 32_768];
        let mut length = path.len() as u32;
        // SAFETY: the observed launcher handle and writable UTF-16 buffer stay live for the query.
        if unsafe {
            QueryFullProcessImageNameW(handle.as_raw_handle(), 0, path.as_mut_ptr(), &mut length)
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
        let image = PathBuf::from(std::ffi::OsString::from_wide(&path[..length as usize]));
        require_same_owner(
            &airk_ipc::endpoint::process_handle_user(handle)?,
            &airk_ipc::endpoint::current_user()?,
        )?;
        ensure!(
            image.canonicalize()? == self.verified()?.airkctl.canonicalize()?,
            "editor recording launcher must be the pinned I4 helper"
        );
        Ok(())
    }

    pub(crate) fn discover(&self) -> Discovery {
        match self.verified() {
            Ok(install) => Discovery::Verified(install),
            Err(error) => Discovery::Unverified {
                code: "installation_unverified".into(),
                message: error.to_string(),
            },
        }
    }

    pub(super) fn spawn_owner(&self) -> Result<Child> {
        let install = self.verified()?;
        Ok(Command::new(&install.airkctl)
            .args([
                "--exact",
                "workbench::host::tests::scope_owner_subprocess",
                "--ignored",
                "--nocapture",
            ])
            .env_remove("AIRK_TEST_SCOPE_BROWSER_CONTROL")
            .env("AIRK_TEST_SCOPE_EDITOR_CONTROL", self.control())
            .env("AIRK_TEST_UI_EDITOR_RECORDING", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(0x08000000)
            .spawn()?)
    }
}

fn require_same_owner(observed: &str, expected: &str) -> Result<()> {
    ensure!(
        observed == expected,
        "editor recording launcher has a different owner"
    );
    Ok(())
}

#[test]
fn recording_refuses_a_different_launcher_owner() {
    assert!(require_same_owner("S-1-5-21-1-2-3-1002", "S-1-5-21-1-2-3-1001").is_err());
    assert!(require_same_owner("S-1-5-21-1-2-3-1001", "S-1-5-21-1-2-3-1001").is_ok());
}

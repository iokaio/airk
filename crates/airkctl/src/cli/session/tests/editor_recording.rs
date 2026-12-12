// SPDX-License-Identifier: Apache-2.0
use super::super::{Options, fixture_window_owner, serve_streams_with};
use crate::workbench::broker::{Broker, recording_fixture::PinnedFixture};
use anyhow::{Context, Result, ensure};
use std::path::PathBuf;

/// Only the installed libtest image can serve these real framed editor requests.
#[test]
#[ignore = "invoked by the disposable installed VS Code recording fixture"]
fn pinned_editor_recording_session() -> Result<()> {
    let control = PathBuf::from(
        std::env::var_os("AIRK_TEST_UI_EDITOR_CONTROL").context("missing editor state")?,
    );
    let fixture = PinnedFixture::admit(&control)?;
    let installed = fixture.verified()?;
    let mut options = Options::new(
        env!("CARGO_PKG_VERSION"),
        installed.record.executables.airkctl.sha256.to_string(),
    );
    options.control_root = Some(fixture.control().to_owned());
    options.label = "Workbench editor review".into();
    options.full_responses = true;
    options.capabilities = [
        "session/2",
        "tools/1",
        "window-scope/1",
        "admin-management/1",
    ]
    .map(String::from)
    .to_vec();
    fixture_window_owner(&mut options);
    let broker = Broker::with_pinned_editor_fixture(fixture)?;
    let code = serve_streams_with(std::io::stdin(), std::io::stderr(), options, broker);
    ensure!(code == 0, "installed editor session stopped with {code}");
    Ok(())
}

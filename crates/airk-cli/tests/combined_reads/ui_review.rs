// SPDX-License-Identifier: Apache-2.0
//! Capture the review surfaces while the test owns the I4 service and its catalog.
use super::super::*;
use common::i4_fixture::I4Fixture;
use std::os::windows::process::CommandExt;

#[test]
#[ignore = "writes requested UI review captures with a disposable Windows I4 install"]
fn capture_ui_review() -> Result<()> {
    let node = std::env::var_os("AIRK_TEST_UI_NODE").context("select the review Node runtime")?;
    let client = std::env::var_os("AIRK_TEST_I4_AIRKCTL").context("select the matching CLI")?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let install = I4Fixture::prepare(&std::env::temp_dir().canonicalize()?, Path::new(&client))?;
    let fixture = Fixture::prepare_topology(
        RuntimeTopology {
            dedicated_is_indexed: true,
            count: 3,
            helper: false,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: true,
        },
        Some((&install.airk, &install.control)),
    )?;
    // The console picker opens the selected project's defaults on F2.
    Connection::open(install.control.join("service-1.4.sqlite3"))?.execute(
        "INSERT INTO project_default_indexes VALUES(?1,?2)",
        params![
            fixture.projects[2].to_string(),
            fixture.indexes[2].to_string()
        ],
    )?;
    let service = install.start()?;
    let capture = (|| -> Result<()> {
        let installed = service.installation();
        let project = fixture.projects[2];
        let entry = airkctl::admin::browser_entry_for_fixture(
            &installed.control,
            env!("CARGO_PKG_VERSION"),
            "/admin/spaces/service/manage/index-library",
        )
        .map_err(|error| anyhow::anyhow!("Browser launch refused: {}", error.code))?;
        let status = Command::new(node)
            .creation_flags(0x0800_0000)
            .current_dir(&root)
            .arg("scripts/ui-review/capture.mjs")
            .arg(project.to_string())
            .arg(&installed.airkctl)
            .arg(&installed.control)
            .arg(&fixture.registrations[2].root)
            .arg(fixture.owner.path())
            .env("AIRK_UI_REVIEW_ENTRY", entry)
            .status()?;
        ensure!(status.success(), "UI capture exited with {status}");
        Ok(())
    })();
    service.shutdown()?;
    capture
}

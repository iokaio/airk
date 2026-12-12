// SPDX-License-Identifier: Apache-2.0

use super::*;
use crate::workbench_records::binding::{ReceiptFence, qualify_legacy_receipt};
use airk_core::agent_assist::{
    hook::{HOOK_SCHEMA, HookClient, HookEvent, HookEventKind, ToolKind},
    receipt::{CommandResult, UnknownReason},
};
use anyhow::{Context, Result, ensure};
use std::{fs, os::windows::process::CommandExt, path::PathBuf, process::Command};

struct Fixture {
    root: tempfile::TempDir,
    control: PathBuf,
    settings: settings::Store,
    private: PathBuf,
    sibling: PathBuf,
}

impl Fixture {
    fn new() -> Result<Self> {
        let root = airk_host::test_support::tempdir()?;
        let control = root.path().join("control");
        let private = root.path().join("Private");
        let sibling = root.path().join("Sibling");
        airk_ipc::endpoint::prepare_root(&control)?;
        fs::create_dir(&private)?;
        fs::create_dir(&sibling)?;
        let settings = settings::Store::new(control.join(settings::SETTINGS_FILE));
        Ok(Self {
            root,
            control,
            settings,
            private,
            sibling,
        })
    }

    fn permitted(&self, receipt: &RecordingReceipt<'_>) -> bool {
        enabled_with(&self.control, receipt, |profile, cwd| {
            self.settings.resolve(profile, Some(cwd)).settings
        })
    }

    fn silence(&self, folder: Option<&Path>) -> Result<()> {
        let folders: Vec<_> = folder.into_iter().map(Path::to_string_lossy).collect();
        let bytes = serde_json::to_vec(&serde_json::json!({ "folders": folders }))?;
        airk_ipc::private_record::write_private(
            &self.control,
            agent_hooks::SILENT_FILE,
            &bytes,
            4096,
            true,
        )
    }

    fn disable_event(&self, folder: &Path) -> Result<()> {
        let key = format!("[repository:{}]", folder.display());
        let bytes = serde_json::to_vec(&serde_json::json!({
            (key): { "hooks.events.postToolUse": false }
        }))?;
        fs::write(self.control.join(settings::SETTINGS_FILE), bytes)?;
        Ok(())
    }
}

fn event(path: &Path) -> HookEvent {
    HookEvent {
        schema: HOOK_SCHEMA.into(),
        client: HookClient::ClaudeCode,
        session: "policy-fixture".into(),
        agent: None,
        cwd: path.to_string_lossy().into_owned(),
        event: HookEventKind::PostToolUse {
            tool: ToolKind::Other,
            paths: vec![],
        },
        observations: vec![],
        tool_evidence: None,
        failure_link: None,
        command_result: Some(
            CommandResult::Unknown(UnknownReason::UnsupportedRunnerOrFormat).into(),
        ),
        profile: None,
    }
}

fn for_recording(event: &HookEvent) -> Option<RecordingReceipt<'_>> {
    qualify_legacy_receipt(event, ReceiptFence::Instance, true, true)
        .expect("valid receipt route")
        .expect("qualified receipt")
        .for_recording()
}

fn assert_canonical_opt_outs(fixture: &Fixture, alias: &Path) -> Result<()> {
    let aliased = event(alias);
    let receipt = for_recording(&aliased).context("expected a resolved alias")?;
    assert_eq!(receipt.cwd(), fixture.private.canonicalize()?);
    assert!(fixture.permitted(&receipt));

    let sibling = event(&fixture.sibling);
    let sibling = for_recording(&sibling).context("expected a resolved sibling")?;
    fixture.silence(Some(&fixture.private))?;
    assert!(!fixture.permitted(&receipt));
    assert!(fixture.permitted(&sibling));

    fixture.silence(None)?;
    fixture.disable_event(&fixture.private)?;
    assert!(!fixture.permitted(&receipt));
    assert!(fixture.permitted(&sibling));
    Ok(())
}

#[test]
fn parent_component_alias_respects_canonical_opt_outs() -> Result<()> {
    let fixture = Fixture::new()?;
    let alias = fixture.sibling.join("..").join("Private");
    assert_canonical_opt_outs(&fixture, &alias)
}

#[test]
fn windows_case_and_separator_variant_respects_canonical_opt_outs() -> Result<()> {
    let fixture = Fixture::new()?;
    let alias = fixture.root.path().join("pRIVATE");
    let alias = alias.to_string_lossy().replace('\\', "/");
    assert_canonical_opt_outs(&fixture, Path::new(&alias))
}

#[test]
fn linked_directory_respects_canonical_opt_outs() -> Result<()> {
    let fixture = Fixture::new()?;
    let link = fixture.root.path().join("Alias");
    match std::os::windows::fs::symlink_dir(&fixture.private, &link) {
        Ok(()) => eprintln!("Directory symbolic link created"),
        Err(error) if error.raw_os_error() == Some(1314) => {
            // A junction exercises directory reparse resolution without symlink privileges.
            let output = Command::new("cmd.exe")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&link)
                .arg(&fixture.private)
                .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
                .output()?;
            ensure!(
                output.status.success(),
                "directory junction creation failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            eprintln!("Directory junction created (symlink privilege unavailable)");
        }
        Err(error) => return Err(error.into()),
    }
    let checked = assert_canonical_opt_outs(&fixture, &link);
    fs::remove_dir(&link)?;
    checked
}

#[test]
fn submitted_alias_still_respects_its_own_opt_outs() -> Result<()> {
    let fixture = Fixture::new()?;
    let alias = fixture.sibling.join("..").join("Private");
    let aliased = event(&alias);
    let receipt = for_recording(&aliased).context("expected a resolved alias")?;
    let canonical = event(&fixture.private);
    let canonical = for_recording(&canonical).context("expected a resolved directory")?;

    fixture.silence(Some(&alias))?;
    assert!(!fixture.permitted(&receipt));
    assert!(fixture.permitted(&canonical));

    fixture.silence(None)?;
    fixture.disable_event(&alias)?;
    assert!(!fixture.permitted(&receipt));
    assert!(fixture.permitted(&canonical));
    Ok(())
}

#[test]
fn missing_regular_or_relative_cwd_cannot_record() -> Result<()> {
    let fixture = Fixture::new()?;
    let regular_file = fixture.root.path().join("file");
    fs::write(&regular_file, b"fixture")?;
    for cwd in [
        fixture.root.path().join("absent"),
        regular_file,
        PathBuf::from("."),
    ] {
        assert!(for_recording(&event(&cwd)).is_none(), "{cwd:?}");
    }
    Ok(())
}

#[tokio::test]
async fn event_opt_out_applies_while_host_membership_is_pending() -> Result<()> {
    let fixture = Fixture::new()?;
    let event = event(&fixture.sibling.join("..").join("Private"));
    let receipt = for_recording(&event).context("expected a resolved alias")?;
    assert!(fixture.permitted(&receipt));
    let (requested, pending) = tokio::sync::oneshot::channel();
    let (approve, response) = tokio::sync::oneshot::channel();
    let membership = async {
        requested.send(()).expect("policy mutator pending");
        response.await.expect("host membership response")
    };
    let opt_out = async {
        pending.await.context("membership request started")?;
        fixture.disable_event(&fixture.private)?;
        approve.send(true).expect("membership request pending");
        Ok::<_, anyhow::Error>(())
    };

    let (allowed, changed) = tokio::join!(
        check_membership(|| fixture.permitted(&receipt), membership),
        opt_out
    );
    changed?;
    assert!(!allowed);
    Ok(())
}

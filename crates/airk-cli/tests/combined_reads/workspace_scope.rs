// SPDX-License-Identifier: Apache-2.0
//! The scope of a read that names no folder or group. A public command sends
//! its working directory, and the service chooses: the saved default of the
//! nearest folder, else the one indexed folder that covers the directory. It
//! never falls back to every folder.
//!
//! The fixture nests `source2` in `source0`, so folders 0 and 2 both cover
//! `source2` and only folder 0 covers the rest of `source0`. Every folder
//! holds `api/policy.md` with the text `boundaryneedle <folder> api`.
use super::{super::*, evidence_delivery::ask};
use airk_core::{
    agent_workspace::WorkspaceScopeDefaultRequest,
    evidence_read::{EvidenceReadError, EvidenceReadReply, EvidenceResult},
    read_scope::EvidenceBase,
};

const BUDGET: Duration = Duration::from_secs(60);

async fn search(
    fixture: &Fixture,
    workspace: &Path,
) -> Result<std::result::Result<EvidenceReadReply, EvidenceReadError>> {
    let base = EvidenceBase::Workspace {
        path: workspace.to_str().context("workspace path")?.into(),
    };
    ask(
        fixture,
        json!({
            "base": base,
            "operation": {"op":"search","input":{"query":"boundaryneedle","limit":32}},
        }),
        BUDGET,
    )
    .await
}

/// The read from `workspace` answers from `folder` alone.
async fn assert_reads(fixture: &Fixture, workspace: &Path, folder: usize) -> Result<()> {
    let reply = search(fixture, workspace)
        .await?
        .map_err(|error| anyhow::anyhow!("{} refused: {error:?}", workspace.display()))?;
    let members: Vec<_> = reply
        .status
        .members
        .iter()
        .map(|member| member.index_id)
        .collect();
    assert_eq!(members, [fixture.indexes[folder]], "{workspace:?}");
    let EvidenceResult::Search(output) = &reply.result else {
        anyhow::bail!("a search replied with a file");
    };
    assert!(
        output
            .results
            .iter()
            .any(|result| result.path == "api/policy.md"),
        "{output:?}"
    );
    assert!(
        output
            .results
            .iter()
            .all(|result| result.at.index_id == fixture.indexes[folder]),
        "{output:?}"
    );
    Ok(())
}

/// The owner learns why no scope was chosen. The refusal has no candidates:
/// only an ambiguous name lists them (`evidence_scenarios`).
async fn assert_refused(fixture: &Fixture, workspace: &Path, code: &str) -> Result<()> {
    match search(fixture, workspace).await? {
        Ok(reply) => anyhow::bail!("{} was answered: {reply:?}", workspace.display()),
        Err(error) => {
            assert_eq!(error.code, code, "{workspace:?}");
            assert!(!error.retryable, "{error:?}");
            assert_eq!(error.retry_after_ms, None, "{error:?}");
            assert!(error.details.is_none(), "{error:?}");
            assert!(error.context.is_none(), "{error:?}");
        }
    }
    Ok(())
}

async fn set_default(fixture: &Fixture, workspace: &Path, folder: Option<usize>) -> Result<()> {
    let workspace = workspace.to_str().context("workspace path")?;
    let index_ids: Vec<_> = folder.map(|n| fixture.indexes[n]).into_iter().collect();
    let response = crate::common::registry::request(
        &fixture.control,
        ControlMethod::WorkspaceScopeDefault(WorkspaceScopeDefaultRequest {
            folders: vec![workspace.into()],
            index_ids: index_ids.clone(),
            index_set_ids: Vec::new(),
        }),
    )
    .await?;
    let ControlResponse::WorkspaceScopeDefaults(saved) = response else {
        anyhow::bail!("default refused: {}", serde_json::to_string(&response)?);
    };
    let stored = saved
        .entries
        .iter()
        .find(|entry| entry.folder == workspace)
        .map(|entry| entry.index_ids.clone())
        .unwrap_or_default();
    assert_eq!(stored, index_ids, "{workspace}");
    Ok(())
}

#[tokio::test]
async fn a_read_without_a_scope_uses_the_nearest_default_or_the_one_covering_folder() -> Result<()>
{
    let fixture = Fixture::with_agent_code(true, true)?;
    let _service = fixture.start().await?;
    let outer = PathBuf::from(&fixture.registrations[0].root);
    let inner = PathBuf::from(&fixture.registrations[2].root);
    let api = outer.join("api");
    let feature = api.join("feature");
    fs::create_dir(&feature)?;

    // One covering folder answers, whole, from any directory below it.
    for workspace in [&outer, &api, &feature, &outer.join("private")] {
        assert_reads(&fixture, workspace, 0).await?;
    }
    // Two folders cover the inner source, and none covers the directory that
    // holds them all.
    assert_refused(&fixture, &inner, "scope_name_ambiguous").await?;
    let outside = outer.parent().context("fixture base")?;
    assert_refused(&fixture, outside, "scope_required").await?;

    // Folder 1 covers neither directory. The nearest saved default wins over
    // the covering folder and over an ambiguous one.
    set_default(&fixture, &outer, Some(0)).await?;
    set_default(&fixture, &api, Some(1)).await?;
    set_default(&fixture, &inner, Some(1)).await?;
    assert_reads(&fixture, &feature, 1).await?;
    assert_reads(&fixture, &outer.join("private"), 0).await?;
    assert_reads(&fixture, &inner, 1).await?;

    // Clearing a default restores the next one, then the covering folder.
    set_default(&fixture, &api, None).await?;
    set_default(&fixture, &inner, None).await?;
    assert_reads(&fixture, &feature, 0).await?;
    assert_reads(&fixture, &inner, 0).await?;
    set_default(&fixture, &outer, None).await?;
    assert_reads(&fixture, &feature, 0).await?;
    assert_refused(&fixture, &inner, "scope_name_ambiguous").await
}

/// An agent gets one fixed refusal for both, which does not say how many
/// folders cover its directory or which.
#[tokio::test]
async fn an_agent_cannot_tell_an_ambiguous_workspace_from_an_unknown_one() -> Result<()> {
    let fixture = Fixture::with_agent_code(true, true)?;
    let _service = fixture.start().await?;
    let inner = PathBuf::from(&fixture.registrations[2].root);
    let outside = Path::new(&fixture.registrations[0].root)
        .parent()
        .context("fixture base")?
        .to_owned();
    let mut mcp = McpSession::start_scope(&fixture, http::Scope::none())?;
    let mut refusals = Vec::new();
    for (id, workspace) in [(2, &inner), (3, &outside)] {
        let reply = mcp.request(
            id,
            "tools/call",
            json!({"name":"find_code","arguments":{"query":"boundaryneedle","workspace":workspace}}),
        )?;
        let refused = &reply["result"];
        assert_eq!(refused["isError"], true, "{reply}");
        assert_eq!(
            refused["structuredContent"],
            json!({"error":{"code":"scoped_read_unavailable",
                "message":"Open read refused: scoped_read_unavailable."}})
        );
        for index in &fixture.indexes {
            assert!(!reply.to_string().contains(&index.to_string()), "{reply}");
        }
        refusals.push(refused.clone());
    }
    assert_eq!(refusals[0], refusals[1]);
    Ok(())
}

/// The data of `airk search` in a process whose working directory is
/// `workspace`, spelled as a shell shows it, or the code of its refusal.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
async fn public_search_in(
    fixture: &Fixture,
    workspace: &Path,
) -> Result<std::result::Result<Value, String>> {
    use std::os::windows::process::CommandExt;
    let mut command = fixture_child_command(
        &fixture
            .isolated_i4
            .as_ref()
            .context("private I4 installation")?
            .airkctl,
    );
    command
        .creation_flags(0x0800_0000)
        .current_dir(workspace)
        .arg("--service-runtime-dir")
        .arg(&fixture.control)
        .args(["search", "boundaryneedle", "--json"]);
    let (command, output) = tokio::task::spawn_blocking(move || {
        read_retry::public_read(&command).map(|output| (command, output))
    })
    .await??;
    common::ctl::answers(&command.get_args().collect::<Vec<_>>(), &output)?;
    if output.status.success() {
        return Ok(Ok(common::ctl::data(&output)?));
    }
    let (exit, error, data) = common::ctl::error(&output)?;
    assert_eq!(exit, 1, "{error}");
    assert_eq!(error["retryable"], false, "{error}");
    assert!(data.is_null(), "{data}");
    Ok(Err(error["code"].as_str().context("code")?.to_owned()))
}

/// The folder `n` as a process sees its own working directory: without the
/// `\\?\` of the stored path.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn shell_path(fixture: &Fixture, n: usize) -> PathBuf {
    let stored = &fixture.registrations[n].root;
    stored.strip_prefix(r"\\?\").unwrap_or(stored).into()
}

/// The in-process client of the other tests has no working directory, so a
/// child process proves that the command line sends its own.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[tokio::test]
async fn a_public_read_uses_the_default_saved_for_its_working_directory() -> Result<()> {
    let fixture = Fixture::with_agent_code(true, true)?;
    let _service = fixture.start().await?;
    let outer = shell_path(&fixture, 0);
    set_default(&fixture, &outer.join("private"), Some(1)).await?;
    set_default(&fixture, &outer.join("api"), Some(0)).await?;
    for (directory, folder) in [("private", 1), ("api", 0)] {
        let found = public_search_in(&fixture, &outer.join(directory)).await?;
        let found = found.map_err(|code| anyhow::anyhow!("{directory}: {code}"))?;
        assert_only_folder(&fixture, &found, folder);
    }
    let outside = outer.parent().context("fixture base")?;
    assert_eq!(
        public_search_in(&fixture, outside).await?.unwrap_err(),
        "scope_required"
    );
    Ok(())
}

/// Without a saved default, the one indexed folder that covers the working
/// directory answers, and two that cover it are ambiguous.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
#[tokio::test]
async fn a_public_read_finds_the_folder_that_covers_its_working_directory() -> Result<()> {
    let fixture = Fixture::with_agent_code(true, true)?;
    let _service = fixture.start().await?;
    let outer = shell_path(&fixture, 0);
    for directory in [outer.clone(), outer.join("api")] {
        let found = public_search_in(&fixture, &directory).await?;
        let found = found.map_err(|code| anyhow::anyhow!("{}: {code}", directory.display()))?;
        assert_only_folder(&fixture, &found, 0);
    }
    assert_eq!(
        public_search_in(&fixture, &shell_path(&fixture, 2))
            .await?
            .unwrap_err(),
        "scope_name_ambiguous"
    );
    Ok(())
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
fn assert_only_folder(fixture: &Fixture, found: &Value, folder: usize) {
    let text = found.to_string();
    for (n, index) in fixture.indexes.iter().enumerate() {
        assert_eq!(text.contains(&index.to_string()), n == folder, "{found}");
    }
}

// SPDX-License-Identifier: Apache-2.0
//! The scope of a read that names no folder or group. A public command sends
//! its working directory, and the service chooses: the saved default of the
//! nearest folder, else the one indexed folder that covers the directory. It
//! never falls back to every folder.
//!
//! The fixture nests `source2` in `source0`, so folders 0 and 2 both cover
//! `source2` and only folder 0 covers the rest of `source0`. Every folder
//! holds `api/policy.md` with the text `boundaryneedle <folder> api`.
use super::{
    super::*,
    agent_tools::{Chosen, agent, unavailable},
    evidence_delivery::ask,
};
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
    for workspace in [&inner, &outside] {
        let chosen = Chosen {
            scope: None,
            workspace: Some(workspace.to_str().context("workspace path")?.into()),
        };
        let find = json!({"query":"boundaryneedle"});
        let reply = agent(&fixture, &chosen, "search", find).await?;
        assert_eq!(reply, unavailable(), "{workspace:?}");
    }
    Ok(())
}

/// The data of `airk search` in a process whose working directory is
/// `workspace`, spelled as a shell shows it, or the code of its refusal.
#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
async fn public_search_in(
    fixture: &Fixture,
    workspace: &Path,
) -> Result<std::result::Result<Value, String>> {
    public_from(fixture, workspace, &["search", "boundaryneedle", "--json"]).await
}

#[cfg(all(windows, debug_assertions, feature = "test-i4-fixture"))]
async fn public_from(
    fixture: &Fixture,
    workspace: &Path,
    arguments: &[&str],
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
        .args(arguments);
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

#[tokio::test]
async fn t07_workspace_read_compares_long_and_short_spellings() -> Result<()> {
    t07_workspace_read(WorkspaceSpelling::Short).await
}

#[tokio::test]
#[ignore = "requires an owned NTFS directory symbolic link"]
async fn t07_workspace_read_from_a_linked_spelling() -> Result<()> {
    t07_workspace_read(WorkspaceSpelling::Link).await
}

#[tokio::test]
#[ignore = "set AIRK_TEST_T07_MAPPED_SCRATCH to an existing private SMB drive path for the fixture scratch"]
async fn t07_workspace_read_from_a_mapped_drive() -> Result<()> {
    let mapped = std::env::var_os("AIRK_TEST_T07_MAPPED_SCRATCH")
        .map(PathBuf::from)
        .context("mapped leg requires an existing private SMB mapping to the fixture scratch")?;
    let Some(std::path::Component::Prefix(prefix)) = mapped.components().next() else {
        anyhow::bail!("the mapped scratch must be a drive-letter path");
    };
    ensure!(
        matches!(prefix.kind(), std::path::Prefix::Disk(_)) && mapped.is_absolute(),
        "the mapped scratch must be an absolute drive-letter path"
    );
    ensure!(
        fs::canonicalize(&mapped)?
            .to_string_lossy()
            .starts_with(r"\\?\UNC\"),
        "the provided scratch spelling must resolve through a mapped network drive"
    );
    let local = std::env::var_os("AIRK_TEST_T07_LOCAL_SCRATCH").map(PathBuf::from);
    let workspace = match &local {
        Some(path) => {
            ensure!(path.is_absolute(), "the local share path must be absolute");
            Some(tempfile::tempdir_in(path)?)
        }
        None => None,
    };
    let native = local
        .or_else(|| std::env::var_os("AIRK_PRIVATE_CENSUS_BASE").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir)
        .canonicalize()?;
    ensure!(
        !native.to_string_lossy().starts_with(r"\\?\UNC\"),
        "the local path must be native"
    );
    t07_workspace_read(WorkspaceSpelling::Mapped {
        mapped,
        native,
        workspace: workspace
            .as_ref()
            .map(|directory| directory.path().to_owned()),
    })
    .await
}

enum WorkspaceSpelling {
    Short,
    Link,
    Mapped {
        mapped: PathBuf,
        native: PathBuf,
        workspace: Option<PathBuf>,
    },
}

async fn t07_workspace_read(spelling: WorkspaceSpelling) -> Result<()> {
    use super::evidence_scenarios::{t07_make_directory_link, t07_short_path};
    let fixture = Fixture::with_agent_code(true, true)?;
    let _service = fixture.start().await?;
    let workspace = match &spelling {
        WorkspaceSpelling::Mapped {
            workspace: Some(path),
            ..
        } => path.clone(),
        _ => shell_path(&fixture, 0),
    };
    let long = workspace.join("Long Scoped Workspace");
    fs::create_dir(&long)?;
    set_default(&fixture, &long, Some(1)).await?;
    let answer = async |workspace: &Path| {
        public_from(&fixture, workspace, &["read", "api/policy.md", "--json"]).await
    };
    let observed = async |workspace: &Path, expected: usize| -> Result<()> {
        let reply = answer(workspace)
            .await?
            .map_err(|error| anyhow::anyhow!("{}: {error}", workspace.display()))?;
        assert_only_folder(&fixture, &reply, expected);
        assert!(
            reply
                .to_string()
                .contains(&format!("boundaryneedle {expected} api")),
            "{reply}"
        );
        Ok(())
    };
    let refused = async |workspace: &Path| -> Result<()> {
        let reply = answer(workspace).await?;
        assert_eq!(
            reply,
            Err("scope_required".to_owned()),
            "{}",
            workspace.display()
        );
        Ok(())
    };
    observed(&long, 1).await?;
    match spelling {
        WorkspaceSpelling::Short => {
            let short = t07_short_path(&long)?;
            refused(&short).await?;
            let short_leaf = long.with_file_name(short.file_name().context("8.3 workspace name")?);
            assert_eq!(fs::canonicalize(&short_leaf)?, fs::canonicalize(&long)?);
            observed(&short_leaf, 0).await?;
        }
        WorkspaceSpelling::Link => {
            let linked = fixture.owner.path().join("workspace-alias");
            t07_make_directory_link(&long, &linked)?;
            assert_eq!(fs::canonicalize(&linked)?, fs::canonicalize(&long)?);
            let answer = refused(&linked).await;
            fs::remove_dir(linked)?;
            answer?;
        }
        WorkspaceSpelling::Mapped { mapped, native, .. } => {
            let physical = long.canonicalize()?;
            let aliased = mapped.join(physical.strip_prefix(&native)?);
            let witness = airk_kernel::service_broker::new_instance_id()?.to_string();
            fs::write(long.join("mapped-fixture-witness"), witness.as_bytes())?;
            assert_eq!(
                fs::read_to_string(aliased.join("mapped-fixture-witness"))?,
                witness,
                "mapped drive does not name this private fixture"
            );
            refused(&aliased).await?;
        }
    }
    Ok(())
}

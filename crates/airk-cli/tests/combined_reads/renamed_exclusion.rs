// SPDX-License-Identifier: Apache-2.0
//! Feedback #31: an excluded folder stays out of what an agent gets over MCP
//! when it is renamed or moved. An excluded file, and a new folder, do not. Every
//! scan here is the service's own, started by the real folder watch.
use super::{super::*, agent_tools::called};
use crate::permanent_trim::{apply_policy, policy_draft, policy_key, policy_revision, wait_policy};
use airk_core::{
    catalog_management::CatalogOperation, catalog_source_draft::SourceMutationSelection,
    index_catalog::PathScope, service_watch::WatchBackend,
};

const FOLDER: usize = 2;
const NAME: &str = "Fictional Project 2";
const TEXT: &str = "pelicanledger";
const MARKER: &str = "heronmarker";
const WAIT: Duration = Duration::from_secs(120);

fn selection(kind: PathScope, path: &str) -> SourceMutationSelection {
    SourceMutationSelection::TrimPath {
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([52; 16])),
        kind,
        path: path.into(),
    }
}

/// The paths and the whole reply of one agent search through `airk mcp call`.
async fn search(fixture: &Fixture, text: &str) -> Result<(Vec<String>, Value)> {
    search_in(fixture, NAME, text).await
}

async fn search_in(fixture: &Fixture, name: &str, text: &str) -> Result<(Vec<String>, Value)> {
    let deadline = Instant::now() + WAIT;
    loop {
        let reply = called(fixture, name, "search", &json!({"query":text,"limit":16})).await?;
        let Some(rows) = reply["result"]["output"]["results"].as_array() else {
            // The catalog moves while the service settles a scan.
            ensure!(Instant::now() < deadline, "{reply}");
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let mut paths: Vec<_> = rows
            .iter()
            .filter_map(|row| row["path"].as_str().map(str::to_owned))
            .collect();
        paths.sort();
        paths.dedup();
        return Ok((paths, reply));
    }
}

async fn watched(fixture: &Fixture) -> Result<()> {
    let project = fixture.registrations[FOLDER].binding;
    let request = |method| crate::common::registry::request(&fixture.control, method);
    request(ControlMethod::ConfigureWatch {
        project,
        enabled: true,
    })
    .await?;
    fixture_pause(fixture, FOLDER, false).await?;
    let deadline = Instant::now() + WAIT;
    loop {
        let ControlResponse::Watch { observation, .. } =
            request(ControlMethod::Watch { project }).await?
        else {
            anyhow::bail!("watch observation was refused");
        };
        if observation.native_roots == 1 && observation.backend == WatchBackend::Native {
            return Ok(());
        }
        ensure!(Instant::now() < deadline, "{observation:?}");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The watch has walked the folder with its new names and goes on natively: only
/// then does the index count as current again. It would not if the walk had read the
/// ignore file of the excluded folder.
async fn still_watched(fixture: &Fixture, case: &Case) -> Result<()> {
    let index = fixture.indexes[FOLDER].to_string();
    let deadline = Instant::now() + WAIT;
    loop {
        let status = public(fixture, &["index", "status", "--in", &index, "--json"]).await?;
        let row = common::ctl::data(&status)?["folders"][0].clone();
        if row["index_status"]["freshness"]["state"] == "current" {
            break;
        }
        ensure!(Instant::now() < deadline, "{}: {row}", case.name);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let project = fixture.registrations[FOLDER].binding;
    let method = ControlMethod::Watch { project };
    let reply = crate::common::registry::request(&fixture.control, method).await?;
    let ControlResponse::Watch { observation, .. } = reply else {
        anyhow::bail!("watch observation was refused");
    };
    assert_eq!(observation.failure, None, "{}: {observation:?}", case.name);
    assert_eq!(observation.backend, WatchBackend::Native, "{}", case.name);
    Ok(())
}

/// Save a file that names this scan and wait until an agent finds it.
async fn scanned(fixture: &Fixture, turn: &str) -> Result<()> {
    let root = Path::new(&fixture.registrations[FOLDER].root);
    fs::write(
        root.join(format!("open/{turn}.md")),
        format!("{MARKER}{turn}\n"),
    )?;
    let deadline = Instant::now() + WAIT;
    while search(fixture, &format!("{MARKER}{turn}"))
        .await?
        .0
        .is_empty()
    {
        ensure!(Instant::now() < deadline, "no automatic scan for {turn}");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Ok(())
}

struct Case {
    name: &'static str,
    kind: PathScope,
    excluded: &'static str,
    change: fn(&Path) -> Result<()>,
    /// The folder keeps its exclusion under this name.
    follows: Option<&'static str>,
    /// The exclusion was saved by a version that did not remember folders.
    earlier: bool,
    /// The folder appears only after its path was excluded, so a scan learns which
    /// one it is and nothing else says so.
    late: bool,
    /// What an agent finds afterwards.
    found: &'static [&'static str],
}

/// Exclude the path of `case`. A running scan refuses the change without an effect.
async fn exclude(fixture: &Fixture, case: &Case) -> Result<()> {
    let deadline = Instant::now() + WAIT;
    for nonce in 41.. {
        let draft = policy_draft(fixture, nonce, selection(case.kind, case.excluded)).await?;
        match apply_policy(fixture, &draft).await {
            Ok(()) => break,
            Err(error) if error.to_string().contains("source_change_busy") => {
                ensure!(Instant::now() < deadline, "{error}");
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            Err(error) => return Err(error),
        }
    }
    wait_policy(fixture).await?;
    Ok(())
}

async fn check(case: Case) -> Result<()> {
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let mut service = fixture.start().await?;
    let root = Path::new(&fixture.registrations[FOLDER].root);
    fs::create_dir(root.join("open"))?;
    let secret = || -> Result<()> {
        fs::create_dir(root.join("secret"))?;
        Ok(fs::write(
            root.join("secret/draft.md"),
            format!("{TEXT} row 42\n"),
        )?)
    };
    if !case.late {
        secret()?;
    }
    watched(&fixture).await?;
    scanned(&fixture, "first").await?;
    let (indexed, _) = search(&fixture, TEXT).await?;
    assert_eq!(indexed.is_empty(), case.late, "{}: {indexed:?}", case.name);

    exclude(&fixture, &case).await?;
    scanned(&fixture, "excluded").await?;
    if case.late {
        // The watch goes on with the exclusion and knows no folder of it.
        still_watched(&fixture, &case).await?;
        secret()?;
        scanned(&fixture, "appeared").await?;
    }
    let (before, _) = search(&fixture, TEXT).await?;
    assert!(before.is_empty(), "{}: {before:?}", case.name);

    if case.follows.is_some() {
        fs::write(root.join("secret/.airkignore"), b"\0\xff")?;
    }
    if case.earlier {
        service = restarted(&fixture, service, true, None).await?;
        scanned(&fixture, "updated").await?;
    }
    (case.change)(root)?;
    scanned(&fixture, "changed").await?;
    let (after, reply) = search(&fixture, TEXT).await?;
    let listed = public(&fixture, &["mcp", "access", "list", "--json"]).await?;
    let list: Value = serde_json::from_slice(&listed.stdout)?;
    let status = common::ctl::data(
        &public(
            &fixture,
            &[
                "index",
                "status",
                "--in",
                &fixture.indexes[FOLDER].to_string(),
                "--json",
            ],
        )
        .await?,
    )?;
    eprintln!(
        "CASE {} found={after:?}\nREPLY {reply}\nACCESS {list}\nRENAMED {}",
        case.name, status["folders"][0]["renamed"]
    );
    assert_eq!(after, case.found, "{}", case.name);
    // The search result carries the text itself, not only the path.
    assert_eq!(
        reply["result"]["output"]["results"]
            .to_string()
            .contains(TEXT),
        !case.found.is_empty()
    );
    let row = &status["folders"][0];
    let Some(name) = case.follows else {
        assert!(row.get("renamed").is_none(), "{}: {row}", case.name);
        return Ok(());
    };
    // Only the owner learns where the folder is now.
    assert_eq!(row["renamed"]["renamed_total"], 1, "{}: {row}", case.name);
    assert_eq!(row["renamed"]["folders"][0]["from"]["path"], case.excluded);
    assert_eq!(row["renamed"]["folders"][0]["to"], name);
    assert!(row.get("missing_exclusions").is_none(), "{row}");
    quiet(&fixture, &case, name).await?;

    // The next scan changes nothing, nor does a new start of the service, even
    // if the folder got another name in between.
    scanned(&fixture, "again").await?;
    still_watched(&fixture, &case).await?;
    assert!(search(&fixture, TEXT).await?.0.is_empty(), "{}", case.name);
    let later = "harrierbox";
    service = restarted(&fixture, service, false, Some((name, later))).await?;
    assert!(search(&fixture, TEXT).await?.0.is_empty(), "{}", case.name);
    scanned(&fixture, "restarted").await?;
    assert!(search(&fixture, TEXT).await?.0.is_empty(), "{}", case.name);
    quiet(&fixture, &case, name).await?;
    quiet(&fixture, &case, later).await?;
    still_watched(&fixture, &case).await?;
    drop(service);
    Ok(())
}

/// Neither an agent nor the log gets the new name of the folder.
async fn quiet(fixture: &Fixture, case: &Case, name: &str) -> Result<()> {
    for (tool, input) in [
        ("search", json!({"query":"draft","limit":16})),
        ("search", json!({"query":TEXT,"limit":16})),
        ("project_overview", json!({})),
    ] {
        let reply = called(fixture, NAME, tool, &input).await?;
        assert!(
            reply.get("error").is_none(),
            "{} {tool}: {reply}",
            case.name
        );
        let reply = reply.to_string();
        assert!(!reply.contains(name), "{} {tool}: {reply}", case.name);
    }
    let log = fs::read_to_string(fixture.owner.path().join("service.log"))?;
    assert!(!log.contains(name), "{}: {log}", case.name);
    let method = ControlMethod::Logs { limit: 32 };
    let logs = crate::common::registry::request(&fixture.control, method).await?;
    let logs = serde_json::to_string(&logs)?;
    assert!(!logs.contains(name), "{}: {logs}", case.name);
    Ok(())
}

async fn stopped(fixture: &Fixture, mut service: OwnedProcess) -> Result<()> {
    crate::common::registry::request(&fixture.control, ControlMethod::Shutdown).await?;
    let deadline = Instant::now() + WAIT;
    while service.child.try_wait()?.is_none() {
        ensure!(Instant::now() < deadline, "the service did not stop");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

/// Stop the service and start it again. `earlier` takes the remembered folders
/// out of the saved record, which is then the one that 1.10.3 writes. `rename`
/// names a folder anew while no service runs.
async fn restarted(
    fixture: &Fixture,
    service: OwnedProcess,
    earlier: bool,
    rename: Option<(&str, &str)>,
) -> Result<OwnedProcess> {
    stopped(fixture, service).await?;
    if let Some((from, to)) = rename {
        let root = Path::new(&fixture.registrations[FOLDER].root);
        fs::rename(root.join(from), root.join(to))?;
    }
    if earlier {
        let db = Connection::open(fixture.control.join("service-1.4.sqlite3"))?;
        // The service needs its write-ahead log to stay where it is.
        db.set_db_config(
            rusqlite::config::DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE,
            true,
        )?;
        let index = fixture.indexes[FOLDER].to_string();
        let payload: Vec<u8> = db.query_row(
            "SELECT payload FROM index_source_policies WHERE index_id=?1",
            [&index],
            |row| row.get(0),
        )?;
        let mut record: Value = serde_json::from_slice(&payload)?;
        ensure!(
            (record.as_object_mut().context("no record")?)
                .remove("remembered")
                .is_some(),
            "the exclusion did not remember its folder"
        );
        ensure!(
            db.execute(
                "UPDATE index_source_policies SET payload=?1 WHERE index_id=?2",
                rusqlite::params![serde_json::to_vec(&record)?, index],
            )? == 1
        );
    }
    let service = fixture.start().await?;
    watched(fixture).await?;
    Ok(service)
}

#[tokio::test]
async fn an_agent_never_finds_an_excluded_folder_after_its_rename() -> Result<()> {
    check(Case {
        name: "renamed",
        kind: PathScope::Subtree,
        excluded: "secret",
        change: |root| Ok(fs::rename(root.join("secret"), root.join("kestrelbox"))?),
        follows: Some("kestrelbox"),
        earlier: false,
        late: false,
        found: &[],
    })
    .await
}

#[tokio::test]
async fn an_excluded_folder_that_appears_later_is_followed_too() -> Result<()> {
    check(Case {
        name: "late",
        kind: PathScope::Subtree,
        excluded: "secret",
        change: |root| Ok(fs::rename(root.join("secret"), root.join("kestrelbox"))?),
        follows: Some("kestrelbox"),
        earlier: false,
        late: true,
        found: &[],
    })
    .await
}

/// The folder still has its excluded path when AIRK is updated. The first scan
/// of the new version remembers it.
#[tokio::test]
async fn an_exclusion_from_before_the_update_follows_its_folder_too() -> Result<()> {
    check(Case {
        name: "updated",
        kind: PathScope::Subtree,
        excluded: "secret",
        change: |root| Ok(fs::rename(root.join("secret"), root.join("kestrelbox"))?),
        follows: Some("kestrelbox"),
        earlier: true,
        late: false,
        found: &[],
    })
    .await
}

#[tokio::test]
async fn an_agent_never_finds_an_excluded_folder_after_a_move_inside_the_source() -> Result<()> {
    check(Case {
        name: "moved",
        kind: PathScope::Subtree,
        excluded: "secret",
        change: |root| {
            fs::create_dir(root.join("open/deeper"))?;
            Ok(fs::rename(
                root.join("secret"),
                root.join("open/deeper/kestrelbox"),
            )?)
        },
        follows: Some("open/deeper/kestrelbox"),
        earlier: false,
        late: false,
        found: &[],
    })
    .await
}

#[tokio::test]
async fn an_agent_finds_an_excluded_file_after_its_rename() -> Result<()> {
    check(Case {
        name: "file",
        kind: PathScope::Exact,
        excluded: "secret/draft.md",
        change: |root| {
            Ok(fs::rename(
                root.join("secret/draft.md"),
                root.join("secret/other.md"),
            )?)
        },
        follows: None,
        earlier: false,
        late: false,
        found: &["secret/other.md"],
    })
    .await
}

#[tokio::test]
async fn an_agent_finds_nothing_of_a_deleted_excluded_folder() -> Result<()> {
    check(Case {
        name: "deleted",
        kind: PathScope::Subtree,
        excluded: "secret",
        change: |root| Ok(fs::remove_dir_all(root.join("secret"))?),
        follows: None,
        earlier: false,
        late: false,
        found: &[],
    })
    .await
}

#[tokio::test]
async fn an_agent_finds_a_new_folder_after_an_excluded_one_was_deleted() -> Result<()> {
    check(Case {
        name: "replaced",
        kind: PathScope::Subtree,
        excluded: "secret",
        change: |root| {
            fs::remove_dir_all(root.join("secret"))?;
            fs::create_dir(root.join("fresh"))?;
            Ok(fs::write(
                root.join("fresh/new.md"),
                format!("{TEXT} new\n"),
            )?)
        },
        follows: None,
        earlier: false,
        late: false,
        found: &["fresh/new.md"],
    })
    .await
}

/// Adding a folder stops after its reservation, and the service ends. The excluded
/// folder gets another name before the same setup goes on. The new index begins
/// with the folder of the review, so an agent never finds anything of it.
#[tokio::test]
async fn an_agent_never_finds_what_an_interrupted_setup_excluded() -> Result<()> {
    use airk_core::catalog_setup::{IndexSetupSelection, SetupExclusionSelection};
    const ADDED: &str = "Interrupted folder";
    let fixture = Fixture::with_runtime_topology(true, 3, None, false, false, true)?;
    let service = fixture.start().await?;
    let base = fixture.owner.path().canonicalize()?;
    let root = base.join("interrupted");
    for path in ["secret/inner", "open"] {
        fs::create_dir_all(root.join(path))?;
    }
    fs::write(root.join("secret/draft.md"), format!("{TEXT} row 42\n"))?;
    fs::write(
        root.join("secret/inner/more.md"),
        format!("{TEXT} row 43\n"),
    )?;
    fs::write(root.join("open/one.md"), format!("{MARKER}added\n"))?;
    let request = |method| crate::common::registry::request(&fixture.control, method);
    let text = |path: &Path| path.to_str().map(str::to_owned).context("a UTF-8 path");
    let selection = IndexSetupSelection {
        key: policy_key(&fixture, 61).await?,
        expected_catalog_revision: policy_revision(&fixture)?,
        name: ADDED.into(),
        primary_root: text(&root)?,
        data_root: text(&base.join("interrupted-data"))?,
        collection: "interrupted".into(),
        additional_roots: vec![],
        setup_watch: true,
        exclusions: vec![SetupExclusionSelection {
            root: None,
            kind: PathScope::Subtree,
            path: "secret".into(),
        }],
        generated_files: None,
    };
    let reply = request(ControlMethod::CatalogIndexSetupDraft { selection }).await?;
    let ControlResponse::CatalogIndexSetupDraft { draft, .. } = reply else {
        anyhow::bail!("no review: {}", serde_json::to_string(&reply)?);
    };
    let apply = || ControlMethod::CatalogIndexSetupApply {
        draft: draft.clone(),
    };
    let binding = draft.request.registration.binding;
    let held = airk_store::service::ProjectLease::acquire(&fixture.control, binding)?;
    // Sent once. The helper above would wait until the setup has ended.
    let reply = airk_cli::service_runtime::request(&fixture.control, apply()).await?;
    ensure!(
        matches!(reply, ControlResponse::CatalogOutcomeUnknown { .. }),
        "the setup did not stop: {}",
        serde_json::to_string(&reply)?
    );
    stopped(&fixture, service).await?;
    drop(held);
    fs::rename(root.join("secret"), root.join("kestrelbox"))?;

    let service = fixture.start().await?;
    let reply = request(apply()).await?;
    let ControlResponse::CatalogIndexSetupApplied { receipt } = reply else {
        anyhow::bail!(
            "the setup did not go on: {}",
            serde_json::to_string(&reply)?
        );
    };
    // A new folder is not available to agents until its owner says so.
    let operation = CatalogOperation::SetAgentAvailability {
        id: receipt.index_id,
        expected_revision: None,
        enabled: true,
        exclusions: vec![],
    };
    super::evidence_delivery::apply(&fixture, 62, operation).await?;
    let deadline = Instant::now() + WAIT;
    while search_in(&fixture, ADDED, &format!("{MARKER}added"))
        .await?
        .0
        != ["open/one.md"]
    {
        ensure!(Instant::now() < deadline, "the new folder was not indexed");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let (found, reply) = search_in(&fixture, ADDED, TEXT).await?;
    let overview = called(&fixture, ADDED, "project_overview", &json!({})).await?;
    eprintln!("INTERRUPTED found={found:?}\nREPLY {reply}\nOVERVIEW {overview}");
    assert!(found.is_empty(), "{found:?}");
    assert!(overview.get("error").is_none(), "{overview}");
    for reply in [reply, overview] {
        let reply = reply.to_string();
        assert!(
            !reply.contains("kestrelbox") && !reply.contains("secret"),
            "{reply}"
        );
    }
    drop(service);
    Ok(())
}

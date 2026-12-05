// SPDX-License-Identifier: Apache-2.0
//! Graphical role journeys from the committed fictional workspace on an isolated I4 service.
use super::super::*;
use common::i4_fixture::I4Fixture;
use std::os::windows::process::CommandExt;

const SOURCES: &[(&str, &str, &[&str])] = &[
    ("contracts", "Contracts", &["export-contract.docx"]),
    (
        "manuscript",
        "Manuscript",
        &["docs/compatibility.md", "src/docx_writer.rs"],
    ),
    (
        "qa-exports",
        "QA exports",
        &[
            "runs/qa-17.md",
            "runs/qa-18.md",
            "runs/retest-exit-zero.md",
            "fixtures/two-scene.fixture.json",
            "out/manuscript-old.docx",
            "out/manuscript-patched.docx",
        ],
    ),
    (
        "exporter",
        "Exporter",
        &[
            "docs/export.md",
            "src/csv.rs",
            "reviews/candidate-v2.rs",
            "checks/test_csv_export.py",
        ],
    ),
    ("importer", "Importer", &["tests/payout.rs"]),
    (
        "payments",
        "Payments spec",
        &["payments-spec.md", "Payments.xlsx"],
    ),
];

#[test]
#[ignore = "captures the accepted role boards with the private Windows I4 fixture"]
fn capture_graphical_role_boards() -> Result<()> {
    let requested = std::env::var("AIRK_UI_REVIEW_BOARDS").unwrap_or_default();
    let boards: Vec<_> = requested.split(',').filter(|id| !id.is_empty()).collect();
    // Each live indexing journey changes the service catalog. Keep the other
    // project's recording grant on its own stable service and publication.
    for publishing in ["04", "07"] {
        if boards.is_empty() || boards.contains(&publishing) {
            capture_role_fixture(publishing == "04", publishing)?;
        }
    }
    let steady: Vec<_> = boards
        .iter()
        .copied()
        .filter(|id| !matches!(*id, "04" | "07"))
        .collect();
    if boards.is_empty() || !steady.is_empty() {
        capture_role_fixture(false, &steady.join(","))?;
    }
    Ok(())
}

fn validate_editor_snapshot(fixture: &Fixture, member: usize, mut command: Command) -> Result<()> {
    use std::time::{Duration, Instant};

    let exchange = fixture.owner.path().join("snapshot-send");
    fs::create_dir(&exchange)?;
    command.env("AIRK_TEST_UI_SNAPSHOT_SYNC", &exchange);
    let mut process = OwnedProcess::start_with_process_limit(command, 48)?;
    common::block_on(async {
        let deadline = Instant::now() + Duration::from_secs(115);
        let mut poll = tokio::time::interval(Duration::from_millis(40));
        while !exchange.join("preview-ready").try_exists()? {
            ensure!(
                process.child.try_wait()?.is_none(),
                "Editor exited before previewing"
            );
            ensure!(
                Instant::now() < deadline,
                "Editor preview deadline exhausted"
            );
            poll.tick().await;
        }
        fixture_pause(fixture, member, false).await?;
        let path = Path::new(&fixture.registrations[member].root).join("src/csv.rs");
        let original = fs::read(&path)?;
        let mut changed = original.clone();
        changed.extend_from_slice(b"\n// Published after the reviewed preview.\n");
        fs::write(&path, changed)?;
        let indexed = super::management_evidence::publish_job(
            fixture,
            member,
            airk_core::service::JobKind::Index,
            [0x96; 16],
        )
        .await;
        fs::write(path, original)?;
        indexed?;
        fs::write(exchange.join("published"), b"indexed")?;
        Ok::<_, anyhow::Error>(())
    })?;
    let status = process.child.wait()?;
    ensure!(
        status.success() && exchange.join("verified").is_file(),
        "Editor snapshot Send fixture failed with {status}"
    );
    Ok(())
}

fn capture_role_fixture(unpublished_payments: bool, boards: &str) -> Result<()> {
    // The combined-reads fixture leaves slot 1 unpublished when requested.
    let slot = |source| match (unpublished_payments, source) {
        (true, 1) => 5,
        (true, 5) => 1,
        _ => source,
    };
    let node = std::env::var_os("AIRK_TEST_UI_NODE").context("select review Node")?;
    let console = std::env::var_os("AIRK_UI_REVIEW_CONSOLE").is_some();
    let client = std::env::var_os(if console {
        "AIRK_TEST_I4_AIRKCTL"
    } else {
        "AIRK_TEST_WB_SCOPE_HOST_IMAGE"
    })
    .context("select the matched worktree client image")?;
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut install =
        I4Fixture::prepare(&std::env::temp_dir().canonicalize()?, Path::new(&client))?;
    let fixture = Fixture::prepare_topology(
        RuntimeTopology {
            dedicated_is_indexed: !unpublished_payments,
            count: SOURCES.len(),
            helper: false,
            removed_last_parent: None,
            shared: false,
            same_source_aliases: false,
            agent_code: false,
        },
        Some((&install.airk, &install.control)),
    )?;
    install.set_source_git_owner(fixture.owner.path());
    let input = repo.join("fixtures/workbench-v2/workspace");
    let mut catalog = Connection::open(install.control.join("service-1.4.sqlite3"))?;
    let tx = catalog.transaction()?;
    let projects = [
        ("prj_70707070707070707070707070707070", "Manuscript exports"),
        ("prj_71717171717171717171717171717171", "Payout CSV"),
    ];
    for (id, name) in projects {
        tx.execute(
            "INSERT INTO query_projects VALUES(?1,?2,1,1,1)",
            params![id, name],
        )?;
    }
    for (n, (directory, name, files)) in SOURCES.iter().enumerate() {
        let registration = &fixture.registrations[slot(n)];
        let root = Path::new(&registration.root);
        for file in *files {
            let destination = root.join(file);
            fs::create_dir_all(destination.parent().context("fixture relative parent")?)?;
            fs::copy(input.join(directory).join(file), destination)?;
        }
        if !unpublished_payments || *directory != "payments" {
            let kernel = airk_kernel::Kernel::open_service_collection(
                root,
                Some(PathBuf::from(&registration.data_root)),
                &registration.collection,
            )?;
            kernel.configure_vectors(false)?;
            kernel.index()?;
        }
        let index = fixture.indexes[slot(n)].to_string();
        let project = projects[usize::from(n >= 3)].0;
        tx.execute(
            "UPDATE index_definitions SET name=?2 WHERE id=?1",
            params![index, name],
        )?;
        tx.execute(
            "INSERT INTO project_index_memberships VALUES(?1,?2,1)",
            params![project, index],
        )?;
        ensure!(tx.execute("INSERT INTO project_index_scopes SELECT ?1,?2,id,'subtree','' FROM index_sources WHERE index_id=?2",
            params![project,index])? == 1, "fixture requires one real root per index");
    }
    tx.commit()?;
    drop(catalog);
    let service = install.start()?;
    let result = (|| -> Result<()> {
        let installed = service.installation();
        let case = if boards.is_empty() || boards.split(',').any(|board| board == "11") {
            Some(common::block_on(super::ui_case::witness(
                &fixture,
                installed,
                &repo,
                projects[0].0,
                console,
            ))?)
        } else {
            None
        };
        if console {
            let folders = [1, 3]
                .map(|n| Path::new(&fixture.registrations[slot(n)].root).canonicalize())
                .into_iter()
                .collect::<std::io::Result<Vec<_>>>()?;
            fs::write(
                installed.root.join("console-role-folders.json"),
                serde_json::to_vec(&folders)?,
            )?;
            if boards == "07" {
                let python = PathBuf::from(
                    std::env::var_os("AIRK_TEST_UI_PYTHON")
                        .context("select the test interpreter")?,
                )
                .canonicalize()?;
                ensure!(
                    python
                        .file_name()
                        .is_some_and(|n| n.eq_ignore_ascii_case("python.exe")),
                    "expected the test interpreter"
                );
                let digest = airk_cli::runtime_pair::digest_file(&python)?;
                fs::write(
                    installed.root.join("console-test-python.json"),
                    serde_json::to_vec(&(python, digest))?,
                )?;
            }
            let payout = |board: &str| matches!(board, "04" | "05" | "06" | "07" | "T03");
            let mut published = Vec::new();
            if boards.is_empty() || boards.split(',').any(|board| !payout(board)) {
                published.extend([
                    (0, "export-contract.docx"),
                    (1, "src/docx_writer.rs"),
                    (2, "fixtures/two-scene.fixture.json"),
                ]);
            }
            if boards.is_empty() || boards.split(',').any(payout) {
                published.extend([(3, "src/csv.rs"), (4, "tests/payout.rs")]);
                if !unpublished_payments {
                    published.push((5, "Payments.xlsx"));
                }
            }
            // Read every expected publication before entering its project. Board 04
            // deliberately keeps Payments unavailable until ordinary index management.
            for (n, file) in published {
                let info = common::block_on(workbench_cli(
                    &fixture,
                    Some(&fixture.indexes[slot(n)].to_string()),
                    "airk_file_info",
                    &json!({ "path": file }),
                ))?;
                let member = if info["schema"] == "airk.combined-read/1" {
                    member_body(&info, &info["members"][0])?
                } else {
                    info
                };
                let body = member
                    .get("content")
                    .filter(|row| row.is_object())
                    .unwrap_or(&member);
                ensure!(
                    body.pointer("/read/publication/token")
                        .or(body.pointer("/publication/token"))
                        .is_some_and(Value::is_string),
                    "expected the indexed fixture file and its publication"
                );
            }
            let status = fixture_child_command("python")
                .creation_flags(0x0800_0000)
                .current_dir(&repo)
                .args(["-B", "scripts/ui-review/console_boards.py"])
                .arg(&installed.airkctl)
                .arg(&installed.control)
                .arg(fixture.owner.path())
                .arg(boards)
                .env("AIRK_UI_REVIEW_CASE", serde_json::to_string(&case)?)
                .env("AIRK_UI_REVIEW_CONSOLE_OBSERVER", std::env::current_exe()?)
                .env(
                    "AIRK_UI_REVIEW_EXPORTER_REGISTRATION",
                    fixture.registrations[slot(3)].binding.to_string(),
                )
                .args((0..SOURCES.len()).map(|source| &fixture.registrations[slot(source)].root))
                .args((0..SOURCES.len()).map(|source| fixture.indexes[slot(source)].to_string()))
                .status()?;
            ensure!(
                status.success(),
                "Console role capture failed with {status}"
            );
            return Ok(());
        }
        if std::env::var_os("AIRK_TEST_UI_EDITOR_BOARDS").is_some() {
            let mut command = fixture_child_command(&node);
            command
                .creation_flags(0x0800_0000)
                .current_dir(&repo)
                .arg("scripts/ui-review/capture-editor-boards.mjs")
                .arg(projects[0].0)
                .arg(projects[1].0)
                .arg(fixture.owner.path())
                .arg(&installed.control)
                .arg(std::env::current_exe()?)
                .args((0..SOURCES.len()).map(|source| &fixture.registrations[slot(source)].root))
                .env("AIRK_TEST_WB_SCOPE_HOST_IMAGE", &installed.airkctl)
                .env("AIRK_TEST_UI_EDITOR_OWNER_SOURCE", &client)
                .env("AIRK_UI_REVIEW_BOARDS", boards)
                .env("AIRK_UI_REVIEW_CASE", serde_json::to_string(&case)?)
                .env(
                    "AIRK_UI_REVIEW_UNPUBLISHED",
                    if unpublished_payments { "1" } else { "0" },
                );
            if std::env::var_os("AIRK_TEST_UI_SNAPSHOT_SEND").is_some() && boards == "06" {
                validate_editor_snapshot(&fixture, slot(3), command)?;
            } else {
                let status = command.status()?;
                ensure!(status.success(), "Editor role capture failed with {status}");
            }
            return Ok(());
        }
        let mut helpers = Vec::new();
        for (n, (id, _)) in projects.iter().enumerate() {
            if !boards.is_empty()
                && !boards
                    .split(',')
                    .any(|id| matches!(id, "04" | "05" | "06" | "07") == (n == 1))
            {
                continue;
            }
            let mut command = super::scope_host::fixture_command_for(&installed.airkctl);
            command
                .env("AIRK_TEST_UI_PARITY_PERMISSIONS", "1")
                .env("AIRK_TEST_UI_PARITY_ROLE_TURNS", "1")
                .env("AIRK_TEST_SCOPE_BROWSER_CONTROL", &installed.control)
                .env("AIRK_TEST_SCOPE_BROWSER_PROJECT", id)
                .env(
                    "AIRK_TEST_SCOPE_BROWSER_FOLDER",
                    &fixture.registrations[slot(if n == 0 { 1 } else { 3 })].root,
                );
            let mut helper = OwnedProcess::start_with_process_limit(command, 5)?;
            let mut line = String::new();
            let stderr = helper
                .child
                .stderr
                .take()
                .context("fixture readiness stream")?;
            let (send, recv) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                use std::io::BufRead;
                let _ = send.send(
                    std::io::BufReader::new(stderr)
                        .read_line(&mut line)
                        .map(|_| line),
                );
            });
            ensure!(
                recv.recv_timeout(std::time::Duration::from_secs(8))??
                    .trim_end()
                    == "scope-browser-helper-ready",
                "private parity helper did not register"
            );
            helpers.push(helper);
        }
        let entry = airkctl::admin::browser_entry_for_fixture(
            &installed.control,
            env!("CARGO_PKG_VERSION"),
            "/admin/spaces/service/manage/index-library",
        )
        .map_err(|error| anyhow::anyhow!("Isolated browser launch refused: {}", error.code))?;
        let status = Command::new(node)
            .creation_flags(0x0800_0000)
            .current_dir(repo)
            .arg("scripts/ui-review/capture-parity.mjs")
            .arg(projects[0].0)
            .arg(projects[1].0)
            .arg(fixture.owner.path())
            .arg(installed.control.parent().context("fixture install")?)
            .env("AIRK_UI_REVIEW_BOARDS", boards)
            .env("AIRK_UI_REVIEW_CASE", serde_json::to_string(&case)?)
            .env("AIRK_UI_REVIEW_ENTRY", entry)
            .status()?;
        ensure!(status.success(), "Role capture failed with {status}");
        Ok(())
    })();
    service.shutdown()?;
    result
}

/// The development-host capture uses the real framed I2 parser and W4 broker. Its
/// control root must belong to this run's disposable I4 install under TEMP.
#[test]
#[ignore = "framed child of the isolated editor role-board capture"]
fn editor_role_session() -> Result<()> {
    let control = PathBuf::from(
        std::env::var_os("AIRK_TEST_UI_EDITOR_CONTROL")
            .context("missing isolated editor control")?,
    )
    .canonicalize()?;
    let temp = std::env::temp_dir().canonicalize()?;
    ensure!(
        control.starts_with(&temp)
            && control.ends_with("i4/state")
            && control.join("service-1.4.sqlite3").is_file(),
        "expected a disposable I4 control root inside the capture TEMP"
    );
    let digest = airk_cli::runtime_pair::digest_file(&std::env::current_exe()?)?;
    let mut options = airkctl::cli::session::Options::new(env!("CARGO_PKG_VERSION"), digest);
    options.control_root = Some(control.clone());
    options.full_responses = true;
    options.label = "Workbench editor review".into();
    options.capabilities = [
        "session/2",
        "tools/1",
        "window-scope/1",
        "admin-management/1",
    ]
    .map(String::from)
    .to_vec();
    let owner = super::scope_host::fixture_command()?
        .env_remove("AIRK_TEST_SCOPE_BROWSER_CONTROL")
        .env("AIRK_TEST_SCOPE_EDITOR_CONTROL", control)
        .env("AIRK_TEST_UI_PARITY_PERMISSIONS", "1")
        .spawn()?;
    let code = airkctl::cli::session::serve_scope_fixture(
        std::io::stdin(),
        std::io::stderr(),
        options,
        owner,
    );
    ensure!(code == 0, "isolated editor session exit {code}");
    Ok(())
}

#[test]
#[ignore = "read-only observation for the disposable console index management journey"]
fn console_management_window() -> Result<()> {
    let control = PathBuf::from(
        std::env::var_os("AIRK_UI_REVIEW_WINDOW_CONTROL")
            .context("missing disposable console control root")?,
    )
    .canonicalize()?;
    ensure!(
        control.starts_with(std::env::temp_dir().canonicalize()?)
            && control.ends_with("i4/state")
            && control.join("service-1.4.sqlite3").is_file(),
        "expected disposable I4 under the capture TEMP"
    );
    let reply = common::block_on(airk_cli::service_runtime::request(
        &control,
        ControlMethod::AssistanceWindows {},
    ))?;
    let ControlResponse::AssistanceWindows { windows } = reply else {
        anyhow::bail!("could not observe private fixture windows");
    };
    let ids: Vec<_> = windows
        .iter()
        .filter(|w| w.label == "Workbench terminal")
        .map(|w| w.window_id)
        .collect();
    ensure!(
        ids.len() == 1,
        "expected exactly one live Workbench terminal"
    );
    println!("console-window {}", ids[0]);
    Ok(())
}

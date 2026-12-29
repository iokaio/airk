// SPDX-License-Identifier: Apache-2.0
use super::*;

const DAMAGE: &[u8] = b"settings database was damaged";
const CHILD: &str = "AIRK_TEST_SETTINGS_ARCHIVE_CHILD";

fn journal(same: &SamePackage) -> PathBuf {
    same.fixture.pointer.with_file_name("settings-reset.json")
}

fn holds(same: &SamePackage) -> (PathBuf, PathBuf) {
    let locations = &same.original.record.locations;
    (
        PathBuf::from(&locations.state),
        PathBuf::from(&locations.data),
    )
}

fn index(same: &SamePackage, name: &str) -> Result<()> {
    let (state, data) = holds(same);
    let source = state.parent().unwrap().join(format!("source-{name}"));
    register_real_indexed_folder(&state, &data, &source, name, "note.txt", b"preserved index")?;
    Ok(())
}

fn arm(point: &'static str, action: impl FnOnce() -> Result<()> + 'static) {
    PLATFORM.with_borrow(|platform| {
        *platform.as_ref().unwrap().settings_hook.borrow_mut() = Some((point, Box::new(action)));
    });
}

async fn approved(same: &SamePackage, mode: SetupMode, consent: bool) -> Result<()> {
    let installed = files::read_installation()?.context("fixture installation missing")?;
    let operation = same.folder.join("operation-request.json");
    write(&operation, &canonical(&same.operation))?;
    let mut request = managed_fixture_request(operation, mode);
    request.confirm_settings_reset = consent;
    run_with_placement(
        request,
        clock,
        Some(ManagedPlacement::Initial(ReviewedPlacement {
            transition: Transition::Retain,
            prior_digest: Some(installed.pointer.record_sha256),
            bases: [None, None, None, None],
            unchosen: [false; 4],
            operation_digest: None,
        })),
        true,
    )
    .await
}

fn candidate(
    same: &mut SamePackage,
    label: &str,
    version: &'static str,
    id: u8,
    kind: OperationKind,
) -> Result<()> {
    let bytes = package(
        &same.folder.with_file_name(label),
        &same.original.record,
        version,
        b"original service",
        &[(SamePackage::GUIDE, b"guide")],
    )?;
    same.folder = same.folder.with_file_name(label);
    same.operation = operation_for(&same.fixture, kind, &bytes);
    same.operation.operation_id = Incarnation::from_bytes([id; 16]);
    same.operation.options.start = false;
    same.operation.options.login_startup = false;
    PLATFORM.with_borrow(|platform| {
        let platform = platform.as_ref().unwrap();
        platform.version.set(version);
        platform.image.replace(
            same.folder
                .join(&same.original.record.executables.airk.path),
        );
    });
    Ok(())
}

fn snapshots(same: &SamePackage) -> Result<settings_reset::ResetReview> {
    let installed = files::read_installation()?.context("fixture installation missing")?;
    settings_reset::review(Host::Windows, &same.operation, Some(&installed))?
        .context("settings do not need a reset")
}

#[tokio::test(flavor = "current_thread")]
async fn g11_refuses_changed_or_unneeded_approval_before_moving_folders() -> Result<()> {
    let mut same = SamePackage::new()?;
    index(&same, "earlier")?;
    let (state, _) = holds(&same);
    let database = state.join("service-1.4.sqlite3");
    let healthy = fs::read(&database)?;
    fs::write(&database, DAMAGE)?;
    let reviewed = snapshots(&same)?;
    let damaged = same.review().await?;
    let summary = damaged["summary"]
        .as_str()
        .context("settings review summary")?;
    assert!(
        summary.contains("The AIRK settings database is damaged."),
        "{summary}"
    );
    assert!(!summary.contains("Nothing is indexed again."), "{summary}");
    assert!(
        !summary.contains("Healthy indexes are kept untouched."),
        "{summary}"
    );
    assert!(!summary.contains("has not indexed"), "{summary}");
    same.operation.kind = OperationKind::Repair;
    fs::write(&database, [0; 128])?;
    let refusal = approved(&same, SetupMode::ConfirmReview, true)
        .await
        .unwrap_err();
    assert!(
        format!("{refusal:#}").contains("setup_review_changed"),
        "{refusal:#}"
    );
    assert_eq!(fs::read(&database)?, [0; 128]);
    assert!(!journal(&same).exists());
    assert!(!reviewed.state.unwrap().destination().exists());

    fs::write(&database, &healthy)?;
    same.review().await?;
    let refusal = approved(&same, SetupMode::ConfirmReview, true)
        .await
        .unwrap_err();
    assert!(
        format!("{refusal:#}").contains("setup_action_changed"),
        "{refusal:#}"
    );
    assert_eq!(fs::read(&database)?, healthy);
    assert!(!journal(&same).exists());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_missing_settings_require_the_offer_the_person_saw() -> Result<()> {
    let mut same = SamePackage::new()?;
    index(&same, "earlier")?;
    let (state, _) = holds(&same);
    same.operation.kind = OperationKind::Repair;
    fs::remove_file(same.installed_guide())?;
    let healthy = same.review().await?;
    assert_eq!(healthy["action"], "repair");
    assert!(healthy["settings_review_sha256"].is_null());
    let database = state.join("service-1.4.sqlite3");
    let saved = state.with_file_name("database-backup");
    fs::rename(&database, &saved)?;
    for mode in [SetupMode::ConfirmReview, SetupMode::Prepare] {
        let error = approved(&same, mode, false).await.unwrap_err();
        assert!(
            error.to_string().starts_with("setup_review_changed:"),
            "{error:#}"
        );
        assert!(!journal(&same).exists());
    }
    let missing = same.review().await?;
    assert_eq!(missing["action"], "repair");
    assert!(
        missing["settings_review_sha256"]
            .as_str()
            .is_some_and(|digest| digest.len() == 64)
    );
    assert!(
        missing["summary"]
            .as_str()
            .unwrap()
            .contains("The AIRK settings database is missing.")
    );
    approved(&same, SetupMode::ConfirmReview, false).await?;
    fs::rename(saved, database)?;
    let error = approved(&same, SetupMode::Prepare, false)
        .await
        .unwrap_err();
    assert!(
        error.to_string().starts_with("setup_review_changed:"),
        "{error:#}"
    );
    assert!(!journal(&same).exists());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_checks_again_before_renaming_and_rolls_back_a_failed_second_move() -> Result<()> {
    let mut same = SamePackage::new()?;
    index(&same, "earlier")?;
    let (state, data) = holds(&same);
    let database = state.join("service-1.4.sqlite3");
    let data_owner = data.join("service-data-1.4.owner.json");
    let data_before = fs::read(&data_owner)?;
    same.operation.kind = OperationKind::Repair;
    fs::write(&database, DAMAGE)?;
    let reset = snapshots(&same)?;
    let saved_state = reset.state.unwrap().destination().to_path_buf();
    let saved_data = reset.data.unwrap().destination().to_path_buf();
    same.review().await?;

    let changed = database.clone();
    arm("settings-recheck", move || {
        fs::write(changed, [0; 128])?;
        Ok(())
    });
    let refusal = approved(&same, SetupMode::Prepare, true).await.unwrap_err();
    assert!(
        format!("{refusal:#}").contains("settings changed while Setup was preparing"),
        "{refusal:#}"
    );
    assert_eq!(fs::read(&database)?, [0; 128]);
    assert!(!journal(&same).exists() && !saved_state.exists() && !saved_data.exists());

    fs::write(&database, DAMAGE)?;
    same.review().await?;
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().settings_capacity.set(Some(0)));
    let full = approved(&same, SetupMode::Prepare, true).await.unwrap_err();
    assert!(
        format!("{full:#}").contains("not enough free space for fresh settings"),
        "{full:#}"
    );
    assert!(!journal(&same).exists() && !saved_state.exists() && !saved_data.exists());
    PLATFORM.with_borrow(|platform| platform.as_ref().unwrap().settings_capacity.set(None));

    same.review().await?;
    let collision = saved_data.clone();
    arm("first-rename", move || {
        airk_ipc::endpoint::prepare_root(&collision)?;
        write(&collision.join("keep.txt"), b"unrelated file")
    });
    let failed = approved(&same, SetupMode::Prepare, true).await.unwrap_err();
    assert!(
        format!("{failed:#}").contains("The original folders were restored"),
        "{failed:#}"
    );
    assert_eq!(fs::read(&database)?, DAMAGE);
    assert_eq!(fs::read(&data_owner)?, data_before);
    assert_eq!(fs::read(saved_data.join("keep.txt"))?, b"unrelated file");
    assert!(!journal(&same).exists() && !saved_state.exists());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
#[ignore = "launched with one private package after Prepare"]
async fn finish_settings_before_archive_child() -> Result<()> {
    let request = PathBuf::from(std::env::var_os(CHILD).context("missing private request")?)
        .canonicalize()?;
    ensure!(
        request.starts_with(std::env::temp_dir().canonicalize()?),
        "request escaped test storage"
    );
    let folder = request.parent().context("operation parent missing")?;
    let root = folder.parent().context("fixture root missing")?;
    ensure!(
        root.file_name()
            .is_some_and(|name| name == "private-installation"),
        "wrong fixture root"
    );
    let pointer = root.join("install-pointer/current.json");
    let installed =
        files::read_installation_at_pointer(&pointer, false)?.context("no fixture installation")?;
    let _scope = scoped_pointer(
        &pointer,
        installed.record.signing.clone(),
        folder.join(&installed.record.executables.airk.path),
    );
    PLATFORM.with_borrow(|platform| {
        let platform = platform.as_ref().unwrap();
        platform.version.set("1.9.202");
        platform.exit_after_interruption.set(true);
    });
    let stage = std::env::var("AIRK_TEST_SETTINGS_ARCHIVE_STAGE")?;
    arm_interruption(match stage.as_str() {
        "settings-before-archive" => "settings-before-archive",
        "settings-before-clear" => "settings-before-clear",
        _ => bail!("unknown settings archive stage"),
    });
    run_inno_test_request(request, SetupMode::Complete).await?;
    bail!("no stop during settings archive")
}

async fn completed_reset(same: &mut SamePackage, stop: &str) -> Result<(PathBuf, Vec<PathBuf>)> {
    index(same, "earlier")?;
    let (state, _) = holds(same);
    fs::write(state.join("service-1.4.sqlite3"), DAMAGE)?;
    same.operation.kind = OperationKind::Repair;
    same.review().await?;
    approved(same, SetupMode::Prepare, true).await?;
    let pending =
        settings_reset::Pending::load(&same.fixture.pointer)?.context("reset journal missing")?;
    let saved = pending
        .leftovers()
        .map(|(path, _)| path.to_path_buf())
        .collect();
    let request = same.folder.join("operation-request.json");
    place_fixture_payload(&same.operation, &request)?;
    let child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "setup_role::in_place_journey::settings_review::finish_settings_before_archive_child",
            "--ignored",
        ])
        .env(CHILD, &request)
        .env("AIRK_TEST_SETTINGS_ARCHIVE_STAGE", stop)
        .output()?;
    assert_eq!(child.status.code(), Some(INTERRUPTED), "{child:?}");
    let (active, _) = transaction::read_active(&same.fixture.pointer)?.context("missing owner")?;
    assert_eq!(active.stage, Stage::Settled);
    assert!(pending.selected_by(&active));
    let archive = same
        .fixture
        .pointer
        .with_file_name("settings-reset-history")
        .join(format!("{}.json", same.operation.operation_id));
    assert_eq!(archive.exists(), stop == "settings-before-clear");
    Ok((archive, saved))
}

async fn run_next_after_stop(stop: &str) -> Result<()> {
    for (id, next) in [
        "repair",
        "new-settings",
        "update",
        "remove",
        "remove-everything",
    ]
    .into_iter()
    .enumerate()
    {
        let mut same = SamePackage::new()?;
        let (archive, saved) = completed_reset(&mut same, stop).await?;
        let pending = fs::read(journal(&same))?;
        let original_pointer = fs::read(&same.fixture.pointer)?;
        let kind = match next {
            "update" => OperationKind::Upgrade,
            "remove" | "remove-everything" => OperationKind::Uninstall,
            _ => OperationKind::Repair,
        };
        let version = if kind == OperationKind::Upgrade {
            "1.9.203"
        } else {
            "1.9.202"
        };
        candidate(&mut same, next, version, id as u8 + 40, kind)?;
        let (state, _) = holds(&same);
        if next == "new-settings" {
            index(&same, "second")?;
            fs::write(state.join("service-1.4.sqlite3"), DAMAGE)?;
        }
        let before = archive.exists();
        if !plan::removes(kind) {
            let result = same.review().await?;
            assert_eq!(result["blockers"], json!([]), "{result}");
        }
        assert_eq!(fs::read(journal(&same))?, pending, "preview {next}");
        assert_eq!(archive.exists(), before, "preview {next}");
        assert_eq!(
            fs::read(&same.fixture.pointer)?,
            original_pointer,
            "preview {next}"
        );
        if next == "repair" && !before {
            arm("settings-write-history", || {
                Err(std::io::Error::from(std::io::ErrorKind::StorageFull).into())
            });
            let refusal = approved(&same, SetupMode::Prepare, false)
                .await
                .unwrap_err();
            assert!(
                format!("{refusal:#}").contains("The disk is full. Free some space"),
                "{refusal:#}"
            );
            assert_eq!(fs::read(journal(&same))?, pending);
            assert!(!archive.exists());
            assert!(saved.iter().all(|path| path.is_dir()));
        }
        let request = same.folder.join("operation-request.json");
        if plan::removes(kind) {
            // A corrupt history entry cannot authorize anything and must not
            // prevent the other valid record from appearing in the report.
            let history = archive.parent().unwrap();
            airk_ipc::endpoint::prepare_root(history)?;
            write(&history.join("another.json"), b"damaged history")?;
            same.operation.options.delete_indexes = if next == "remove" {
                IndexDeletion::Keep
            } else {
                IndexDeletion::Purge
            };
            same.operation.acknowledgements.index_reset = next != "remove";
            write(&request, &canonical(&same.operation))?;
            run_inno_test_request(request.clone(), SetupMode::Complete).await?;
            run_inno_test_request(request, SetupMode::FinishInnoRemoval).await?;
            let result = files::read_receipt(&state, &same.operation.operation_id)?
                .context("removal receipt missing")?;
            assert!(
                result.closed && result.failure.is_none(),
                "{next}: {result:?}"
            );
            assert!(saved.iter().all(|path| {
                result
                    .leftovers
                    .iter()
                    .any(|item| item.item == display_path(path))
            }));
            assert_eq!(fs::read(history.join("another.json"))?, b"damaged history");
        } else {
            approved(&same, SetupMode::Prepare, next == "new-settings").await?;
            place_fixture_payload(&same.operation, &request)?;
            run_inno_test_request(request.clone(), SetupMode::Complete).await?;
            run_inno_test_request(request, SetupMode::SealInno).await?;
            let actual = files::read_installation()?.context("placement did not finish")?;
            assert_eq!(
                actual.record.installed_by.operation_id, same.operation.operation_id,
                "{next}"
            );
            if next == "new-settings" {
                assert_eq!(
                    settings_reset::previous_settings_folders(
                        &same.fixture.pointer,
                        actual.record.install_id
                    )?
                    .len(),
                    4
                );
            }
        }
        assert!(!journal(&same).exists(), "{next}");
        assert_eq!(fs::read(&archive)?, pending, "{next}");
        assert_eq!(fs::read(saved[0].join("service-1.4.sqlite3"))?, DAMAGE);
        assert!(saved[1].join("service-data-1.4.owner.json").exists());
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_settled_reset_before_history_can_be_followed_by_any_operation() -> Result<()> {
    run_next_after_stop("settings-before-archive").await
}

#[tokio::test(flavor = "current_thread")]
async fn g11_settled_reset_with_history_can_be_followed_by_any_operation() -> Result<()> {
    run_next_after_stop("settings-before-clear").await
}

#[tokio::test(flavor = "current_thread")]
async fn g11_settled_reset_with_open_receipt_cannot_archive() -> Result<()> {
    let mut same = SamePackage::new()?;
    let (archive, saved) = completed_reset(&mut same, "settings-before-archive").await?;
    let (state, _) = holds(&same);
    let state_pin = airk_process::directory::OpenedDirectory::open(&state)?;
    let mut receipt = files::read_receipt(&state, &same.operation.operation_id)?
        .context("completed fixture receipt missing")?;
    receipt.closed = false;
    files::write_receipt(&state_pin, &receipt)?;
    assert!(
        files::read_receipt(&state, &same.operation.operation_id)?
            .is_some_and(|receipt| !receipt.closed)
    );
    let pending = fs::read(journal(&same))?;
    let installed = fs::read(&same.fixture.pointer)?;
    candidate(
        &mut same,
        "retry-after-open-receipt",
        "1.9.202",
        59,
        OperationKind::Repair,
    )?;
    let refusal = approved(&same, SetupMode::Prepare, false)
        .await
        .unwrap_err();
    assert!(
        format!("{refusal:#}").contains("setup_owner_refused:"),
        "{refusal:#}"
    );
    assert_eq!(fs::read(journal(&same))?, pending);
    assert_eq!(fs::read(&same.fixture.pointer)?, installed);
    assert!(!archive.exists());
    assert_eq!(fs::read(saved[0].join("service-1.4.sqlite3"))?, DAMAGE);
    assert!(saved[1].join("service-data-1.4.owner.json").exists());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_settled_reset_of_another_installation_cannot_archive() -> Result<()> {
    let mut same = SamePackage::new()?;
    let (archive, saved) = completed_reset(&mut same, "settings-before-archive").await?;
    // Keep matching paths, operation and prior digest. A foreign installation
    // identity alone must prevent this record being selected for archiving.
    let record = journal(&same);
    let contents = String::from_utf8(fs::read(&record)?)?;
    let actual = files::read_installation()?.context("fixture installation missing")?;
    let original = format!(
        "\"install_id\":{}",
        serde_json::to_string(&actual.record.install_id)?
    );
    let other = format!(
        "\"install_id\":{}",
        serde_json::to_string(&Incarnation::from_bytes([98; 16]))?
    );
    assert_eq!(contents.matches(&original).count(), 1);
    let foreign = contents.replace(&original, &other);
    write(&record, foreign.as_bytes())?;
    let installed = fs::read(&same.fixture.pointer)?;
    candidate(
        &mut same,
        "retry-after-foreign-record",
        "1.9.202",
        60,
        OperationKind::Repair,
    )?;
    let refusal = approved(&same, SetupMode::Prepare, false)
        .await
        .unwrap_err();
    assert!(
        format!("{refusal:#}").contains("settings_reset_interrupted:"),
        "{refusal:#}"
    );
    assert_eq!(fs::read(&record)?, foreign.as_bytes());
    assert_eq!(fs::read(&same.fixture.pointer)?, installed);
    assert!(!archive.exists());
    assert_eq!(fs::read(saved[0].join("service-1.4.sqlite3"))?, DAMAGE);
    assert!(saved[1].join("service-data-1.4.owner.json").exists());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_removal_with_unusable_settings_history_keeps_the_saved_folders() -> Result<()> {
    let mut same = SamePackage::new()?;
    let (archive, saved) = completed_reset(&mut same, "settings-before-clear").await?;
    let (state, _) = holds(&same);
    let pending = settings_reset::Pending::load(&same.fixture.pointer)?
        .context("fixture reset record missing")?;
    pending.archive()?;
    let history = archive.parent().unwrap();
    let moved = history.with_extension("kept");
    fs::rename(history, &moved)?;
    write(history, b"not a history folder")?;
    candidate(
        &mut same,
        "remove-with-unusable-history",
        "1.9.202",
        61,
        OperationKind::Uninstall,
    )?;
    same.operation.options.delete_indexes = IndexDeletion::Purge;
    same.operation.acknowledgements.index_reset = true;
    let request = same.folder.join("operation-request.json");
    write(&request, &canonical(&same.operation))?;
    run_inno_test_request(request.clone(), SetupMode::Complete).await?;
    run_inno_test_request(request, SetupMode::FinishInnoRemoval).await?;
    let receipt = files::read_receipt(&state, &same.operation.operation_id)?
        .context("missing removal receipt")?;
    assert!(receipt.closed && receipt.failure.is_none(), "{receipt:?}");
    assert!(
        receipt
            .leftovers
            .iter()
            .all(|item| !saved.iter().any(|path| item.item == display_path(path)))
    );
    assert_eq!(fs::read(history)?, b"not a history folder");
    assert!(moved.join(archive.file_name().unwrap()).is_file());
    assert_eq!(fs::read(saved[0].join("service-1.4.sqlite3"))?, DAMAGE);
    assert!(saved[1].join("service-data-1.4.owner.json").exists());
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_busy_live_state_keeps_the_specific_refusal_and_one_wait() -> Result<()> {
    use std::time::{Duration, Instant};
    for version in ["1.9.202", "1.9.203"] {
        for busy_index in [true, false] {
            let mut same = SamePackage::new()?;
            index(&same, "earlier")?;
            candidate(
                &mut same,
                "busy-review",
                version,
                0x23,
                OperationKind::Install,
            )?;
            let (state, data) = holds(&same);
            let lease = airk_store::service::ServiceLease::acquire(&state)?;
            let index_lock;
            let db;
            if busy_index {
                index_lock = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(data.join("collections-1.4/earlier/manifest.lock"))?;
                index_lock.try_lock()?;
            } else {
                db = rusqlite::Connection::open(state.join("service-1.4.sqlite3"))?;
                db.execute_batch("PRAGMA journal_mode=DELETE; BEGIN EXCLUSIVE")?;
            }
            let before = Instant::now();
            let result = same.review().await?;
            let took = before.elapsed();
            let message = result["blockers"][0]
                .as_str()
                .context("busy review had no blocker")?;
            assert!(
                message.starts_with("setup_index_busy:"),
                "{version}, index={busy_index}: {message}"
            );
            let target = if busy_index {
                "index \"earlier\""
            } else {
                "the settings database"
            };
            assert!(message.contains(target), "{message}");
            assert!(
                took < Duration::from_secs(8),
                "two waits for {target} on {version}: {took:?}"
            );
            drop(lease);
        }
    }
    Ok(())
}

#[tokio::test(flavor = "current_thread")]
async fn g11_damaged_settings_can_be_removed_with_kept_data() -> Result<()> {
    let mut same = SamePackage::new()?;
    index(&same, "earlier")?;
    let (state, data) = holds(&same);
    let database = state.join("service-1.4.sqlite3");
    fs::write(&database, DAMAGE)?;
    candidate(
        &mut same,
        "purge-damaged",
        "1.9.202",
        88,
        OperationKind::Uninstall,
    )?;
    same.operation.options.delete_indexes = IndexDeletion::Purge;
    same.operation.acknowledgements.index_reset = true;
    let request = same.folder.join("operation-request.json");
    write(&request, &canonical(&same.operation))?;
    let refused = run_inno_test_request(request, SetupMode::Complete)
        .await
        .unwrap_err();
    let text = format!("{refused:#}");
    assert!(text.contains("file is not a database"), "{text}");

    candidate(
        &mut same,
        "keep-damaged",
        "1.9.202",
        89,
        OperationKind::Uninstall,
    )?;
    same.operation.acknowledgements.index_reset = false;
    let request = same.folder.join("operation-request.json");
    write(&request, &canonical(&same.operation))?;
    run_inno_test_request(request.clone(), SetupMode::Complete).await?;
    run_inno_test_request(request, SetupMode::FinishInnoRemoval).await?;
    let receipt = files::read_receipt(&state, &same.operation.operation_id)?
        .context("missing removal receipt")?;
    assert!(receipt.closed && receipt.failure.is_none());
    assert_eq!(fs::read(&database)?, DAMAGE);
    assert!(data.join("collections-1.4/earlier").is_dir());
    Ok(())
}

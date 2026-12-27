// SPDX-License-Identifier: Apache-2.0
use super::*;

fn staged_fixture() -> Result<(tempfile::TempDir, Pending)> {
    let owner = airk_host::test_support::tempdir()?;
    let root = owner.path().canonicalize()?;
    let authority_path = root.join("install-pointer");
    airk_ipc::endpoint::prepare_root(&authority_path)?;
    let authority = OpenedDirectory::open(&authority_path)?;
    let operation = Incarnation::from_bytes([3; 16]);
    let staged = |role: &str| -> Result<StagedMove> {
        let path = root.join(role);
        airk_ipc::endpoint::prepare_root(&path)?;
        fs::write(path.join("old"), role)?;
        let reviewed = Move::observe(&path, ".previous-example")?;
        let fresh = airk_ipc::endpoint::create_root_at(
            &reviewed.open_parent()?,
            &reviewed.stage_name(operation),
        )?;
        Ok(StagedMove {
            reviewed,
            fresh: transaction::native(&fresh)?,
        })
    };
    let record = Record {
        schema: SCHEMA.into(),
        install_id: Incarnation::from_bytes([1; 16]),
        prior_digest: Sha256Digest::from_bytes([2; 32]),
        prior_inventory: Sha256Digest::from_bytes([3; 32]),
        operation_id: operation,
        operation_digest: Sha256Digest::from_bytes([4; 32]),
        state: Some(staged("state")?),
        data: Some(staged("data")?),
    };
    write_private_at(&authority, RECORD, &canonical(&record), LIMIT, false)?;
    let pending = Pending::load(&authority_path.join("current.json"))?
        .context("settings recovery fixture missing")?;
    Ok((owner, pending))
}

#[test]
fn g11_private_record_from_another_installation_is_preserved() -> Result<()> {
    let (_owner, pending) = staged_fixture()?;
    let foreign = transaction::tests::fixture(false)?;
    let installed = Installed {
        pointer: foreign.original.pointer,
        record: foreign.original.record,
    };
    let bytes = fs::read(&pending.path)?;
    let error = pending.verify_prior(&installed).unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("belongs to a different installation"),
        "{message}"
    );
    assert!(message.contains("settings-reset.json"), "{message}");
    assert_eq!(fs::read(&pending.path)?, bytes);
    for entry in pending.moves() {
        assert!(!entry.reviewed.destination().exists());
    }
    Ok(())
}

#[test]
fn one_saved_folder_has_the_right_tense_and_a_named_path() -> Result<()> {
    let (_owner, pending) = staged_fixture()?;
    let earlier = pending
        .record
        .state
        .as_ref()
        .context("missing fixture state")?;
    let path = display_path(earlier.reviewed.destination());
    let review = ResetReview {
        state: Some(earlier.reviewed.clone()),
        data: None,
        damaged: false,
        finding: "missing".into(),
    };
    assert!(review.text().contains(&format!(
        "Setup keeps the earlier folder under this new name:\r\n  Settings: {path}"
    )));
    let notice = Leftover {
        item: path.clone(),
        reason: LEFT_SETTINGS.into(),
        restarts_old_service: false,
    };
    let report =
        saved_folders_text([&notice].into_iter(), "\n").context("saved folder report missing")?;
    assert!(report.contains(&format!(
        "Setup kept the earlier folder under this new name:\n  Settings: {path}"
    )));
    assert!(review.text().contains(EARLIER_FOLDER_SPACE));
    assert!(report.contains(EARLIER_FOLDER_SPACE));
    assert!(!report.contains("Indexes:"));
    Ok(())
}

#[test]
fn settings_offer_binds_folders_installation_and_repair_or_update() -> Result<()> {
    use airk_core::install_record::OperationKind::{Repair, Upgrade};

    let (_owner, pending) = staged_fixture()?;
    let fixture = transaction::tests::fixture(false)?;
    let locations = &fixture.original.record.locations;
    let prior = Some(fixture.original.pointer.record_sha256);
    let review = ResetReview {
        state: pending
            .record
            .state
            .as_ref()
            .map(|entry| entry.reviewed.clone()),
        data: pending
            .record
            .data
            .as_ref()
            .map(|entry| entry.reviewed.clone()),
        damaged: false,
        finding: "missing".into(),
    };
    let digest = review.digest(locations, Repair, prior);
    let mut other = locations.clone();
    other.cache.push_str("-different");
    assert_ne!(digest, review.digest(&other, Repair, prior));
    assert_ne!(
        digest,
        review.digest(locations, Repair, Some(Sha256Digest::from_bytes([9; 32])))
    );
    assert_ne!(digest, review.digest(locations, Upgrade, prior));
    Ok(())
}

#[test]
fn older_settings_receipt_preserves_a_single_sanitized_folder_line() -> Result<()> {
    let old = Leftover {
        item: "/example/AIRK\nold\tsettings".into(),
        reason: "Setup started with new settings and kept this earlier folder. It uses disk space until you delete it.".into(),
        restarts_old_service: false,
    };
    let report =
        saved_folders_text(std::iter::once(&old), "\n").context("old completion note lost")?;
    assert!(
        report.contains("  Earlier folder: /example/AIRK old settings\n"),
        "{report}"
    );
    assert!(report.contains(EARLIER_FOLDER_SPACE));
    assert!(!report.contains("\t"));
    Ok(())
}

#[test]
fn staging_left_before_the_record_is_reusable_only_when_empty_and_private() -> Result<()> {
    let (_owner, pending) = staged_fixture()?;
    pending.clear()?;
    let id = pending.record.operation_id;
    for stage in pending.moves() {
        let reviewed = &stage.reviewed;
        assert_eq!(reviewed.prepare_stage(id)?.fresh, stage.fresh);
        let content = reviewed
            .path
            .with_file_name(reviewed.stage_name(id))
            .join("keep");
        fs::write(&content, b"evidence")?;
        assert!(reviewed.prepare_stage(id).is_err());
        assert_eq!(fs::read(content)?, b"evidence");
        assert!(!reviewed.destination.exists());
    }
    assert!(!pending.path.exists());
    Ok(())
}

#[test]
fn both_original_folders_resume_with_exact_bytes_and_native_identities() -> Result<()> {
    let (_owner, pending) = staged_fixture()?;
    pending.advance()?;
    for entry in pending.moves() {
        let old = entry.reviewed.path.file_name().unwrap().to_str().unwrap();
        assert_eq!(
            fs::read(entry.reviewed.destination.join("old"))?,
            old.as_bytes()
        );
        assert!(!entry.reviewed.path.join("old").exists());
        assert_eq!(
            transaction::native(&OpenedDirectory::open(&entry.reviewed.path)?)?,
            entry.fresh,
        );
    }
    pending.rollback()?;
    for entry in pending.moves() {
        let old = entry.reviewed.path.file_name().unwrap().to_str().unwrap();
        assert_eq!(fs::read(entry.reviewed.path.join("old"))?, old.as_bytes());
        assert!(!entry.reviewed.destination.exists());
        assert_eq!(
            transaction::native(&OpenedDirectory::open(&entry.reviewed.path)?)?,
            entry.reviewed.original,
        );
    }
    assert!(!pending.path.exists());
    Ok(())
}

#[test]
fn a_fresh_folder_with_new_files_prevents_rollback_of_either_folder() -> Result<()> {
    let (_owner, pending) = staged_fixture()?;
    pending.advance()?;
    let data = &pending.record.data.as_ref().unwrap().reviewed.path;
    fs::write(data.join("new"), b"user file")?;
    let error = with_recovery_error(
        anyhow::anyhow!("original placement failure"),
        pending.rollback(),
    );
    let shown = format!("{error:#}");
    assert!(shown.contains("original placement failure"), "{shown}");
    assert!(
        shown.contains("an original or recovery folder was replaced or is in use"),
        "{shown}"
    );
    assert_eq!(fs::read(data.join("new"))?, b"user file");
    for entry in pending.moves() {
        assert!(entry.reviewed.destination.join("old").exists());
        assert!(!entry.reviewed.path.join("old").exists());
    }
    assert!(pending.path.exists());
    Ok(())
}

#[test]
fn ready_check_refuses_a_taken_second_name_before_any_move() -> Result<()> {
    let (_owner, pending) = staged_fixture()?;
    let occupied = &pending.record.data.as_ref().unwrap().reviewed.destination;
    airk_ipc::endpoint::prepare_root(occupied)?;
    fs::write(occupied.join("user file"), b"keep it")?;
    assert!(pending.advance().is_err());
    pending.rollback()?;
    for entry in pending.moves() {
        assert!(entry.reviewed.path.join("old").exists());
    }
    assert_eq!(fs::read(occupied.join("user file"))?, b"keep it");
    Ok(())
}

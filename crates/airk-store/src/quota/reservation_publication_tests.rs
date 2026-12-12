// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::store_fs::SetupDirectory;
use airk_core::identity::Incarnation;

#[test]
fn partial_writer_is_invisible_to_quota_and_replacement_readers() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let quota = Quota::open_service(owner.path())?;
    let root = SetupDirectory::open_canonical(quota.root())?;
    let _ledger = quota.lock()?;
    let directory = quota.control_path().join("reservations");
    let (record_path, _, _lease) = quota.publish_reservation(
        &Record {
            collection: String::new(),
            bytes: 4096,
        },
        |file, record| {
            file.write_all(b"{\"collection\":")?;
            file.flush()?;
            let entries = fs::read_dir(&directory)?.collect::<io::Result<Vec<_>>>()?;
            assert_eq!(entries.len(), 2);
            assert!(entries.iter().all(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|ext| ext == "pending" || ext == "lease")
            }));
            assert!(quota.records_without_recovery(None)?.is_empty());
            let retirement = clean_break_inventory(&root, quota.root(), &[])?;
            assert!(retirement.staging.is_empty());
            assert_eq!(
                retirement
                    .files
                    .iter()
                    .filter(|(path, _, _)| path.len() == 3)
                    .count(),
                2
            );

            file.set_len(0)?;
            file.rewind()?;
            serde_json::to_writer(file, record)?;
            Ok(())
        },
    )?;
    assert_eq!(
        fs::read(&record_path)?,
        br#"{"collection":"","bytes":4096}"#
    );
    assert_eq!(quota.records_without_recovery(None)?[0].record.bytes, 4096);
    assert_eq!(fs::read_dir(&directory)?.count(), 2);
    Ok(())
}

#[test]
fn crash_scratch_and_empty_leases_are_recovered_without_credit() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let directory = {
        let quota = Quota::open_service(owner.path())?;
        let _ledger = quota.lock()?;
        let directory = quota.control_path().join("reservations");
        fs::write(directory.join("r-abandoned.pending"), b"{\"collection\":")?;
        fs::write(directory.join("r-abandoned.lease"), [])?;
        fs::write(directory.join("r-before-lease.pending"), [])?;
        fs::write(directory.join("r-after-record.lease"), [])?;
        assert!(quota.records_without_recovery(None)?.is_empty());
        assert_eq!(fs::read_dir(&directory)?.count(), 4);
        directory
    };
    let reopened = Quota::open_service(owner.path())?;
    let status = reopened.status()?;
    assert_eq!(status.active_reservations, 0);
    assert_eq!(status.reserved_bytes, 0);
    assert!(fs::read_dir(directory)?.next().is_none());
    Ok(())
}

#[test]
fn setup_retries_the_same_allocation_after_partial_record_write() -> Result<()> {
    let owner = tempfile::tempdir()?;
    let quota = Quota::open_service(owner.path())?;
    let root = SetupDirectory::open_canonical(quota.root())?;
    let allocation = Incarnation::from_bytes([1; 16]);
    let directory = quota.control_path().join("reservations");
    let pending = directory.join(format!("r-{allocation}.pending"));
    let published = directory.join(format!("r-{allocation}"));
    fs::write(&pending, b"{\"collection\":")?;
    fs::write(directory.join(format!("r-{allocation}.lease")), [])?;

    let allowance =
        setup::SetupMetadataAllowance::reserve_at(&root, quota.root(), "", 64, allocation)?;
    assert_eq!(fs::read(&published)?, br#"{"collection":"","bytes":64}"#);
    assert!(!pending.exists());
    assert_eq!(quota.status()?.reserved_bytes, 64);
    drop(allowance);
    assert!(fs::read_dir(directory)?.next().is_none());
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! A setup with exclusions that stops after its reservation goes on with the
//! folders of its review, and with no others (Decision 210).
use super::*;
use crate::{
    catalog_index_setup_control::execute,
    reviewed_folders::{ExcludedFolderChanged, ReviewExpired, ReviewedFolders, confirm_setup},
};
use airk_core::{
    catalog_setup::{IndexSetupDraft, SetupExclusionSelection},
    index_catalog::PathScope,
    remembered_folders::RememberedFolder,
    service::{ControlMethod, ControlResponse},
};
use airk_process::root_identity::FolderIdentity;
use airk_store::service::ProjectLease;

struct Setup {
    _temp: tempfile::TempDir,
    control: PathBuf,
    registry: Option<ServiceRegistry>,
    reviews: ReviewedFolders,
}

#[derive(Clone, Copy, Debug)]
enum Stop {
    Reserved,
    Prepared,
}

impl Setup {
    fn new() -> Result<Self> {
        let (temp, control, registry) = control_setup_fixture()?;
        let setup = Self {
            _temp: temp,
            control,
            registry: Some(registry),
            reviews: ReviewedFolders::default(),
        };
        fs::create_dir(setup.at("secret"))?;
        fs::write(setup.at("secret/key.txt"), "hidden")?;
        Ok(setup)
    }

    fn source(&self) -> PathBuf {
        self.control.parent().unwrap().join("source")
    }

    fn at(&self, path: &str) -> PathBuf {
        self.source().join(path)
    }

    fn registry(&mut self) -> &mut ServiceRegistry {
        self.registry.as_mut().expect("the service runs")
    }

    fn reviewed(&mut self, nonce: u8, excluded: &[&str]) -> Result<IndexSetupDraft> {
        let control = self.control.clone();
        let exclusions = excluded.iter().map(|path| SetupExclusionSelection {
            root: None,
            kind: PathScope::Subtree,
            path: (*path).into(),
        });
        let exclusions = exclusions.collect();
        let draft = control_setup_draft_without(self.registry(), &control, nonce, exclusions)?;
        self.reviews.review_setup(&draft.request)?;
        Ok(draft)
    }

    fn apply(&mut self, draft: &IndexSetupDraft) -> Result<ControlResponse> {
        let (control, reviews) = (self.control.clone(), self.reviews.clone());
        let registry = self.registry();
        confirm_setup(registry, Some(&reviews), &draft.request)?;
        let apply = ControlMethod::CatalogIndexSetupApply {
            draft: draft.clone(),
        };
        execute(registry, &control, &apply)?.context("a setup reply")
    }

    fn finished(&mut self, draft: &IndexSetupDraft) -> Result<IndexSetupReceipt> {
        match self.apply(draft)? {
            ControlResponse::CatalogIndexSetupApplied { receipt } => Ok(receipt),
            other => anyhow::bail!("{}", serde_json::to_string(&other)?),
        }
    }

    fn unknown(&mut self, draft: &IndexSetupDraft) -> Result<()> {
        let reply = self.apply(draft)?;
        ensure!(
            matches!(reply, ControlResponse::CatalogOutcomeUnknown { .. }),
            "{}",
            serde_json::to_string(&reply)?
        );
        Ok(())
    }

    fn receipt(&mut self, draft: &IndexSetupDraft) -> Result<Option<IndexSetupReceipt>> {
        let request = &draft.request;
        self.registry()
            .index_setup_receipt(request.caller, &request.key)
    }

    /// The setup is accepted and does not get further than `stop`.
    fn interrupted(&mut self, draft: &IndexSetupDraft, stop: Stop) -> Result<()> {
        let binding = draft.request.registration.binding;
        let held = ProjectLease::acquire(&self.control, binding)?;
        self.unknown(draft)?;
        drop(held);
        let stage = match stop {
            Stop::Reserved => SetupStage::Reserved,
            Stop::Prepared => {
                let control = self.control.clone();
                let registry = self.registry();
                let review = review(&control, &draft.request)?;
                prepare(registry, &control, review)?.record(registry)?;
                SetupStage::Prepared
            }
        };
        assert_eq!(self.receipt(draft)?.context("receipt")?.stage, stage);
        Ok(())
    }

    /// The service stops, and another one opens the same registry.
    fn restart(&mut self) -> Result<()> {
        drop(self.registry.take());
        let namespace = Incarnation::from_bytes([1; 16]);
        self.registry = Some(ServiceRegistry::open(&self.control, namespace)?);
        self.reviews = ReviewedFolders::default();
        Ok(())
    }

    fn list(&mut self, draft: &IndexSetupDraft) -> Result<Vec<RememberedFolder>> {
        let binding = draft.request.registration.binding;
        self.registry().remembered_folders(binding)
    }

    fn saved_row(&self) -> Result<String> {
        let db = rusqlite::Connection::open(self.control.join("service-1.4.sqlite3"))?;
        let row: Vec<u8> = db.query_row(
            "SELECT payload FROM index_operation_receipts WHERE kind='catalog_index_setup'",
            [],
            |row| row.get(0),
        )?;
        Ok(String::from_utf8(row)?)
    }
}

fn number(path: &Path) -> Result<u128> {
    Ok(FolderIdentity::of(path)?.context("a folder")?.file)
}

/// Between the reservation and the end of the setup, the excluded folder is
/// renamed, or another one takes its path. The setup goes on by itself, in the same
/// service or in the next one, and excludes the folder of the review.
#[test]
fn an_interrupted_setup_goes_on_with_its_reviewed_folders() -> Result<()> {
    for stop in [Stop::Reserved, Stop::Prepared] {
        for restarted in [false, true] {
            for replaced in [false, true] {
                let case = format!("{stop:?}, restarted {restarted}, replaced {replaced}");
                let mut setup = Setup::new()?;
                let reviewed = number(&setup.at("secret"))?;
                let draft = setup.reviewed(41, &["secret"])?;
                setup.interrupted(&draft, stop)?;
                fs::rename(setup.at("secret"), setup.at("renamed"))?;
                if replaced {
                    fs::create_dir(setup.at("secret"))?;
                }
                if restarted {
                    setup.restart()?;
                }
                let receipt = setup.finished(&draft).context(case.clone())?;
                assert_eq!(receipt.stage, SetupStage::Ready, "{case}");
                let list = setup.list(&draft)?;
                assert_eq!(list.len(), 1, "{case}");
                assert_eq!(list[0].folder.file(), reviewed, "{case}");
                assert_eq!(number(&setup.at("renamed"))?, reviewed, "{case}");
                // The finished receipt is the only thing that is left of it.
                assert_eq!(setup.saved_row()?, serde_json::to_string(&receipt)?);
            }
        }
    }
    Ok(())
}

/// The folders are named in the saved row only. No receipt has them.
#[test]
fn a_receipt_never_names_the_reviewed_folders() -> Result<()> {
    let mut setup = Setup::new()?;
    let draft = setup.reviewed(41, &["secret", "later"])?;
    for stop in [Stop::Reserved, Stop::Prepared] {
        if matches!(stop, Stop::Reserved) {
            setup.interrupted(&draft, stop)?;
        } else {
            let control = setup.control.clone();
            let review = review(&control, &draft.request)?;
            prepare(setup.registry(), &control, review)?.record(setup.registry())?;
        }
        let receipt = serde_json::to_string(&setup.receipt(&draft)?.context("receipt")?)?;
        let row = setup.saved_row()?;
        assert!(row.contains("reviewed_folders") && row.contains("not_there"));
        assert!(!receipt.contains("reviewed_folders") && !receipt.contains("not_there"));
        assert_eq!(
            draft.request.identity()?,
            setup.receipt(&draft)?.context("receipt")?.request_digest
        );
    }
    Ok(())
}

/// Nothing lay at the path in the review. A folder that is there when the setup
/// goes on is not taken for a reviewed one.
#[test]
fn an_empty_path_stays_empty_when_the_setup_goes_on() -> Result<()> {
    let mut setup = Setup::new()?;
    let draft = setup.reviewed(41, &["later"])?;
    setup.interrupted(&draft, Stop::Reserved)?;
    fs::create_dir(setup.at("later"))?;
    setup.restart()?;
    setup.finished(&draft)?;
    assert!(setup.list(&draft)?.is_empty());
    Ok(())
}

/// An older AIRK saved the reservation, so nothing tells which folder the review
/// showed. It is not guessed from the disk.
#[test]
fn a_reservation_without_its_review_does_not_go_on() -> Result<()> {
    for stop in [Stop::Reserved, Stop::Prepared] {
        let mut setup = Setup::new()?;
        let draft = setup.reviewed(41, &["secret"])?;
        setup.interrupted(&draft, stop)?;
        let receipt = setup.receipt(&draft)?.context("receipt")?;
        rusqlite::Connection::open(setup.control.join("service-1.4.sqlite3"))?.execute(
            "UPDATE index_operation_receipts SET payload=?1 WHERE kind='catalog_index_setup'",
            [serde_json::to_vec(&receipt)?],
        )?;
        let revision = setup.registry().catalog_state()?;
        for restarted in [false, true] {
            if restarted {
                setup.restart()?;
            }
            let refused = setup.apply(&draft).err().context("accepted")?;
            assert!(refused.is::<ReviewExpired>(), "{refused:#}");
            assert_eq!(setup.receipt(&draft)?.as_ref(), Some(&receipt));
            assert_eq!(setup.registry().catalog_state()?, revision);
        }
    }
    Ok(())
}

/// The answer to a finished setup needs neither the review nor the folders, and
/// another request under its key does not reach the disk either.
#[test]
fn a_finished_setup_stays_answered_without_its_source_folder() -> Result<()> {
    let mut setup = Setup::new()?;
    let draft = setup.reviewed(41, &["secret"])?;
    let receipt = setup.finished(&draft)?;
    let list = setup.list(&draft)?;
    assert_eq!(setup.finished(&draft)?, receipt);

    let away = setup.control.parent().unwrap().join("away");
    fs::rename(setup.source(), &away)?;
    assert_eq!(setup.finished(&draft)?, receipt);
    setup.restart()?;
    assert_eq!(setup.finished(&draft)?, receipt);
    let mut other = draft.clone();
    other.request.name = "Another name".into();
    setup.unknown(&other)?;
    assert_eq!(setup.receipt(&draft)?, Some(receipt));
    assert_eq!(setup.list(&draft)?, list);
    Ok(())
}

/// The source folder is out of reach while the setup should go on. Nothing is
/// lost, and it goes on when the folder is back.
#[test]
fn an_interrupted_setup_waits_for_its_source_folder() -> Result<()> {
    let mut setup = Setup::new()?;
    let reviewed = number(&setup.at("secret"))?;
    let draft = setup.reviewed(41, &["secret"])?;
    setup.interrupted(&draft, Stop::Reserved)?;
    let reserved = setup.receipt(&draft)?;
    let row = setup.saved_row()?;
    let away = setup.control.parent().unwrap().join("away");
    fs::rename(setup.source(), &away)?;
    setup.restart()?;
    setup.unknown(&draft)?;
    let mut other = draft.clone();
    other.request.name = "Another name".into();
    setup.unknown(&other)?;
    assert_eq!(setup.receipt(&draft)?, reserved);
    assert_eq!(setup.saved_row()?, row);
    fs::rename(&away, setup.source())?;
    fs::rename(setup.at("secret"), setup.at("renamed"))?;
    setup.finished(&draft)?;
    assert_eq!(setup.list(&draft)?[0].folder.file(), reviewed);
    Ok(())
}

/// Without an exclusion there is nothing to review. The row of such a setup is the
/// receipt alone, as an older AIRK wrote it, and it goes on after a restart.
#[test]
fn a_setup_without_exclusions_goes_on_as_before() -> Result<()> {
    let mut setup = Setup::new()?;
    let draft = setup.reviewed(41, &[])?;
    setup.interrupted(&draft, Stop::Reserved)?;
    let receipt = setup.receipt(&draft)?.context("receipt")?;
    assert_eq!(setup.saved_row()?, serde_json::to_string(&receipt)?);
    setup.restart()?;
    setup.finished(&draft)?;
    Ok(())
}

/// Nothing is reserved for an approval whose review gave way to newer ones, and the
/// same request is not reviewed a second time in this service.
#[test]
fn an_older_approval_is_not_revived() -> Result<()> {
    let mut setup = Setup::new()?;
    let old = setup.reviewed(41, &["secret"])?;
    let mut newer = old.request.clone();
    for nonce in 0..=255 {
        newer.key.nonce = Incarnation::from_bytes([nonce; 16]);
        newer.name = "A newer review".into();
        setup.reviews.review_setup(&newer)?;
    }
    fs::rename(setup.at("secret"), setup.at("renamed"))?;
    fs::create_dir(setup.at("secret"))?;
    let refused = |result: Result<()>| result.err().is_some_and(|e| e.is::<ReviewExpired>());
    assert!(refused(setup.apply(&old).map(drop)));
    assert!(refused(setup.reviews.review_setup(&old.request).map(drop)));
    assert!(refused(setup.apply(&old).map(drop)));
    assert!(setup.receipt(&old)?.is_none());

    let fresh = setup.reviewed(42, &["secret"])?;
    fs::remove_dir(setup.at("secret"))?;
    let changed = setup.apply(&fresh).err().context("accepted")?;
    assert!(changed.is::<ExcludedFolderChanged>(), "{changed:#}");
    assert!(setup.receipt(&fresh)?.is_none());
    Ok(())
}

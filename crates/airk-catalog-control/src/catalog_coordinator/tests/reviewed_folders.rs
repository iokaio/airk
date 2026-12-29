// SPDX-License-Identifier: Apache-2.0
//! An exclusion is accepted only for the folder that its review saw
//! (Decision 210). Every refusal leaves the exclusions, the reads and the
//! watcher as they were.
use super::{
    busy_registry::{Fixture, busy},
    *,
};
use crate::reviewed_folders::{ExcludedFolderChanged, ReviewExpired};
use airk_core::{
    catalog_source_draft::FolderTracking,
    index_catalog::PathScope,
    remembered_folders::{FolderPlace, RememberedFolder},
    service::ProjectBinding,
};
use airk_process::root_identity::FolderIdentity;
use std::path::PathBuf;

type Change = (CatalogRequest, Sha256Digest);

struct Folder(Fixture);

impl Folder {
    fn new() -> Result<Self> {
        let folder = Self(busy(None)?);
        std::fs::create_dir(folder.at("secret"))?;
        Ok(folder)
    }

    fn at(&self, path: &str) -> PathBuf {
        self.0.root._owner.path().join("folder-30").join(path)
    }

    fn number(&self, path: &str) -> Result<u128> {
        Ok(FolderIdentity::of(&self.at(path))?
            .context("a folder")?
            .file)
    }

    /// The owner opens the review of an exclusion of `secret`.
    fn reviewed(&mut self, nonce: u8) -> Result<(Change, Option<FolderTracking>)> {
        let change = self.0.exclusion_of(nonce, PathScope::Subtree, "secret")?;
        let review = self.0.gate.reviewed_folders().review(&change.0)?;
        assert!(review.untracked.is_empty(), "one folder has no list");
        Ok((change, review.tracking))
    }

    fn apply(&mut self, change: &Change) -> Result<()> {
        let at = &mut self.0;
        at.coordinator
            .apply_fenced(&mut at.registry, &change.0, change.1)
            .map(drop)
    }

    /// `change` is refused with `E`, and nothing happened.
    fn refused<E: std::error::Error + Send + Sync + 'static>(
        &mut self,
        change: &Change,
        case: &str,
    ) -> Result<()> {
        let before = self.0.registry.catalog_state()?;
        let Err(error) = self.apply(change) else {
            anyhow::bail!("{case}: the change was accepted");
        };
        assert!(
            error.is::<E>() && error.is::<CatalogApplyRejectedNoEffects>(),
            "{case}: {error:?}"
        );
        assert_eq!(self.0.registry.catalog_state()?, before, "{case}");
        assert!(self.0.registry.catalog_pending_fence()?.is_none(), "{case}");
        assert!(
            self.0
                .registry
                .catalog_source_policy(self.0.index)?
                .is_none()
        );
        assert!(self.0.reads(), "{case}: every read is held up");
        assert_eq!(self.0.stopped(), 0, "{case}: the watcher stays stopped");
        assert!(!self.0.coordinator.has_pending_cleanup(), "{case}");
        Ok(())
    }

    fn project(&self) -> Result<ProjectBinding> {
        let policy = self.0.registry.catalog_source_policy(self.0.index)?;
        Ok(policy.context("an accepted exclusion")?.owner_binding)
    }

    fn list(&self) -> Result<Vec<RememberedFolder>> {
        self.0.registry.remembered_folders(self.project()?)
    }
}

/// The accepted exclusion remembers the folder of its review. The same request
/// sent again has no further effect, also when nothing is known of the review
/// any more and another folder lies at the path.
#[test]
fn an_unchanged_folder_is_accepted_and_the_same_request_stays_answered() -> Result<()> {
    let mut at = Folder::new()?;
    let number = at.number("secret")?;
    let (change, tracking) = at.reviewed(90)?;
    assert_eq!(tracking, Some(FolderTracking::Tracked));
    at.apply(&change)?;
    let list = at.list()?;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].folder.file(), number);
    assert_eq!(list[0].place, FolderPlace::AtPath);
    let revision = at.0.registry.catalog_state()?;

    at.apply(&change)?;
    at.0.gate.reviewed_folders().forget_all();
    std::fs::rename(at.at("secret"), at.at("renamed"))?;
    std::fs::create_dir(at.at("secret"))?;
    at.apply(&change)?;
    assert_eq!(at.0.registry.catalog_state()?, revision);
    assert_eq!(at.list()?, list);
    Ok(())
}

/// Between the review and the approval, the folder became another one, a file,
/// or nothing, or came to a path that was empty in the review.
#[test]
fn a_changed_folder_is_refused_without_effects() -> Result<()> {
    type Edit = fn(&Folder) -> Result<()>;
    let gone: Edit = |at| Ok(std::fs::rename(at.at("secret"), at.at("away"))?);
    let another: Edit = |at| {
        std::fs::rename(at.at("secret"), at.at("away"))?;
        Ok(std::fs::create_dir(at.at("secret"))?)
    };
    let file: Edit = |at| {
        std::fs::rename(at.at("secret"), at.at("away"))?;
        Ok(std::fs::write(at.at("secret"), "a file")?)
    };
    let nothing: Edit = |_| Ok(());
    let came: Edit = |at| Ok(std::fs::rename(at.at("away"), at.at("secret"))?);
    for (case, before, after, folder) in [
        ("gone", nothing, gone, true),
        ("another folder", nothing, another, true),
        ("a file", nothing, file, false),
        ("came after the review", gone, came, true),
    ] {
        let mut at = Folder::new()?;
        before(&at)?;
        let (change, _) = at.reviewed(90)?;
        after(&at)?;
        at.refused::<ExcludedFolderChanged>(&change, case)?;
        // The review is still the first one. A fresh one is accepted.
        at.refused::<ExcludedFolderChanged>(&change, case)?;
        if !folder {
            // A file is not excluded as a folder at all.
            assert!(at.reviewed(91).is_err(), "{case}");
            continue;
        }
        let (fresh, _) = at.reviewed(91)?;
        at.apply(&fresh)?;
    }
    Ok(())
}

/// Nothing at the path is something that the review saw. It is not the same as
/// no review at all.
#[test]
fn an_empty_path_can_be_excluded_after_its_review_only() -> Result<()> {
    let mut at = Folder::new()?;
    std::fs::remove_dir(at.at("secret"))?;
    let change = at.0.exclusion_of(90, PathScope::Subtree, "secret")?;
    at.refused::<ReviewExpired>(&change, "never reviewed")?;
    let (change, tracking) = at.reviewed(91)?;
    assert_eq!(tracking, Some(FolderTracking::NotThere));
    at.apply(&change)?;
    assert!(at.list()?.is_empty());
    Ok(())
}

/// The service was started again, or 256 newer reviews were opened. The folder
/// is still there, and the change is refused all the same.
#[test]
fn a_lost_review_needs_a_fresh_one() -> Result<()> {
    for restarted in [true, false] {
        let mut at = Folder::new()?;
        let (change, _) = at.reviewed(90)?;
        if restarted {
            at.0.gate.reviewed_folders().forget_all();
        } else {
            for path in ["secret", "other"] {
                for nonce in 100..228 {
                    let other = at.0.exclusion_of(nonce, PathScope::Subtree, path)?;
                    at.0.gate.reviewed_folders().review(&other.0)?;
                }
            }
        }
        at.refused::<ReviewExpired>(&change, "lost")?;
        if !restarted {
            // The same request is not reviewed a second time, or an approval of
            // the lost review would hold for the folder of today.
            let again = at.0.gate.reviewed_folders().review(&change.0);
            assert!(again.unwrap_err().is::<ReviewExpired>());
            at.refused::<ReviewExpired>(&change, "asked again")?;
        }
        let (fresh, _) = at.reviewed(91)?;
        at.apply(&fresh)?;
        assert_eq!(at.list()?.len(), 1);
    }
    Ok(())
}

/// Two reviews of one path are open, with another folder at it each time. The
/// newer one never makes the older approval valid, in whichever order they come.
#[test]
fn overlapping_reviews_stay_apart() -> Result<()> {
    let mut at = Folder::new()?;
    let (first, _) = at.reviewed(90)?;
    std::fs::rename(at.at("secret"), at.at("first"))?;
    std::fs::create_dir(at.at("secret"))?;
    let (second, _) = at.reviewed(91)?;
    at.refused::<ExcludedFolderChanged>(&first, "the older approval")?;
    // Asking for the first review again does not renew it.
    let again = at.0.gate.reviewed_folders().review(&first.0);
    assert!(again.unwrap_err().is::<ExcludedFolderChanged>());
    at.refused::<ExcludedFolderChanged>(&first, "the older approval, asked again")?;
    let number = at.number("secret")?;
    at.apply(&second)?;
    assert_eq!(at.list()?[0].folder.file(), number);

    // The first folder is back at the path, so its own review is right again.
    let mut at = Folder::new()?;
    let number = at.number("secret")?;
    let (first, _) = at.reviewed(90)?;
    std::fs::rename(at.at("secret"), at.at("first"))?;
    std::fs::create_dir(at.at("secret"))?;
    let (second, _) = at.reviewed(91)?;
    std::fs::remove_dir(at.at("secret"))?;
    std::fs::rename(at.at("first"), at.at("secret"))?;
    at.refused::<ExcludedFolderChanged>(&second, "the newer approval")?;
    at.apply(&first)?;
    assert_eq!(at.list()?[0].folder.file(), number);
    Ok(())
}

/// The folder is replaced after the workers were counted and before the change
/// is saved. That is the last look before the exclusion is stored.
#[test]
fn a_replacement_right_before_the_change_is_saved_is_refused() -> Result<()> {
    let mut at = Folder::new()?;
    let (change, _) = at.reviewed(90)?;
    let (from, to) = (at.at("secret"), at.at("away"));
    let fixture = &mut at.0;
    let error = fixture
        .coordinator
        .apply_with_hook(&mut fixture.registry, &change.0, change.1, || {
            std::fs::rename(&from, &to).unwrap();
            std::fs::create_dir(&from).unwrap();
        })
        .unwrap_err();
    assert!(error.is::<ExcludedFolderChanged>(), "{error:?}");
    at.refused::<ExcludedFolderChanged>(&change, "replaced")?;
    std::fs::remove_dir(at.at("secret"))?;
    std::fs::rename(at.at("away"), at.at("secret"))?;
    at.apply(&change)
}

/// The service stopped after it had prepared an exclusion. The next one knows
/// nothing of the review, so it takes the change back.
#[test]
fn a_prepared_exclusion_is_taken_back_by_a_service_that_starts() -> Result<()> {
    let mut at = Folder::new()?;
    let (change, _) = at.reviewed(90)?;
    let fixture = &mut at.0;
    let revision = (fixture.registry.catalog_state()?.context("catalog")?).revision;
    let reader = Connection::open(fixture.root.path().join("service-1.4.sqlite3"))?;
    let stopped = fixture.coordinator.apply_fenced_after_prepare(
        &mut fixture.registry,
        &change.0,
        change.1,
        || {
            // An open read keeps the next commit out.
            reader
                .execute_batch("BEGIN; SELECT count(*) FROM index_catalog_meta;")
                .unwrap();
        },
    );
    assert!(stopped.is_err());
    reader.execute_batch("ROLLBACK")?;
    assert!(fixture.registry.catalog_pending_fence()?.is_some());

    let clock = change.0.key.namespace;
    let gate = NativeCatalogAdmission::new(change.0.caller, clock, revision, 1)?;
    let mut next = CatalogCoordinator::new(gate.clone(), NoTargets { gate: gate.clone() })?;
    assert!(next.restore_pending(&mut fixture.registry)?.is_none());
    assert!(fixture.registry.catalog_pending_fence()?.is_none());
    assert!(
        (fixture.registry)
            .catalog_source_policy(fixture.index)?
            .is_none()
    );
    let left = (fixture.registry).catalog_fence_observation(change.0.caller, &change.0.key)?;
    assert!(left.is_none(), "the owner may review it again");
    gate.begin_issue(clock, revision)?;
    let late = next.apply_fenced(&mut fixture.registry, &change.0, change.1);
    assert!(late.unwrap_err().is::<ReviewExpired>());
    Ok(())
}

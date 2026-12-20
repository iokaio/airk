// SPDX-License-Identifier: Apache-2.0
use super::{
    super::fixture::{Folder, add, apply, library, request},
    *,
};
use airk_core::{
    agent_availability::{AgentDenial, DenialCause},
    catalog_management::{CatalogItem, CatalogOperation},
};
use std::fs;

fn set(
    folder: &Folder,
    revision: Option<u64>,
    enabled: bool,
    exclusions: &[&str],
) -> Result<CatalogOperation> {
    Ok(CatalogOperation::SetAgentAvailability {
        id: folder.index,
        expected_revision: revision.map(TryInto::try_into).transpose()?,
        enabled,
        exclusions: exclusions.iter().map(|path| folder.at(path)).collect(),
    })
}

fn denial(at: Location, cause: DenialCause, folder: &Folder) -> AgentDenial {
    AgentDenial {
        at,
        cause,
        folder: folder.index,
    }
}

fn reason(registry: &ServiceRegistry, folder: &Folder) -> Result<Option<AvailabilityReview>> {
    Ok(optional(&registry.connection, folder.index)?.and_then(|record| record.review))
}

#[test]
fn a_folder_is_off_until_its_owner_turns_it_on() -> Result<()> {
    let (_temp, mut registry, [docs, code]) = library(["docs", "code"])?;
    fs::create_dir(docs.root.join("private"))?;
    let start = registry.agent_availability_snapshot()?;
    assert!(start.folder(docs.index).is_none() && start.folder(code.index).is_none());
    assert!(!start.permits(&docs.at("")));

    apply(&mut registry, 1, set(&docs, None, true, &["private"])?)?;
    let on = registry.agent_availability_snapshot()?;
    assert!(on.revision > start.revision);
    assert_eq!(
        on.folder(docs.index),
        Some(&[denial(docs.at("private"), DenialCause::Excluded, &docs)][..])
    );
    assert!(on.permits(&docs.at("guide")));
    assert!(!on.permits(&docs.at("private/key.md")));
    assert!(on.folder(code.index).is_none());

    // The exclusions stay saved while the folder is off.
    apply(&mut registry, 2, set(&docs, Some(1), false, &["private"])?)?;
    let off = registry.agent_availability_snapshot()?;
    assert!(off.revision > on.revision);
    assert!(off.folder(docs.index).is_none());
    let record = optional(&registry.connection, docs.index)?.context("record")?;
    assert_eq!((record.revision.get(), record.roots.len()), (2, 0));
    assert_eq!(record.exclusions[0].at, docs.at("private"));
    Ok(())
}

#[test]
fn a_preview_shows_the_record_and_its_effect_and_writes_nothing() -> Result<()> {
    let (_temp, mut registry, [docs, guide]) = library(["docs", "docs/guide"])?;
    let fence = registry.agent_availability_snapshot()?.revision;
    let request = request(&registry, 1, set(&docs, None, true, &[])?)?;
    let preview = registry.catalog_preview(&request)?;
    assert!(preview.before.is_empty());
    assert!(matches!(
        &preview.after[..],
        [CatalogItem::Availability(record)] if record.enabled && record.index_id == docs.index
    ));
    let impact = preview.availability_impact.context("impact")?;
    assert!(!impact.visible_before && impact.visible_after);
    assert_eq!(
        impact.denied,
        [denial(
            docs.at("guide"),
            DenialCause::FolderWithheld,
            &guide
        )]
    );
    assert!(optional(&registry.connection, docs.index)?.is_none());
    assert_eq!(registry.agent_availability_snapshot()?.revision, fence);
    Ok(())
}

#[test]
fn a_withheld_folder_stays_withheld_through_an_enabled_ancestor() -> Result<()> {
    let (_temp, mut registry, [docs, guide]) = library(["docs", "docs/guide"])?;
    apply(&mut registry, 1, set(&docs, None, true, &[])?)?;
    let snapshot = registry.agent_availability_snapshot()?;
    assert_eq!(
        snapshot.folder(docs.index),
        Some(
            &[denial(
                docs.at("guide"),
                DenialCause::FolderWithheld,
                &guide
            )][..]
        )
    );
    assert!(snapshot.permits(&docs.at("api")));
    assert!(!snapshot.permits(&docs.at("guide/start.md")));
    assert!(snapshot.folder(guide.index).is_none());
    // Once the inner folder is on, its own exclusion still holds for both.
    fs::create_dir(guide.root.join("old"))?;
    apply(&mut registry, 2, set(&guide, None, true, &["old"])?)?;
    let snapshot = registry.agent_availability_snapshot()?;
    assert!(snapshot.permits(&docs.at("guide/start.md")));
    assert!(!snapshot.permits(&docs.at("guide/old")));
    assert!(!snapshot.permits(&guide.at("old/page.md")));
    Ok(())
}

#[test]
fn an_enabled_folder_is_withheld_inside_one_that_is_off() -> Result<()> {
    let (_temp, mut registry, [docs, guide]) = library(["docs", "docs/guide"])?;
    apply(&mut registry, 1, set(&guide, None, true, &[])?)?;
    let snapshot = registry.agent_availability_snapshot()?;
    assert!(snapshot.folder(guide.index).is_none());
    assert_eq!(
        snapshot.denials(guide.index),
        [denial(guide.at(""), DenialCause::FolderWithheld, &docs)]
    );
    apply(&mut registry, 2, set(&docs, None, true, &["guide"])?)?;
    let snapshot = registry.agent_availability_snapshot()?;
    assert_eq!(
        snapshot.denials(guide.index),
        [denial(guide.at(""), DenialCause::Excluded, &docs)],
        "an exclusion of the outer folder reaches the inner one"
    );
    Ok(())
}

#[test]
fn a_replaced_root_is_withheld_at_once_and_stays_so_until_review() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    apply(&mut registry, 1, set(&docs, None, true, &[])?)?;
    assert!(!registry.record_location_reviews(docs.binding)?);
    let away = docs.root.with_file_name("moved");
    fs::rename(&docs.root, &away)?;
    assert!(
        registry
            .agent_availability_snapshot()?
            .folder(docs.index)
            .is_none(),
        "a root that is gone"
    );
    fs::create_dir(&docs.root)?;
    let before = registry.agent_availability_snapshot()?;
    assert!(before.folder(docs.index).is_none());
    assert_eq!(reason(&registry, &docs)?, None, "a read writes nothing");
    assert!(registry.record_location_reviews(docs.binding)?);
    assert_eq!(
        reason(&registry, &docs)?,
        Some(AvailabilityReview::RootReplaced)
    );
    assert!(registry.agent_availability_snapshot()?.revision > before.revision);
    // The reviewed directory comes back, but only its owner can accept it.
    fs::remove_dir(&docs.root)?;
    fs::rename(&away, &docs.root)?;
    assert!(!registry.record_location_reviews(docs.binding)?);
    assert!(
        registry
            .agent_availability_snapshot()?
            .folder(docs.index)
            .is_none()
    );
    apply(&mut registry, 2, set(&docs, Some(2), true, &[])?)?;
    assert_eq!(reason(&registry, &docs)?, None);
    assert!(
        registry
            .agent_availability_snapshot()?
            .folder(docs.index)
            .is_some()
    );
    Ok(())
}

#[test]
fn another_root_or_a_missing_exclusion_withholds_the_folder() -> Result<()> {
    let (temp, mut registry, [docs, code]) = library(["docs", "code"])?;
    fs::create_dir(code.root.join("private"))?;
    apply(&mut registry, 1, set(&docs, None, true, &[])?)?;
    apply(&mut registry, 2, set(&code, None, true, &["private"])?)?;
    let extra = temp.path().canonicalize()?.join("extra");
    fs::create_dir(&extra)?;
    registry.connection.execute(
        "INSERT INTO index_sources VALUES(?1,?2,?3,0,1)",
        params![
            SourceRootId::from_identity(Incarnation::from_bytes([77; 16])).to_string(),
            docs.index.to_string(),
            extra.to_str()
        ],
    )?;
    fs::remove_dir(code.root.join("private"))?;
    let snapshot = registry.agent_availability_snapshot()?;
    for (folder, expected) in [
        (&docs, AvailabilityReview::RootsChanged),
        (&code, AvailabilityReview::ExclusionMissing),
    ] {
        assert!(snapshot.folder(folder.index).is_none());
        assert!(registry.record_location_reviews(folder.binding)?);
        assert_eq!(reason(&registry, folder)?, Some(expected));
    }
    assert!(
        snapshot.denials(code.index).contains(&denial(
            code.at("private"),
            DenialCause::Excluded,
            &code
        )),
        "a folder in review keeps its exclusions"
    );
    Ok(())
}

#[test]
fn the_fence_changes_with_a_registration_that_no_result_names() -> Result<()> {
    let (temp, mut registry, [docs]) = library(["docs"])?;
    apply(&mut registry, 1, set(&docs, None, true, &[])?)?;
    let before = registry.agent_availability_snapshot()?;
    assert!(before.permits(&docs.at("guide")));
    // A folder that is off is added inside the enabled one.
    let guide = add(
        &mut registry,
        &temp.path().canonicalize()?,
        "docs/guide",
        50,
    )?;
    let added = registry.agent_availability_snapshot()?;
    assert!(added.revision > before.revision);
    assert!(!added.permits(&docs.at("guide")));
    let mut last = added.revision;
    for change in [
        "UPDATE index_definitions SET source_import_state='pending_metadata' WHERE id=?1",
        "UPDATE index_definitions SET source_import_state='complete' WHERE id=?1",
        "UPDATE index_sources SET enabled=0 WHERE index_id=?1",
        "UPDATE index_definitions SET tombstone=1 WHERE id=?1",
    ] {
        registry
            .connection
            .execute(change, [guide.index.to_string()])?;
        let next = registry.agent_availability_snapshot()?.revision;
        assert!(next > last, "{change}");
        last = next;
    }
    // A change that cannot affect the limit keeps the fence.
    registry.connection.execute(
        "UPDATE index_definitions SET name='Renamed' WHERE id=?1",
        [docs.index.to_string()],
    )?;
    let after = registry.agent_availability_snapshot()?;
    assert_eq!(after.revision, last);
    assert!(after.permits(&docs.at("guide")));
    Ok(())
}

#[test]
fn the_second_writer_of_one_revision_is_refused() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    let first = request(&registry, 1, set(&docs, None, true, &[])?)?;
    let second = request(&registry, 2, set(&docs, None, false, &[])?)?;
    let digests = [
        registry.catalog_preview(&first)?.identity()?,
        registry.catalog_preview(&second)?.identity()?,
    ];
    registry.catalog_apply(&first, digests[0])?;
    assert!(registry.catalog_apply(&second, digests[1]).is_err());
    let late = request(&registry, 3, set(&docs, None, false, &[])?)?;
    assert!(
        registry.catalog_preview(&late).is_err(),
        "no record is no longer the current state"
    );
    assert!(
        optional(&registry.connection, docs.index)?
            .context("record")?
            .enabled
    );
    Ok(())
}

#[test]
fn a_choice_that_cannot_be_checked_is_refused() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    let missing = request(&registry, 1, set(&docs, None, true, &["private"])?)?;
    let error = registry.catalog_preview(&missing).unwrap_err();
    assert_eq!(
        error.downcast_ref::<AvailabilityRefused>(),
        Some(&AvailabilityRefused::Missing(docs.at("private")))
    );
    fs::remove_dir(&docs.root)?;
    let gone = request(&registry, 2, set(&docs, None, true, &[])?)?;
    let error = registry.catalog_preview(&gone).unwrap_err();
    assert_eq!(
        error.downcast_ref::<AvailabilityRefused>(),
        Some(&AvailabilityRefused::Root(docs.source))
    );
    // Turning a folder off needs no directory.
    apply(&mut registry, 3, set(&docs, None, false, &["private"])?)?;
    Ok(())
}

#[test]
fn a_removed_folder_gives_up_its_choice() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    apply(&mut registry, 1, set(&docs, None, true, &[])?)?;
    let before = registry.agent_availability_snapshot()?.revision;
    let tx = registry.connection.transaction()?;
    folder_removed(&tx, docs.index)?;
    tx.commit()?;
    assert!(optional(&registry.connection, docs.index)?.is_none());
    let after = registry.agent_availability_snapshot()?;
    assert!(after.revision > before);
    assert!(after.folder(docs.index).is_none());
    Ok(())
}

/// Apply observes the roots once and writes what it observed only when that is
/// what the owner reviewed. A root replaced after the preview is a stale review,
/// and nothing is written.
#[test]
fn a_root_replaced_after_the_preview_makes_the_apply_stale() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    let request = request(&registry, 1, set(&docs, None, true, &[])?)?;
    let reviewed = registry.catalog_preview(&request)?.identity()?;
    let before = registry.agent_availability_snapshot()?;
    fs::rename(&docs.root, docs.root.with_file_name("away"))?;
    fs::create_dir(&docs.root)?;
    let error = registry.catalog_apply(&request, reviewed).unwrap_err();
    assert_eq!(
        error.downcast_ref::<airk_core::catalog_fences::FencePrepareRejected>(),
        Some(&airk_core::catalog_fences::FencePrepareRejected::StaleReview)
    );
    assert!(optional(&registry.connection, docs.index)?.is_none());
    assert_eq!(
        registry.agent_availability_snapshot()?.revision,
        before.revision
    );
    assert_eq!(
        registry.catalog_receipt(request.caller, &request.key)?,
        None
    );
    // Reviewed again, the same choice applies.
    let reviewed = registry.catalog_preview(&request)?.identity()?;
    registry.catalog_apply(&request, reviewed)?;
    assert!(optional(&registry.connection, docs.index)?.is_some());
    Ok(())
}

/// On a volume that ignores case, an exclusion is stored in the spelling that
/// the system gives the directory, which is the one the indexed paths use. A
/// case-only rename later withholds the folder until its owner reviews it,
/// through its own registration and through one that overlaps it.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn an_exclusion_is_stored_as_the_system_spells_it_and_a_case_rename_withholds() -> Result<()> {
    let (_temp, mut registry, [docs, guide]) = library(["docs", "docs/guide"])?;
    fs::create_dir(docs.root.join("Private"))?;
    fs::create_dir(guide.root.join("Drafts"))?;
    apply(&mut registry, 1, set(&guide, None, true, &[])?)?;
    let both = ["private", "guide/drafts"];
    apply(&mut registry, 2, set(&docs, None, true, &both)?)?;
    let record = optional(&registry.connection, docs.index)?.context("record")?;
    let stored: Vec<_> = record
        .exclusions
        .iter()
        .map(|exclusion| exclusion.at.path.as_str())
        .collect();
    assert_eq!(stored, ["Private", "guide/Drafts"]);
    let snapshot = registry.agent_availability_snapshot()?;
    assert!(!snapshot.permits(&docs.at("Private/key.md")));
    assert!(!snapshot.permits(&docs.at("guide/Drafts/new.md")));
    assert!(!snapshot.permits(&guide.at("Drafts/new.md")));
    assert!(snapshot.permits(&guide.at("page.md")));

    // A case-only rename of a child of the folder.
    fs::rename(docs.root.join("Private"), docs.root.join("private"))?;
    let renamed = registry.agent_availability_snapshot()?;
    assert!(renamed.folder(docs.index).is_none());
    assert!(!renamed.permits(&docs.at("private/key.md")));
    assert!(
        !renamed.permits(&guide.at("page.md")),
        "inside a withheld folder"
    );
    fs::rename(docs.root.join("private"), docs.root.join("Private"))?;
    assert!(
        registry
            .agent_availability_snapshot()?
            .folder(docs.index)
            .is_some()
    );

    // A case-only rename inside the overlapping registration.
    fs::rename(guide.root.join("Drafts"), guide.root.join("drafts"))?;
    let renamed = registry.agent_availability_snapshot()?;
    assert!(renamed.folder(docs.index).is_none());
    assert!(!renamed.permits(&guide.at("drafts/new.md")));
    assert!(registry.record_location_reviews(docs.binding)?);
    assert_eq!(
        reason(&registry, &docs)?,
        Some(AvailabilityReview::ExclusionMissing)
    );

    // Reviewed again, the new spelling holds through both registrations.
    apply(&mut registry, 3, set(&docs, Some(2), true, &both)?)?;
    let reviewed = registry.agent_availability_snapshot()?;
    assert!(reviewed.folder(docs.index).is_some());
    assert!(!reviewed.permits(&docs.at("guide/drafts/new.md")));
    assert!(!reviewed.permits(&guide.at("drafts/new.md")));
    Ok(())
}

/// Two spellings of one directory are one exclusion, and an exclusion that is
/// missing does not stop the owner from turning the folder off.
#[test]
fn spellings_of_one_directory_are_refused_and_turning_off_never_fails() -> Result<()> {
    let (_temp, mut registry, [docs]) = library(["docs"])?;
    fs::create_dir_all(docs.root.join("private/old"))?;
    apply(&mut registry, 1, set(&docs, None, true, &["private/old"])?)?;
    fs::remove_dir(docs.root.join("private/old"))?;
    apply(
        &mut registry,
        2,
        set(&docs, Some(1), false, &["private/old"])?,
    )?;
    let record = optional(&registry.connection, docs.index)?.context("record")?;
    assert!(!record.enabled && record.exclusions[0].witness.is_none());
    let refused = apply(
        &mut registry,
        3,
        set(&docs, Some(2), true, &["private/old"])?,
    )
    .err()
    .context("a missing exclusion was accepted")?;
    assert!(matches!(
        refused.downcast_ref(),
        Some(AvailabilityRefused::Missing(_))
    ));
    #[cfg(any(windows, target_os = "macos"))]
    {
        let twice = apply(
            &mut registry,
            4,
            set(&docs, Some(2), true, &["private", "PRIVATE"])?,
        )
        .err()
        .context("two spellings of one directory were accepted")?;
        assert!(matches!(
            twice.downcast_ref(),
            Some(AvailabilityRefused::Exclusions)
        ));
    }
    Ok(())
}

/// A child folder that is off, or that its owner has not reviewed, withholds
/// its place in an enabled parent, whichever of the two was added first.
#[test]
fn an_off_or_unreviewed_child_withholds_its_place_in_either_order() -> Result<()> {
    let withheld = |registry: &ServiceRegistry, docs: &Folder, guide: &Folder| -> Result<()> {
        let snapshot = registry.agent_availability_snapshot()?;
        assert_eq!(
            snapshot.folder(docs.index),
            Some(&[denial(docs.at("guide"), DenialCause::FolderWithheld, guide)][..])
        );
        assert!(snapshot.permits(&docs.at("api/page.md")));
        assert!(!snapshot.permits(&docs.at("guide/page.md")));
        Ok(())
    };
    // The parent first, then a child that nobody has reviewed, then turned off.
    let (temp, mut registry, [docs]) = library(["docs"])?;
    let base = temp.path().canonicalize()?;
    apply(&mut registry, 1, set(&docs, None, true, &[])?)?;
    let guide = add(&mut registry, &base, "docs/guide", 2)?;
    withheld(&registry, &docs, &guide)?;
    apply(&mut registry, 2, set(&guide, None, false, &[])?)?;
    withheld(&registry, &docs, &guide)?;

    // The child first.
    let (temp, mut registry, [guide]) = library(["docs/guide"])?;
    let base = temp.path().canonicalize()?;
    let docs = add(&mut registry, &base, "docs", 2)?;
    apply(&mut registry, 1, set(&docs, None, true, &[])?)?;
    withheld(&registry, &docs, &guide)?;
    apply(&mut registry, 2, set(&guide, None, false, &[])?)?;
    withheld(&registry, &docs, &guide)?;
    Ok(())
}

/// A root that cannot be placed any more leaves every folder that may overlap
/// it withheld, beside the overlaps already proved.
#[cfg(unix)]
#[test]
fn a_root_without_a_known_place_withholds_its_neighbours() -> Result<()> {
    let (_temp, mut registry, [docs, guide]) = library(["docs", "elsewhere/guide"])?;
    apply(&mut registry, 1, set(&docs, None, true, &[])?)?;
    assert!(
        registry
            .agent_availability_snapshot()?
            .permits(&docs.at(""))
    );
    fs::remove_dir(&guide.root)?;
    std::os::unix::fs::symlink(guide.root.with_file_name("nothing"), &guide.root)?;
    let snapshot = registry.agent_availability_snapshot()?;
    assert_eq!(
        snapshot.denials(docs.index),
        [denial(docs.at(""), DenialCause::ContainmentUnproven, &docs)]
    );
    Ok(())
}

/// The review binds the whole effect, not the cut lists that the owner sees.
/// Inside the apply, a case-only rename moves the place of an inner folder in
/// a folder that is already listed as affected, so the displayed summary is
/// the same while the limit is not. The apply is stale and writes nothing.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_change_inside_the_apply_that_the_summary_hides_makes_it_stale() -> Result<()> {
    let (_temp, mut registry, [outer, inner, other]) = library(["x", "x/a", "x/sub/c"])?;
    apply(&mut registry, 1, set(&outer, None, true, &[])?)?;
    apply(&mut registry, 2, set(&inner, None, true, &[])?)?;
    let record = optional(&registry.connection, inner.index)?.context("record")?;
    let off = CatalogOperation::SetAgentAvailability {
        id: inner.index,
        expected_revision: Some(record.revision),
        enabled: false,
        exclusions: Vec::new(),
    };
    let request = request(&registry, 3, off)?;
    let preview = registry.catalog_preview(&request)?;
    let reviewed = preview.identity()?;
    let shown = preview.availability_impact.context("impact")?;
    assert_eq!(shown.folders, [outer.index]);
    assert!(
        registry
            .agent_availability_snapshot()?
            .denials(outer.index)
            .contains(&denial(
                outer.at("sub/c"),
                DenialCause::FolderWithheld,
                &other
            ))
    );
    let before = registry.agent_availability_snapshot()?.revision;
    let (from, to) = (outer.root.join("sub"), outer.root.join("Sub"));
    super::super::operations::IN_APPLY.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            let _ = fs::rename(from, to);
        }));
    });
    let error = registry.catalog_apply(&request, reviewed).unwrap_err();
    let renamed = fs::read_dir(&outer.root)?
        .map(|entry| Ok(entry?.file_name()))
        .collect::<Result<Vec<_>>>()?;
    assert!(
        renamed.contains(&"Sub".into()),
        "the rename ran in the apply"
    );
    assert_eq!(
        error.downcast_ref::<airk_core::catalog_fences::FencePrepareRejected>(),
        Some(&airk_core::catalog_fences::FencePrepareRejected::StaleReview)
    );
    // Rules, fence and receipt are as they were.
    assert_eq!(
        optional(&registry.connection, inner.index)?.context("record")?,
        record
    );
    assert_eq!(registry.agent_availability_snapshot()?.revision, before);
    assert_eq!(
        registry.catalog_receipt(request.caller, &request.key)?,
        None
    );
    // What the owner would see again is the same; only the effect differs.
    let again = registry
        .catalog_preview(&request)?
        .availability_impact
        .context("impact")?;
    assert_ne!(again.effect, shown.effect);
    assert_eq!(
        (again.visible_before, again.visible_after, again.truncated),
        (shown.visible_before, shown.visible_after, shown.truncated)
    );
    assert_eq!(
        (&again.denied, &again.folders, &again.defaults),
        (&shown.denied, &shown.folders, &shown.defaults)
    );
    Ok(())
}

/// An exclusion reviewed again after a case-only rename keeps its earlier
/// spelling as a denial through both registrations, because a publication of
/// either can still carry it. A registration lets it go only after a later
/// publication than the first one observed has no file below it there; the
/// row stays until the last registration has let it go. The earlier spelling
/// stays denied after that through the exclusion itself, which matches every
/// spelling of its directory.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn an_earlier_spelling_denies_until_each_registration_republishes_without_it() -> Result<()> {
    let (_temp, mut registry, [docs, guide]) = library(["docs", "docs/guide"])?;
    fs::create_dir(guide.root.join("Drafts"))?;
    apply(&mut registry, 1, set(&guide, None, true, &[])?)?;
    apply(&mut registry, 2, set(&docs, None, true, &["guide/Drafts"])?)?;
    fs::rename(guide.root.join("Drafts"), guide.root.join("drafts"))?;
    let record = optional(&registry.connection, docs.index)?.context("record")?;
    let again = set(&docs, Some(record.revision.get()), true, &["guide/drafts"])?;
    apply(&mut registry, 3, again)?;
    let earlier = [docs.at("guide/Drafts/new.md"), guide.at("Drafts/new.md")];
    let now = [docs.at("guide/drafts/new.md"), guide.at("drafts/new.md")];
    let denied = |registry: &ServiceRegistry, at: &[Location]| -> Result<Vec<bool>> {
        let snapshot = registry.agent_availability_snapshot()?;
        Ok(at.iter().map(|at| !snapshot.permits(at)).collect())
    };
    let held = |registry: &ServiceRegistry| -> Result<bool> {
        let snapshot = registry.agent_availability_snapshot()?;
        Ok(snapshot.denials(docs.index).contains(&denial(
            docs.at("guide/Drafts"),
            DenialCause::Excluded,
            &docs,
        )))
    };
    let snapshot = registry.agent_availability_snapshot()?;
    assert!(snapshot.folder(docs.index).is_some(), "reviewed again");
    assert!(held(&registry)?);
    assert_eq!(denied(&registry, &earlier)?, [true, true]);
    assert_eq!(denied(&registry, &now)?, [true, true]);

    // A publication as each registration indexes it: its token and its paths.
    let publish = |registry: &ServiceRegistry, holder: &Folder, token: &str, paths: &[&str]| {
        super::release_observed(&registry.connection, holder.index, token, &mut |prefix| {
            Some(paths.iter().any(|path| path.starts_with(prefix)))
        })
    };
    // The first publication observed is only the baseline, and a later one
    // that still carries the earlier spelling keeps it.
    let first = publish(&registry, &guide, "g1", &[])?;
    assert!(first.observed && !first.released);
    let late = publish(&registry, &guide, "g2", &["Drafts/new.md", "page.md"])?;
    assert!(!late.observed && !late.released);
    assert_eq!(denied(&registry, &earlier)?, [true, true]);
    // The inner registration republished without it; the outer one has not.
    let fence = snapshot.revision;
    assert!(publish(&registry, &guide, "g3", &["drafts/new.md"])?.released);
    assert_eq!(denied(&registry, &earlier)?, [true, true]);
    assert!(publish(&registry, &docs, "d1", &["guide/Drafts/new.md"])?.observed);
    assert!(!publish(&registry, &docs, "d2", &["guide/Drafts/new.md"])?.released);
    assert_eq!(denied(&registry, &earlier)?, [true, true]);
    assert!(held(&registry)?);
    assert!(publish(&registry, &docs, "d3", &["guide/drafts/new.md"])?.released);
    assert!(!held(&registry)?);
    assert_eq!(denied(&registry, &earlier)?, [true, true]);
    assert_eq!(denied(&registry, &now)?, [true, true]);
    assert!(registry.agent_availability_snapshot()?.revision > fence);
    Ok(())
}

/// A root with a mount below it, or without a known place, may show one
/// directory at more than one position. As the only registration, it
/// withholds itself once it withholds any branch, because the branch could be
/// read at a position that no denial names. Without a withheld branch it
/// stays readable, and a root with a proved place keeps only its exclusion.
#[test]
fn a_root_that_may_show_a_branch_twice_withholds_itself_when_it_excludes_one() {
    let index = IndexId::from_identity(airk_core::identity::Incarnation::from_bytes([1; 16]));
    let root = SourceRootId::from_identity(airk_core::identity::Incarnation::from_bytes([101; 16]));
    let at = |path: &str| Location {
        index_id: index,
        source_root_id: root,
        path: path.into(),
    };
    let policy = |exclusions: Vec<Location>| FolderPolicy {
        index_id: index,
        roots: BTreeSet::from([root]),
        available: true,
        exclusions,
    };
    let ambiguous = BTreeSet::from([root]);
    let project = |exclusions: Vec<Location>, ambiguous: &BTreeSet<SourceRootId>| {
        super::project(1, &[policy(exclusions)], &[], BTreeSet::new(), ambiguous)
    };
    let excluded = project(vec![at("private")], &ambiguous);
    assert!(excluded.folder(index).is_none());
    assert!(!excluded.permits(&at("open/page.md")));
    assert!(excluded.denials(index).contains(&AgentDenial {
        at: at(""),
        cause: DenialCause::ContainmentUnproven,
        folder: index,
    }));
    let plain = project(Vec::new(), &ambiguous);
    assert!(plain.folder(index).is_some());
    assert!(plain.permits(&at("open/page.md")));
    let placed = project(vec![at("private")], &BTreeSet::new());
    assert!(placed.permits(&at("open/page.md")));
    assert!(!placed.permits(&at("private/key.md")));
}

/// A child folder that stays off through a case-only rename above it keeps
/// its place withheld in an enabled parent in every spelling: the one that
/// the parent's older publication carries and the one the system gives now.
/// That holds after the next publication of the parent too, and for a child
/// that its owner turned on and that a replaced root then puts in review.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn an_off_child_stays_withheld_in_its_old_and_new_spelling() -> Result<()> {
    let (_temp, mut registry, [outer, child]) = library(["x", "x/sub/c"])?;
    apply(&mut registry, 1, set(&outer, None, true, &[])?)?;
    let published = [outer.at("sub/c/notes.md"), outer.at("sub/c/deep/a.md")];
    let withheld = |registry: &ServiceRegistry, now: &str| -> Result<()> {
        let snapshot = registry.agent_availability_snapshot()?;
        let current = outer.at(&format!("{now}/notes.md"));
        for at in published.iter().chain([&current]) {
            assert!(!snapshot.permits(at), "{at:?} with the child at {now}");
        }
        assert!(snapshot.permits(&outer.at("sub/other.md")));
        assert!(snapshot.permits(&outer.at("Sub/other.md")));
        Ok(())
    };
    withheld(&registry, "sub/c")?;

    fs::rename(outer.root.join("sub"), outer.root.join("Sub"))?;
    let snapshot = registry.agent_availability_snapshot()?;
    assert!(snapshot.denials(outer.index).contains(&denial(
        outer.at("Sub/c"),
        DenialCause::FolderWithheld,
        &child
    )));
    withheld(&registry, "Sub/c")?;
    // The parent's next publications, first in the old spelling, then only
    // in the new one, change nothing.
    registry.record_location_reviews(outer.binding)?;
    for (token, paths) in [("p1", ["sub/c/notes.md"]), ("p2", ["Sub/c/notes.md"])] {
        super::release_observed(&registry.connection, outer.index, token, &mut |prefix| {
            Some(paths.iter().any(|path| path.starts_with(prefix)))
        })?;
        withheld(&registry, "Sub/c")?;
    }

    // The child is turned on, then its directory is replaced by one spelled
    // in another case: its owner must review it again.
    apply(&mut registry, 2, set(&child, None, true, &[])?)?;
    assert!(
        registry
            .agent_availability_snapshot()?
            .permits(&outer.at("Sub/c/notes.md"))
    );
    fs::remove_dir(outer.root.join("Sub/c"))?;
    fs::create_dir(outer.root.join("Sub/C"))?;
    let snapshot = registry.agent_availability_snapshot()?;
    assert!(snapshot.folder(child.index).is_none());
    withheld(&registry, "Sub/C")?;
    withheld(&registry, "Sub/c")?;
    assert!(registry.record_location_reviews(child.binding)?);
    assert_eq!(
        reason(&registry, &child)?,
        Some(AvailabilityReview::RootReplaced)
    );
    withheld(&registry, "Sub/C")?;
    Ok(())
}

/// An exclusion kept through an off save after a case-only rename keeps its
/// earlier spelling for both registrations, also through a second off save
/// while the directory is missing. Turned on again, the folder denies both
/// spellings through both registrations, and every change moves the fence.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn an_off_and_on_edit_after_a_case_change_keeps_the_earlier_spelling() -> Result<()> {
    let (_temp, mut registry, [docs, guide]) = library(["docs", "docs/guide"])?;
    fs::create_dir(guide.root.join("Drafts"))?;
    apply(&mut registry, 1, set(&guide, None, true, &[])?)?;
    apply(&mut registry, 2, set(&docs, None, true, &["guide/Drafts"])?)?;
    let mut fence = registry.agent_availability_snapshot()?.revision;
    let mut moved = |registry: &ServiceRegistry| -> Result<()> {
        let next = registry.agent_availability_snapshot()?.revision;
        assert!(next > fence, "the fence did not move");
        fence = next;
        Ok(())
    };
    let revision = |registry: &ServiceRegistry| -> Result<u64> {
        Ok(optional(&registry.connection, docs.index)?
            .context("record")?
            .revision
            .get())
    };
    let held = |registry: &ServiceRegistry| -> Result<[bool; 2]> {
        Ok([
            holds_retired(&registry.connection, docs.index)?,
            holds_retired(&registry.connection, guide.index)?,
        ])
    };
    let both = |registry: &ServiceRegistry| -> Result<()> {
        let snapshot = registry.agent_availability_snapshot()?;
        for spelling in ["Drafts", "drafts"] {
            assert!(snapshot.denials(guide.index).contains(&denial(
                guide.at(spelling),
                DenialCause::Excluded,
                &docs
            )));
            for at in [
                docs.at(&format!("guide/{spelling}/new.md")),
                guide.at(&format!("{spelling}/new.md")),
            ] {
                assert!(!snapshot.permits(&at), "{at:?}");
            }
        }
        Ok(())
    };

    fs::rename(guide.root.join("Drafts"), guide.root.join("drafts"))?;
    // Off, with the exclusion kept as the owner saved it.
    let off = set(&docs, Some(revision(&registry)?), false, &["guide/Drafts"])?;
    apply(&mut registry, 3, off)?;
    moved(&registry)?;
    let record = optional(&registry.connection, docs.index)?.context("record")?;
    assert_eq!(record.exclusions[0].at, docs.at("guide/drafts"));
    assert_eq!(held(&registry)?, [true, true]);
    both(&registry)?;

    // Off again while the directory is missing: the save succeeds and the
    // earlier spelling stays.
    fs::remove_dir(guide.root.join("drafts"))?;
    let again = set(&docs, Some(revision(&registry)?), false, &["guide/drafts"])?;
    apply(&mut registry, 4, again)?;
    moved(&registry)?;
    assert_eq!(held(&registry)?, [true, true]);

    // On again: both spellings are denied through both registrations.
    fs::create_dir(guide.root.join("drafts"))?;
    let on = set(&docs, Some(revision(&registry)?), true, &["guide/drafts"])?;
    apply(&mut registry, 5, on)?;
    moved(&registry)?;
    let snapshot = registry.agent_availability_snapshot()?;
    assert!(snapshot.folder(docs.index).is_some());
    for spelling in ["guide/Drafts", "guide/drafts"] {
        assert!(snapshot.denials(docs.index).contains(&denial(
            docs.at(spelling),
            DenialCause::Excluded,
            &docs
        )));
    }
    assert_eq!(held(&registry)?, [true, true]);
    both(&registry)?;
    assert!(snapshot.permits(&guide.at("page.md")));
    Ok(())
}

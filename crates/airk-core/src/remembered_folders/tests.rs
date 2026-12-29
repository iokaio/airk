// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::{
    catalog_policy::PolicySnapshot,
    identity::Incarnation,
    index_catalog::{CatalogRevision, SourceRootId},
    size_exclusions::{SizeExclusion, SizeLimit},
};

const WRITTEN: &str = include_str!("../source_policy/fixtures/policy-snapshot-1.10.2.json");

fn saved() -> Result<PolicySnapshot> {
    Ok(serde_json::from_str(WRITTEN)?)
}

fn id(number: u16) -> DenyId {
    let mut bytes = [1; 16];
    bytes[..2].copy_from_slice(&number.to_be_bytes());
    DenyId::from_identity(Incarnation::from_bytes(bytes))
}

fn rule(source_root_id: SourceRootId, number: u16, path: &str) -> DenyRule {
    DenyRule {
        source_root_id,
        kind: PathScope::Subtree,
        path: path.into(),
        rule_id: id(number),
        reason: DenyReason::Trim,
        created_epoch: CatalogRevision::INITIAL,
        size: None,
    }
}

fn folder(rule_id: DenyId, file: u128, place: FolderPlace) -> RememberedFolder {
    RememberedFolder {
        rule_id,
        volume: Some(5),
        source: FolderNumber::new(1, Some(-2)),
        folder: FolderNumber::new(file, Some(3)),
        place,
    }
}

/// The stored form, written out here. A record of an earlier version has no list
/// and keeps its bytes, and the list never changes the digest of the policy.
#[test]
fn the_list_has_one_stored_form_outside_the_digest() -> Result<()> {
    let written = WRITTEN.trim_end();
    let mut record = saved()?;
    assert!(record.remembered.is_empty());
    assert_eq!(serde_json::to_string(&record)?, written);
    let digest = record.policy.identity()?;
    let rule_id = record.policy.denies[0].rule_id;
    record.remembered = vec![
        folder(rule_id, (7 << 64) | 9, FolderPlace::AtPath),
        RememberedFolder {
            volume: None,
            source: FolderNumber::new(1, None),
            ..folder(rule_id, 10, FolderPlace::Moved(Some("open/new".into())))
        },
        folder(rule_id, 11, FolderPlace::Moved(None)),
        folder(rule_id, 12, FolderPlace::Gone),
    ];
    record.validate()?;
    let rule = r#""rule_id":"deny_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa""#;
    let list = [
        format!(
            r#"{{{rule},"volume":5,"source":{{"file":[0,1],"created_unix_ns":-2}},"folder":{{"file":[7,9],"created_unix_ns":3}}}}"#
        ),
        format!(
            r#"{{{rule},"source":{{"file":[0,1]}},"folder":{{"file":[0,10],"created_unix_ns":3}},"place":{{"moved":"open/new"}}}}"#
        ),
        format!(
            r#"{{{rule},"volume":5,"source":{{"file":[0,1],"created_unix_ns":-2}},"folder":{{"file":[0,11],"created_unix_ns":3}},"place":{{"moved":null}}}}"#
        ),
        format!(
            r#"{{{rule},"volume":5,"source":{{"file":[0,1],"created_unix_ns":-2}},"folder":{{"file":[0,12],"created_unix_ns":3}},"place":"gone"}}"#
        ),
    ];
    let stored = serde_json::to_string(&record)?;
    assert_eq!(
        stored,
        written.replace(
            r#""last_error":null}"#,
            &format!(r#""last_error":null,"remembered":[{}]}}"#, list.join(","))
        )
    );
    let read: PolicySnapshot = serde_json::from_str(&stored)?;
    assert_eq!(read, record);
    assert_eq!(read.policy.identity()?, digest);
    assert_eq!(read.remembered[0].folder.file(), (7 << 64) | 9);
    Ok(())
}

#[test]
fn a_damaged_list_is_refused() -> Result<()> {
    let mut record = saved()?;
    let root = record.policy.roots[0].id;
    let named = record.policy.denies[0].rule_id;
    let mut file = rule(root, 2, "one.md");
    file.kind = PathScope::Exact;
    record.policy.denies.push(file);
    let at = |rule_id, file| folder(rule_id, file, FolderPlace::AtPath);
    for (case, list) in [
        ("another exclusion", vec![at(id(9), 1)]),
        ("a single file", vec![at(id(2), 1)]),
        ("twice", vec![at(named, 1), at(named, 1)]),
        ("five", (1..=5).map(|file| at(named, file)).collect()),
        (
            "outside its source folder",
            vec![folder(
                named,
                1,
                FolderPlace::Moved(Some("../other".into())),
            )],
        ),
        (
            "too large",
            vec![folder(
                named,
                1,
                FolderPlace::Moved(Some("a".repeat(MAX_REMEMBERED_BYTES))),
            )],
        ),
    ] {
        assert!(validate(&list, &record.policy).is_err(), "{case}");
    }
    validate(
        &(1..=4).map(|file| at(named, file)).collect::<Vec<_>>(),
        &record.policy,
    )
}

/// Only one folder below a source folder that the user excluded is followed.
#[test]
fn files_sizes_and_whole_source_folders_are_not_followed() -> Result<()> {
    let root = saved()?.policy.roots[0].id;
    let one = rule(root, 1, "a/b");
    assert!(follows(&one));
    assert!(!follows(&DenyRule {
        kind: PathScope::Exact,
        ..one.clone()
    }));
    assert!(!follows(&DenyRule {
        path: String::new(),
        ..one.clone()
    }));
    assert!(!follows(&DenyRule {
        reason: DenyReason::Size,
        size: Some(SizeExclusion {
            limit: SizeLimit::Files,
            allowed: 1,
            measured: 2,
            source_bytes: 0,
            files: 2,
            extracted_bytes: None,
        }),
        ..one
    }));
    Ok(())
}

/// A fifth folder at the path never pushes out one that may still exist.
#[test]
fn only_a_folder_that_is_gone_gives_way() {
    let (one, two) = (id(1), id(2));
    let mut list = Vec::new();
    for file in 1..=4 {
        assert!(remember(&mut list, folder(one, file, FolderPlace::AtPath)));
    }
    list[1].place = FolderPlace::Moved(None);
    let full = list.clone();
    assert!(!remember(&mut list, folder(one, 5, FolderPlace::AtPath)));
    assert_eq!(list, full);
    // One that is known already needs no room, wherever it lies now.
    assert!(remember(&mut list, folder(one, 2, FolderPlace::AtPath)));
    assert_eq!(list, full);
    // Another exclusion has its own room, and its folders never give way here.
    assert!(remember(&mut list, folder(two, 1, FolderPlace::Gone)));
    assert!(!remember(&mut list, folder(one, 5, FolderPlace::AtPath)));
    list[2].place = FolderPlace::Gone;
    list[3].place = FolderPlace::Gone;
    assert!(remember(&mut list, folder(one, 5, FolderPlace::AtPath)));
    let files: Vec<_> = list
        .iter()
        .map(|entry| (entry.rule_id, entry.folder.file()))
        .collect();
    assert_eq!(files, [(one, 1), (one, 2), (one, 4), (two, 1), (one, 5)]);
}

/// The list loses last found paths before it loses a folder. Without any room
/// it stays as it is and says so.
#[test]
fn a_large_list_leaves_out_paths_and_never_a_folder() -> Result<()> {
    let moved = |number: u16| FolderPlace::Moved(Some(format!("{number:04}{}", "a".repeat(996))));
    let mut list: Vec<_> = (0..200)
        .map(|number| folder(id(number), 1, moved(number)))
        .collect();
    assert!(fit(&mut list));
    assert!(serde_json::to_vec(&list)?.len() <= MAX_REMEMBERED_BYTES);
    assert_eq!(list.len(), 200);
    let named = list
        .iter()
        .take_while(|entry| entry.place != FolderPlace::Moved(None))
        .count();
    assert!((50..200).contains(&named), "{named}");
    assert!(
        list[named..]
            .iter()
            .all(|entry| entry.place == FolderPlace::Moved(None)),
        "the newest paths go first"
    );
    let mut number = 200;
    while remember(&mut list, folder(id(number), 1, FolderPlace::AtPath)) {
        number += 1;
        ensure!(number < 5_000, "the list has no limit");
    }
    assert_eq!(list.len(), usize::from(number));
    assert!(serde_json::to_vec(&list)?.len() <= MAX_REMEMBERED_BYTES);
    Ok(())
}

/// The folders of a removed exclusion are forgotten, and those of an index that
/// moved belong to the same paths there, whatever ID the exclusion has.
#[test]
fn folders_stay_with_their_exclusion() -> Result<()> {
    let mut before = saved()?.policy;
    let root = before.roots[0].id;
    before.denies = vec![rule(root, 1, "a"), rule(root, 2, "b")];
    let list = vec![
        folder(id(1), 1, FolderPlace::Moved(Some("c".into()))),
        folder(id(2), 2, FolderPlace::AtPath),
    ];
    let mut after = before.clone();
    after.denies.remove(0);
    assert_eq!(carried(&list, &after), list[1..]);

    let new_root = SourceRootId::from_identity(Incarnation::from_bytes([8; 16]));
    let mut moved = before.clone();
    moved.roots[0].id = new_root;
    moved.denies = vec![rule(new_root, 12, "b"), rule(new_root, 11, "a")];
    assert_eq!(
        carried_over(&list, &before, &moved),
        [
            RememberedFolder {
                rule_id: id(11),
                ..list[0].clone()
            },
            RememberedFolder {
                rule_id: id(12),
                ..list[1].clone()
            },
        ]
    );
    // The same path in another source folder is another folder.
    moved.roots[0].canonical_path.push_str("-other");
    assert!(carried_over(&list, &before, &moved).is_empty());
    Ok(())
}

/// The owner's two replies on the wire, written out here. A reply without the
/// new fields is read and written as before, and an unknown field is refused.
#[test]
fn the_owner_replies_keep_their_form_without_the_new_fields() -> Result<()> {
    use crate::{
        catalog_management::{CatalogOperation, CatalogPreview, CatalogRequest},
        catalog_source_draft::{FolderTracking, SourceMutationDraft},
        identity::Sha256Digest,
        index_catalog::{IndexId, QueryProjectId},
        service::{ControlResponse, RequestKey},
    };
    let read = |text: &str| serde_json::from_str::<ControlResponse>(text);
    let missing = r#"{"status":"catalog_missing_exclusions","missing_exclusions":{"total":0,"truncated":false,"paths":[]}}"#;
    assert_eq!(serde_json::to_string(&read(missing)?)?, missing);

    let location = serde_json::to_string(&crate::location_selection::Location {
        index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
        source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([3; 16])),
        path: "secret".into(),
    })?;
    let renamed = format!(
        r#"{{"status":"catalog_missing_exclusions","renamed":{{"renamed_total":1,"untracked_total":0,"unplaced_total":0,"truncated":false,"folders":[{{"from":{location},"to":"open/new"}}]}}}}"#
    );
    let ControlResponse::CatalogMissingExclusions {
        renamed: Some(report),
        ..
    } = read(&renamed)?
    else {
        anyhow::bail!("the report is lost");
    };
    assert_eq!(report.folders[0].to, "open/new");
    assert!(report.untracked.is_empty() && report.unplaced.is_empty());
    assert_eq!(serde_json::to_string(&read(&renamed)?)?, renamed);
    let unknown = renamed.replace(r#""truncated""#, r#""guessed":1,"truncated""#);
    assert!(read(&unknown).is_err());

    // The tracking of a reviewed folder lies beside the draft, outside of it.
    let operation = CatalogOperation::CreateGroup {
        id: QueryProjectId::from_identity(Incarnation::from_bytes([5; 16])),
        name: "Fictional group".into(),
        rules: vec![],
    };
    let digest = Sha256Digest::from_bytes([4; 32]);
    let draft = SourceMutationDraft {
        request: CatalogRequest {
            caller: Incarnation::from_bytes([6; 16]),
            key: RequestKey {
                namespace: Incarnation::from_bytes([7; 16]),
                epoch: 1,
                nonce: Incarnation::from_bytes([8; 16]),
            },
            expected_catalog_revision: CatalogRevision::INITIAL,
            operation: operation.clone(),
        },
        preview: CatalogPreview {
            request_digest: digest,
            catalog_revision: CatalogRevision::INITIAL,
            next_revision: CatalogRevision::INITIAL,
            operation,
            before: vec![],
            after: vec![],
            authority_fence_required: false,
            file_data_changes: false,
            source_policy_impact: None,
            availability_impact: None,
            retained_index: vec![],
        },
        preview_digest: digest,
    };
    let inner = serde_json::to_string(&draft)?;
    let plain = format!(r#"{{"status":"catalog_source_mutation_draft","draft":{inner}}}"#);
    assert_eq!(serde_json::to_string(&read(&plain)?)?, plain);
    for (name, tracking) in [
        ("tracked", FolderTracking::Tracked),
        ("not_there", FolderTracking::NotThere),
        ("no_creation_time", FolderTracking::NoCreationTime),
    ] {
        let told = format!(
            r#"{{"status":"catalog_source_mutation_draft","draft":{inner},"folder_tracking":"{name}"}}"#
        );
        let ControlResponse::CatalogSourceMutationDraft {
            draft: same,
            folder_tracking,
            untracked_folders,
        } = read(&told)?
        else {
            anyhow::bail!("another reply");
        };
        assert_eq!((same, folder_tracking), (draft.clone(), Some(tracking)));
        assert!(untracked_folders.is_empty());
        assert_eq!(serde_json::to_string(&read(&told)?)?, told);
    }
    let unknown = plain.replace(r#"{"status""#, r#"{"guessed":1,"status""#);
    assert!(read(&unknown).is_err());

    // Several folders have a list instead, in the order that it came in.
    let second = location.replace(r#""secret""#, r#""a\u202etxt""#);
    let several = format!(
        r#"{{"status":"catalog_source_mutation_draft","draft":{inner},"untracked_folders":[{location},{second}]}}"#
    );
    let ControlResponse::CatalogSourceMutationDraft {
        draft: same,
        folder_tracking: None,
        untracked_folders,
    } = read(&several)?
    else {
        anyhow::bail!("another reply");
    };
    assert_eq!(same, draft);
    let paths: Vec<_> = untracked_folders.iter().map(|at| &at.path).collect();
    assert_eq!(paths, ["secret", "a\u{202e}txt"]);
    let written = serde_json::to_value(read(&several)?)?;
    assert_eq!(
        written,
        serde_json::from_str::<serde_json::Value>(&several)?
    );
    Ok(())
}

/// The reply for a new folder, written out here. Without the list it keeps its
/// form.
#[test]
fn the_setup_reply_keeps_its_form_without_untracked_folders() -> Result<()> {
    use crate::{
        catalog_setup::{
            IndexSetupDraft, IndexSetupRequest, SetupSource, SetupStorageAction,
            UntrackedSetupFolder,
        },
        identity::Sha256Digest,
        service::{ControlResponse, ProjectRegistration, RequestKey},
    };
    let id = |byte| Incarnation::from_bytes([byte; 16]);
    let registration = ProjectRegistration::new(
        "/fiction/docs".into(),
        "/fiction/index".into(),
        "docs".into(),
    )?;
    let request = IndexSetupRequest {
        caller: id(1),
        key: RequestKey {
            namespace: id(2),
            epoch: 1,
            nonce: id(3),
        },
        expected_catalog_revision: CatalogRevision::INITIAL,
        name: "Docs".into(),
        registration,
        sources: vec![SetupSource {
            canonical_path: "/fiction/docs".into(),
            aliases: vec![],
            owner: true,
        }],
        setup_watch: false,
        exclusions: vec![],
        moves: None,
        generated_files: None,
    };
    let digest = request.identity()?;
    let draft = IndexSetupDraft::new(
        request,
        SetupStorageAction::CreateMissingLeaf,
        Sha256Digest::from_bytes([4; 32]),
    )?;
    let inner = serde_json::to_string(&draft)?;
    let read = |text: &str| serde_json::from_str::<ControlResponse>(text);
    let plain = format!(
        r#"{{"status":"catalog_index_setup_draft","draft":{inner},"request_digest":"{digest}"}}"#
    );
    assert_eq!(serde_json::to_string(&read(&plain)?)?, plain);
    let told = plain.replace(
        &format!(r#""{digest}"}}"#),
        &format!(
            r#""{digest}","untracked_folders":[{{"source":"/fiction/docs","path":"secret"}}]}}"#
        ),
    );
    assert_ne!(told, plain);
    let ControlResponse::CatalogIndexSetupDraft {
        draft: same,
        untracked_folders,
        ..
    } = read(&told)?
    else {
        anyhow::bail!("another reply");
    };
    assert_eq!(same, draft);
    let expected = UntrackedSetupFolder {
        source: "/fiction/docs".into(),
        path: "secret".into(),
    };
    assert_eq!(untracked_folders, [expected]);
    assert_eq!(serde_json::to_string(&read(&told)?)?, told);
    assert!(read(&told.replace(r#""source""#, r#""volume""#)).is_err());
    Ok(())
}

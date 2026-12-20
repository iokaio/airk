// SPDX-License-Identifier: Apache-2.0
//! Which folder a tree request means, and what the index worker and the caller
//! then receive. The two digests come from the contract's worked example.
use airk_core::{
    agent_scope::CatalogListing,
    agent_workspace::WorkspaceDefault,
    identity::Incarnation,
    index_catalog::{
        CatalogRevision, IndexDefinition, IndexId, QueryProject, QueryProjectId, SourceImportState,
    },
    location_tree::{LocationTreePage, LocationTreeRequest, TreeRefused},
    location_tree_base::one_folder,
    read_continuation::issue,
    read_scope::EvidenceBase,
    service::ProjectRegistration,
};
use anyhow::Result;
use serde_json::{Value, json};

const EXPORTER: &str = "idx_11111111111111111111111111111111";
const PAYMENTS: &str = "idx_22222222222222222222222222222222";
const RETIRED: &str = "idx_33333333333333333333333333333333";
const TEAM: &str = "prj_44444444444444444444444444444444";
const SOURCE: &str = "src_33333333333333333333333333333333";
const REVISION: &str = "airk-r1:44444444444444444444444444444444:7:5555555555555555555555555555555555555555555555555555555555555555";

fn id(value: &str) -> IndexId {
    value.parse().unwrap()
}

fn folder(index: &str, name: &str, tombstone: bool) -> IndexDefinition {
    IndexDefinition {
        id: id(index),
        name: name.into(),
        backing: ProjectRegistration::new("root".into(), "data".into(), "fixture".into()).unwrap(),
        definition_revision: CatalogRevision::INITIAL,
        source_revision: CatalogRevision::try_from(3).unwrap(),
        policy: None,
        tombstone,
        source_import: SourceImportState::Complete,
        description: None,
    }
}

/// Exporter covers `C:\work\exporter`. Payments covers its subdirectory `pay`
/// and `C:\work\payments`, and has a root that is switched off.
fn listing() -> CatalogListing {
    let source = |id: &str, index: &str, path: &str, aliases: &[&str], enabled: bool| {
        serde_json::from_value(json!({
            "id": id, "index_id": index, "canonical_path": path,
            "owner": aliases.is_empty(), "enabled": enabled, "aliases": aliases,
        }))
        .unwrap()
    };
    let group = |id: &str, name: &str| QueryProject {
        id: id.parse().unwrap(),
        name: name.into(),
        definition_revision: CatalogRevision::INITIAL,
        scope_revision: CatalogRevision::INITIAL,
        defaults_revision: CatalogRevision::INITIAL,
        default_indexes: vec![],
        description: None,
        group: Default::default(),
    };
    CatalogListing {
        namespace: Incarnation::from_bytes([8; 16]),
        revision: Some(CatalogRevision::INITIAL),
        indexes: vec![
            folder(EXPORTER, "Exporter", false),
            folder(PAYMENTS, "Payments", false),
            folder(RETIRED, "Old", true),
        ],
        projects: vec![
            group(TEAM, "Team"),
            group("prj_55555555555555555555555555555555", "Payments"),
        ],
        memberships: vec![],
        sources: vec![
            source(SOURCE, EXPORTER, r"C:\work\exporter", &[], true),
            source(
                "src_66666666666666666666666666666666",
                PAYMENTS,
                r"C:\work\payments",
                &[],
                true,
            ),
            source(
                "src_77777777777777777777777777777777",
                PAYMENTS,
                r"C:\work\exporter\pay",
                &["pay"],
                true,
            ),
            source(
                "src_88888888888888888888888888888888",
                PAYMENTS,
                r"C:\work\off",
                &["off"],
                false,
            ),
        ],
    }
}

fn chosen(base: Value, stored: Option<(&[&str], &[&str])>) -> Result<IndexId, &'static str> {
    let base: EvidenceBase = serde_json::from_value(base).unwrap();
    let stored = stored.map(|(indexes, groups)| WorkspaceDefault {
        folder: r"C:\work".into(),
        index_ids: indexes.iter().map(|index| id(index)).collect(),
        index_set_ids: groups
            .iter()
            .map(|group| group.parse::<QueryProjectId>().unwrap())
            .collect(),
        applied_unix_ms: 1,
    });
    one_folder(&listing(), &base, stored.as_ref()).map(|folder| folder.id)
}

#[test]
fn a_name_chooses_one_folder_and_never_guesses() {
    let named = |name: &str| chosen(json!({"kind": "named", "name": name}), None);
    assert_eq!(named("Exporter"), Ok(id(EXPORTER)));
    assert_eq!(named("folder:Payments"), Ok(id(PAYMENTS)));
    assert_eq!(named(EXPORTER), Ok(id(EXPORTER)));
    for (name, code) in [
        ("Nowhere", "scope_name_unknown"),
        ("folder:Team", "scope_name_unknown"),
        (RETIRED, "scope_name_unknown"),
        // A folder and a group share this name.
        ("Payments", "scope_name_ambiguous"),
        // A group waits for the shared executor, however it is named.
        ("Team", "selection_unavailable"),
        ("group:Team", "selection_unavailable"),
        ("group:Payments", "selection_unavailable"),
        (TEAM, "selection_unavailable"),
        ("group:Exporter", "scope_name_unknown"),
    ] {
        assert_eq!(named(name), Err(code), "{name}");
    }
}

#[test]
fn a_workspace_uses_its_saved_default_or_its_only_folder() {
    let workspace = |path: &str, stored| chosen(json!({"kind": "workspace", "path": path}), stored);
    assert_eq!(workspace(r"C:\work\exporter\src", None), Ok(id(EXPORTER)));
    assert_eq!(workspace(r"C:\work\payments", None), Ok(id(PAYMENTS)));
    for (path, code) in [
        // Both folders cover it.
        (r"C:\work\exporter\pay", "scope_name_ambiguous"),
        (r"C:\work", "scope_required"),
        (r"C:\work\exporter2", "scope_required"),
        (r"C:\work\off", "scope_required"),
    ] {
        assert_eq!(workspace(path, None), Err(code), "{path}");
    }
    // A saved default is used or refused. It never falls back to the folder
    // that covers the workspace.
    let inside = r"C:\work\exporter\src";
    assert_eq!(
        workspace(inside, Some((&[PAYMENTS], &[]))),
        Ok(id(PAYMENTS))
    );
    for (stored, code) in [
        ((&[RETIRED][..], &[][..]), "scope_name_unknown"),
        (
            (&[EXPORTER, PAYMENTS][..], &[][..]),
            "selection_unavailable",
        ),
        ((&[][..], &[TEAM][..]), "selection_unavailable"),
    ] {
        assert_eq!(workspace(inside, Some(stored)), Err(code), "{stored:?}");
    }
}

fn request(locations: Value) -> LocationTreeRequest {
    serde_json::from_value(json!({
        "base": {"kind": "named", "name": "folder:Exporter"},
        "locations": locations,
        "input": {"parent": null, "depth": 1, "repositories_only": false, "limit": 32},
        "read_attempt": {
            "schema": 1, "request_id": "11111111111111111111111111111111",
            "clock": "unix_monotonic", "expires_monotonic_ns": 9, "remaining_ns": 9,
        },
    }))
    .unwrap()
}

#[test]
fn the_worker_and_the_caller_receive_the_worked_example() -> Result<()> {
    let listing = listing();
    let folder = &listing.indexes[0];
    let request = request(json!({
        "include": [{"mode": "subtree", "at": {"path": "src"}}],
        "exclude": [{"path": "src/generated"}],
    }));
    let member = request.member(&listing, folder)?;
    let at = |path: &str| json!({"index_id": EXPORTER, "source_root_id": SOURCE, "path": path});
    assert_eq!(
        serde_json::to_value(&member)?,
        json!({
            "index_id": EXPORTER,
            "roots": [{"source_root_id": SOURCE, "aliases": []}],
            "include": [{"at": at("src"), "repository": null}],
            "exclude": [at("src/generated")],
            "parent": null, "depth": 1, "repositories_only": false, "limit": 32,
            "max_bytes": 262_144,
            "scope": "c531304a3bc55591d462b1de2c22de44b5ef0f1d7b585ef0479fc83b3e89590f",
            "request": "19230b6ebd4009689bde98aa46e2c7bcecafb47e1d2609c30b26ceed0d96edfe",
            "continuation": null,
        })
    );

    let page = |gaps: Value, row: Value| -> Result<LocationTreePage> {
        Ok(serde_json::from_value(json!({
            "revision": REVISION,
            "rows": [{"at": row, "path": "src", "kind": "directory", "level": 0,
                "children": true, "coverage": "complete"}],
            "total": {"kind": "exact", "count": 1},
            "gaps": gaps, "continuation": null,
        }))?)
    };
    let reply = serde_json::to_value(member.reply("Exporter", page(json!([]), at("src"))?)?)?;
    assert_eq!(
        reply["status"],
        json!({
            "scope": "folder:Exporter",
            "members": [{"index_id": EXPORTER, "name": "Exporter", "revision": REVISION}],
            "selection": {
                "include": [{"mode": "subtree", "at": at("src")}],
                "exclude": [at("src/generated")],
            },
            "coverage": "complete",
        })
    );
    assert_eq!(reply["rows"][0]["at"], at("src"));
    assert!(reply.get("continuation").is_none());
    let partial = member.reply(
        "Exporter",
        page(json!([{"reason": "time_budget"}]), at("src"))?,
    )?;
    assert_eq!(
        serde_json::to_value(partial.status.coverage)?,
        json!("partial")
    );
    // A worker of one folder cannot describe another one.
    let mut foreign = at("src");
    foreign["index_id"] = json!(PAYMENTS);
    assert!(member.reply("Exporter", page(json!([]), foreign)?).is_err());
    Ok(())
}

#[test]
fn a_spelling_outside_the_folder_is_refused_before_the_worker() {
    let listing = listing();
    let refused = |folder: usize, locations: Value| {
        request(locations)
            .member(&listing, &listing.indexes[folder])
            .unwrap_err()
            .downcast::<TreeRefused>()
            .unwrap()
    };
    let other = json!({"include": [
        {"mode": "subtree", "at": {"folder": "Payments", "path": "src"}}]});
    assert_eq!(refused(0, other), TreeRefused::ScopeNameUnknown);
    // A folder without an enabled root has nothing to show.
    assert_eq!(refused(2, json!({})), TreeRefused::SelectionEmpty);
}

/// A resumed request is judged by its token before its locations: a removed
/// alias makes the token stale, and only a first page learns which location is
/// gone.
#[test]
fn a_removed_alias_makes_a_resumed_request_stale_first() -> Result<()> {
    let mut listing = listing();
    let folder = listing.indexes[1].clone();
    let mut request = request(json!({
        "include": [{"mode": "subtree", "at": {"path": "@pay/src"}}]}));
    request.base = serde_json::from_value(json!({"kind": "named", "name": "folder:Payments"}))?;
    let resolved = request.member(&listing, &folder)?;
    listing
        .sources
        .retain(|source| !source.aliases.iter().any(|alias| alias == "pay"));
    let refused = |request: &LocationTreeRequest| {
        request
            .member(&listing, &folder)
            .unwrap_err()
            .downcast::<TreeRefused>()
            .unwrap()
    };
    let fresh = refused(&request);
    assert_ne!(fresh, TreeRefused::StaleContinuation);
    request.continuation = Some(issue(
        &resolved.request,
        &airk_core::identity::Sha256Digest::from_bytes([5; 32]),
        1,
    )?);
    assert_eq!(refused(&request), TreeRefused::StaleContinuation);
    request.continuation = Some("p_zz".into());
    assert_eq!(refused(&request), TreeRefused::ContinuationInvalid);
    Ok(())
}

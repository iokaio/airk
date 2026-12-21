// SPDX-License-Identifier: Apache-2.0
//! Unfiltered lexical evidence and revocation of native Search authority.
use airk_core::{
    SearchQuery,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, QueryProjectId, SourceRootId},
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef, SourceDescriptor},
    service::ProjectRegistration,
};
use airk_kernel::{Kernel, current::CurrentSearchMode, scoped_reads::SelectionReadAuthority};
use anyhow::Result;
use std::fs;

fn selected(owner: &Kernel, subtree: &str) -> Result<Kernel> {
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
    let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
    let root = owner.root().to_string_lossy().into_owned();
    owner.with_selection_reads(SelectionReadAuthority {
        schema: 2,
        backing: ProjectRegistration::new(
            root.clone(),
            owner.data_dir().to_string_lossy().into_owned(),
            owner.collection().to_owned(),
        )?
        .binding,
        index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
        project_ids: vec![project],
        selection: SelectionScopeRef {
            owner: SelectionOwnerKind::Window,
            grant_nonce: Incarnation::from_bytes([10; 16]),
            service_instance: Incarnation::from_bytes([11; 16]),
            scope_identity: Sha256Digest::from_bytes([12; 32]),
            catalog_revision: CatalogRevision::try_from(5_u64)?,
        },
        arms: vec![(
            project,
            airk_core::scoped_reads::ReadArm::below(airk_core::location_selection::Location {
                index_id: IndexId::from_identity(Incarnation::from_bytes([2; 16])),
                source_root_id: source,
                path: subtree.into(),
            }),
        )],
        exclude: Vec::new(),
        withheld: Vec::new(),
        availability_revision: None,
        scope: airk_core::identity::Sha256Digest::from_bytes([13; 32]),
        sources: vec![SourceDescriptor {
            source_root_id: source,
            original_root: root,
        }],
        membership_revisions: vec![(project, CatalogRevision::INITIAL)],
        source_revision: CatalogRevision::INITIAL,
        policy_epoch: 0,
        policy_digest: None,
    })
}

#[test]
fn lexical_search_refuses_revoked_session_and_preserves_owner_read() -> Result<()> {
    let source = tempfile::tempdir()?;
    let publication = tempfile::tempdir()?;
    fs::create_dir(source.path().join("allowed"))?;
    fs::write(
        source.path().join("allowed/in-scope.txt"),
        b"scope sentinel",
    )?;
    fs::write(source.path().join("outside.txt"), b"scope sentinel")?;
    let owner =
        Kernel::open_service_collection(source.path(), Some(publication.path().into()), "default")?;
    owner.configure_vectors(false)?;
    owner.index()?;
    let reader = selected(&owner, "allowed")?.for_scoped_read_request()?;
    let query = SearchQuery {
        text: "sentinel".into(),
        path_prefix: None,
        limit: 10,
        max_bytes: 4096,
    };
    let initial = reader.search_response(&query, CurrentSearchMode::Lexical, None)?;
    assert_eq!(initial.hits.len(), 1);
    assert_eq!(initial.hits[0].citation.path, "allowed/in-scope.txt");

    let in_node = |path: &str| {
        reader.search_response_in_node(
            &query,
            CurrentSearchMode::Lexical,
            None,
            &airk_core::result_page::ResultFilters::default(),
            &airk_core::SearchNodeFilter {
                exact_path: Some(path.into()),
                source_root_id: None,
            },
        )
    };
    assert_eq!(in_node("allowed/in-scope.txt")?.evidence.hits.len(), 1);
    assert!(in_node("outside.txt").is_err());
    let miss = SearchQuery {
        text: "unmatchedneedle".into(),
        path_prefix: Some("allowed/in-scope.txt".into()),
        ..query.clone()
    };
    let control = reader.search_response(&miss, CurrentSearchMode::Lexical, None)?;
    assert!(control.hits.is_empty());
    assert!(!control.truncated);

    let checkpoint_called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observed = checkpoint_called.clone();
    let revoker = reader.clone();
    let revoked = reader.clone().with_lexical_nomination_checkpoint(move || {
        observed.store(true, std::sync::atomic::Ordering::Relaxed);
        revoker.revoke_scoped_reads();
        anyhow::bail!("test stopped optional nomination")
    });
    let reply = revoked.search_response(&miss, CurrentSearchMode::Lexical, None);
    assert!(
        checkpoint_called.load(std::sync::atomic::Ordering::Relaxed),
        "the lexical miss must reach the checkpoint after response assembly"
    );
    let refusal = reply.expect_err("delivery must refuse the revoked reader");
    assert!(
        refusal.is::<airk_core::scoped_reads::ScopeReadRefused>(),
        "{refusal:#}"
    );

    assert!(
        reader
            .search_response(&query, CurrentSearchMode::Lexical, None)
            .is_err()
    );
    let protected = owner.search_response(&query, CurrentSearchMode::Lexical, None)?;
    assert_eq!(protected.hits.len(), 2);
    Ok(())
}

#[test]
fn unfiltered_search_matches_lexical_wire_contract() -> Result<()> {
    use sha2::{Digest, Sha256};

    const SOURCE: &str = "// needle retained for the search fixture\n";
    let source = tempfile::tempdir()?;
    let data = tempfile::tempdir()?;
    fs::write(source.path().join("a.ts"), SOURCE)?;
    fs::write(source.path().join("b.ts"), "// another documented match\n")?;
    let owner = Kernel::open(source.path(), Some(data.path().into()))?;
    owner.index()?;
    let reader = selected(&owner, "")?;

    for (mode, requested, limit) in [
        (CurrentSearchMode::Lexical, "lexical", 1),
        (CurrentSearchMode::Default, "default", 2),
        (CurrentSearchMode::Default, "default", 10),
    ] {
        let query = SearchQuery {
            text: "needle".into(),
            path_prefix: None,
            limit,
            max_bytes: 65_536,
        };
        let response = reader.search_response_with_navigation(
            &query,
            mode,
            None,
            &airk_core::result_page::ResultFilters::default(),
        )?;
        let payload = serde_json::to_value(response)?;
        assert_eq!(
            payload["execution"],
            serde_json::json!({
                "version": 2,
                "requested_mode": requested,
                "served_mode": "lexical",
            })
        );
        assert_eq!(payload["hits"].as_array().unwrap().len(), 1);
        let citation = &payload["hits"][0]["citation"];
        assert_eq!(citation["path"], "a.ts");
        assert_eq!(
            citation["content_hash"],
            format!("{:x}", Sha256::digest(SOURCE))
        );
        assert_eq!(citation["start_line"], 1);
        assert_eq!(citation["end_line"], 1);
        assert!(payload.get("semantic_readiness").is_none());
    }
    Ok(())
}

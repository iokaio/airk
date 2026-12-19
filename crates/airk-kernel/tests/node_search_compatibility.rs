// SPDX-License-Identifier: Apache-2.0
//! Cross-build qualification of the complete unfiltered native Search response.
use airk_core::{
    SearchFilters, SearchQuery,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, PathScope, QueryProjectId, ScopeAtom, SourceRootId},
    scoped_reads::{SelectionOwnerKind, SelectionScopeRef, SourceDescriptor},
    service::ProjectRegistration,
};
use airk_kernel::{Kernel, current::CurrentSearchMode, scoped_reads::SelectionReadAuthority};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn selected(owner: &Kernel, subtree: &str) -> Result<Kernel> {
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
    let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
    let root = owner.root().to_string_lossy().into_owned();
    owner.with_selection_reads(SelectionReadAuthority {
        schema: 1,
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
        atoms: vec![(
            project,
            ScopeAtom {
                source_root_id: source,
                kind: PathScope::Subtree,
                path: subtree.into(),
            },
        )],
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
            &SearchFilters::default(),
            false,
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

fn create_new(path: &Path, data: &[u8]) -> Result<()> {
    fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?
        .write_all(data)?;
    Ok(())
}

#[test]
#[ignore = "run the unchanged probe first on the recorded base and then on the candidate over the same private publication"]
fn unfiltered_search_matches_base_wire_bytes() -> Result<()> {
    let dir = PathBuf::from(
        std::env::var_os("AIRK_NODE_SEARCH_COMPAT_DIR")
            .context("choose a private compatibility directory")?,
    )
    .canonicalize()?;
    let capture = match std::env::var("AIRK_NODE_SEARCH_COMPAT_MODE")?.as_str() {
        "record-base" => true,
        "verify-candidate" => false,
        _ => anyhow::bail!("choose record-base or verify-candidate"),
    };
    let source = dir.join("source");
    if capture {
        fs::create_dir(&source)?;
        create_new(
            &source.join("a.ts"),
            b"// needle retained for the search fixture\n",
        )?;
        create_new(&source.join("b.ts"), b"// another documented needle\n")?;
    }
    let owner = Kernel::open(&source, Some(dir.join("publication")))?;
    if capture {
        owner.configure_vectors(false)?;
        owner.index()?;
    }
    let reader = selected(&owner, "")?;
    for (name, mode, limit, automatic) in [
        ("explicit-lexical", CurrentSearchMode::Lexical, 1, false),
        ("default-policy", CurrentSearchMode::Default, 2, false),
        ("omitted-limit", CurrentSearchMode::Default, 10, true),
    ] {
        let query = SearchQuery {
            text: "needle".into(),
            path_prefix: None,
            limit,
            max_bytes: 65536,
        };
        let result = reader.search_response_with_adaptive_limit(
            &query,
            mode,
            None,
            &SearchFilters::default(),
            automatic,
        )?;
        ensure!(
            !result.evidence.hits.is_empty(),
            "fixture returned no hits for {name}"
        );
        let bytes = serde_json::to_vec(&result)?;
        let base = dir.join(format!("{name}-base.json"));
        if capture {
            create_new(&base, &bytes)?;
        } else {
            let original = fs::read(&base)?;
            ensure!(
                original == bytes,
                "{name} differs from the captured base bytes ({} / {} bytes)",
                original.len(),
                bytes.len()
            );
        }
    }
    Ok(())
}

// SPDX-License-Identifier: Apache-2.0
//! The kernel's per-file profile metadata and the closed agent catalog.
use super::*;
use airk_core::{
    evidence::{EvidenceReadOptions, EvidenceReadStatus},
    index_catalog::CatalogRevision,
    scoped_reads::{
        MemberSelection, ReadArm, SelectionOwnerKind, SelectionScopeRef, SourceDescriptor,
    },
};
use airk_kernel::scoped_reads::OpenReadAuthority;

#[tokio::test]
async fn opted_file_family_report_keeps_its_full_native_result_and_input_catalog() -> Result<()> {
    let f = Fixture::new(true)?;
    let _service = f.start().await?;
    let mut mcp = McpSession::start_configured(&f, &f.indexes[0].to_string())?;
    let catalog = mcp.request(2, "tools/list", json!({}))?;
    assert_eq!(
        listed_tools(&catalog)?,
        [
            "project_overview",
            "search",
            "read_source",
            "map_change",
            "related_code",
            "airk_help"
        ]
    );
    for (id, flag) in [(3, json!(true)), (4, json!("true"))] {
        let refused = mcp.call_mcp(
            id,
            "file_info",
            json!({"path":"api/policy.md","include_profile_families":flag}),
        )?;
        http::assert_open_read_refused(&refused)?;
    }

    let project = &f.registrations[0];
    let kernel = airk_kernel::Kernel::open_service_collection(
        &project.root,
        Some(PathBuf::from(&project.data_root)),
        &project.collection,
    )?;
    let index_id = f.indexes[0];
    let source_root_id = SourceRootId::from_identity(Incarnation::from_bytes([50; 16]));
    let clock = pipe::clock(&f.control).await?;
    let scoped = kernel.with_open_reads(OpenReadAuthority {
        schema: OpenReadAuthority::SCHEMA,
        backing: project.binding,
        index_id,
        selection: SelectionScopeRef {
            owner: SelectionOwnerKind::Agent,
            grant_nonce: Incarnation::from_bytes([71; 16]),
            service_instance: Incarnation::from_bytes([72; 16]),
            scope_identity: Sha256Digest::from_bytes([73; 32]),
            catalog_revision: clock.revision,
        },
        member: MemberSelection {
            index_id,
            arms: vec![ReadArm::below(airk_core::location_selection::Location {
                index_id,
                source_root_id,
                path: "api".into(),
            })],
            exclude: Vec::new(),
            withheld: Vec::new(),
        },
        sources: vec![SourceDescriptor {
            source_root_id,
            original_root: project.root.clone(),
        }],
        scope: Sha256Digest::from_bytes([74; 32]),
        source_revision: CatalogRevision::INITIAL,
        policy_epoch: 0,
        policy_digest: None,
    })?;
    let path = "api/policy.md";
    for (reader, collection_state, pending) in [
        (&kernel, "known", json!(false)),
        (&scoped, "unavailable", Value::Null),
    ] {
        let base = EvidenceReadOptions::default();
        let implicit = reader.file_info_conditional(path, &base)?;
        let absent = serde_json::to_value(&implicit)?;
        assert!(absent.get("profile_families").is_none());
        let explicit = reader.file_info_conditional_with_profile_families(path, &base, false)?;
        assert_eq!(serde_json::to_value(explicit)?, absent);
        let opted = reader.file_info_conditional_with_profile_families(
            path,
            &EvidenceReadOptions {
                if_evidence: implicit.read.validator,
                ..base.clone()
            },
            true,
        )?;
        assert_eq!(opted.read.status, EvidenceReadStatus::Content);
        assert_ne!(opted.read.validator, implicit.read.validator);
        let file = opted.content.context("family payload")?;
        let publication = file.publication.context("file publication")?.token;
        let report = serde_json::to_value(file.profile_families.context("profile report")?)?;
        assert_eq!(
            report["families"].as_array().context("profile rows")?.len(),
            18
        );
        assert_eq!(report["file"]["path"], path);
        assert_eq!(report["file"]["publication"], json!(publication));
        assert_eq!(report["live_source_checked"], false);
        assert_eq!(report["pending_collection_reindex"], pending);
        for field in [
            "configured_collection_policy",
            "published_collection_policy",
        ] {
            assert_eq!(report[field]["state"], collection_state, "{report}");
            if collection_state == "unavailable" {
                assert_eq!(report[field]["reason"], "selected_scope");
            }
        }
        let unchanged = reader.file_info_conditional_with_profile_families(
            path,
            &EvidenceReadOptions {
                if_evidence: opted.read.validator,
                ..base
            },
            true,
        )?;
        assert_eq!(unchanged.read.status, EvidenceReadStatus::NotModified);
        assert_eq!(unchanged.read.publication, opted.read.publication);
        assert!(unchanged.content.is_none());
    }
    assert!(scoped.file_info("private/policy.md").is_err());
    f.assert_sources_unchanged()?;
    Ok(())
}

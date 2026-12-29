// SPDX-License-Identifier: Apache-2.0
//! The choice of a saved default and the words of a refusal. The live service
//! tests are in `airk-cli/tests/combined_reads/agent_tools.rs`.
use super::*;
use airk_core::{
    agent_availability::FolderPolicy,
    agent_workspace::{WorkspaceDefault, WorkspaceDefaults},
    catalog_management::CatalogSource,
    evidence_read::ErrorDetails,
    identity::Incarnation,
    index_catalog::{CatalogRevision, IndexDefinition, SourceImportState, SourceRootId},
    service::ProjectRegistration,
};
use serde_json::json;

fn folder(byte: u8) -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn root(byte: u8) -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([byte; 16]))
}

fn availability(second: bool) -> AvailabilitySnapshot {
    let folders = [1, 2].map(|byte| FolderPolicy {
        index_id: folder(byte),
        roots: [root(byte)].into(),
        available: byte == 1 || second,
        exclusions: Vec::new(),
    });
    AvailabilitySnapshot::project(1, &folders, &[], &BTreeSet::new())
}

fn listing(tombstone: bool) -> CatalogListing {
    let revision = CatalogRevision::INITIAL;
    CatalogListing {
        namespace: Incarnation::from_bytes([1; 16]),
        revision: Some(revision),
        indexes: [1, 2]
            .into_iter()
            .map(|byte| IndexDefinition {
                id: folder(byte),
                name: format!("folder {byte}"),
                backing: ProjectRegistration::new(
                    format!("/src/{byte}"),
                    "/data".into(),
                    format!("c{byte}"),
                )
                .unwrap(),
                definition_revision: revision,
                source_revision: revision,
                policy: None,
                tombstone: tombstone && byte == 2,
                source_import: SourceImportState::Complete,
                description: None,
                index_data: None,
            })
            .collect(),
        projects: Vec::new(),
        memberships: Vec::new(),
        sources: [1, 2]
            .into_iter()
            .map(|byte| CatalogSource {
                id: root(byte),
                index_id: folder(byte),
                canonical_path: format!("/src/{byte}"),
                owner: true,
                enabled: true,
                aliases: Vec::new(),
            })
            .collect(),
    }
}

fn defaults(entries: &[(&str, &[u8])]) -> WorkspaceDefaults {
    WorkspaceDefaults {
        schema: 1,
        namespace: Incarnation::from_bytes([1; 16]),
        entries: entries
            .iter()
            .map(|(path, folders)| WorkspaceDefault {
                folder: (*path).into(),
                index_ids: folders.iter().map(|byte| folder(*byte)).collect(),
                index_set_ids: Vec::new(),
                applied_unix_ms: 1,
            })
            .collect(),
    }
}

/// One client may work in several folders. They choose a base only together.
#[test]
fn working_folders_choose_one_saved_default_or_none() {
    let defaults = defaults(&[
        ("/work/pay", &[1]),
        ("/work/export", &[2]),
        ("/work/both", &[1, 2]),
        ("/work/both-again", &[2, 1]),
    ]);
    for (workspaces, expected) in [
        (&["/work/pay/src"][..], Some(vec![1])),
        (&["/work/pay", "/work/pay/deeper"], Some(vec![1])),
        // A folder without a default says nothing.
        (&["/elsewhere", "/work/export"], Some(vec![2])),
        (&["/work/both", "/work/both-again"], Some(vec![1, 2])),
        // Two defaults are the user's choice to make.
        (&["/work/pay", "/work/export"], None),
        (&["/work/pay", "/work/both"], None),
        (&["/work"], None),
        (&["/elsewhere"], None),
        (&[], None),
    ] {
        let given: Vec<_> = workspaces.iter().map(|path| path.to_string()).collect();
        let chosen =
            saved(&listing(false), &availability(true), &defaults, &given).map(|base| base.folders);
        let expected = expected.map(|folders| folders.into_iter().map(folder).collect::<Vec<_>>());
        assert_eq!(chosen, expected, "{workspaces:?}");
    }
    // A default whose folder is gone does not shrink to the rest.
    let both = ["/work/both".to_owned()];
    assert!(saved(&listing(true), &availability(true), &defaults, &both).is_none());
}

#[test]
fn a_withheld_workspace_default_counts_like_no_default() {
    let listing = listing(false);
    let availability = availability(false);
    let workspaces = ["/work/shared".into(), "/work/private".into()];
    let with_private = defaults(&[("/work/shared", &[1]), ("/work/private", &[2])]);
    let without_private = defaults(&[("/work/shared", &[1])]);
    let plain = saved(&listing, &availability, &without_private, &workspaces);
    assert_eq!(
        plain.as_ref().map(|base| &base.folders[..]),
        Some(&[folder(1)][..])
    );
    assert_eq!(
        saved(&listing, &availability, &with_private, &workspaces),
        plain
    );
    assert!(saved(&listing, &availability, &with_private, &workspaces[1..]).is_none());
}

/// Neither the details nor the context of a refusal reach an agent, and a
/// refused selection has one text.
#[test]
fn a_refusal_has_one_text_and_no_context() {
    let mut error = EvidenceRefused::ScopedReadUnavailable.error();
    error.message = "folder Payments is switched off".into();
    assert_eq!(
        refused(error),
        json!({
            "content": [{"type":"text","text":json!({"error":{
                "code":"scoped_read_unavailable","message":UNAVAILABLE,"retryable":false}}).to_string()}],
            "structuredContent": {"error":{
                "code":"scoped_read_unavailable","message":UNAVAILABLE,"retryable":false}},
            "isError": true
        })
    );
    let busy = EvidenceReadError {
        code: "query_busy".into(),
        message: "Try again.".into(),
        retryable: true,
        retry_after_ms: Some(250),
        details: None::<ErrorDetails>,
        context: None,
    };
    assert_eq!(
        refused(busy)["structuredContent"],
        json!({"error":{"code":"query_busy","message":"Try again.","retryable":true,
            "retry_after_ms":250}})
    );
}

#[tokio::test]
async fn an_agent_lookup_checks_a_save_on_both_sides_before_disclosing_the_result()
-> anyhow::Result<()> {
    use airk_catalog_control::catalog_admission::NativeCatalogAdmission;
    use airk_core::{
        catalog_management::{CatalogOperation, CatalogRequest},
        identity::Incarnation,
        index_catalog::{CatalogRevision, IndexId},
        service::RequestKey,
    };

    for pending_before in [true, false] {
        let namespace = Incarnation::from_bytes([71; 16]);
        let service = Incarnation::from_bytes([72; 16]);
        let gate = NativeCatalogAdmission::new(service, namespace, CatalogRevision::INITIAL, 1)?;
        let start_save = || {
            gate.close_request_admission(&CatalogRequest {
                caller: service,
                key: RequestKey {
                    namespace,
                    epoch: 1,
                    nonce: Incarnation::from_bytes([73; 16]),
                },
                expected_catalog_revision: CatalogRevision::INITIAL,
                operation: CatalogOperation::SetAgentAvailability {
                    id: IndexId::from_identity(Incarnation::from_bytes([74; 16])),
                    expected_revision: Some(CatalogRevision::INITIAL),
                    enabled: false,
                    exclusions: Vec::new(),
                },
            })
            .unwrap();
        };
        if pending_before {
            start_save();
        }
        let looked = std::cell::Cell::new(false);
        let result = super::lookup_under_catalog(
            || {
                gate.begin_issue(namespace, CatalogRevision::INITIAL)
                    .map(|_| ())
                    .map_err(|error| super::from_selection(super::tools_call::setup_refusal(error)))
            },
            async {
                looked.set(true);
                if !pending_before {
                    start_save();
                }
                Ok("scope resolved")
            },
        )
        .await;
        assert_eq!(looked.get(), !pending_before);
        let error = result.expect_err("save must win over the lookup");
        assert_eq!(error.code, "catalog_admission_pending");
        assert!(error.retryable && error.details.is_none());
    }
    Ok(())
}

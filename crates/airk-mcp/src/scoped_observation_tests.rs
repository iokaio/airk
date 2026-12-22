// SPDX-License-Identifier: Apache-2.0
//! Canonical authorization observations survive native MCP sessions and plans.
use super::*;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    index_catalog::*,
    scoped_reads::SourceDescriptor,
};
use anyhow::{Context, Result};
use serde_json::Value;

pub(super) fn authority(
    kernel: &Kernel,
) -> Result<airk_kernel::scoped_reads::SelectionReadAuthority> {
    let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
    let index = IndexId::from_identity(Incarnation::from_bytes([2; 16]));
    let source = SourceRootId::from_identity(Incarnation::from_bytes([3; 16]));
    Ok(airk_kernel::scoped_reads::SelectionReadAuthority {
        schema: 2,
        backing: airk_core::service::ProjectRegistration::new(
            kernel.root().to_str().unwrap().into(),
            kernel.data_dir().to_str().unwrap().into(),
            kernel.collection().into(),
        )?
        .binding,
        index_id: index,
        project_ids: vec![project],
        selection: airk_core::scoped_reads::SelectionScopeRef {
            owner: airk_core::scoped_reads::SelectionOwnerKind::Window,
            grant_nonce: airk_core::identity::Incarnation::from_bytes([10; 16]),
            service_instance: airk_core::identity::Incarnation::from_bytes([11; 16]),
            scope_identity: airk_core::identity::Sha256Digest::from_bytes([12; 32]),
            catalog_revision: airk_core::index_catalog::CatalogRevision::try_from(5_u64).unwrap(),
        },
        arms: vec![(
            project,
            airk_core::scoped_reads::ReadArm::below(airk_core::location_selection::Location {
                index_id: index,
                source_root_id: source,
                path: "public".into(),
            }),
        )],
        exclude: Vec::new(),
        withheld: Vec::new(),
        availability_revision: None,
        scope: airk_core::identity::Sha256Digest::from_bytes([13; 32]),
        sources: vec![SourceDescriptor {
            source_root_id: source,
            original_root: kernel.root().to_str().unwrap().into(),
        }],
        membership_revisions: vec![(project, airk_core::index_catalog::CatalogRevision::INITIAL)],
        source_revision: airk_core::index_catalog::CatalogRevision::INITIAL,
        policy_epoch: 0,
        policy_digest: None,
    })
}
fn payload(reply: &CallToolResult) -> Result<Value> {
    serde_json::from_str(
        &reply
            .content
            .first()
            .and_then(|content| content.as_text())
            .context("JSON result missing")?
            .text,
    )
    .map_err(Into::into)
}

#[tokio::test]
async fn preserved_read_failure_retains_current_scope_fence_and_rejects_foreign_observation()
-> Result<()> {
    let temporary = tempfile::tempdir()?;
    let root = temporary.path().join("source");
    std::fs::create_dir_all(root.join("public"))?;
    std::fs::write(root.join("public/a.rs"), "pub struct Public;\n")?;
    let kernel = Kernel::open(&root, Some(temporary.path().join("data")))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    let frozen = authority(&kernel)?;
    let native = kernel.with_selection_reads(frozen)?;
    let first = native.scope_observation().unwrap().clone();
    let typed = anyhow::anyhow!("native publication admission")
        .context(airk_kernel::CurrentGateContention::Applying)
        .context(airk_core::scoped_reads::ScopeErrorObservation {
            observation: first.clone(),
            message: "first native owner".into(),
        });
    let preserved = response::PreservedReadFailure::from_error(&typed).unwrap();
    let same = typed.context(preserved);
    assert_eq!(
        payload(&response::error_result(&same))?["scope_observation"],
        serde_json::to_value(&first)?
    );
    let mut current = first.clone();
    current.fingerprint = Sha256Digest::from_bytes([98; 32]);
    current.selection.catalog_revision = CatalogRevision::INITIAL.next()?;
    let changed = same.context(airk_core::scoped_reads::ScopeErrorObservation {
        observation: current.clone(),
        message: "replacement native owner".into(),
    });
    let reply = response::error_result(&changed);
    let body = payload(&reply)?;
    assert_eq!(body["scope_observation"], serde_json::to_value(current)?);
    assert_eq!(body["error"]["code"], "scoped_read_unavailable");
    assert_eq!(body["error"]["retryable"], false);
    assert_eq!(reply.is_error, Some(true));
    Ok(())
}

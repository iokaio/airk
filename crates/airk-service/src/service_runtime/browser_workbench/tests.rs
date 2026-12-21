// SPDX-License-Identifier: Apache-2.0
use super::*;
use serde_json::json;

#[tokio::test]
async fn retained_helper_connection_is_project_pinned_and_eof_revokes_it() -> Result<()> {
    let project: QueryProjectId = "prj_01010101010101010101010101010101".parse()?;
    let registry = Registry::default();
    let helper = Arc::new(Helper {
        generation: Incarnation::from_bytes([7; 16]),
        closed: registry.closed.child_token(),
    });
    let registration = registry.reserve(project, helper.clone()).unwrap();
    assert!(registry.reserve(project, helper.clone()).is_err());
    let (service, mut host) = tokio::io::duplex(4 * 1024);
    let generation = helper.generation;
    let fake = async {
        let hello: WorkbenchOwnerRequestFrame = read_helper_frame(&mut host, HELPER_REQUEST_BYTES)
            .await?
            .unwrap();
        assert!(matches!(
            serde_json::from_str(hello.request.get())?,
            WorkbenchOwnerRequest::Hello {
                protocol: 1,
                owner_kind: WorkbenchOwnerKind::BrowserPage
            }
        ));
        local_ipc::write_message(
            &mut host,
            &json!({
                "id":hello.id,
                "outcome":{"status":"hello","protocol":1,"owner_id":generation,"lease_ms":0}
            }),
            HELPER_FRAME_DEADLINE,
        )
        .await?;
        drop(host);
        Ok::<_, anyhow::Error>(())
    };
    let (relay, host) = tokio::time::timeout(HELPER_FRAME_DEADLINE, async {
        tokio::join!(drive(service, &helper), fake)
    })
    .await?;
    relay?;
    host?;
    drop(registration);
    assert!(helper.closed.is_cancelled());
    assert!(registry.entries.lock().unwrap().is_empty());
    Ok(())
}

#[cfg(windows)]
#[tokio::test]
async fn dropping_browser_scope_revokes_the_selection() -> Result<()> {
    use airk_core::{
        combined_reads::MemberAvailability, identity::Sha256Digest, index_catalog::CatalogRevision,
        scoped_reads::ScopeSelectionObservation,
    };

    let instance = new_instance_id()?;
    let namespace = new_instance_id()?;
    let revision = CatalogRevision::INITIAL;
    let gate = NativeCatalogAdmission::new(instance, namespace, revision, 1)?;
    let ticket = gate.begin_issue(namespace, revision)?;
    let reference = SelectionScopeRef {
        owner: SelectionOwnerKind::Admin,
        scope_identity: Sha256Digest::from_bytes([4; 32]),
        catalog_revision: revision,
        service_instance: instance,
        grant_nonce: new_instance_id()?,
    };
    gate.register_selection(&reference)?;
    let relay = Arc::new(Scope {
        selection_control: None,
        runtime: tokio::runtime::Handle::current(),
        gate: gate.clone(),
        reference,
        resolved: ResolvedSelection {
            project_ids: Vec::new(),
            members: Vec::new(),
            selection: ScopeSelectionObservation {
                owner: reference.owner,
                scope_identity: reference.scope_identity,
                catalog_revision: revision,
            },
            member_availability: MemberAvailability::Report,
        },
    });
    assert!(gate.with_live_selection(ticket, &reference, || ()).is_ok());
    drop(relay);
    assert!(gate.with_live_selection(ticket, &reference, || ()).is_err());
    Ok(())
}

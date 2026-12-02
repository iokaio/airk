// SPDX-License-Identifier: Apache-2.0
use super::*;

#[tokio::test]
async fn retained_helper_connection_is_project_pinned_and_eof_revokes_it() -> Result<()> {
    let project: QueryProjectId = "prj_01010101010101010101010101010101".parse()?;
    let foreign: QueryProjectId = "prj_02020202020202020202020202020202".parse()?;
    let registry = Registry::default();
    let (requests, jobs) = mpsc::channel(2);
    let helper = Arc::new(Helper {
        generation: Incarnation::from_bytes([7; 16]),
        ready: AtomicBool::new(false),
        closed: registry.closed.child_token(),
        requests,
        conversations: Default::default(),
    });
    let registration = registry.reserve(project, helper.clone()).unwrap();
    assert!(registry.reserve(project, helper.clone()).is_err());
    assert!(registry.lookup(project).is_none());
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
        let read: WorkbenchOwnerRequestFrame = read_helper_frame(&mut host, HELPER_REQUEST_BYTES)
            .await?
            .unwrap();
        assert!(matches!(
            serde_json::from_str(read.request.get())?,
            WorkbenchOwnerRequest::Capabilities {}
        ));
        local_ipc::write_message(
            &mut host,
            &json!({"id":read.id,"outcome":{"status":"capabilities","clients":[]}}),
            HELPER_FRAME_DEADLINE,
        )
        .await?;
        drop(host);
        Ok::<_, anyhow::Error>(())
    };
    let page = async {
        let selected = loop {
            if let Some(selected) = registry.lookup(project) {
                break selected;
            }
            tokio::task::yield_now().await;
        };
        assert!(registry.lookup(foreign).is_none());
        assert!(matches!(
            selected.request(WorkbenchOwnerRequest::Capabilities {}, None).await,
            Ok(WorkbenchOwnerOutcome::Capabilities { clients }) if clients.is_empty()
        ));
        Ok::<_, anyhow::Error>(())
    };
    let (relay, host, page) = tokio::time::timeout(HELPER_FRAME_DEADLINE, async {
        tokio::join!(drive(service, &helper, jobs), fake, page)
    })
    .await?;
    relay?;
    host?;
    page?;
    drop(registration);
    assert!(helper.closed.is_cancelled());
    assert!(registry.lookup(project).is_none());
    Ok(())
}

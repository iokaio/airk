// SPDX-License-Identifier: Apache-2.0
//! Foreground checkpoint admission while a real source transaction owns a spill.
use super::super::*;
use airk_core::service::{JobKind, JobOutcome, JobState};
use airk_core::service_checkpoint::CheckpointState;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[tokio::test]
async fn foreground_checkpoint_waits_for_a_spilling_refresh_and_seals_the_commit() -> Result<()> {
    let fixture = Fixture::new(true)?;
    let registration = &fixture.registrations[0];
    let source = Path::new(&registration.root);
    let data = Path::new(&registration.data_root);
    let collection = &registration.collection;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let service = fixture
        .start_with_env(&[(
            "AIRK_TEST_REFRESH_RENDEZVOUS_PORT",
            listener.local_addr()?.port().to_string(),
        )])
        .await?;
    let request = |method| common::registry::request(&fixture.control, method);
    let ControlResponse::Watch { observation, .. } = request(ControlMethod::ConfigureWatch {
        project: registration.binding,
        enabled: false,
    })
    .await?
    else {
        anyhow::bail!("fixture watch configuration was refused")
    };
    assert!(!observation.enabled);
    let kernel =
        airk_kernel::Kernel::open_service_collection(source, Some(data.to_path_buf()), collection)?;
    let before = kernel
        .stored_reconciliation()?
        .context("seeded dated publication")?;
    let store = airk_store::service::collection::Collection::existing(
        data,
        &registration.root,
        collection,
    )?
    .selected_store()?;
    let scope = store
        .current_scope(&registration.root, collection)?
        .context("pinned scope")?;
    let reader = store.current_read(&scope)?;
    let wal = store.directory().join("index.sqlite3-wal");
    let initial_wal = std::fs::metadata(&wal)?.len();
    common::native::write_spill_corpus(source)?;
    fixture_pause(&fixture, 0, false).await?;
    let job = enqueue_fixture_job(&fixture, 0, JobKind::Index).await?;
    let accept = async |wanted| {
        let result = tokio::time::timeout(Duration::from_secs(120), async {
            let (mut socket, _) = listener.accept().await?;
            assert_eq!(socket.read_u8().await?, wanted);
            Result::<_>::Ok(socket)
        })
        .await;
        result?
    };
    let mut spilling = accept(b'b').await?;
    let before_commit_bytes = fs::metadata(&wal)?.len();
    assert!(
        before_commit_bytes > initial_wal,
        "foreground refresh did not spill"
    );
    assert_eq!(kernel.stored_reconciliation()?, Some(before.clone()));
    assert!(reader.artifact("new-00.txt")?.is_none());
    let registry = ServiceRegistry::open_saved(&fixture.control)?;
    assert_eq!(registry.job(job.id)?.state, JobState::Running);

    let operation_id = airk_kernel::service_broker::new_instance_id()?;
    let candidate_execution_sha256 = Sha256Digest::from_bytes([79; 32]);
    let ControlResponse::UpgradeCheckpoint { observation } =
        request(ControlMethod::PrepareUpgradeCheckpoint {
            operation_id,
            candidate_execution_sha256,
        })
        .await?
    else {
        anyhow::bail!("foreground checkpoint preparation refused")
    };
    assert_eq!(observation.operation_id, operation_id);
    assert_eq!(observation.state, CheckpointState::Pending);
    assert_eq!(
        observation.candidate_execution_sha256,
        candidate_execution_sha256
    );

    let observe = || async {
        match request(ControlMethod::ObserveUpgradeCheckpoint { operation_id }).await? {
            ControlResponse::UpgradeCheckpoint { observation } => {
                observation.validate()?;
                assert_eq!(observation.operation_id, operation_id);
                assert_eq!(
                    observation.candidate_execution_sha256,
                    candidate_execution_sha256
                );
                Ok(observation)
            }
            response => anyhow::bail!(
                "foreground checkpoint observation refused: {}",
                serde_json::to_string(&response)?
            ),
        }
    };
    let pending = tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            let observed = observe().await?;
            assert_eq!(observed.state, CheckpointState::Pending, "{observed:?}");
            assert!(observed.native_packet_sha256.is_none(), "{observed:?}");
            if observed.blocked_code.as_deref() == Some("accepted_native_work_pending") {
                break Result::<_>::Ok(observed);
            }
            tokio::task::yield_now().await;
        }
    })
    .await??;
    assert_eq!(pending.sealed_workers, 0);
    assert_eq!(fs::metadata(&wal)?.len(), before_commit_bytes);

    spilling.write_all(b"r").await?;
    let mut published = accept(b'a').await?;
    let after = kernel
        .stored_reconciliation()?
        .context("freshly committed scan")?;
    assert_ne!(after.publication, before.publication);
    assert!(after.completed_unix_ms > before.completed_unix_ms);
    assert_eq!(after.refresh.context("refresh binding")?.job_id, job.id);
    assert!(reader.artifact("new-00.txt")?.is_none());
    let committed_bytes = fs::metadata(&wal)?.len();
    assert!(committed_bytes >= before_commit_bytes);
    assert_eq!(registry.job(job.id)?.state, JobState::Running);
    published.write_all(b"r").await?;
    let sealed = tokio::time::timeout(Duration::from_secs(45), async {
        loop {
            let observed = observe().await?;
            if observed.state == CheckpointState::Ready {
                break Result::<_>::Ok(observed);
            }
            tokio::task::yield_now().await;
        }
    })
    .await??;
    assert_eq!(sealed.pending_operations, Some(0));
    assert!(sealed.sealed_workers >= 1);
    assert!(sealed.native_packet_sha256.is_some());
    assert_eq!(
        registry.job(job.id)?.outcome,
        Some(JobOutcome::Succeeded {
            revision: Some(after.publication)
        })
    );
    assert!(reader.artifact("new-00.txt")?.is_none());
    assert!(fs::metadata(&wal)?.len() >= committed_bytes);
    eprintln!(
        "foreground checkpoint {operation_id}: spill={before_commit_bytes}, committed={committed_bytes}, sealed_workers={}",
        sealed.sealed_workers
    );
    assert!(matches!(
        request(ControlMethod::Shutdown).await?,
        ControlResponse::Stopping
    ));
    drop(service);
    Ok(())
}

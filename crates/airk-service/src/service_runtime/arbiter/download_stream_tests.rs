// SPDX-License-Identifier: Apache-2.0
//! Retained legacy Store integration at the shared download boundary.
use super::download::{Failure, PartBudget, consume, consume_checked};
use super::*;
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

struct CancelOnData {
    cancel: CancellationToken,
    sent: bool,
}
impl http_body::Body for CancelOnData {
    type Data = bytes::Bytes;
    type Error = std::convert::Infallible;
    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<http_body::Frame<Self::Data>, Self::Error>>>
    {
        let body = self.get_mut();
        if body.sent {
            return std::task::Poll::Ready(None);
        }
        body.sent = true;
        body.cancel.cancel();
        std::task::Poll::Ready(Some(Ok(http_body::Frame::data(bytes::Bytes::from_static(
            b"hello",
        )))))
    }
}
/// A real body can transfer a prefix and then stop producing frames. The
/// virtual clock exercises the existing idle bound without wall-clock sleeps.
struct StalledAfterData(bool);
impl http_body::Body for StalledAfterData {
    type Data = bytes::Bytes;
    type Error = std::convert::Infallible;
    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<http_body::Frame<Self::Data>, Self::Error>>>
    {
        if std::mem::replace(&mut self.get_mut().0, true) {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(Some(Ok(http_body::Frame::data(bytes::Bytes::from_static(
                b"hello",
            )))))
        }
    }
}
#[tokio::test(start_paused = true)]
async fn streamed_part_hash_and_length_failures_never_publish_logical_asset() -> Result<()> {
    use airk_store::service::{
        ServiceLease,
        arbiter_assets::{AssetStore, Phase},
    };
    let root = tempfile::tempdir()?;
    let lease = Arc::new(ServiceLease::acquire(root.path())?);
    let store = AssetStore::open(
        lease,
        airk_core::identity::Sha256Digest::from_bytes([1; 32]),
        airk_core::identity::Incarnation::from_bytes([2; 16]),
    )?;
    let mut profile: Profile = serde_json::from_slice(include_bytes!(
        "../../../../../fixtures/arbiter/profile-downloads.json"
    ))?;
    // This is a Store/stream boundary fixture, not a qualified model.
    profile.qualification = None;
    profile.stage = Some(airk_core::arbiter::Stage::Context);
    profile.model = airk_core::arbiter::ModelChoice::ContextQwenCompact;
    profile.tasks = std::collections::BTreeSet::from([airk_core::arbiter::Task::ContextAction]);
    let task_policy = airk_retrieval::arbiter::context_action::policy_digest()?;
    profile.task_policies =
        std::collections::BTreeMap::from([(airk_core::arbiter::Task::ContextAction, task_policy)]);
    profile.abi = super::failure_tests::structural_context_abi();
    let digest = airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(b"hello").into());
    profile.assets.truncate(6);
    profile.peak_disk_bytes = 1 << 20;
    for asset in &mut profile.assets {
        asset.bytes = 10;
        asset.sha256 =
            airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(b"helloworld").into());
    }
    // Descriptor pins name the exact raw fixture bytes, just like the
    // logical assets; the injected part failures below remain unchanged.
    profile.compiler =
        airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(b"helloworld").into());
    profile.calibration =
        airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(b"helloworld").into());
    let transaction = store.begin(&profile, 1)?;
    let mut writer = transaction
        .asset(&profile.assets[0])?
        .context("missing stage")?;
    let first = AssetPart {
        url: "https://github.com/iokaio/airk/releases/download/v1.9.0/model.part01".into(),
        backup_urls: vec![],
        bytes: 5,
        sha256: digest,
    };
    consume(
        http_body_util::Full::new(bytes::Bytes::from_static(b"hello")),
        &first,
        &mut writer,
    )
    .await?;
    let mut second = first.clone();
    second.sha256 = airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(b"world").into());
    consume(
        http_body_util::Full::new(bytes::Bytes::from_static(b"world")),
        &second,
        &mut writer,
    )
    .await?;
    transaction.publish(writer)?;
    let mut bad = transaction
        .asset(&profile.assets[1])?
        .context("missing bad stage")?;
    assert!(
        consume(
            http_body_util::Full::new(bytes::Bytes::from_static(b"wrong")),
            &first,
            &mut bad
        )
        .await
        .is_err()
    );
    assert!(transaction.publish(bad).is_err());
    let mut oversized = transaction
        .asset(&profile.assets[2])?
        .context("missing size stage")?;
    assert!(
        consume(
            http_body_util::Full::new(bytes::Bytes::from_static(b"hello!")),
            &first,
            &mut oversized
        )
        .await
        .is_err()
    );
    let mut stopped = transaction
        .asset(&profile.assets[3])?
        .context("missing cancellation stage")?;
    let cancel = CancellationToken::new();
    let budget = PartBudget::new();
    let result = consume_checked(
        CancelOnData {
            cancel: cancel.clone(),
            sent: false,
        },
        &first,
        &mut stopped,
        || budget.admit(&cancel),
    )
    .await;
    assert!(matches!(result, Err(Failure::Canceled)));
    drop(stopped);
    let untouched = root
        .path()
        .join("arbiter-v3/assets")
        .join(profile.manifest.to_string())
        .join("stage-1")
        .join(&profile.assets[3].name);
    assert_eq!(std::fs::metadata(untouched)?.len(), 0);
    let mut stalled = transaction
        .asset(&profile.assets[4])?
        .context("missing stalled stage")?;
    let whole = AssetPart {
        bytes: 10,
        sha256: airk_core::identity::Sha256Digest::from_bytes(Sha256::digest(b"helloworld").into()),
        ..first.clone()
    };
    let idle_started = tokio::time::Instant::now();
    let failure = consume(StalledAfterData(false), &whole, &mut stalled)
        .await
        .expect_err("stalled partial body must expire");
    assert!(matches!(failure, Failure::Source(_)));
    assert_eq!(idle_started.elapsed(), Duration::from_secs(30));
    assert!(transaction.publish(stalled).is_err());
    drop(transaction);
    assert_eq!(store.phase(&profile)?, Some(Phase::Failed));
    assert!(store.pin(&profile).is_err());
    let path = root
        .path()
        .join("arbiter-v3/assets")
        .join(profile.manifest.to_string());
    assert_eq!(
        std::fs::read(path.join(&profile.assets[0].name))?,
        b"helloworld"
    );
    assert!(!path.join(&profile.assets[1].name).exists());
    assert!(!path.join(&profile.assets[2].name).exists());
    Ok(())
}

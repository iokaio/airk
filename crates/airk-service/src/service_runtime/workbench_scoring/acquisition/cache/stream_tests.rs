// SPDX-License-Identifier: Apache-2.0
//! Stream and publication checks at the scoring cache boundary.

use super::*;
use crate::service_runtime::model_download::{Failure, PartBudget, consume, consume_checked};
use airk_core::workbench_scoring::{AssetPart, AssetRole, ScoringAsset, raw_digest};
use bytes::Bytes;
use http_body_util::Full;
use std::time::Duration;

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
async fn streamed_part_failures_never_publish_scoring_asset() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("private-scoring");
    endpoint::prepare_root(&path)?;
    let path = path.canonicalize()?;
    let cache = Cache {
        directory: OpenedDirectory::open(&path)?,
        path,
        digest: raw_digest(b"stream fixture profile"),
    };
    let _lock = cache.lock()?;
    let cancel = CancellationToken::new();
    let first = AssetPart {
        url: "https://github.com/iokaio/airk/releases/download/v1.9.0/model.part01".into(),
        backup_urls: vec![],
        bytes: 5,
        sha256: raw_digest(b"hello"),
    };
    let second = AssetPart {
        sha256: raw_digest(b"world"),
        ..first.clone()
    };
    let whole = AssetPart {
        bytes: 10,
        sha256: raw_digest(b"helloworld"),
        ..first.clone()
    };
    let good = Asset {
        name: "model.onnx".into(),
        role: AssetRole::Model,
        bytes: whole.bytes,
        sha256: whole.sha256,
    };
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../scoring_qualification/fixtures/resident.json"
    ))?;
    let mut profile: Profile = serde_json::from_value(fixture["catalog"]["profiles"][0].clone())?;
    profile.assets = ["model.onnx", "stalled.onnx", "wrong.onnx"]
        .into_iter()
        .map(|name| ScoringAsset {
            asset: Asset {
                name: name.into(),
                ..good.clone()
            },
            parts: Vec::new(),
        })
        .collect();
    let stage = staged_name(0);
    let mut writer = cache.create_stage(&stage)?;
    consume(Full::new(Bytes::from_static(b"hello")), &first, &mut writer).await?;
    consume(
        Full::new(Bytes::from_static(b"world")),
        &second,
        &mut writer,
    )
    .await?;
    writer.sync_all()?;
    drop(writer);
    cache
        .publish(&stage, &good.name, &profile, &cancel)
        .expect("matching parts publish");

    let stage = staged_name(1);
    let mut writer = cache.create_stage(&stage)?;
    consume(Full::new(Bytes::from_static(b"hello")), &first, &mut writer).await?;
    assert!(matches!(
        consume(
            Full::new(Bytes::from_static(b"wrong")),
            &second,
            &mut writer
        )
        .await,
        Err(Failure::Integrity(_))
    ));
    drop(writer);
    assert!(matches!(
        cache.publish(&stage, "wrong.onnx", &profile, &cancel),
        Err(AssetFailure::Integrity)
    ));
    cache.remove(&stage)?;

    let stage = staged_name(2);
    let mut writer = cache.create_stage(&stage)?;
    assert!(matches!(
        consume(
            Full::new(Bytes::from_static(b"hello!")),
            &first,
            &mut writer
        )
        .await,
        Err(Failure::Integrity(_))
    ));
    assert_eq!(writer.metadata()?.len(), 0);
    drop(writer);
    cache.remove(&stage)?;

    let stage = staged_name(3);
    let mut writer = cache.create_stage(&stage)?;
    let stopped = CancellationToken::new();
    let budget = PartBudget::for_part(first.bytes);
    let result = consume_checked(
        CancelOnData {
            cancel: stopped.clone(),
            sent: false,
        },
        &first,
        &mut writer,
        || budget.admit(&stopped),
    )
    .await;
    assert!(matches!(result, Err(Failure::Canceled)));
    assert_eq!(writer.metadata()?.len(), 0);
    drop(writer);
    cache.remove(&stage)?;

    let stage = staged_name(4);
    let mut writer = cache.create_stage(&stage)?;
    let idle_started = tokio::time::Instant::now();
    let failure = consume(StalledAfterData(false), &whole, &mut writer)
        .await
        .expect_err("stalled partial body must expire");
    assert!(matches!(failure, Failure::Source(_)));
    assert_eq!(idle_started.elapsed(), Duration::from_secs(30));
    assert_eq!(writer.metadata()?.len(), 5);
    drop(writer);
    assert!(matches!(
        cache.publish(&stage, "stalled.onnx", &profile, &cancel),
        Err(AssetFailure::Integrity)
    ));
    cache.remove(&stage)?;

    assert_eq!(cache.source()?, None);
    let visible = std::fs::read_dir(cache.path())?
        .map(|entry| entry.map(|file| file.file_name()))
        .collect::<io::Result<std::collections::BTreeSet<_>>>()?;
    assert_eq!(visible, ["model.onnx".into(), "writer.lock".into()].into());
    assert_eq!(std::fs::read(cache.path().join(&good.name))?, b"helloworld");
    Ok(())
}

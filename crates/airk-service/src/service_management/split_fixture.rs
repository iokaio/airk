// SPDX-License-Identifier: Apache-2.0
//! One native split turn coordinated with the private I4 integration fixture.
use airk_core::catalog_split::{SplitFinalizationProgress, SplitSnapshot, SplitStage};
use airk_ipc::endpoint::{self, Stream};
use anyhow::{Context, Result, ensure};
use std::{path::Path, time::Duration};
use tokio::runtime::Handle;

const ROLE: &str = "split-ack-fixture";
const FRAME_LIMIT: usize = 128;
const TURN_LIMIT: Duration = Duration::from_secs(180);

pub(super) struct Observer {
    runtime: Handle,
    pipe: String,
}

impl Observer {
    pub(super) fn for_control(control: &Path) -> Result<Option<Self>> {
        if std::env::var_os("AIRK_TEST_SPLIT_ACK_FIXTURE").is_none() {
            return Ok(None);
        }
        let root = airk_process::user_folders::i4_fixture_root()
            .context("split fixture acknowledgment requires an admitted I4 root")?;
        ensure!(
            root.join("state").canonicalize()? == control.canonicalize()?,
            "split fixture pipe must use the admitted I4 control"
        );
        Ok(Some(Self {
            runtime: Handle::try_current()?,
            pipe: endpoint::endpoint(control, ROLE)?,
        }))
    }
}

pub(super) struct Turn {
    runtime: Handle,
    stream: Stream,
}

pub(super) fn before_acknowledgment(
    observer: &mut Option<Observer>,
    snapshot: &SplitSnapshot,
) -> Result<Option<Turn>> {
    if snapshot.receipt.stage != SplitStage::Complete
        || !snapshot.finalization.as_ref().is_some_and(|state| {
            state.progress == SplitFinalizationProgress::Acknowledging
                && state.attention.is_none()
                && state.funding_acknowledged.is_empty()
        })
    {
        return Ok(None);
    }
    let Some(Observer { runtime, pipe }) = observer.take() else {
        return Ok(None);
    };
    let stream = runtime.block_on(async {
        let mut stream = endpoint::connect(&pipe).await?;
        endpoint::write_message_limited(
            &mut stream,
            &snapshot.receipt.operation_id,
            TURN_LIMIT,
            FRAME_LIMIT,
        )
        .await?;
        let proceed = endpoint::read_message_limited(&mut stream, TURN_LIMIT, FRAME_LIMIT).await?;
        ensure!(
            proceed == Some(true),
            "fixture did not release the split turn"
        );
        Ok::<_, anyhow::Error>(stream)
    })?;
    Ok(Some(Turn { runtime, stream }))
}

impl Turn {
    pub(super) fn after_acknowledgment(mut self) -> Result<()> {
        self.runtime.block_on(endpoint::write_message_limited(
            &mut self.stream,
            &true,
            TURN_LIMIT,
            FRAME_LIMIT,
        ))
    }
}

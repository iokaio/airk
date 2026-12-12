// SPDX-License-Identifier: Apache-2.0
//! Bounded frames on the retained same-user Workbench helper connection.
use airk_core::workbench_owner::WorkbenchOwnerRequest;
use anyhow::{Result, ensure};
use serde::de::DeserializeOwned;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};

pub const HELPER_REQUEST_BYTES: usize = 192 * 1024;
pub const HELPER_REPLY_BYTES: usize = 2 * 1024 * 1024;
pub const HELPER_FRAME_DEADLINE: Duration = Duration::from_secs(5);

/// Context preparation can wait for the scorer and still has time to assemble its reply.
pub fn owner_reply_budget(request: &WorkbenchOwnerRequest, ordinary: Duration) -> Duration {
    if matches!(request, WorkbenchOwnerRequest::PrepareTurn(turn) if turn.draft.context_enabled) {
        Duration::from_secs(20)
    } else {
        ordinary
    }
}

/// Leave an idle connection open. Once its peer starts a frame, require that
/// whole frame within the ordinary native I/O deadline.
pub async fn read_helper_frame<S: AsyncRead + Unpin, T: DeserializeOwned>(
    stream: &mut S,
    limit: usize,
) -> Result<Option<T>> {
    let mut header = [0; 4];
    if stream.read(&mut header[..1]).await? == 0 {
        return Ok(None);
    }
    tokio::time::timeout(HELPER_FRAME_DEADLINE, async {
        stream.read_exact(&mut header[1..]).await?;
        let length = u32::from_be_bytes(header) as usize;
        ensure!(
            length > 0 && length <= limit,
            "invalid Workbench frame length"
        );
        let mut payload = vec![0; length];
        stream.read_exact(&mut payload).await?;
        Ok(Some(serde_json::from_slice(&payload)?))
    })
    .await?
}

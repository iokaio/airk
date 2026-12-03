// SPDX-License-Identifier: Apache-2.0
//! Framing for the private I1 stream, with a cancellation-safe reader.
use super::{Frame, MAX_FRAME_BYTES, Reply, ReplyFrame, Request, RequestFrame};
use crate::endpoint::{self, Stream};
use airk_core::identity::Incarnation;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use std::time::Duration;
use tokio::sync::mpsc;

pub struct Channel {
    output: tokio::io::WriteHalf<Stream>,
    incoming: mpsc::Receiver<Box<RawValue>>,
    reader: tokio::task::JoinHandle<()>,
}

impl Channel {
    pub fn new(stream: Stream) -> Self {
        let (mut input, output) = tokio::io::split(stream);
        let (tx, incoming) = mpsc::channel(8);
        let reader = tokio::spawn(async move {
            while let Ok(Some(frame)) = endpoint::read_message_limited::<_, Box<RawValue>>(
                &mut input,
                Duration::from_secs(3600),
                MAX_FRAME_BYTES,
            )
            .await
            {
                if tx.send(frame).await.is_err() {
                    break;
                }
            }
        });
        Self {
            output,
            incoming,
            reader,
        }
    }

    /// The opener may receive a typed refusal for a well-formed unknown version.
    pub async fn first(&mut self) -> Result<Option<Opening>> {
        let Some(value) = self.incoming.recv().await else {
            return Ok(None);
        };
        decode_opening(&value).map(Some)
    }

    pub async fn next(&mut self) -> Result<Option<Frame>> {
        let Some(value) = self.incoming.recv().await else {
            return Ok(None);
        };
        let frame: Frame = serde_json::from_str(value.get())?;
        let id = match &frame {
            Frame::Request(value) => value.id,
            Frame::Reply(value) => value.id,
        };
        ensure!(id.as_bytes() != &[0; 16], "invalid recording frame ID");
        Ok(Some(frame))
    }

    pub async fn write(&mut self, frame: &impl Serialize) -> Result<()> {
        endpoint::write_message_limited(
            &mut self.output,
            frame,
            Duration::from_secs(1),
            MAX_FRAME_BYTES,
        )
        .await
    }

    /// One request while servicing requests from the other peer.
    /// Only this actor can access the stream while a request awaits its reply.
    pub async fn exchange(
        &mut self,
        id: Incarnation,
        request: Request,
        deadline: Duration,
        mut on_request: impl FnMut(Request) -> Reply,
    ) -> Result<Reply> {
        tokio::time::timeout(deadline, async {
            self.write(&RequestFrame::new(id, request)).await?;
            while let Some(frame) = self.next().await? {
                match frame {
                    Frame::Reply(received) => {
                        ensure!(received.id == id, "unexpected recording reply ID");
                        return Ok(received.reply);
                    }
                    Frame::Request(request) => {
                        let reply = on_request(request.request);
                        self.write(&ReplyFrame::new(request.id, reply)).await?;
                    }
                }
            }
            anyhow::bail!("recording peer disconnected")
        })
        .await?
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

pub enum Opening {
    Request(Box<RequestFrame>),
    Unsupported(Incarnation),
}

fn decode_opening(value: &RawValue) -> Result<Opening> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Envelope<'a> {
        schema: &'a str,
        id: Incarnation,
        #[serde(borrow, rename = "request")]
        _request: &'a RawValue,
    }
    let envelope: Envelope<'_> = serde_json::from_str(value.get())?;
    ensure!(
        envelope.id.as_bytes() != &[0; 16],
        "invalid recording frame ID"
    );
    if envelope.schema != "airk.workbench.recording/1" {
        return Ok(Opening::Unsupported(envelope.id));
    }
    Ok(Opening::Request(Box::new(serde_json::from_str(
        value.get(),
    )?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_opening_refuses_a_future_version_and_duplicate_envelope() {
        const ID: &str = "03030303030303030303030303030303";
        let version = RawValue::from_string(format!(
            "{{\"schema\":\"airk.workbench.recording/2\",\"id\":\"{ID}\",\"request\":{{}}}}",
        ))
        .unwrap();
        assert!(
            matches!(decode_opening(&version), Ok(Opening::Unsupported(id)) if id.to_string() == ID)
        );
        let duplicate = RawValue::from_string(format!(
            "{{\"schema\":\"airk.workbench.recording/2\",\"id\":\"{ID}\",\"id\":\"{ID}\",\"request\":{{}}}}",
        )).unwrap();
        assert!(decode_opening(&duplicate).is_err());
    }
}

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

#[cfg(target_os = "linux")]
mod pidfd;

#[cfg(target_os = "linux")]
type Input = tokio::net::unix::OwnedReadHalf;
#[cfg(target_os = "linux")]
type Output = tokio::net::unix::OwnedWriteHalf;
#[cfg(not(target_os = "linux"))]
type Input = tokio::io::ReadHalf<Stream>;
#[cfg(not(target_os = "linux"))]
type Output = tokio::io::WriteHalf<Stream>;

/// Optional process custody relayed between the already authenticated I1 peers.
#[derive(Default)]
pub struct Witness {
    #[cfg(target_os = "linux")]
    handle: Option<std::os::fd::OwnedFd>,
}

impl Witness {
    #[cfg(target_os = "linux")]
    pub fn from_peer(peer: &endpoint::NativePeer) -> Result<Self> {
        Ok(Self {
            handle: Some(peer.duplicate_pidfd()?),
        })
    }

    #[cfg(target_os = "linux")]
    pub fn into_peer(self, pid: u32) -> Result<endpoint::NativePeer> {
        let handle = self
            .handle
            .ok_or(airk_process::unix_peer::SocketPeerProofUnavailable)?;
        endpoint::NativePeer::from_relayed_pidfd(pid, handle)
    }

    pub fn check_empty(&self) -> Result<()> {
        #[cfg(target_os = "linux")]
        ensure!(self.handle.is_none(), "unexpected recording pidfd");
        Ok(())
    }
}

pub struct Channel {
    output: Output,
    incoming: mpsc::Receiver<(Box<RawValue>, Witness)>,
    reader: tokio::task::JoinHandle<()>,
}

impl Channel {
    pub fn new(stream: Stream) -> Self {
        #[cfg(target_os = "linux")]
        let (mut input, output) = stream.into_split();
        #[cfg(not(target_os = "linux"))]
        let (mut input, output) = tokio::io::split(stream);
        let (tx, incoming) = mpsc::channel(8);
        let reader = tokio::spawn(async move {
            while let Ok(Some(frame)) = read(&mut input).await {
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
    pub async fn first(&mut self) -> Result<Option<(Opening, Witness)>> {
        let Some((value, witness)) = self.incoming.recv().await else {
            return Ok(None);
        };
        Ok(Some((decode_opening(&value)?, witness)))
    }

    pub async fn next(&mut self) -> Result<Option<Frame>> {
        let Some((frame, witness)) = self.next_with_witness().await? else {
            return Ok(None);
        };
        witness.check_empty()?;
        Ok(Some(frame))
    }

    pub async fn next_with_witness(&mut self) -> Result<Option<(Frame, Witness)>> {
        let Some((value, witness)) = self.incoming.recv().await else {
            return Ok(None);
        };
        let frame: Frame = serde_json::from_str(value.get())?;
        let id = match &frame {
            Frame::Request(value) => value.id,
            Frame::Reply(value) => value.id,
        };
        ensure!(id.as_bytes() != &[0; 16], "invalid recording frame ID");
        Ok(Some((frame, witness)))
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
        self.exchange_with_witness(
            id,
            request,
            Witness::default(),
            deadline,
            |request, witness| {
                witness.check_empty()?;
                Ok(on_request(request))
            },
        )
        .await
    }

    pub async fn exchange_with_witness(
        &mut self,
        id: Incarnation,
        request: Request,
        witness: Witness,
        deadline: Duration,
        mut on_request: impl FnMut(Request, Witness) -> Result<Reply>,
    ) -> Result<Reply> {
        tokio::time::timeout(deadline, async {
            let request = RequestFrame::new(id, request);
            #[cfg(target_os = "linux")]
            if let Some(handle) = witness.handle {
                pidfd::write(&mut self.output, &request, &handle).await?;
            } else {
                self.write(&request).await?;
            }
            #[cfg(not(target_os = "linux"))]
            {
                witness.check_empty()?;
                self.write(&request).await?;
            }
            while let Some((frame, witness)) = self.next_with_witness().await? {
                match frame {
                    Frame::Reply(received) => {
                        witness.check_empty()?;
                        ensure!(received.id == id, "unexpected recording reply ID");
                        return Ok(received.reply);
                    }
                    Frame::Request(request) => {
                        let reply = on_request(request.request, witness)?;
                        self.write(&ReplyFrame::new(request.id, reply)).await?;
                    }
                }
            }
            anyhow::bail!("recording peer disconnected")
        })
        .await?
    }
}

#[cfg(target_os = "linux")]
async fn read(input: &mut Input) -> Result<Option<(Box<RawValue>, Witness)>> {
    tokio::time::timeout(Duration::from_secs(3600), pidfd::read(input)).await?
}

#[cfg(not(target_os = "linux"))]
async fn read(input: &mut Input) -> Result<Option<(Box<RawValue>, Witness)>> {
    Ok(
        endpoint::read_message_limited(input, Duration::from_secs(3600), MAX_FRAME_BYTES)
            .await?
            .map(|frame| (frame, Witness::default())),
    )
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

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn pid_reuse_recording_frame_relays_only_its_retained_witness() -> Result<()> {
        use std::process::{Command, Stdio};
        use tokio::net::UnixStream;
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let peer = endpoint::NativePeer::from_child(&mut child)?;
        let (sender, receiver) = UnixStream::pair()?;
        let mut client = Channel::new(sender);
        let mut host = Channel::new(receiver);
        let id = Incarnation::from_bytes([3; 16]);
        let (reply, relayed) = tokio::try_join!(
            client.exchange_with_witness(
                id,
                Request::Open {
                    expected_instance: id,
                    owner_generation: id,
                    launcher_pid: peer.pid(),
                    launcher_creation_filetime: super::super::FileTime::LINUX_PIDFD,
                },
                Witness::from_peer(&peer)?,
                Duration::from_secs(1),
                |_, _| unreachable!("unsolicited peer request"),
            ),
            async {
                let Some((Opening::Request(request), witness)) = host.first().await? else {
                    anyhow::bail!("recording opening missing");
                };
                ensure!(request.id == id, "recording request mismatch");
                host.write(&ReplyFrame::new(id, Reply::Opened {})).await?;
                witness.into_peer(peer.pid())
            },
        )?;
        assert_eq!(reply, Reply::Opened {});
        assert!(endpoint::same_live_peer(&peer, &relayed));
        drop(child.stdin.take());
        assert!(child.wait()?.success());
        assert_eq!(peer.pid(), relayed.pid());
        assert!(!endpoint::same_live_peer(&peer, &relayed));
        Ok(())
    }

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

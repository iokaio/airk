// SPDX-License-Identifier: Apache-2.0
//! Terminal peer of the existing private Workbench host stdio protocol.

use super::{ErrorLine, Incarnation, Outcome, Request, id, owner_error};
use crate::contract::{
    MAX_REQUEST_FRAME_BYTES, MAX_RESPONSE_FRAME_BYTES,
    workbench_owner::{WorkbenchOwnerKind, WorkbenchOwnerOutputFrame, WorkbenchOwnerRequestFrame},
};
use airk_ipc::frame::{read_frame_limited, write_frame_limited};
use serde_json::value::to_raw_value;
use std::{
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, SyncSender, sync_channel},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Threading::CREATE_NEW_PROCESS_GROUP;

const ROUND_TRIP: Duration = Duration::from_secs(5);

pub(super) struct Owner {
    _child: Option<Child>,
    requests: Option<SyncSender<WorkbenchOwnerRequestFrame>>,
    replies: Receiver<WorkbenchOwnerOutputFrame>,
    pub owner_id: Incarnation,
    renew_at: Instant,
}

impl Owner {
    #[cfg(test)]
    pub(super) fn fixture(owner_id: Incarnation, renew_at: Instant) -> Self {
        let (_, replies) = sync_channel(1);
        Self {
            _child: None,
            requests: None,
            replies,
            owner_id,
            renew_at,
        }
    }

    pub fn open() -> Result<Self, ErrorLine> {
        let executable = std::env::current_exe().map_err(|_| owner_lost())?;
        let mut child = Command::new(executable)
            .args(["workbench", "open"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NEW_PROCESS_GROUP)
            .spawn()
            .map_err(|_| owner_lost())?;
        let mut to_host = child.stdin.take().ok_or_else(owner_lost)?;
        let mut from_host = child.stdout.take().ok_or_else(owner_lost)?;
        let (requests, writer) = sync_channel(1);
        let (reader, replies) = sync_channel(16);
        thread::Builder::new()
            .name("workbench-terminal-owner-write".into())
            .spawn(move || {
                for request in writer {
                    if write_frame_limited(&mut to_host, &request, MAX_REQUEST_FRAME_BYTES).is_err()
                    {
                        break;
                    }
                }
            })
            .map_err(|_| owner_lost())?;
        thread::Builder::new()
            .name("workbench-terminal-owner-read".into())
            .spawn(move || {
                while let Ok(Some(frame)) =
                    read_frame_limited(&mut from_host, MAX_RESPONSE_FRAME_BYTES)
                {
                    if reader.send(frame).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| owner_lost())?;
        let mut owner = Self {
            _child: Some(child),
            requests: Some(requests),
            replies,
            owner_id: Incarnation::from_bytes([0; 16]),
            renew_at: Instant::now(),
        };
        let Outcome::Hello {
            protocol: 1,
            owner_id,
            lease_ms: 30_000,
        } = owner.exchange(Request::Hello {
            protocol: 1,
            owner_kind: WorkbenchOwnerKind::TerminalConsole,
        })?
        else {
            return Err(owner_lost());
        };
        owner.owner_id = owner_id;
        owner.schedule_renew();
        Ok(owner)
    }

    pub fn exchange(&mut self, request: Request) -> Result<Outcome, ErrorLine> {
        let id = id()?;
        let request = to_raw_value(&request).map_err(|_| owner_lost())?;
        let sent = self.requests.as_ref().is_some_and(|writer| {
            writer
                .try_send(WorkbenchOwnerRequestFrame { id, request })
                .is_ok()
        });
        if sent {
            let deadline = Instant::now() + ROUND_TRIP;
            while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
                match self.replies.recv_timeout(remaining) {
                    // The active turn renders the canonical cursor replay.
                    Ok(WorkbenchOwnerOutputFrame::Event(_)) => {}
                    Ok(WorkbenchOwnerOutputFrame::Reply(reply)) if reply.id == id => {
                        return match reply.outcome {
                            Outcome::Refused { code, retryable } => {
                                let mut error = owner_error(
                                    &code,
                                    crate::workbench::owner_refusal_message(&code),
                                );
                                error.retryable = retryable;
                                Err(error)
                            }
                            outcome => Ok(outcome),
                        };
                    }
                    _ => break,
                }
            }
        }
        self.requests.take();
        Err(owner_lost())
    }

    pub fn renew(&mut self) -> Result<(), ErrorLine> {
        if Instant::now() >= self.renew_at {
            match self.exchange(Request::RenewOwner {})? {
                Outcome::OwnerRenewed { lease_ms: 30_000 } => self.schedule_renew(),
                _ => return Err(owner_lost()),
            }
        }
        Ok(())
    }

    pub fn close(&mut self) {
        if self.requests.is_some() {
            let _ = self.exchange(Request::CloseOwner {});
            self.requests.take();
        }
    }

    fn schedule_renew(&mut self) {
        self.renew_at = Instant::now() + Duration::from_secs(8);
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.close();
    }
}

pub(super) fn owner_lost() -> ErrorLine {
    owner_error(
        "workbench_terminal_owner_lost",
        "The verified terminal owner channel closed.",
    )
}

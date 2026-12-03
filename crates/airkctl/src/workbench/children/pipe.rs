// SPDX-License-Identifier: Apache-2.0
//! Private, terminating native connection between the coordinator leaf and its host.
use crate::contract::{
    MAX_BUFFERED_EVENT_BYTES, MAX_INVOKE_DEADLINE_MS, MAX_REQUEST_FRAME_BYTES,
    workbench_agent::{WorkbenchAgentReplyFrame, WorkbenchAgentRequestFrame},
};
use airk_ipc::endpoint::{
    self, Listener, WindowsPipePeer, read_message_limited, write_message_limited,
};
use airk_process::child_job::ChildJob;
use anyhow::{Result, ensure};
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, watch};
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::Threading::{GetCurrentProcess, GetProcessTimes},
};

pub(in crate::workbench) const LOCATOR: &str = "AIRK_WORKBENCH_CHILD_PIPE";
const CHILD_PIPE_PREFIX: &str = r"\\.\pipe\airk-1.4-wb-child-";
const WIRE_LIMIT: usize = MAX_BUFFERED_EVENT_BYTES + MAX_REQUEST_FRAME_BYTES;
const IO_LIMIT: Duration = Duration::from_secs(2);
const CALL_LIMIT: Duration = Duration::from_millis(MAX_INVOKE_DEADLINE_MS + 2_000);

pub(in crate::workbench) struct Call {
    pub peer: WindowsPipePeer,
    pub received_at: Instant,
    pub request: WorkbenchAgentRequestFrame,
    pub answer: oneshot::Sender<WorkbenchAgentReplyFrame>,
}

pub(in crate::workbench) struct Gate {
    pub locator: String,
    pub calls: mpsc::Receiver<Call>,
    _shutdown: watch::Sender<()>,
}

impl Gate {
    pub fn bind(job: Arc<ChildJob>) -> Result<Self> {
        let random = super::super::protocol::new_id().map_err(anyhow::Error::msg)?;
        let address = format!("{CHILD_PIPE_PREFIX}{random}");
        let locator = format!("{}:{}:{address}", std::process::id(), creation_time()?);
        let (sender, calls) = mpsc::sync_channel(1);
        let (shutdown, mut stopped) = watch::channel(());
        let (ready, ready_rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("workbench-child-pipe".into())
            .spawn(move || {
                let run = async move {
                    let mut listener = Listener::bind(&address)?;
                    ready.send(())?;
                    loop {
                        let (mut stream, peer) = match listener.accept_attested().await {
                            Ok(accepted) => accepted,
                            Err(error) if error.is::<endpoint::PeerRejected>() => continue,
                            Err(error) => return Err::<(), _>(error),
                        };
                        if !job.contains_live_process(peer.process_handle()) {
                            continue;
                        }
                        let Ok(Some(request)) =
                            read_message_limited(&mut stream, IO_LIMIT, MAX_REQUEST_FRAME_BYTES)
                                .await
                        else {
                            continue;
                        };
                        if !job.contains_live_process(peer.process_handle()) {
                            continue;
                        }
                        let received_at = Instant::now();
                        let (answer, response) = oneshot::channel();
                        if sender
                            .try_send(Call {
                                peer,
                                received_at,
                                request,
                                answer,
                            })
                            .is_err()
                        {
                            continue;
                        }
                        if let Ok(Ok(reply)) = tokio::time::timeout(CALL_LIMIT, response).await {
                            let _ =
                                write_message_limited(&mut stream, &reply, IO_LIMIT, WIRE_LIMIT)
                                    .await;
                        }
                    }
                };
                if let Ok(runtime) = runtime() {
                    runtime.block_on(async move {
                        tokio::select! {
                            _ = run => {},
                            _ = stopped.changed() => {},
                        }
                    });
                }
            })?;
        ready_rx.recv_timeout(IO_LIMIT)?;
        Ok(Self {
            locator,
            calls,
            _shutdown: shutdown,
        })
    }
}

fn creation_time() -> Result<u64> {
    let mut creation = FILETIME::default();
    let mut exit = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: the current-process pseudo-handle is live and the outputs are writable.
    ensure!(
        unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut creation,
                &mut exit,
                &mut kernel,
                &mut user,
            )
        } != 0,
        "Workbench host process identity unavailable"
    );
    Ok((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
}

pub(super) fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

pub(super) fn locator() -> Option<String> {
    std::env::var(LOCATOR)
        .ok()
        .filter(|value| value.len() <= 160)
}

pub(super) fn invoke(
    runtime: &tokio::runtime::Runtime,
    locator: &str,
    request: &WorkbenchAgentRequestFrame,
) -> Result<WorkbenchAgentReplyFrame> {
    let mut parts = locator.splitn(3, ':');
    let pid: u32 = parts.next().unwrap_or_default().parse()?;
    let created: u64 = parts.next().unwrap_or_default().parse()?;
    let address = parts.next().unwrap_or_default();
    ensure!(
        address.starts_with(CHILD_PIPE_PREFIX),
        "invalid Workbench child pipe endpoint"
    );
    runtime.block_on(async {
        let mut stream = endpoint::connect(address).await?;
        let peer = stream.server_peer()?;
        ensure!(
            peer.pid() == pid && peer.created_filetime() == created && peer.is_live(),
            "Workbench host proof unavailable"
        );
        write_message_limited(&mut stream, request, IO_LIMIT, MAX_REQUEST_FRAME_BYTES).await?;
        let reply: WorkbenchAgentReplyFrame =
            read_message_limited(&mut stream, CALL_LIMIT, WIRE_LIMIT)
                .await?
                .ok_or_else(|| anyhow::anyhow!("Workbench child authority ended"))?;
        ensure!(
            reply.id == request.id && reply.protocol == request.protocol,
            "Workbench child reply binding mismatch"
        );
        Ok(reply)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::workbench_agent::{WORKBENCH_AGENT_PROTOCOL, WorkbenchAgentRequest};

    use std::{
        collections::BTreeMap,
        io::{Read, Write},
    };

    fn list_request() -> WorkbenchAgentRequestFrame {
        WorkbenchAgentRequestFrame {
            protocol: WORKBENCH_AGENT_PROTOCOL,
            id: airk_core::identity::Incarnation::from_bytes([5; 16]),
            request: WorkbenchAgentRequest::List {},
        }
    }

    #[test]
    fn child_mcp_locator_does_not_authorize_same_account_outside_the_leaf() -> Result<()> {
        let leaf = Arc::new(ChildJob::unassigned()?);
        let gate = Gate::bind(leaf)?;
        let runtime = runtime()?;
        assert!(invoke(&runtime, &gate.locator, &list_request()).is_err());
        assert!(gate.calls.try_recv().is_err());
        Ok(())
    }

    #[test]
    fn child_mcp_rejects_non_child_pipe_prefix() -> Result<()> {
        let error = invoke(
            &runtime()?,
            r"123:456:\\.\pipe\airk-1.4-control-fixture",
            &list_request(),
        )
        .err()
        .expect("the child client must reject other pipe roles before connecting");
        assert_eq!(error.to_string(), "invalid Workbench child pipe endpoint");
        Ok(())
    }

    #[test]
    #[ignore = "launched inside the sibling child leaf"]
    fn sibling_locator_fixture() -> Result<()> {
        std::io::stdin().read_exact(&mut [0])?;
        let copied = locator().expect("fixture copied the coordinator locator");
        assert!(invoke(&runtime()?, &copied, &list_request()).is_err());
        println!("sibling locator refused");
        Ok(())
    }

    #[test]
    fn child_mcp_rejects_a_copied_locator_from_a_sibling_leaf() -> Result<()> {
        let outer = ChildJob::unassigned()?;
        let coordinator = Arc::new(ChildJob::unassigned()?);
        let sibling = ChildJob::unassigned()?;
        let gate = Gate::bind(coordinator.clone())?;
        let args = [
            "--ignored",
            "--exact",
            "workbench::children::pipe::tests::sibling_locator_fixture",
            "--nocapture",
        ]
        .map(str::to_owned);
        let mut process = sibling.spawn_guarded_nested_command(
            &outer,
            &std::env::current_exe()?,
            &args,
            &std::env::temp_dir().canonicalize()?,
            &BTreeMap::from([(LOCATOR.into(), gate.locator.clone())]),
        )?;
        assert!(process.assigned_to(&outer)?);
        assert!(process.assigned_to(&sibling)?);
        assert!(!process.assigned_to(&coordinator)?);
        process.stdin.take().unwrap().write_all(&[1])?;
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = process.try_wait()? {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "sibling pipe refusal did not complete"
            );
            std::thread::yield_now();
        };
        assert!(status.success());
        let mut stdout = String::new();
        process.stdout.take().unwrap().read_to_string(&mut stdout)?;
        assert!(stdout.contains("sibling locator refused"));
        assert!(gate.calls.try_recv().is_err());
        Ok(())
    }
}

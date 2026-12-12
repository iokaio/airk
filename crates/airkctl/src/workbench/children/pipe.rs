// SPDX-License-Identifier: Apache-2.0
//! Private, terminating native connection between the coordinator leaf and its host.
use crate::contract::{
    MAX_BUFFERED_EVENT_BYTES, MAX_INVOKE_DEADLINE_MS, MAX_REQUEST_FRAME_BYTES,
    workbench_agent::{WorkbenchAgentReplyFrame, WorkbenchAgentRequestFrame},
};
use crate::workbench::native::{ChildJob, member};
use airk_ipc::endpoint::{self, Listener, NativePeer, read_message_limited, write_message_limited};
use anyhow::{Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    future::Future,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
use tokio::sync::{oneshot, watch};
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::FILETIME,
    System::Threading::{GetCurrentProcess, GetProcessTimes},
};

pub(in crate::workbench) const LOCATOR: &str = "AIRK_WORKBENCH_CHILD_PIPE";
#[cfg(windows)]
const CHILD_PIPE_PREFIX: &str = r"\\.\pipe\airk-1.4-wb-child-";
const WIRE_LIMIT: usize = MAX_BUFFERED_EVENT_BYTES + MAX_REQUEST_FRAME_BYTES;
const IO_LIMIT: Duration = Duration::from_secs(2);
const CALL_LIMIT: Duration = Duration::from_millis(MAX_INVOKE_DEADLINE_MS + 2_000);

pub(in crate::workbench) struct Call {
    pub peer: Arc<NativePeer>,
    pub received_at: Instant,
    pub request: WorkbenchAgentRequestFrame,
    pub answer: oneshot::Sender<WorkbenchAgentReplyFrame>,
}

pub(in crate::workbench) struct Gate {
    pub locator: String,
    pub calls: mpsc::Receiver<Call>,
    _endpoint: ToolEndpoint,
}

impl Gate {
    pub fn bind(job: Arc<ChildJob>) -> Result<Self> {
        let (sender, calls) = mpsc::sync_channel(1);
        let endpoint = ToolEndpoint::bind(job, move |peer, request| {
            let (answer, response) = oneshot::channel();
            let queued = sender
                .try_send(Call {
                    peer,
                    received_at: Instant::now(),
                    request,
                    answer,
                })
                .is_ok();
            async move { if queued { response.await.ok() } else { None } }
        })?;
        Ok(Self {
            locator: endpoint.locator.clone(),
            calls,
            _endpoint: endpoint,
        })
    }
}

pub(in crate::workbench) struct ToolEndpoint {
    pub locator: String,
    _shutdown: watch::Sender<()>,
}

impl ToolEndpoint {
    pub fn bind<R, S, F, Task>(job: Arc<ChildJob>, handle: F) -> Result<Self>
    where
        R: DeserializeOwned + Send + 'static,
        S: Serialize + Send + 'static,
        F: FnMut(Arc<NativePeer>, R) -> Task + Send + 'static,
        Task: Future<Output = Option<S>> + Send,
    {
        Self::bind_until(job, std::future::pending(), handle)
    }

    pub fn bind_until<R, S, F, Task>(
        job: Arc<ChildJob>,
        authority_closed: impl Future<Output = ()> + Send + 'static,
        mut handle: F,
    ) -> Result<Self>
    where
        R: DeserializeOwned + Send + 'static,
        S: Serialize + Send + 'static,
        F: FnMut(Arc<NativePeer>, R) -> Task + Send + 'static,
        Task: Future<Output = Option<S>> + Send,
    {
        let (address, _directory) = address()?;
        let locator = format!("{}:{}:{address}", std::process::id(), creation_time()?);
        let (shutdown, mut stopped) = watch::channel(());
        let (ready, ready_rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("workbench-child-pipe".into())
            .spawn(move || {
                let run = async move {
                    #[cfg(any(target_os = "linux", target_os = "macos"))]
                    let _directory = _directory;
                    let mut listener = Listener::bind(&address)?;
                    ready.send(())?;
                    loop {
                        let (mut stream, peer) = match listener.accept_attested().await {
                            Ok(accepted) => accepted,
                            Err(error) if error.is::<endpoint::PeerRejected>() => continue,
                            Err(error) => return Err::<(), _>(error),
                        };
                        if !member(&job, &peer) {
                            continue;
                        }
                        let Ok(Some(request)) =
                            read_message_limited(&mut stream, IO_LIMIT, MAX_REQUEST_FRAME_BYTES)
                                .await
                        else {
                            continue;
                        };
                        if !member(&job, &peer) {
                            continue;
                        }
                        let peer = Arc::new(peer);
                        if let Ok(Some(reply)) =
                            tokio::time::timeout(CALL_LIMIT, handle(peer.clone(), request)).await
                            && member(&job, &peer)
                        {
                            let _ =
                                write_message_limited(&mut stream, &reply, IO_LIMIT, WIRE_LIMIT)
                                    .await;
                        }
                    }
                };
                if let Ok(runtime) = runtime() {
                    runtime.block_on(async move {
                        tokio::select! {
                            biased;
                            _ = stopped.changed() => {},
                            _ = authority_closed => {},
                            _ = run => {},
                        }
                    });
                }
            })?;
        ready_rx.recv_timeout(IO_LIMIT)?;
        Ok(Self {
            locator,
            _shutdown: shutdown,
        })
    }
}

#[cfg(windows)]
fn address() -> Result<(String, ())> {
    let random = super::super::protocol::new_id().map_err(anyhow::Error::msg)?;
    Ok((format!("{CHILD_PIPE_PREFIX}{random}"), ()))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn address() -> Result<(String, tempfile::TempDir)> {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::Builder::new()
        .prefix("airk-wb-")
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let path = directory.path().join("children.sock");
    let address = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("invalid child socket path"))?;
    Ok((address.to_owned(), directory))
}

#[cfg(windows)]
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

#[cfg(target_os = "macos")]
fn creation_time() -> Result<u64> {
    Ok(NativePeer::open(std::process::id())?.birth())
}

#[cfg(target_os = "linux")]
fn creation_time() -> Result<u64> {
    // Keep the locator format shared with the other platforms. Linux does
    // not use the legacy creation field to authenticate the host.
    Ok(0)
}

#[cfg(any(windows, target_os = "macos"))]
fn host_matches(peer: &NativePeer, pid: u32, creation: u64) -> bool {
    peer.pid() == pid && endpoint::peer_birth(peer) == creation && peer.is_live()
}

#[cfg(target_os = "linux")]
fn host_matches(peer: &NativePeer, pid: u32, creation: u64) -> bool {
    creation == 0
        && peer.pid() == pid
        && std::env::current_exe()
            .and_then(|path| path.canonicalize())
            .ok()
            .zip(peer.image_path().canonicalize().ok())
            .is_some_and(|(expected, actual)| expected == actual)
        && peer.is_live_ancestor()
}

fn valid_address(address: &str) -> bool {
    #[cfg(windows)]
    return address.starts_with(CHILD_PIPE_PREFIX);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let Some(path) = address.strip_prefix("/tmp/airk-wb-") else {
            return false;
        };
        let Some(name) = path.strip_suffix("/children.sock") else {
            return false;
        };
        !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric())
    }
}

pub(in crate::workbench) fn runtime() -> Result<tokio::runtime::Runtime> {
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
    let reply: WorkbenchAgentReplyFrame = invoke_tool(runtime, locator, request)?;
    ensure!(
        reply.id == request.id && reply.protocol == request.protocol,
        "Workbench child reply binding mismatch"
    );
    Ok(reply)
}

pub(in crate::workbench) fn invoke_tool<R: Serialize, S: DeserializeOwned>(
    runtime: &tokio::runtime::Runtime,
    locator: &str,
    request: &R,
) -> Result<S> {
    let mut parts = locator.splitn(3, ':');
    let pid: u32 = parts.next().unwrap_or_default().parse()?;
    let created: u64 = parts.next().unwrap_or_default().parse()?;
    let address = parts.next().unwrap_or_default();
    ensure!(
        valid_address(address),
        "invalid Workbench child pipe endpoint"
    );
    runtime.block_on(async {
        let mut stream = endpoint::connect(address).await?;
        let peer = endpoint::server_peer(&stream)?;
        ensure!(
            host_matches(&peer, pid, created),
            "Workbench host proof unavailable"
        );
        write_message_limited(&mut stream, request, IO_LIMIT, MAX_REQUEST_FRAME_BYTES).await?;
        let reply = read_message_limited(&mut stream, CALL_LIMIT, WIRE_LIMIT)
            .await?
            .ok_or_else(|| anyhow::anyhow!("Workbench child authority ended"))?;
        ensure!(peer.is_live(), "Workbench host proof expired");
        Ok(reply)
    })
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::*;
    use std::{
        os::{fd::OwnedFd, unix::net::UnixStream},
        process::{Command, Stdio},
    };

    #[test]
    fn pid_reuse_children_requires_a_live_ancestor() -> Result<()> {
        let (_parent, inherited) = UnixStream::pair()?;
        let input: OwnedFd = inherited.into();
        let report = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                concat!(module_path!(), "::pid_custody_fixture")
                    .split_once("::")
                    .unwrap()
                    .1,
                "--ignored",
            ])
            .stdin(Stdio::from(input))
            .output()?;
        ensure!(
            report.status.success(),
            "child fixture: {}",
            String::from_utf8_lossy(&report.stdout)
        );
        ensure!(
            String::from_utf8_lossy(&report.stdout).contains("1 passed"),
            "child fixture did not run"
        );
        let mut child = Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        let stale = NativePeer::from_child(&mut child)?;
        let reused = stale.pid();
        drop(child.stdin.take());
        assert!(child.wait()?.success());
        assert!(!host_matches(&stale, reused, 0));
        Ok(())
    }

    #[test]
    #[ignore = "launches with an independently attested stdio parent"]
    fn pid_custody_fixture() -> Result<()> {
        let parent = NativePeer::from_inherited_parent(&std::io::stdin())?;
        assert!(host_matches(&parent, parent.pid(), 0));
        assert!(!host_matches(&parent, parent.pid() + 1, 0));
        Ok(())
    }
}

#[cfg(all(test, windows))]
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

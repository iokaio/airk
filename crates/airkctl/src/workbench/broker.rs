// SPDX-License-Identifier: Apache-2.0
//! Native ownership of one Workbench host, its W4 grant, and recording authorization.
use crate::contract::{
    MAX_REQUEST_FRAME_BYTES, MAX_RESPONSE_FRAME_BYTES,
    workbench_admission::WorkbenchAdmissionControl,
    workbench_owner::{
        WorkbenchOwnerKind, WorkbenchOwnerOutcome as Outcome, WorkbenchOwnerReply,
        WorkbenchOwnerRequest as Request, WorkbenchOwnerRequestFrame,
    },
};
use airk_core::{
    combined_reads::SelectedScopeObservation,
    identity::{Incarnation, Sha256Digest},
    scoped_reads::SelectionOwnerKind,
    service::{WindowLease, WindowScopeSelection},
    workbench_packet::{TurnOutcome, TurnRequest},
};
use airk_ipc::{
    frame::{read_frame_limited, write_frame_limited},
    workbench_recording::{self as wire, Authorization},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

mod terminal;
#[cfg(test)]
mod tests;
pub use terminal::TerminalWorkbenchOwner;

const DEADLINE: Duration = Duration::from_secs(4);
const MAX_CLICKS: usize = 64;
const MISMATCH: &str = "workbench_packet_binding_mismatch";
const LOST: &str = "workbench_owner_closed";
type Key = (Incarnation, Incarnation);

pub(crate) struct WindowAuthority<'a> {
    pub instance: Incarnation,
    pub window_id: Incarnation,
    pub lease: &'a WindowLease,
    pub epoch: u64,
    pub generation: u64,
    pub scope: Option<&'a GrantedScope>,
    pub root: Option<&'a Path>,
}

#[derive(Clone)]
pub(crate) struct GrantedScope {
    pub selection: WindowScopeSelection,
    pub identity: Sha256Digest,
}

impl GrantedScope {
    fn matches(&self, observation: &SelectedScopeObservation) -> bool {
        fn same_set<T: Copy + Ord>(a: &[T], b: &[T]) -> bool {
            a.len() == b.len()
                && a.iter().copied().collect::<BTreeSet<_>>() == b.iter().copied().collect()
        }
        observation.selection.owner == SelectionOwnerKind::Window
            && observation.selection.scope_identity == self.identity
            && observation.selection.catalog_revision == self.selection.expected_catalog_revision
            && same_set(&observation.index_ids, &self.selection.index_ids)
            && same_set(&observation.project_ids, &self.selection.project_ids)
    }
}

#[derive(Default)]
pub(crate) struct Broker {
    host: Option<Host>,
    owner: Option<Incarnation>,
    epoch: Option<u64>,
    generation: u64,
    prepared: BTreeMap<Incarnation, Preview>,
    held: BTreeMap<Key, Packet>,
    spent: BTreeSet<Key>,
    #[cfg(test)]
    fixture: Option<Fixture>,
}

struct Preview {
    packet: Packet,
    scope: SelectedScopeObservation,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Packet {
    id: Incarnation,
    sha256: Sha256Digest,
    scope: Sha256Digest,
}

impl From<&TurnRequest> for Packet {
    fn from(request: &TurnRequest) -> Self {
        Self {
            id: request.packet_id(),
            sha256: request.packet_sha256(),
            scope: request.read_scope_id(),
        }
    }
}

impl Broker {
    pub fn request(
        &mut self,
        authority: &WindowAuthority<'_>,
        kind: WorkbenchOwnerKind,
        request: Request,
        current: impl Fn() -> bool,
    ) -> Outcome {
        let result = self.process(authority, kind, request, &current);
        result.unwrap_or_else(refused)
    }

    fn process(
        &mut self,
        authority: &WindowAuthority<'_>,
        kind: WorkbenchOwnerKind,
        request: Request,
        current: &impl Fn() -> bool,
    ) -> Result<Outcome, &'static str> {
        if !current() {
            return Err(LOST);
        }
        if self.epoch != Some(authority.epoch) {
            self.close();
            self.epoch = Some(authority.epoch);
        }
        let deadline = Instant::now() + DEADLINE;
        if self.generation != authority.generation {
            self.invalidate(deadline)?;
            self.generation = authority.generation;
        }
        match request {
            Request::Hello {
                protocol: 1,
                owner_kind,
            } if owner_kind == kind && self.host.is_none() => {
                let mut host = Host::launch(kind).map_err(|_| "workbench_owner_unverified")?;
                let hello = host
                    .exchange(
                        Request::Hello {
                            protocol: 1,
                            owner_kind: kind,
                        },
                        deadline,
                    )
                    .map_err(|_| LOST)?;
                if let Outcome::Hello {
                    protocol: 1,
                    owner_id,
                    ..
                } = &hello
                {
                    self.owner = Some(*owner_id);
                    self.host = Some(host);
                }
                Ok(hello)
            }
            Request::Hello { .. } => Err("workbench_protocol_mismatch"),
            Request::PrepareTurn(request) => {
                let conversation = request.conversation_id;
                self.prepared.remove(&conversation);
                if !authority
                    .scope
                    .is_some_and(|grant| grant.matches(&request.captured_scope))
                {
                    self.revoke(conversation, deadline)?;
                    return Err(MISMATCH);
                }
                let scope = request.captured_scope.clone();
                let outcome = self.relay(Request::PrepareTurn(request), deadline)?;
                if let Outcome::TurnPrepared { result, .. } = &outcome
                    && let TurnOutcome::Ready { request, .. } = &result.outcome
                {
                    self.prepared.insert(
                        conversation,
                        Preview {
                            packet: Packet::from(request.as_ref()),
                            scope,
                        },
                    );
                }
                Ok(outcome)
            }
            Request::WorkbenchAdmissionClaim(control) => match *control {
                WorkbenchAdmissionControl::Prepared {
                    conversation_id,
                    click_id,
                    packet_id,
                    current_scope,
                } => {
                    let key = (conversation_id, click_id);
                    let owner = self.owner.ok_or(LOST)?;
                    let preview = self
                        .prepared
                        .get(&conversation_id)
                        .filter(|preview| {
                            preview.packet.id == packet_id && preview.scope == *current_scope
                        })
                        .ok_or(MISMATCH)?;
                    if !authority
                        .scope
                        .is_some_and(|grant| grant.matches(&current_scope))
                        || self.spent.contains(&key)
                    {
                        return Err(MISMATCH);
                    }
                    if self.spent.len() >= MAX_CLICKS {
                        return Err("workbench_admission_capacity");
                    }
                    let coordinates = prepared_authorization(key, preview.packet)?;
                    let packet = preview.packet;
                    self.spent.insert(key);
                    self.prepared.remove(&conversation_id);
                    let held = self.relay(
                        Request::WorkbenchAdmissionClaim(Box::new(
                            WorkbenchAdmissionControl::Prepared {
                                conversation_id,
                                click_id,
                                packet_id,
                                current_scope,
                            },
                        )),
                        deadline,
                    )?;
                    if matches!(held, Outcome::WorkbenchAdmissionHeld {}) {
                        self.authorize(authority, owner, coordinates, deadline);
                        if !current() {
                            self.close();
                            return Err(LOST);
                        }
                        self.held.insert(key, packet);
                    }
                    Ok(held)
                }
                WorkbenchAdmissionControl::ScopeChanged {
                    owner_generation,
                    conversation_id,
                } if Some(owner_generation) == self.owner => {
                    self.revoke(conversation_id, deadline)?;
                    Ok(Outcome::WorkbenchAdmissionRevoked {})
                }
                _ => Err("workbench_owner_unverified"),
            },
            Request::Send(request) => {
                let key = (request.conversation_id, request.click_id);
                let expected = self.held.remove(&key).ok_or(MISMATCH)?;
                let packet: TurnRequest =
                    serde_json::from_str(request.packet.get()).map_err(|_| MISMATCH)?;
                if Packet::from(&packet) != expected
                    || !authority
                        .scope
                        .is_some_and(|grant| grant.identity == expected.scope)
                    || !current()
                {
                    self.revoke(key.0, deadline)?;
                    return Err(MISMATCH);
                }
                self.relay(Request::Send(request), deadline)
            }
            Request::CloseOwner {} => {
                let reply = self.relay(Request::CloseOwner {}, deadline);
                self.close();
                reply
            }
            request => self.relay(request, deadline),
        }
    }

    fn authorize(
        &mut self,
        authority: &WindowAuthority<'_>,
        owner: Incarnation,
        coordinates: Authorization,
        deadline: Instant,
    ) {
        #[cfg(test)]
        if let Some(fixture) = self.fixture.as_mut() {
            return (fixture.authorize)(authority, owner, coordinates);
        }
        authorize(authority, owner, coordinates, deadline);
    }

    fn revoke(&mut self, conversation: Incarnation, deadline: Instant) -> Result<(), &'static str> {
        self.prepared.remove(&conversation);
        self.held.retain(|(id, _), _| *id != conversation);
        if let Some(owner_generation) = self.owner {
            self.relay(
                Request::WorkbenchAdmissionClaim(Box::new(
                    WorkbenchAdmissionControl::ScopeChanged {
                        owner_generation,
                        conversation_id: conversation,
                    },
                )),
                deadline,
            )?;
        }
        Ok(())
    }

    fn invalidate(&mut self, deadline: Instant) -> Result<(), &'static str> {
        let conversations: BTreeSet<_> = self
            .prepared
            .keys()
            .copied()
            .chain(self.held.keys().map(|key| key.0))
            .collect();
        for conversation in conversations {
            self.revoke(conversation, deadline)?;
        }
        Ok(())
    }

    fn relay(&mut self, request: Request, deadline: Instant) -> Result<Outcome, &'static str> {
        #[cfg(test)]
        if let Some(fixture) = self.fixture.as_mut() {
            return (fixture.exchange)(request);
        }
        match self.host.as_mut().ok_or(LOST)?.exchange(request, deadline) {
            Ok(outcome) => Ok(outcome),
            Err(_) => {
                self.close();
                Err(LOST)
            }
        }
    }

    pub(crate) fn close(&mut self) {
        self.host.take();
        self.owner = None;
        self.prepared.clear();
        self.held.clear();
    }
}

fn prepared_authorization(key: Key, packet: Packet) -> Result<Authorization, &'static str> {
    Ok(Authorization::Prepared {
        conversation_id: key.0.try_into().map_err(|_| MISMATCH)?,
        click_id: key.1.try_into().map_err(|_| MISMATCH)?,
        packet_id: packet.id,
        packet_sha256: packet.sha256,
        read_scope_id: packet.scope,
    })
}

fn authorize(
    authority: &WindowAuthority<'_>,
    owner: Incarnation,
    authorization: Authorization,
    deadline: Instant,
) {
    let crate::install::Discovery::Verified(install) = crate::install::discover() else {
        return;
    };
    if authority.root.is_some_and(|root| {
        root.canonicalize().ok()
            != Path::new(&install.record.locations.state)
                .canonicalize()
                .ok()
    }) {
        return;
    }
    let Ok(id) = super::protocol::new_id() else {
        return;
    };
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return;
    };
    if let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        let _ = runtime.block_on(async {
            tokio::time::timeout(
                remaining,
                wire::authorize(
                    &install,
                    authority.instance,
                    authority.window_id,
                    authority.lease.clone(),
                    owner,
                    authorization,
                    id,
                ),
            )
            .await
        });
    }
}

pub(crate) fn refused(code: &str) -> Outcome {
    Outcome::Refused {
        code: code.into(),
        retryable: false,
    }
}

struct Host {
    child: Child,
    input: mpsc::SyncSender<WorkbenchOwnerRequestFrame>,
    output: mpsc::Receiver<WorkbenchOwnerReply>,
}

impl Host {
    fn launch(kind: WorkbenchOwnerKind) -> io::Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        if kind == WorkbenchOwnerKind::VscodePanel {
            command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        }
        let child = command
            .args(["workbench", "open"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (input, requests) = mpsc::sync_channel(1);
        let (replies, output) = mpsc::sync_channel(1);
        let mut host = Self {
            child,
            input,
            output,
        };
        let mut stdin = host
            .child
            .stdin
            .take()
            .ok_or_else(io::Error::last_os_error)?;
        let mut stdout = host
            .child
            .stdout
            .take()
            .ok_or_else(io::Error::last_os_error)?;
        std::thread::Builder::new()
            .name("workbench-broker-input".into())
            .spawn(move || {
                for request in requests {
                    if write_frame_limited(&mut stdin, &request, MAX_REQUEST_FRAME_BYTES).is_err() {
                        break;
                    }
                }
            })?;
        std::thread::Builder::new()
            .name("workbench-broker-output".into())
            .spawn(move || {
                while let Ok(Some(reply)) =
                    read_frame_limited(&mut stdout, MAX_RESPONSE_FRAME_BYTES)
                {
                    if replies.send(reply).is_err() {
                        break;
                    }
                }
            })?;
        Ok(host)
    }

    fn exchange(&mut self, request: Request, deadline: Instant) -> anyhow::Result<Outcome> {
        let id = super::protocol::new_id().map_err(anyhow::Error::msg)?;
        let request = serde_json::value::to_raw_value(&request)?;
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(|| anyhow::anyhow!("Workbench owner request expired"))?;
        self.input
            .try_send(WorkbenchOwnerRequestFrame { id, request })
            .map_err(|_| anyhow::anyhow!("Workbench owner input unavailable"))?;
        let reply = self.output.recv_timeout(remaining)?;
        anyhow::ensure!(reply.id == id, "Workbench owner reply identity changed");
        Ok(reply.outcome)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // This child alone owns all provider Job handles.
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
type IssueAuthorization = Box<dyn FnMut(&WindowAuthority<'_>, Incarnation, Authorization) + Send>;

#[cfg(test)]
struct Fixture {
    exchange: Box<dyn FnMut(Request) -> Result<Outcome, &'static str> + Send>,
    authorize: IssueAuthorization,
}

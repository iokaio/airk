// SPDX-License-Identifier: Apache-2.0
//! The host's private I1 client. Recording failure cannot resend vendor input.
use super::{
    claude::Link,
    protocol::{History, Receipt, new_id},
};
use crate::contract::workbench_admission::WorkbenchAdmissionClaim;
use airk_core::{
    identity::{Incarnation, Sha256Digest},
    workbench_records::{Client, WorkbenchId},
};
use airk_ipc::workbench_recording::{
    self as wire, Channel, Claim, Code, Commitment, FileTime, Frame, Reply, ReplyFrame, Request,
};
use airk_process::child_job::ChildJob;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    collections::BTreeMap,
    os::windows::io::AsHandle,
    sync::{Weak, mpsc as sync},
    time::Duration,
};
use tokio::sync::mpsc;

const LIMIT: Duration = Duration::from_millis(900);
type TurnKey = (WorkbenchId, WorkbenchId);

pub(super) struct Recorder(mpsc::Sender<Command>);

pub(super) struct RecordedTurn {
    pub session: WorkbenchId,
    pub client: Client,
    pub last_vendor: Option<(String, Option<String>)>,
    pub job_sent: bool,
}

enum Command {
    Stage(Claim, sync::SyncSender<()>),
    Register(
        Claim,
        Incarnation,
        wire::Admitted,
        sync::SyncSender<Option<WorkbenchId>>,
    ),
    Job(WorkbenchId, Weak<ChildJob>),
    Vendor(WorkbenchId, Client, String, Option<String>),
    Close(WorkbenchId),
}

struct State {
    notices: BTreeMap<TurnKey, (Incarnation, Incarnation)>,
    jobs: BTreeMap<WorkbenchId, (Incarnation, Weak<ChildJob>)>,
}

impl Recorder {
    pub fn start(generation: Incarnation, launcher: u32) -> Option<Self> {
        let owner = airk_process::client_owner::observe().ok()?;
        let handle = owner.windows_launcher(launcher)?;
        let creation = FileTime(airk_ipc::endpoint::process_creation_filetime(handle).ok()?);
        let (send, receive) = mpsc::channel(8);
        std::thread::Builder::new()
            .name("workbench-recording".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                let _ = runtime.block_on(run(generation, launcher, creation, receive));
            })
            .ok()?;
        Some(Self(send))
    }

    pub fn stage(&self, claim: Claim) {
        let (tx, rx) = sync::sync_channel(1);
        if self.0.try_send(Command::Stage(claim, tx)).is_ok() {
            let _ = rx.recv_timeout(LIMIT);
        }
    }

    pub fn register(
        &self,
        claim: Claim,
        receipt: &Receipt,
        cwd: &std::path::Path,
    ) -> Option<RecordedTurn> {
        let client = match receipt.adapter_id.as_str() {
            "claude" => Client::ClaudeCode,
            "codex" => Client::Codex,
            "copilot" => Client::Copilot,
            "grok" => Client::Grok,
            "antigravity" | "agy" => Client::Antigravity,
            _ => return None,
        };
        let expected_vendor_session_id = match &receipt.history {
            History::Fresh => None,
            History::Resume { vendor_session_id } => Some(vendor_session_id.clone()),
        };
        let admitted = wire::Admitted {
            client,
            working_directory: cwd.to_str()?.to_owned(),
            expected_vendor_session_id,
        };
        let (tx, rx) = sync::sync_channel(1);
        self.0
            .try_send(Command::Register(
                claim,
                receipt.process_owner_id,
                admitted,
                tx,
            ))
            .ok()?;
        let session = rx.recv_timeout(LIMIT).ok()??;
        Some(RecordedTurn {
            session,
            client,
            last_vendor: None,
            job_sent: false,
        })
    }

    pub fn observe(
        &self,
        recorded: &mut RecordedTurn,
        link: Option<&Link>,
        session: Option<&str>,
        turn: Option<&str>,
    ) {
        if !recorded.job_sent
            && let Some(link) = link
        {
            recorded.job_sent = self
                .0
                .try_send(Command::Job(recorded.session, link.job_observer()))
                .is_ok();
        }
        if let Some(session) = session
            && !recorded
                .last_vendor
                .as_ref()
                .is_some_and(|(prev, kind)| prev == session && kind.as_deref() == turn)
            && self
                .0
                .try_send(Command::Vendor(
                    recorded.session,
                    recorded.client,
                    session.into(),
                    turn.map(str::to_owned),
                ))
                .is_ok()
        {
            recorded.last_vendor = Some((session.into(), turn.map(str::to_owned)));
        }
    }

    pub fn close(&self, turn: &RecordedTurn) -> bool {
        self.0.try_send(Command::Close(turn.session)).is_ok() || self.0.is_closed()
    }
}

pub(super) fn prepared(claim: &WorkbenchAdmissionClaim) -> Option<Claim> {
    commitment(
        claim,
        Commitment::prepared(
            claim.owner_generation,
            claim.claim_id,
            claim.packet.packet_id(),
            claim.packet.packet_sha256(),
        ),
    )
}

pub(super) fn transfer(claim: &WorkbenchAdmissionClaim, request: &RawValue) -> Option<Claim> {
    use sha2::{Digest, Sha256};
    #[derive(Deserialize)]
    struct Envelope<'a> {
        #[serde(borrow)]
        workbench_admission_claim: Transfer<'a>,
    }
    #[derive(Deserialize)]
    struct Transfer<'a> {
        #[serde(borrow)]
        transfer: Payload<'a>,
    }
    #[derive(Deserialize)]
    struct Payload<'a> {
        #[serde(borrow)]
        claim: &'a RawValue,
    }
    let raw: Envelope<'_> = serde_json::from_str(request.get()).ok()?;
    let claim_transfer_sha256 = Sha256Digest::from_bytes(
        Sha256::digest(
            raw.workbench_admission_claim
                .transfer
                .claim
                .get()
                .as_bytes(),
        )
        .into(),
    );
    commitment(
        claim,
        Commitment::Transfer {
            claim_transfer_sha256,
        },
    )
}

fn commitment(claim: &WorkbenchAdmissionClaim, commitment: Commitment) -> Option<Claim> {
    Some(Claim {
        claim_id: claim.claim_id,
        conversation_id: claim.conversation_id.try_into().ok()?,
        click_id: claim.click_id.try_into().ok()?,
        packet_id: claim.packet.packet_id(),
        packet_sha256: claim.packet.packet_sha256(),
        read_scope_id: claim.packet.read_scope_id(),
        commitment,
    })
}

async fn run(
    owner_generation: Incarnation,
    launcher_pid: u32,
    launcher_creation_filetime: FileTime,
    mut inbox: mpsc::Receiver<Command>,
) -> anyhow::Result<()> {
    let crate::install::Discovery::Verified(installation) = crate::install::discover() else {
        return Ok(());
    };
    if std::env::current_exe()?.canonicalize()? != installation.airkctl.canonicalize()? {
        return Ok(());
    }
    let (mut channel, expected_instance) = wire::connect_verified(&installation).await?;
    let mut state = State {
        notices: BTreeMap::new(),
        jobs: BTreeMap::new(),
    };
    let opened = state
        .exchange(
            &mut channel,
            Request::Open {
                expected_instance,
                owner_generation,
                launcher_pid,
                launcher_creation_filetime,
            },
        )
        .await?;
    if opened != (Reply::Opened {}) {
        return Ok(());
    }

    loop {
        tokio::select! {
            pushed = channel.next() => match pushed? {
                Some(Frame::Request(request)) => channel.write(&ReplyFrame::new(request.id, state.reply(request.request))).await?,
                Some(Frame::Reply(_)) => anyhow::bail!("unexpected recording reply"),
                None => break,
            },
            command = inbox.recv() => match command {
                Some(command) => state.command(&mut channel, command).await?,
                None => break,
            },
        }
    }
    Ok(())
}

impl State {
    async fn exchange(&mut self, channel: &mut Channel, request: Request) -> anyhow::Result<Reply> {
        let id = new_id().map_err(anyhow::Error::msg)?;
        channel
            .exchange(id, request, LIMIT, |request| self.reply(request))
            .await
    }

    fn reply(&mut self, request: Request) -> Reply {
        match request {
            Request::TurnChallenge {
                challenge_id,
                claim_id,
                conversation_id,
                click_id,
            } => {
                let key = (conversation_id, click_id);
                if challenge_id.as_bytes() == &[0; 16]
                    || self.notices.contains_key(&key)
                    || self.notices.len() >= 64
                {
                    return Code::RecordingChallengeStale.into();
                }
                self.notices.insert(key, (challenge_id, claim_id));
                Reply::ChallengeReceived {}
            }
            Request::CheckHookMembership {
                membership_id,
                session_id,
                process_owner_id,
                child_id: None,
                hook_pid,
                hook_creation_filetime,
            } => {
                let member = membership_id.as_bytes() != &[0; 16]
                    && self
                        .jobs
                        .get(&session_id)
                        .filter(|(owner, _)| *owner == process_owner_id)
                        .and_then(|(_, job)| job.upgrade())
                        .is_some_and(|job| member(&job, hook_pid, hook_creation_filetime.0));
                Reply::HookMembership { member }
            }
            Request::CheckHookMembership { .. } => Reply::HookMembership { member: false },
            _ => Code::RecordingPeerUnverified.into(),
        }
    }

    async fn command(&mut self, channel: &mut Channel, command: Command) -> anyhow::Result<()> {
        match command {
            Command::Stage(claim, reply) => {
                self.exchange(channel, Request::StagePrepared { claim })
                    .await?;
                let _ = reply.send(());
            }
            Command::Register(claim, process_owner_id, admitted, reply) => {
                let session = if let Some((challenge_id, claim_id)) =
                    self.notices.remove(&claim.key())
                    && claim_id == claim.claim_id
                    && let Reply::TurnRegistered { session_id } = self
                        .exchange(
                            channel,
                            Request::RegisterTurn {
                                challenge_id,
                                process_owner_id,
                                claim,
                                admitted,
                            },
                        )
                        .await?
                {
                    if self.jobs.len() >= 64 {
                        anyhow::bail!("recording slot unavailable");
                    }
                    self.jobs
                        .insert(session_id, (process_owner_id, Weak::new()));
                    Some(session_id)
                } else {
                    None
                };
                if reply.send(session).is_err()
                    && let Some(session_id) = session
                {
                    self.jobs.remove(&session_id);
                    self.exchange(channel, Request::CloseTurn { session_id })
                        .await?;
                }
            }
            Command::Job(session, job) => {
                if let Some((_, observed)) = self.jobs.get_mut(&session) {
                    *observed = job;
                }
            }
            Command::Vendor(session_id, client, vendor_session_id, vendor_turn_id) => {
                self.exchange(
                    channel,
                    Request::BindParticipant {
                        session_id,
                        child_id: None,
                        client,
                        vendor_session_id,
                        vendor_turn_id,
                        vendor_child_id: None,
                    },
                )
                .await?;
            }
            Command::Close(session_id) => {
                self.jobs.remove(&session_id);
                self.exchange(channel, Request::CloseTurn { session_id })
                    .await?;
            }
        }
        Ok(())
    }
}

fn member(job: &ChildJob, pid: u32, creation: u64) -> bool {
    airk_ipc::endpoint::open_verified_process(pid, creation)
        .is_ok_and(|peer| job.contains_live_process(peer.as_handle()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Read,
        os::windows::io::{FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    #[test]
    #[ignore = "spawned as a deterministic member of the test Job"]
    fn membership_fixture() {
        assert_eq!(std::io::stdin().read(&mut [0u8; 1]).unwrap(), 0);
    }

    #[test]
    fn hook_membership_refuses_foreign_job_wrong_birth_and_exited_member() -> anyhow::Result<()> {
        let job = ChildJob::unassigned()?;
        let foreign = ChildJob::unassigned()?;
        let exe = std::env::current_exe()?;
        let cwd = std::env::temp_dir();
        let args = [
            "--ignored",
            "--exact",
            "workbench::recording::tests::membership_fixture",
        ]
        .map(String::from);
        let mut child = job.spawn_guarded_command(&exe, &args, &cwd, &BTreeMap::new())?;
        let pid = child.id();
        // SAFETY: this test retains the owned child until every assertion settles.
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                pid,
            )
        };
        assert!(!raw.is_null());
        // SAFETY: successful OpenProcess transfers this handle into the test.
        let retained = unsafe { OwnedHandle::from_raw_handle(raw) };
        let birth = airk_ipc::endpoint::process_creation_filetime(retained.as_handle())?;
        assert!(member(&job, pid, birth));
        assert!(!member(&foreign, pid, birth));
        assert!(!member(&job, pid, birth + 1));
        drop(child.stdin.take());
        assert!(child.wait()?.success());
        assert!(!member(&job, pid, birth));
        assert!(!job.contains_live_process(retained.as_handle()));
        Ok(())
    }
}

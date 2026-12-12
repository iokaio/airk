// SPDX-License-Identifier: Apache-2.0
//! Live 1D recording admission behind the verified native owner boundary.

use super::{RecordRepository, RecordScope, TrailReceipt, WriteResult};
use airk_core::{
    agent_assist::{
        hook::{HookClient, HookEvent},
        receipt::{
            CaptureState, CommandResultExtension, Completion, Coverage, ExecutionDirectory,
            Termination, TestOutcome,
        },
    },
    identity::{Incarnation, RevisionToken, Sha256Digest, framed_digest},
    index_catalog::{IndexId, SourceRootId},
    workbench_records::{
        Client, Gap, GapKind, Observation, Status, TestCounts, TrailDraft, Witness, WitnessKind,
        WorkbenchId, reads::safe_test_label,
    },
};
use anyhow::{Context, Result, bail, ensure};
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

mod host_activity;
mod selection;
mod workspace_changes;
pub(crate) use selection::RecordingSelection;
pub use workspace_changes::{HasherAdmission, HasherAdmitted, WriteRoot};

const MAX_TURNS: usize = 256;

/// Metadata from the live native host and the native scope owner after
/// validating the 1C receipt and current exact grant. These are process-local
/// API arguments. No network or session decoder constructs this type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TurnBinding {
    pub service_instance: Incarnation,
    pub owner: Incarnation,
    pub conversation: WorkbenchId,
    pub click: WorkbenchId,
    pub process_owner: Incarnation,
    pub scope: Sha256Digest,
    pub index: IndexId,
    pub roots: BTreeSet<SourceRootId>,
    pub other_indexes: BTreeMap<IndexId, BTreeSet<SourceRootId>>,
    pub write_folder_outside_project: bool,
    /// Decision 88: the recording root that contains the write folder.
    pub write_root: Option<WriteRoot>,
    pub cwd: PathBuf,
    pub client: Client,
    pub expected_vendor_session: Option<String>,
}

#[derive(Clone, Copy)]
pub struct TurnHandle {
    owner: Incarnation,
    conversation: WorkbenchId,
    click: WorkbenchId,
    session: WorkbenchId,
}

impl TurnHandle {
    pub fn session(self) -> WorkbenchId {
        self.session
    }
}

#[derive(Clone, Copy)]
pub enum Origin {
    Host,
    ClientStream,
}

/// Already witnessed by the associated host or attributed client stream.
/// Execution, when present, is the qualified producer invocation identity.
pub struct HostObservation {
    pub id: WorkbenchId,
    pub at_ms: u64,
    pub publication: Option<RevisionToken>,
    pub gaps: Vec<Gap>,
    pub event: Observation,
    pub origin: Origin,
    pub execution: Option<Sha256Digest>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HookParticipant {
    /// Empty for the parent. The issuer proves the observed native peer was
    /// in this exact participant's process domain.
    pub child: Option<WorkbenchId>,
    pub client: HookClient,
    pub vendor_session: String,
    pub vendor_child: Option<String>,
}

type TurnKey = (Incarnation, WorkbenchId, WorkbenchId);

struct LiveTurn {
    binding: TurnBinding,
    session: WorkbenchId,
    owner_live: Box<dyn Fn() -> bool + Send + Sync>,
    selection: RecordingSelection,
    parent: Option<String>,
    children: BTreeMap<WorkbenchId, HookParticipant>,
    closed_children: BTreeSet<WorkbenchId>,
    recording_on_at_admission: bool,
    closed: bool,
}

impl LiveTurn {
    fn is_live(&self) -> bool {
        (self.owner_live)() && self.selection.with_live(|| ()).is_ok()
    }
}

pub struct Registry {
    instance: Incarnation,
    repo: RecordRepository,
    turns: Mutex<BTreeMap<TurnKey, LiveTurn>>,
    workspace: Mutex<BTreeMap<WorkbenchId, workspace_changes::Slot>>,
}

impl Registry {
    pub fn new(instance: Incarnation, control: &Path) -> Result<Self> {
        Ok(Self {
            instance,
            repo: super::bind(control)?,
            turns: Mutex::new(BTreeMap::new()),
            workspace: Mutex::new(BTreeMap::new()),
        })
    }

    fn turns(&self) -> Result<MutexGuard<'_, BTreeMap<TurnKey, LiveTurn>>> {
        self.turns
            .lock()
            .map_err(|_| anyhow::anyhow!("Workbench binding unavailable"))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn register_fixture(
        &self,
        binding: TurnBinding,
        owner_live: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Result<TurnHandle> {
        let selection = RecordingSelection::fixture(binding.service_instance, binding.scope)?;
        self.register(binding, selection, owner_live)
    }

    /// Called after native admission. The retained issuer supplies the permit
    /// and owner check. No request claims participate in final admission.
    pub(crate) fn register(
        &self,
        binding: TurnBinding,
        selection: RecordingSelection,
        owner_live: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Result<TurnHandle> {
        ensure!(
            binding.service_instance == self.instance
                && binding.owner.as_bytes() != &[0; 16]
                && binding.process_owner.as_bytes() != &[0; 16]
                && binding.cwd.is_absolute()
                && binding.roots.len() <= airk_core::index_catalog::MAX_SOURCE_ROOTS
                && !binding.other_indexes.contains_key(&binding.index)
                && binding.other_indexes.len() < airk_core::index_catalog::MAX_SELECTION
                && binding
                    .other_indexes
                    .values()
                    .all(|roots| roots.len() <= airk_core::index_catalog::MAX_SOURCE_ROOTS)
                && binding
                    .expected_vendor_session
                    .as_deref()
                    .is_none_or(valid_vendor_id)
                && selection.reference.service_instance == self.instance
                && selection.reference.scope_identity == binding.scope
                && owner_live()
                && selection.with_live(|| ()).is_ok(),
            "Workbench binding authority unavailable"
        );
        let mut turns = self.turns()?;
        let key = (binding.owner, binding.conversation, binding.click);
        if let Some(prior) = turns.get(&key) {
            ensure!(
                prior.binding == binding && !prior.closed && prior.is_live(),
                "Workbench click binding conflict"
            );
            return Ok(handle(prior));
        }
        ensure!(
            turns.len() < MAX_TURNS
                && turns.values().all(|prior| {
                    prior.binding.process_owner != binding.process_owner
                        && (prior.binding.conversation != binding.conversation
                            || prior.closed
                            || !prior.is_live())
                }),
            "Workbench binding capacity or active turn conflict"
        );
        let mut bytes = [0; 16];
        SystemRandom::new()
            .fill(&mut bytes)
            .map_err(|_| anyhow::anyhow!("Workbench session identity unavailable"))?;
        let turn = LiveTurn {
            binding,
            session: Incarnation::from_bytes(bytes).try_into()?,
            owner_live: Box::new(owner_live),
            selection,
            parent: None,
            children: BTreeMap::new(),
            closed_children: BTreeSet::new(),
            recording_on_at_admission: self
                .repo
                .read_snapshot(|snapshot| Ok(snapshot.activity_policy()?.enabled))
                .unwrap_or(false),
            closed: false,
        };
        if turn.binding.write_folder_outside_project && turn.recording_on_at_admission {
            let id = airk_core::workbench_records::outside_folder_observation_id(turn.session)?;
            let time = self.repo.read_snapshot(|snapshot| Ok(snapshot.now_ms))?;
            let notice = draft(
                &turn,
                Witness {
                    kind: WitnessKind::WorkbenchHost,
                    client: None,
                    observation_id: None,
                },
                Status::Observed,
                time,
                None,
                vec![Gap {
                    kind: GapKind::OutOfRoot,
                    count: None,
                }],
                Observation::Gap,
                id,
            );
            append(&self.repo, &turn, |_| notice)?;
        }
        let admitted = handle(&turn);
        turns.insert(key, turn);
        Ok(admitted)
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(crate) fn is_live(&self, handle: TurnHandle) -> bool {
        self.turns()
            .is_ok_and(|mut turns| live_turn(&mut turns, handle).is_ok())
    }

    /// Positive transport evidence from the already admitted host.
    pub fn bind_vendor(&self, handle: TurnHandle, vendor_session: &str) -> Result<()> {
        let mut turns = self.turns()?;
        let turn = live_turn(&mut turns, handle)?;
        ensure!(
            valid_vendor_id(vendor_session)
                && turn
                    .binding
                    .expected_vendor_session
                    .as_deref()
                    .is_none_or(|id| id == vendor_session)
                && turn.parent.as_deref().is_none_or(|id| id == vendor_session),
            "Workbench vendor session binding mismatch"
        );
        turn.parent = Some(vendor_session.into());
        Ok(())
    }

    /// The host has already bound this child's native process owner and vendor identity.
    pub fn bind_child(&self, handle: TurnHandle, child: HookParticipant) -> Result<()> {
        ensure!(
            child.vendor_child.as_deref().is_some_and(valid_vendor_id),
            "Workbench vendor child identity is invalid"
        );
        self.bind_child_participant(handle, child)
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(crate) fn bind_child_session(
        &self,
        handle: TurnHandle,
        child: HookParticipant,
    ) -> Result<()> {
        ensure!(
            child.vendor_child.is_none(),
            "expected a separate child CLI session"
        );
        self.bind_child_participant(handle, child)
    }

    fn bind_child_participant(&self, handle: TurnHandle, child: HookParticipant) -> Result<()> {
        let id = child.child.context("missing Workbench child identity")?;
        let mut turns = self.turns()?;
        let turn = live_turn(&mut turns, handle)?;
        let known = turn.children.get(&id);
        let parent_identities = [
            turn.binding.service_instance,
            turn.binding.owner,
            turn.binding.conversation.into(),
            turn.binding.click.into(),
            turn.binding.process_owner,
            turn.session.into(),
        ];
        ensure!(
            !parent_identities.contains(&Incarnation::from(id))
                && valid_vendor_id(&child.vendor_session)
                && !turn.closed_children.contains(&id)
                && known.is_none_or(|prior| prior == &child)
                && (known.is_some() || turn.children.len() < MAX_TURNS)
                && !turn.children.iter().any(|(existing_id, existing)| {
                    *existing_id != id
                        && existing.client == child.client
                        && existing.vendor_session == child.vendor_session
                        && existing.vendor_child == child.vendor_child
                }),
            "Workbench child binding mismatch"
        );
        turn.children.insert(id, child);
        Ok(())
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    pub(crate) fn close_child_session(&self, handle: TurnHandle, child: WorkbenchId) -> Result<()> {
        let mut turns = self.turns()?;
        let turn = live_turn(&mut turns, handle)?;
        ensure!(
            turn.children.contains_key(&child),
            "Workbench recording child binding unavailable"
        );
        turn.closed_children.insert(child);
        Ok(())
    }

    /// Owner loss, revoked scope, or drained turn. The retained key fences retries.
    pub fn close(&self, handle: TurnHandle) -> Result<()> {
        // A witness that never settled records its missing change list while
        // the registration can still write. Owner loss leaves only the gap.
        let _ = self.workspace_abandon(handle);
        let mut turns = self.turns()?;
        if let Some(turn) = turns.get_mut(&(handle.owner, handle.conversation, handle.click))
            && turn.session == handle.session
        {
            turn.closed = true;
        }
        Ok(())
    }

    /// A completed process can still be inspected while its original owner and grant remain live.
    pub(crate) fn recording_address(
        &self,
        handle: TurnHandle,
    ) -> Result<Option<airk_core::service_events::workbench_lifecycle::WorkbenchRecordingAddress>>
    {
        use airk_core::service_events::workbench_lifecycle::WorkbenchRecordingAddress;
        let turns = self.turns()?;
        let Some(turn) = turns.get(&(handle.owner, handle.conversation, handle.click)) else {
            return Ok(None);
        };
        if turn.session != handle.session || !turn.recording_on_at_admission || !turn.is_live() {
            return Ok(None);
        }
        let enabled = self
            .repo
            .read_snapshot(|snapshot| Ok(snapshot.activity_policy()?.enabled))?;
        Ok(
            (enabled && turn.is_live()).then_some(WorkbenchRecordingAddress {
                index_id: turn.binding.index,
                session_id: turn.session,
                write_folder_outside_project: turn.binding.write_folder_outside_project,
            }),
        )
    }

    /// Release tombstones only after the native issuer proves this owner
    /// generation has ended and cannot submit another click.
    pub fn discard_owner(&self, owner: Incarnation) -> Result<()> {
        let sessions = {
            let mut turns = self.turns()?;
            let sessions = turns
                .iter()
                .filter(|((generation, _, _), _)| *generation == owner)
                .map(|(_, turn)| turn.session)
                .collect::<Vec<_>>();
            turns.retain(|(generation, _, _), _| *generation != owner);
            sessions
        };
        // Stop any background hasher that belonged to the discarded owner.
        if let Ok(mut slots) = self.workspace.lock() {
            for session in sessions {
                slots.remove(&session);
            }
        }
        Ok(())
    }

    pub fn append_host(
        &self,
        handle: TurnHandle,
        observation: HostObservation,
    ) -> Result<WriteResult<TrailReceipt>> {
        self.append_host_at_capture(handle, observation, |draft, _| draft)
    }

    pub(crate) fn append_mcp_read(
        &self,
        handle: TurnHandle,
        observation: HostObservation,
    ) -> Result<WriteResult<TrailReceipt>> {
        use airk_core::workbench_records::{McpOutcome, McpRefusal};
        let turns = self.turns()?;
        let turn = turns
            .get(&(handle.owner, handle.conversation, handle.click))
            .filter(|turn| !turn.closed && turn.session == handle.session)
            .context("Workbench MCP recording binding expired")?;
        let Observation::McpRead(read) = &observation.event else {
            bail!("expected a turn MCP read witness");
        };
        let refused = matches!(read.outcome, Some(McpOutcome::Refused { .. }));
        ensure!(
            read.scope_identity == turn.binding.scope
                && read.catalog_revision == turn.selection.reference.catalog_revision
                && matches!(observation.origin, Origin::Host)
                && observation.execution.is_none()
                && (!refused || read.citations.is_empty()),
            "MCP read witnessed outside its registered grant"
        );
        let id = observation.id;
        let domain: &[u8] = if read.outcome
            == Some(McpOutcome::Refused {
                reason: McpRefusal::Revoked,
            }) {
            b"mcp-revoked"
        } else {
            b"mcp-outcome"
        };
        let draft = draft(
            turn,
            Witness {
                kind: WitnessKind::WorkbenchHost,
                client: Some(turn.binding.client),
                observation_id: Some(id),
            },
            Status::Observed,
            observation.at_ms,
            observation.publication,
            observation.gaps,
            observation.event,
            correlate(turn.session, domain, Incarnation::from(id).as_bytes())?,
        );
        if !refused {
            // Only the service evaluator can supply this candidate and its admitted citations.
            return append_checked(&self.repo, turn, |_| draft, |_| Ok(()));
        }
        if !turn.recording_on_at_admission {
            return Ok(WriteResult::RecordingOff);
        }
        // The private host stream still owns the retained turn. A refusal
        // writes audit metadata and never borrows a revoked read grant.
        self.repo.append_at_capture(
            &RecordScope::new(turn.binding.index, []),
            |_| draft,
            |_| bail!("MCP refusal cannot disclose a citation"),
        )
    }

    fn append_host_at_capture(
        &self,
        handle: TurnHandle,
        observation: HostObservation,
        prepare: impl FnOnce(TrailDraft, airk_core::workbench_records::Capture) -> TrailDraft,
    ) -> Result<WriteResult<TrailReceipt>> {
        let mut turns = self.turns()?;
        let turn = live_turn(&mut turns, handle)?;
        let HostObservation {
            id,
            at_ms,
            publication,
            gaps,
            mut event,
            origin,
            execution,
        } = observation;
        let (namespace, witness) = match origin {
            Origin::Host => (&b"host"[..], WitnessKind::WorkbenchHost),
            Origin::ClientStream => (&b"stream"[..], WitnessKind::ClientStream),
        };
        if let Some(slot) = execution_slot(&mut event) {
            let invocation = execution.context("missing observed Workbench invocation identity")?;
            *slot = correlate(turn.session, namespace, invocation.as_bytes())?;
        } else {
            ensure!(
                execution.is_none(),
                "unexpected Workbench invocation identity"
            );
        }
        let status = if matches!(event, Observation::AgentStatement { .. }) {
            Status::Asserted
        } else {
            Status::Observed
        };
        let draft = draft(
            turn,
            Witness {
                kind: witness,
                client: Some(turn.binding.client),
                observation_id: Some(id),
            },
            status,
            at_ms,
            publication,
            gaps,
            event,
            correlate(turn.session, namespace, Incarnation::from(id).as_bytes())?,
        );
        append(&self.repo, turn, |capture| prepare(draft, capture))
    }

    /// A legacy receipt preserves its I1 qualification and gains a recording
    /// binding only after the native handoff verifies the exact peer domain.
    pub fn append_hook_receipt(
        &self,
        handle: TurnHandle,
        peer: &HookParticipant,
        eligible: &RecordingReceipt<'_>,
        at_ms: u64,
        publication: Option<RevisionToken>,
    ) -> Result<Option<WriteResult<TrailReceipt>>> {
        let mut turns = self.turns()?;
        let turn = live_turn(&mut turns, handle)?;
        let event = eligible.event;
        let registered = match peer.child {
            None => {
                trail_client(peer.client) == turn.binding.client
                    && turn.parent.as_deref() == Some(peer.vendor_session.as_str())
                    && peer.vendor_child.is_none()
            }
            Some(id) => !turn.closed_children.contains(&id) && turn.children.get(&id) == Some(peer),
        };
        if !registered
            || event.client != peer.client
            || event.session != peer.vendor_session
            || event.agent != peer.vendor_child
            || eligible.cwd != turn.binding.cwd
        {
            return Ok(None);
        }
        let Some(CommandResultExtension::Observed(receipt)) = event.command_result.as_ref() else {
            return Ok(None);
        };
        if receipt.execution_dir != ExecutionDirectory::HookCwd {
            return Ok(None);
        }
        // The I1 parser's invocation ID is based on the vendor session and
        // exact tool-use ID. Scope it again to the identified participant.
        let participant = peer.child.unwrap_or(turn.binding.click);
        let invocation = framed_digest(
            b"airk.workbench.hook-invocation/1",
            &[
                Incarnation::from(participant).as_bytes(),
                receipt.invocation_id.as_bytes(),
            ],
        );
        let id = correlate(turn.session, b"hook-receipt", invocation.as_bytes())?;
        let execution_id = correlate(turn.session, b"hook", invocation.as_bytes())?;
        let mut gaps = Vec::new();
        if receipt.capture.state != CaptureState::Complete {
            gaps.push(Gap {
                kind: GapKind::CaptureTruncated,
                count: None,
            });
        }
        if receipt.completion == Completion::Unknown || receipt.termination == Termination::Unknown
        {
            gaps.push(Gap {
                kind: GapKind::CompletionUnknown,
                count: None,
            });
        }
        // Only a qualified parser can supply a test name. Discard the whole
        // list if one label could carry a path or unstructured console text.
        let mut failing_names = receipt
            .targets
            .iter()
            .flat_map(|target| &target.named)
            .filter(|test| test.outcome == TestOutcome::Failed)
            .map(|test| test.name.clone())
            .collect::<Vec<_>>();
        let counts = if let [target] = receipt.targets.as_slice()
            && target.coverage == Coverage::Complete
            && let (Some(executed), Some(ignored)) = (target.executed, target.ignored)
            && let Ok(failed) = u32::try_from(failing_names.len())
            && let Some(passed) = executed.checked_sub(failed)
        {
            // These totals cover only the complete, observed suite.
            Some(TestCounts {
                passed,
                failed,
                ignored,
            })
        } else {
            None
        };
        if !failing_names.iter().all(|name| safe_test_label(name)) {
            failing_names.clear();
        }
        let mut draft = draft(
            turn,
            Witness {
                kind: WitnessKind::TypedReceipt,
                client: Some(trail_client(peer.client)),
                observation_id: None,
            },
            Status::Observed,
            at_ms,
            publication,
            gaps,
            Observation::TestReceipt {
                execution_id,
                runner: receipt.runner,
                completion: receipt.completion,
                capture_state: receipt.capture.state,
                counts,
                failing_names,
            },
            id,
        );
        draft.turn_id = Some(participant);
        if let super::Lookup::Found(prior) = self.repo.read_event(
            &RecordScope::new(turn.binding.index, turn.binding.roots.iter().copied()),
            id,
        )? {
            draft.observed_at_ms = prior.observed_at_ms;
        }
        append(&self.repo, turn, |_| draft).map(Some)
    }
}

fn append(
    repo: &RecordRepository,
    turn: &LiveTurn,
    prepare: impl FnOnce(airk_core::workbench_records::Capture) -> TrailDraft,
) -> Result<WriteResult<TrailReceipt>> {
    let binding = &turn.binding;
    append_checked(repo, turn, prepare, |source| {
        let roots = if source.index_id == binding.index {
            Some(&binding.roots)
        } else {
            binding.other_indexes.get(&source.index_id)
        };
        ensure!(
            roots.is_some_and(|roots| roots.contains(&source.source_root_id)),
            "Workbench trail source outside the live grant"
        );
        Ok(())
    })
}

fn append_checked(
    repo: &RecordRepository,
    turn: &LiveTurn,
    prepare: impl FnOnce(airk_core::workbench_records::Capture) -> TrailDraft,
    check: impl Fn(&airk_core::workbench_records::SourceLocator) -> Result<()>,
) -> Result<WriteResult<TrailReceipt>> {
    ensure!(
        !turn.closed && (turn.owner_live)(),
        "Workbench recording binding expired"
    );
    if !turn.recording_on_at_admission {
        return Ok(WriteResult::RecordingOff);
    }
    let binding = &turn.binding;
    turn.selection
        .with_live(|| {
            repo.append_at_capture(
                &RecordScope::new(binding.index, binding.roots.iter().copied()),
                prepare,
                check,
            )
        })
        .context("Workbench recording binding expired")?
}

fn execution_slot(event: &mut Observation) -> Option<&mut WorkbenchId> {
    match event {
        Observation::CommandLaunch { execution_id, .. }
        | Observation::CommandExit { execution_id, .. }
        | Observation::OutputAssertion { execution_id, .. }
        | Observation::TestReceipt { execution_id, .. } => Some(execution_id),
        _ => None,
    }
}

fn handle(turn: &LiveTurn) -> TurnHandle {
    TurnHandle {
        owner: turn.binding.owner,
        conversation: turn.binding.conversation,
        click: turn.binding.click,
        session: turn.session,
    }
}

fn live_turn(turns: &mut BTreeMap<TurnKey, LiveTurn>, handle: TurnHandle) -> Result<&mut LiveTurn> {
    let turn = turns
        .get_mut(&(handle.owner, handle.conversation, handle.click))
        .context("missing Workbench recording binding")?;
    if turn.closed || turn.session != handle.session || !turn.is_live() {
        bail!("Workbench recording binding expired");
    }
    Ok(turn)
}

pub(crate) fn valid_vendor_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 256 && !id.chars().any(char::is_control)
}

fn correlate(session: WorkbenchId, domain: &[u8], id: &[u8]) -> Result<WorkbenchId> {
    let digest = framed_digest(
        b"airk.workbench.event-identity/1",
        &[Incarnation::from(session).as_bytes(), domain, id],
    );
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest.as_bytes()[..16]);
    Ok(Incarnation::from_bytes(bytes).try_into()?)
}

fn trail_client(client: HookClient) -> Client {
    match client {
        HookClient::ClaudeCode => Client::ClaudeCode,
        HookClient::Codex => Client::Codex,
        HookClient::Copilot => Client::Copilot,
    }
}

#[allow(clippy::too_many_arguments)]
fn draft(
    turn: &LiveTurn,
    witness: Witness,
    status: Status,
    observed_at_ms: u64,
    publication: Option<RevisionToken>,
    mut gaps: Vec<Gap>,
    event: Observation,
    id: WorkbenchId,
) -> TrailDraft {
    if publication.is_none()
        && !gaps
            .iter()
            .any(|gap| gap.kind == GapKind::RevisionUnavailable)
    {
        gaps.push(Gap {
            kind: GapKind::RevisionUnavailable,
            count: None,
        });
    }
    TrailDraft {
        id,
        index_id: turn.binding.index,
        session_id: turn.session,
        turn_id: Some(turn.binding.click),
        observed_at_ms,
        witness,
        status,
        publication,
        gaps,
        event,
    }
}

/// The direct I1 listener checks protocol, instance and image before it can
/// issue this non-serializable evidence. Ordinary hook calls yield no proof.
pub struct QualifiedReceipt<'a> {
    event: &'a HookEvent,
}

impl<'a> QualifiedReceipt<'a> {
    /// Resolve the working directory once for recording policy and turn admission.
    pub fn for_recording(&self) -> Option<RecordingReceipt<'a>> {
        let submitted = Path::new(&self.event.cwd);
        if !submitted.is_absolute() {
            return None;
        }
        let cwd = submitted.canonicalize().ok()?;
        cwd.is_dir().then_some(RecordingReceipt {
            event: self.event,
            cwd,
        })
    }
}

/// A qualified receipt tied to the working directory resolved by the service.
pub struct RecordingReceipt<'a> {
    event: &'a HookEvent,
    cwd: PathBuf,
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
impl RecordingReceipt<'_> {
    pub(crate) fn event(&self) -> &HookEvent {
        self.event
    }

    pub(crate) fn cwd(&self) -> &Path {
        &self.cwd
    }
}

pub enum ReceiptFence<'a> {
    Ordinary,
    Instance,
    InstalledImage {
        expected: Sha256Digest,
        actual: &'a str,
    },
}

pub fn qualify_legacy_receipt<'a>(
    event: &'a HookEvent,
    fence: ReceiptFence<'_>,
    windows: bool,
    receipt_enabled: bool,
) -> Result<Option<QualifiedReceipt<'a>>, &'static str> {
    if let ReceiptFence::InstalledImage { expected, actual } = &fence {
        if expected.to_string() != *actual {
            return Err("agent_hook_service_image_changed");
        }
        if !windows
            || event.client != HookClient::ClaudeCode
            || (event.command_result.is_none() && event.failure_link.is_none())
        {
            return Err("agent_hook_receipt_unsupported");
        }
    }
    if matches!(fence, ReceiptFence::Ordinary)
        || !windows
        || event.client != HookClient::ClaudeCode
        || !receipt_enabled
        || event.command_result.is_none()
    {
        return Ok(None);
    }
    event
        .validate()
        .map_err(|_| "agent_hook_receipt_unsupported")?;
    Ok(Some(QualifiedReceipt { event }))
}

#[cfg(test)]
mod tests;

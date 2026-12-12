// SPDX-License-Identifier: Apache-2.0
//! Bounded dispatch for one admitted coordinator and its sibling child jobs.
use super::*;
use crate::workbench::native::{ChildJob, member};
use crate::{
    contract::{
        MAX_INVOKE_STDIN_BYTES,
        workbench_agent::{
            WORKBENCH_AGENT_PROTOCOL, WorkbenchAgentOutcome as Outcome, WorkbenchAgentReplyFrame,
            WorkbenchAgentRequest as AgentRequest, WorkbenchChildCursor, WorkbenchChildEvent,
        },
    },
    workbench::children::{
        pipe::{Call, Gate},
        refused,
    },
};
use airk_core::{
    service_events::workbench_lifecycle::WorkbenchChildSnapshot,
    workbench_packet::{TurnDraft, TurnOutcome, freeze_turn},
};
use std::sync::Arc;

const AUTHORITY: Refusal = "workbench_child_authority_refused";
const CAPACITY: Refusal = "workbench_admission_capacity";
const MAX_RETAINED_CHILDREN: usize = 64;
const MAX_RETAINED_MESSAGE_BYTES: usize = 4 * MAX_INVOKE_STDIN_BYTES;
const MAX_RETAINED_MESSAGES: usize = 64;

pub(super) struct Supervisor {
    outer: Arc<ChildJob>,
    leaf: Arc<ChildJob>,
    gate: Option<Gate>,
    context: Context,
    children: Vec<Child>,
    wait: Option<Wait>,
    completing: bool,
    message_bytes: usize,
    messages: BTreeMap<Incarnation, (Incarnation, String)>,
}

struct Context {
    conversation: ConversationScope,
    selection: SelectedScopeObservation,
    origins: Vec<QualifiedOrigin>,
    launch: fn(&WorkbenchAdmissionBinding) -> Result<Launch, Refusal>,
    permission: PermissionContext,
}

struct Wait {
    call: Call,
    child: Incarnation,
    cursor: Option<WorkbenchChildCursor>,
    deadline: Instant,
}

struct Child {
    request_id: Incarnation,
    prompt: String,
    turn: Turn,
    forwarded: u32,
    last_snapshot: Option<WorkbenchChildSnapshot>,
}

impl Supervisor {
    pub fn bind(
        prepared: &Prepared,
        launch: fn(&WorkbenchAdmissionBinding) -> Result<Launch, Refusal>,
        permission: PermissionContext,
    ) -> Result<Self, Refusal> {
        let outer = Arc::new(ChildJob::unassigned().map_err(|_| CAPACITY)?);
        let leaf = Arc::new(ChildJob::unassigned().map_err(|_| CAPACITY)?);
        let gate = Gate::bind(leaf.clone()).map_err(|_| CAPACITY)?;
        Ok(Self {
            outer,
            leaf,
            gate: Some(gate),
            context: Context {
                conversation: prepared.conversation.clone(),
                selection: prepared.current_scope.clone(),
                origins: prepared.origins.clone(),
                launch,
                permission,
            },
            children: Vec::new(),
            wait: None,
            completing: false,
            message_bytes: 0,
            messages: BTreeMap::new(),
        })
    }

    pub fn spawn_coordinator(
        &self,
        launch: &Launch,
        mode: EditMode,
        history: &History,
        evidence: Option<recording::EvidenceRelay>,
    ) -> anyhow::Result<Link> {
        let gate = self
            .gate
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!(AUTHORITY))?;
        Link::spawn_in(
            launch,
            mode,
            history,
            Some((&self.outer, self.leaf.clone())),
            Some(&gate.locator),
            evidence,
        )
    }

    pub fn busy(&self) -> bool {
        self.children.iter().any(|child| {
            !matches!(
                child.turn.snapshot.phase,
                Phase::Terminal | Phase::Uncertain
            )
        })
    }

    pub fn drained(&self) -> bool {
        self.children.iter().all(|child| !child.turn.active())
    }

    pub fn drain_outer(&self) -> bool {
        let outer_drained = self
            .outer
            .terminate_and_wait(Duration::from_millis(10))
            .is_ok();
        outer_drained && self.drained()
    }

    pub fn drain_coordinator(&self) -> bool {
        self.leaf
            .terminate_and_wait(Duration::from_millis(10))
            .is_ok()
    }

    #[cfg(all(windows, test))]
    pub fn outer_members(&self) -> Vec<u32> {
        self.outer.member_pids().unwrap()
    }

    pub fn completing(&self) -> bool {
        self.completing
    }

    pub fn hold_completion(&mut self) {
        self.completing = true;
        self.end_authority();
    }

    fn end_authority(&mut self) {
        self.gate = None;
        self.wait = None;
    }

    pub fn stop_all(&mut self, now: Instant, owner_lost: bool, outcomes: &mut Vec<Value>) {
        self.completing = false;
        self.end_authority();
        for child in &mut self.children {
            child.turn.stop(now, owner_lost, outcomes);
        }
    }

    pub fn stop_child(
        &mut self,
        parent: &Receipt,
        id: Incarnation,
        now: Instant,
        outcomes: &mut Vec<Value>,
    ) -> Result<Value, Refusal> {
        let child = self.get_mut(id)?;
        child.turn.stop(now, false, outcomes);
        Ok(json!({"status":"child","child":child.snapshot(parent, &child.turn.snapshot)}))
    }

    pub fn pending_permission(&mut self, permission: Incarnation) -> Option<&mut Turn> {
        self.children
            .iter_mut()
            .find(|child| {
                child
                    .turn
                    .approval
                    .as_ref()
                    .is_some_and(|approval| approval.id == permission)
            })
            .map(|child| &mut child.turn)
    }

    pub fn tick(
        &mut self,
        parent: &mut Turn,
        now: Instant,
        outcomes: &mut Vec<Value>,
        recorder: Option<&Recorder>,
    ) {
        if let Some(call) = self
            .gate
            .as_ref()
            .and_then(|gate| gate.calls.try_recv().ok())
            && !call.answer.is_closed()
            && member(&self.leaf, &call.peer)
        {
            self.call(parent, call, now, outcomes);
        }
        let receipt = parent.snapshot.receipt.clone();
        for child in &mut self.children {
            child.turn.tick(now, outcomes);
            child.turn.observe_recording(recorder);
            let snapshot = child.snapshot(&receipt, &child.turn.snapshot);
            if child.last_snapshot.as_ref() != Some(&snapshot) {
                parent.event(json!({"kind":"child","child":snapshot}));
                child.last_snapshot = Some(snapshot);
            }
            let forwarded = child.forwarded;
            for (_, event) in child
                .turn
                .events
                .iter()
                .filter(|(_, event)| sequence(event) > forwarded)
            {
                match event["kind"].as_str() {
                    Some("permission_request") => {
                        let mut event = event.clone();
                        event["child_id"] = json!(child.id());
                        parent.event(event);
                    }
                    Some("permission_resolved") => parent.event(event.clone()),
                    _ => {}
                }
            }
            child.forwarded = child.turn.sequence;
        }
        if let Some(wait) = self.wait.take()
            && !wait.call.answer.is_closed()
            && member(&self.leaf, &wait.call.peer)
        {
            let result = self.read(&receipt, wait.child, wait.cursor);
            if now >= wait.deadline || ready(&result) {
                respond(wait.call, result);
            } else {
                self.wait = Some(wait);
            }
        }
    }

    fn call(&mut self, parent: &mut Turn, call: Call, now: Instant, outcomes: &mut Vec<Value>) {
        if let Err(code) = call.request.validate() {
            respond(call, Err(code));
            return;
        }
        if self.completing || parent.drain_deadline.is_some() {
            respond(call, Err(AUTHORITY));
            return;
        }
        let receipt = &parent.snapshot.receipt;
        let result = match &call.request.request {
            AgentRequest::Start {
                adapter_id,
                child_request_id,
                prompt,
            } => {
                if parent.fenced && parent.link.is_some() {
                    self.start(parent, adapter_id, *child_request_id, prompt, now)
                } else {
                    Err(AUTHORITY)
                }
            }
            AgentRequest::Send {
                child_id,
                message_id,
                message,
            } => self.send(receipt, *child_id, *message_id, message, now, outcomes),
            AgentRequest::Read { child_id, cursor } => self.read(receipt, *child_id, *cursor),
            AgentRequest::Wait {
                child_id,
                cursor,
                deadline_ms,
            } => {
                let result = self.read(receipt, *child_id, *cursor);
                let deadline = call.received_at + Duration::from_millis(*deadline_ms);
                if now < deadline && !ready(&result) && self.wait.is_none() {
                    let child = *child_id;
                    let cursor = *cursor;
                    self.wait = Some(Wait {
                        call,
                        child,
                        cursor,
                        deadline,
                    });
                    return;
                }
                result
            }
            AgentRequest::Stop { child_id } => self.get_mut(*child_id).map(|child| {
                child.turn.stop(now, false, outcomes);
                child.status(receipt)
            }),
            AgentRequest::List {} => Ok(Outcome::Children {
                children: self
                    .children
                    .iter()
                    .map(|child| child.snapshot(receipt, &child.turn.snapshot))
                    .collect(),
            }),
        };
        respond(call, result);
    }

    pub(super) fn start(
        &mut self,
        parent: &Turn,
        adapter: &str,
        request: Incarnation,
        prompt: &str,
        now: Instant,
    ) -> Result<Outcome, Refusal> {
        let receipt = &parent.snapshot.receipt;
        if let Some(prior) = self
            .children
            .iter()
            .find(|child| child.request_id == request)
        {
            return if prior.prompt == prompt && prior.turn.input.adapter_id == adapter {
                Ok(prior.status(receipt))
            } else {
                Err("workbench_child_request_conflict")
            };
        }
        if self.children.len() >= receipt.child_limit as usize {
            return Err("workbench_child_limit_reached");
        }
        if self.children.len() >= MAX_RETAINED_CHILDREN {
            return Err(CAPACITY);
        }
        let mut binding = self.context.child_binding(receipt, &parent.cwd, adapter)?;
        binding.permission_revision = self.context.permission.permission_for_launch(
            adapter,
            binding.effective_edit_mode,
            None,
            true,
        )?;
        let child_id = new_id()?;
        if [
            receipt.owner_id,
            receipt.conversation_id,
            receipt.click_id,
            receipt.process_owner_id,
        ]
        .contains(&child_id)
            || self.children.iter().any(|child| child.id() == child_id)
        {
            return Err(CAPACITY);
        }
        let draft = TurnDraft {
            revision: request,
            read_scope_id: receipt.read_scope_id,
            destination: binding.destination.clone(),
            prompt: prompt.to_owned(),
            history: Vec::new(),
            skill: None,
            context_enabled: false,
            attachment_budget_bytes: None,
            evidence: Vec::new(),
        };
        let TurnOutcome::Ready {
            request: packet, ..
        } = freeze_turn(&draft, request, child_id).outcome
        else {
            return Err("workbench_invalid_request");
        };
        let mut launch = (self.context.launch)(&binding)?;
        if launch.cwd != parent.cwd {
            return Err(BINDING_MISMATCH);
        }
        launch.content = claude::turn_content(&packet);
        let input = SendTurn {
            conversation_id: receipt.conversation_id,
            click_id: child_id,
            packet: serde_json::value::to_raw_value(&packet)
                .map_err(|_| "workbench_invalid_request")?,
            adapter_id: adapter.to_owned(),
            history: binding.history.clone(),
            turn_kind: binding.turn_kind,
            edit_mode: binding.effective_edit_mode,
            allow_subagents: false,
        };
        let mut turn = Turn::admit(
            receipt.owner_id,
            input,
            Prepared {
                launch,
                confirmed: *packet,
                conversation: self.context.conversation.clone(),
                current_scope: self.context.selection.clone(),
                origins: self.context.origins.clone(),
                adapter_version: binding.adapter_version,
                destination: binding.destination,
            },
            now,
        )?;
        if let Ok(Some(recorded)) = &parent.recorded {
            let child = recorded
                .child(child_id, &turn.snapshot.receipt)
                .ok_or(AUTHORITY)?;
            turn.recorded = Ok(Some(child));
        }
        turn.evidence = parent.evidence.clone();
        turn.child_job = Some((
            self.outer.clone(),
            Arc::new(ChildJob::unassigned().map_err(|_| CAPACITY)?),
        ));
        turn.changed();
        let child = Child {
            request_id: request,
            prompt: prompt.to_owned(),
            turn,
            forwarded: 0,
            last_snapshot: None,
        };
        let result = child.status(receipt);
        self.children.push(child);
        Ok(result)
    }

    fn send(
        &mut self,
        parent: &Receipt,
        id: Incarnation,
        message_id: Incarnation,
        text: &str,
        now: Instant,
        outcomes: &mut Vec<Value>,
    ) -> Result<Outcome, Refusal> {
        if id == message_id {
            return Err("workbench_child_message_conflict");
        }
        if let Some((target, prior)) = self.messages.get(&message_id) {
            return if *target == id && prior == text {
                Ok(self.get(id)?.status(parent))
            } else {
                Err("workbench_child_message_conflict")
            };
        }
        if self.messages.len() >= MAX_RETAINED_MESSAGES
            || self.message_bytes + text.len() > MAX_RETAINED_MESSAGE_BYTES
        {
            return Err(CAPACITY);
        }
        let child = self.get(id)?;
        if !child.turn.accepts_followup() {
            return Err("workbench_child_not_live");
        }
        self.message_bytes += text.len();
        self.messages.insert(message_id, (id, text.to_owned()));
        let child = self.get_mut(id)?;
        child.turn.followup(message_id, text, now, outcomes);
        Ok(child.status(parent))
    }

    fn read(
        &self,
        parent: &Receipt,
        id: Incarnation,
        cursor: Option<WorkbenchChildCursor>,
    ) -> Result<Outcome, Refusal> {
        self.get(id)?.read(parent, cursor)
    }

    fn get(&self, id: Incarnation) -> Result<&Child, Refusal> {
        self.children
            .iter()
            .find(|child| child.id() == id)
            .ok_or(AUTHORITY)
    }

    fn get_mut(&mut self, id: Incarnation) -> Result<&mut Child, Refusal> {
        self.children
            .iter_mut()
            .find(|child| child.id() == id)
            .ok_or(AUTHORITY)
    }
}

impl Context {
    fn child_binding(
        &self,
        parent: &Receipt,
        cwd: &Path,
        adapter: &str,
    ) -> Result<WorkbenchAdmissionBinding, Refusal> {
        if adapter != parent.adapter_id {
            return Err("workbench_route_unavailable");
        }
        let history = History::Fresh;
        check_route(
            adapter,
            &history,
            parent.turn_kind,
            parent.effective_edit_mode,
        )?;
        self.conversation
            .require_read_scope(&self.selection)
            .map_err(|_| BINDING_MISMATCH)?;
        if cwd
            .canonicalize()
            .ok()
            .as_ref()
            .is_none_or(|current| current != cwd)
        {
            return Err(BINDING_MISMATCH);
        }
        Ok(WorkbenchAdmissionBinding {
            adapter_id: adapter.to_owned(),
            adapter_version: parent.adapter_version.clone(),
            executable: parent.executable.clone(),
            destination: parent.destination.clone(),
            working_directory: cwd.to_str().ok_or(BINDING_MISMATCH)?.to_owned(),
            intended_write_folder: parent.intended_write_folder.clone(),
            history,
            turn_kind: parent.turn_kind,
            effective_edit_mode: parent.effective_edit_mode,
            // The supervisor runs inside the already admitted parent turn.
            permission_revision: None,
        })
    }
}

impl Child {
    fn id(&self) -> Incarnation {
        self.turn.input.click_id
    }

    fn cursor(&self, parent: &Receipt, sequence: u32) -> WorkbenchChildCursor {
        WorkbenchChildCursor {
            owner_id: parent.owner_id,
            conversation_id: parent.conversation_id,
            click_id: parent.click_id,
            parent_process_owner_id: parent.process_owner_id,
            child_id: self.id(),
            sequence,
        }
    }

    fn status(&self, parent: &Receipt) -> Outcome {
        Outcome::Child {
            child: Box::new(self.snapshot(parent, &self.turn.snapshot)),
        }
    }

    fn snapshot(&self, parent: &Receipt, turn: &TurnSnapshot) -> WorkbenchChildSnapshot {
        let mut snapshot = serde_json::to_value(turn).expect("typed native snapshot");
        let row = snapshot.as_object_mut().expect("native snapshot object");
        row.remove("receipt");
        row.insert("child_id".into(), json!(self.id()));
        row.insert("child_request_id".into(), json!(self.request_id));
        row.insert("parent_click_id".into(), json!(parent.click_id));
        row.insert(
            "parent_process_owner_id".into(),
            json!(parent.process_owner_id),
        );
        row.insert(
            "process_owner_id".into(),
            json!(self.turn.snapshot.receipt.process_owner_id),
        );
        row.insert("adapter_id".into(), json!(self.turn.input.adapter_id));
        serde_json::from_value(snapshot)
            .expect("native child snapshot matches the lifecycle contract")
    }

    fn read(
        &self,
        parent: &Receipt,
        cursor: Option<WorkbenchChildCursor>,
    ) -> Result<Outcome, Refusal> {
        let after = if let Some(cursor) = cursor {
            if cursor.sequence == 0
                || cursor.sequence > self.turn.sequence
                || cursor != self.cursor(parent, cursor.sequence)
            {
                return Err("workbench_cursor_scope_mismatch");
            }
            cursor.sequence
        } else {
            0
        };
        let gap = self.turn.sequence > after
            && self
                .turn
                .events
                .front()
                .is_none_or(|(_, first)| sequence(first) > after.saturating_add(1));
        let events: Vec<_> = self
            .turn
            .events
            .iter()
            .filter_map(|(_, event)| {
                let seq = sequence(event);
                if seq <= after {
                    return None;
                }
                let cursor = self.cursor(parent, seq);
                match event["kind"].as_str() {
                    Some("turn") => Some(WorkbenchChildEvent::Child {
                        cursor,
                        child: Box::new(self.event_snapshot(parent, &event["turn"])),
                    }),
                    Some("output") => Some(WorkbenchChildEvent::Output {
                        cursor,
                        text: event["text"].as_str()?.to_owned(),
                    }),
                    _ => None,
                }
            })
            .collect();
        let next_cursor = events.last().map(|event| *event.cursor());
        Ok(Outcome::ChildRead {
            child: Box::new(self.snapshot(parent, &self.turn.snapshot)),
            events,
            next_cursor,
            gap,
        })
    }

    fn event_snapshot(&self, parent: &Receipt, event: &Value) -> WorkbenchChildSnapshot {
        let mut snapshot = serde_json::to_value(self.snapshot(parent, &self.turn.snapshot))
            .expect("typed child snapshot");
        for key in [
            "phase",
            "stop_status",
            "terminal_kind",
            "uncertain_reason",
            "vendor_session_id",
            "vendor_turn_id",
        ] {
            snapshot[key] = event[key].clone();
        }
        serde_json::from_value(snapshot).expect("native child event snapshot")
    }
}

fn sequence(event: &Value) -> u32 {
    event["cursor"]["sequence"].as_u64().map_or(0, |n| n as u32)
}

fn ready(result: &Result<Outcome, Refusal>) -> bool {
    !matches!(result, Ok(Outcome::ChildRead { events, gap: false, .. }) if events.is_empty())
}

fn respond(call: Call, result: Result<Outcome, Refusal>) {
    let _ = call.answer.send(WorkbenchAgentReplyFrame {
        protocol: WORKBENCH_AGENT_PROTOCOL,
        id: call.request.id,
        outcome: result.unwrap_or_else(refused),
    });
}

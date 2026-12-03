// SPDX-License-Identifier: Apache-2.0
//! Child policy projected only on the verified Workbench recording connection.

use airk_core::agent_assist::settings::{WorkbenchChildPolicy, store};
use airk_ipc::workbench_recording::Code;

pub(super) fn capture_policy(requested: bool) -> Result<Option<WorkbenchChildPolicy>, Code> {
    if !requested {
        return Ok(None);
    }
    store()
        .ok_or(Code::RecordingChildSettingsUnavailable)?
        .fresh_workbench_child_policy()
        .map(Some)
        .map_err(|code| {
            if code == "workbench_child_limit_caution_required" {
                Code::RecordingChildLimitCautionRequired
            } else {
                Code::RecordingChildSettingsUnavailable
            }
        })
}

use super::{BoundTurn, HookParticipant, LiveConnection, Reply, hook_client};
use crate::workbench_records::binding::valid_vendor_id;
use airk_core::{
    identity::Incarnation,
    workbench_records::{Client, WorkbenchId},
};

#[derive(Clone)]
pub(super) struct BoundChild {
    process_owner: Incarnation,
    participant: HookParticipant,
    closed: bool,
}

impl BoundTurn {
    pub(super) fn participants(&self) -> impl Iterator<Item = (Incarnation, &HookParticipant)> {
        self.participant
            .iter()
            .map(|part| (self.process_owner, part))
            .chain(
                self.children
                    .values()
                    .filter(|child| !child.closed)
                    .map(|child| (child.process_owner, &child.participant)),
            )
    }
}

impl LiveConnection {
    pub(super) fn bind_child_participant(
        &self,
        session_id: WorkbenchId,
        child_id: WorkbenchId,
        process_owner: Incarnation,
        client: Client,
        vendor_session: String,
    ) -> Result<Reply, Code> {
        let mismatch = Code::RecordingBindingMismatch;
        let mut turns = self
            .owner
            .turns
            .lock()
            .map_err(|_| Code::RecordingCapacity)?;
        let turn = turns
            .get_mut(&session_id)
            .filter(|turn| turn.connection == self.connection)
            .ok_or(mismatch)?;
        let limit = turn.child_policy.as_ref().ok_or(mismatch)?.child_limit;
        let client = hook_client(client).ok_or(mismatch)?;
        if !turn.vendor_bound
            || !self.owner.registry.is_live(turn.handle)
            || [session_id, turn.conversation, turn.click].contains(&child_id)
            || [self.generation, turn.process_owner].contains(&Incarnation::from(child_id))
            || process_owner == turn.process_owner
            || process_owner.as_bytes() == &[0; 16]
            || !valid_vendor_id(&vendor_session)
        {
            return Err(mismatch);
        }
        let child = BoundChild {
            process_owner,
            participant: HookParticipant {
                child: Some(child_id),
                client,
                vendor_session,
                vendor_child: None,
            },
            closed: false,
        };
        if let Some(prior) = turn.children.get(&child_id) {
            if !prior.closed
                && prior.process_owner == child.process_owner
                && prior.participant == child.participant
            {
                return Ok(Reply::ParticipantBound {});
            }
            return Err(mismatch);
        }
        if turn.children.len() >= limit as usize {
            return Err(Code::RecordingCapacity);
        }
        if turn
            .children
            .values()
            .any(|part| part.process_owner == process_owner)
            || turn
                .participant
                .iter()
                .chain(turn.children.values().map(|child| &child.participant))
                .any(|part| {
                    part.client == child.participant.client
                        && part.vendor_session == child.participant.vendor_session
                        && part.vendor_child == child.participant.vendor_child
                })
        {
            return Err(mismatch);
        }
        self.owner
            .registry
            .bind_child_session(turn.handle, child.participant.clone())
            .map_err(|_| mismatch)?;
        turn.children.insert(child_id, child);
        Ok(Reply::ParticipantBound {})
    }

    pub(super) fn close_child(
        &self,
        session_id: WorkbenchId,
        child_id: WorkbenchId,
        process_owner: Incarnation,
    ) -> Result<Reply, Code> {
        let mismatch = Code::RecordingBindingMismatch;
        let mut turns = self
            .owner
            .turns
            .lock()
            .map_err(|_| Code::RecordingCapacity)?;
        let turn = turns
            .get_mut(&session_id)
            .filter(|turn| turn.connection == self.connection)
            .ok_or(mismatch)?;
        let child = turn
            .children
            .get_mut(&child_id)
            .filter(|child| child.process_owner == process_owner)
            .ok_or(mismatch)?;
        self.owner
            .registry
            .close_child_session(turn.handle, child_id)
            .map_err(|_| mismatch)?;
        child.closed = true;
        Ok(Reply::ChildClosed {})
    }
}

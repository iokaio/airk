// SPDX-License-Identifier: Apache-2.0
//! Route the existing Workbench owner frames through the session that owns W4.
use super::{Event, Incarnation, Session, Shared, Snapshot, encode};
use crate::{
    contract::{
        MAX_RESPONSE_FRAME_BYTES,
        workbench_owner::{
            WorkbenchOwnerKind, WorkbenchOwnerReply, WorkbenchOwnerRequest as Request,
            WorkbenchOwnerRequestFrame,
        },
    },
    workbench::broker::{GrantedScope, WindowAuthority, refused},
};
use serde_json::value::RawValue;

pub(super) const CAPABILITY: &str = "workbench-owner-broker/1";

pub(super) fn decode(raw: &RawValue) -> Option<(Incarnation, Request)> {
    let frame: WorkbenchOwnerRequestFrame = serde_json::from_str(raw.get()).ok()?;
    let request = serde_json::from_str(frame.request.get()).ok()?;
    Some((frame.id, request))
}

impl Session {
    pub(super) fn start_workbench(&mut self, id: Incarnation, request: Request) {
        if self.entries.contains_key(&id) || self.workbench_pending == Some(id) {
            self.workbench_reply(WorkbenchOwnerReply {
                id,
                outcome: refused("workbench_invalid_request"),
            });
            return;
        }
        let (snapshot, shared, sender) =
            (self.snapshot(), self.shared.clone(), self.sender.clone());
        let refusal = if self.workbench_pending.is_some()
            || self.in_flight() >= crate::contract::MAX_IN_FLIGHT
        {
            Some("workbench_admission_capacity")
        } else if !self.greeted || self.owner.is_none() || snapshot.window.is_none() {
            Some("workbench_owner_unverified")
        } else {
            None
        };
        if let Some(code) = refusal {
            self.workbench_reply(WorkbenchOwnerReply {
                id,
                outcome: refused(code),
            });
            return;
        }
        let task = std::thread::Builder::new()
            .name("airkctl-session-workbench".into())
            .spawn(move || {
                let outcome = shared.workbench(&snapshot, request);
                let _ = sender.send(Event::WorkbenchFinished(Box::new(WorkbenchOwnerReply {
                    id,
                    outcome,
                })));
            });
        if task.is_ok() {
            self.workbench_pending = Some(id);
        } else {
            self.workbench_reply(WorkbenchOwnerReply {
                id,
                outcome: refused("workbench_admission_capacity"),
            });
        }
    }

    pub(super) fn workbench_reply(&mut self, reply: WorkbenchOwnerReply) {
        let bytes = encode(&reply, MAX_RESPONSE_FRAME_BYTES).or_else(|| {
            encode(
                &WorkbenchOwnerReply {
                    id: reply.id,
                    outcome: refused("workbench_admission_capacity"),
                },
                MAX_RESPONSE_FRAME_BYTES,
            )
        });
        if bytes.is_none_or(|bytes| !self.outbox.reply(bytes)) {
            self.begin_close();
        }
    }

    pub(super) fn close_workbench(&self) {
        if let Ok(mut broker) = self.shared.workbench.try_lock() {
            broker.close();
        }
    }
}

impl Shared {
    fn workbench(
        &self,
        snapshot: &Snapshot,
        request: Request,
    ) -> crate::contract::workbench_owner::WorkbenchOwnerOutcome {
        let (Some(window), Some(instance)) = (&snapshot.window, snapshot.instance) else {
            return refused("workbench_owner_unverified");
        };
        let Ok(_mutation) = self.scope_mutation.try_lock() else {
            return refused("workbench_admission_capacity");
        };
        let current = || self.scope_current(snapshot.epoch, snapshot.scope_generation);
        if !current() {
            return refused("workbench_packet_binding_mismatch");
        }
        let Ok(mut broker) = self.workbench.lock() else {
            return refused("workbench_owner_closed");
        };
        let scope =
            self.scope()
                .identity
                .zip(snapshot.scope.clone())
                .map(|(identity, selection)| GrantedScope {
                    identity,
                    selection,
                });
        let authority = WindowAuthority {
            instance,
            window_id: window.id,
            lease: &window.lease,
            epoch: snapshot.epoch,
            generation: snapshot.scope_generation,
            scope: scope.as_ref(),
            root: self.explicit_root.as_deref(),
        };
        broker.request(
            &authority,
            WorkbenchOwnerKind::VscodePanel,
            request,
            current,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn workbench_frames_reuse_the_session_transport_without_generic_invoke() {
        let id = "01010101010101010101010101010101";
        let owner = serde_json::value::to_raw_value(&json!({
            "id": id, "request": {"hello":{"protocol":1,"owner_kind":"vscode_panel"}}
        }))
        .unwrap();
        assert!(matches!(
            decode(&owner),
            Some((frame_id, Request::Hello { protocol: 1, owner_kind: WorkbenchOwnerKind::VscodePanel }))
                if frame_id.to_string() == id
        ));
        let session = serde_json::value::to_raw_value(&json!({
            "id": id, "request": {"hello":{"protocol":2,"client":{"name":"fixture","version":"1"},"i2_contracts":[1]}}
        })).unwrap();
        assert!(decode(&session).is_none());
        for action in ["open", "chat", "agent", "send"] {
            assert!(crate::cli::session::refused_command(&[
                "workbench".into(),
                action.into()
            ]));
        }
    }
}

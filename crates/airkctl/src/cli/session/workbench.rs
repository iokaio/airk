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
        if self.entries.contains_key(&id)
            || self.workbench_pending == Some(id)
            || self.workbench_feedback_pending == Some(id)
            || self.workbench_renew_pending == Some(id)
        {
            self.workbench_reply(WorkbenchOwnerReply {
                id,
                outcome: refused("workbench_invalid_request"),
            });
            return;
        }
        if !crate::workbench::broker::native_owner_request(&request) {
            self.workbench_reply(WorkbenchOwnerReply {
                id,
                outcome: refused("workbench_agent_turns_retired"),
            });
            return;
        }
        let (snapshot, shared, sender) =
            (self.snapshot(), self.shared.clone(), self.sender.clone());
        let feedback = matches!(request, Request::FeedbackSubmit(_));
        // The normal idle route also reconciles a newly selected scope. Only
        // an outstanding broker call needs the independent, already-bound route.
        let renew = matches!(request, Request::RenewOwner {}) && self.workbench_pending.is_some();
        let lane_busy = if matches!(request, Request::RenewOwner {}) {
            self.workbench_renew_pending.is_some()
        } else if feedback {
            self.workbench_feedback_pending.is_some()
        } else {
            self.workbench_pending.is_some()
        };
        let refusal = if lane_busy || self.in_flight() >= crate::contract::MAX_IN_FLIGHT {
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
        if renew {
            let task = std::thread::Builder::new()
                .name("airkctl-session-owner-renewal".into())
                .spawn(move || {
                    let outcome = shared.owner_renewals.renew(
                        snapshot.epoch,
                        snapshot.scope_generation,
                        || shared.scope_current(snapshot.epoch, snapshot.scope_generation),
                    );
                    let _ = sender.send(Event::WorkbenchFinished(Box::new(WorkbenchOwnerReply {
                        id,
                        outcome,
                    })));
                });
            if task.is_ok() {
                self.workbench_renew_pending = Some(id);
            } else {
                self.workbench_reply(WorkbenchOwnerReply {
                    id,
                    outcome: refused("workbench_admission_capacity"),
                });
            }
            return;
        }
        if let Request::FeedbackSubmit(input) = request {
            // Enqueue on the current host before accepting the next I2 frame.
            // The worker only observes the result and holds no owner or scope lock.
            let pending = shared
                .workbench
                .try_lock()
                .map_err(|_| "workbench_admission_capacity")
                .and_then(|mut broker| broker.start_feedback(snapshot.epoch, input));
            let pending = match pending {
                Ok(pending) => pending,
                Err(code) => {
                    self.workbench_reply(WorkbenchOwnerReply {
                        id,
                        outcome: refused(code),
                    });
                    return;
                }
            };
            let worker = std::thread::Builder::new()
                .name("airkctl-session-feedback".into())
                .spawn(move || {
                    let outcome = pending.wait();
                    let _ = sender.send(Event::WorkbenchFinished(Box::new(WorkbenchOwnerReply {
                        id,
                        outcome,
                    })));
                });
            if worker.is_ok() {
                self.workbench_feedback_pending = Some(id);
            } else {
                self.workbench_reply(WorkbenchOwnerReply {
                    id,
                    outcome: refused("feedback_outcome_unknown"),
                });
            }
            return;
        }
        let service = self.service.clone();
        let task = std::thread::Builder::new()
            .name("airkctl-session-workbench".into())
            .spawn(move || {
                let outcome = match request {
                    Request::ProjectDisposition { project, request } => {
                        shared.project_disposition(&snapshot, service.as_deref(), project, request)
                    }
                    request => shared.workbench(&snapshot, service.as_deref(), request),
                };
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
        self.shared.owner_renewals.close();
        if let Ok(mut broker) = self.shared.workbench.try_lock() {
            broker.close();
        }
    }
}

impl Shared {
    fn project_disposition(
        &self,
        snapshot: &Snapshot,
        service: Option<&dyn super::Service>,
        project: airk_core::index_catalog::QueryProjectId,
        request: Box<airk_core::workbench_records::ProjectDispositionRequest>,
    ) -> crate::contract::workbench_owner::WorkbenchOwnerOutcome {
        use crate::contract::workbench_owner::WorkbenchOwnerOutcome;
        use airk_core::{
            service::{ControlMethod, ControlResponse},
            workbench_records::{
                CaseRefusal, ProjectDispositionOutcome,
                transfer::owner::{DispositionWindow, Request as RecordRequest},
            },
        };
        let is_case = request.request.is_case();
        let stale = || {
            if is_case {
                WorkbenchOwnerOutcome::ProjectDisposition {
                    result: Box::new(ProjectDispositionOutcome::CaseUnavailable {
                        reason: CaseRefusal::Stale,
                    }),
                }
            } else {
                refused("workbench_disposition_scope_changed")
            }
        };
        let (Some(service), Some(window), Some(instance)) =
            (service, &snapshot.window, snapshot.instance)
        else {
            return refused("workbench_owner_unverified");
        };
        let Ok(_mutation) = self.scope_mutation.try_lock() else {
            return refused("workbench_admission_capacity");
        };
        if !self.scope_current(snapshot.epoch, snapshot.scope_generation)
            || snapshot.scope.as_ref() != Some(&request.selection)
        {
            return stale();
        }
        let request = RecordRequest::ProjectDisposition {
            project,
            request,
            window: Some(DispositionWindow {
                id: window.id,
                lease: window.lease.clone(),
            }),
        };
        let outcome = service.request(ControlMethod::WorkbenchRecordsOwner { request }, instance);
        if !self.scope_current(snapshot.epoch, snapshot.scope_generation) {
            return stale();
        }
        match outcome {
            Ok(ControlResponse::WorkbenchRecords { result }) => {
                match serde_json::from_value(result) {
                    Ok(result) => WorkbenchOwnerOutcome::ProjectDisposition { result },
                    Err(_) => refused("workbench_records_request_failed"),
                }
            }
            Ok(ControlResponse::Failure { code }) => refused(&code),
            Err(error) => refused(&error.code),
            Ok(_) => refused("workbench_records_request_failed"),
        }
    }

    fn workbench(
        &self,
        snapshot: &Snapshot,
        service: Option<&dyn super::Service>,
        request: Request,
    ) -> crate::contract::workbench_owner::WorkbenchOwnerOutcome {
        let (Some(window), Some(instance), Some(service)) =
            (&snapshot.window, snapshot.instance, service)
        else {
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
            request: Some(&|method, deadline| service.request_until(method, instance, deadline)),
        };
        let outcome = broker.request(
            &authority,
            WorkbenchOwnerKind::VscodePanel,
            request,
            current,
        );
        if !self.scope_open(snapshot.epoch) {
            broker.close();
            return refused("workbench_owner_closed");
        }
        outcome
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
        for flags in [
            &[][..],
            &["--console"][..],
            &["--web", "--project", "fixture"][..],
        ] {
            let argv = std::iter::once("workbench")
                .chain(flags.iter().copied())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            assert!(crate::cli::session::refused_command(&argv));
        }
        assert!(!crate::cli::session::refused_command(&[
            "workbench".into(),
            "--help".into()
        ]));
        for action in ["owner-stdio", "child-mcp", "agent", "send"] {
            assert!(crate::cli::session::refused_command(&[
                "workbench".into(),
                action.into()
            ]));
        }
    }
}

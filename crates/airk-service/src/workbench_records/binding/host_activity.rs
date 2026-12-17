// SPDX-License-Identifier: Apache-2.0
//! Convert facts from the attested parent process into existing trail observations.
use super::*;
use airk_core::workbench_records::{AgentDecisionStage, Capture};
use airk_ipc::workbench_recording::{HostActivity, MAX_HOST_STATEMENT_BYTES, TimedHostActivity};

impl Registry {
    pub(crate) fn append_process_activity(
        &self,
        handle: TurnHandle,
        process: Incarnation,
        observed: TimedHostActivity,
        publication: Option<RevisionToken>,
    ) -> Result<Option<Capture>> {
        let outside = {
            let mut turns = self.turns()?;
            let turn = live_turn(&mut turns, handle)?;
            ensure!(
                turn.binding.process_owner == process,
                "recording process differs"
            );
            if !turn.recording_on_at_admission {
                return Ok(None);
            }
            turn.binding.write_folder_outside_project
        };
        if let HostActivity::TreeDrained { confirmed } = observed.activity {
            // Decision 88: settle the write-folder witness after drain.
            self.workspace_settle(handle, confirmed)?;
            return Ok(None);
        }
        let execution = framed_digest(b"airk.workbench.host-process/1", &[process.as_bytes()]);
        let mut gaps = Vec::new();
        let (key, origin, event, invocation) = match observed.activity {
            HostActivity::Launch => (
                b"launch".to_vec(),
                Origin::Host,
                Observation::CommandLaunch {
                    execution_id: handle.session(),
                    command_text: None,
                },
                Some(execution),
            ),
            HostActivity::Exit { termination } => (
                b"exit".to_vec(),
                Origin::Host,
                Observation::CommandExit {
                    execution_id: handle.session(),
                    termination,
                },
                Some(execution),
            ),
            HostActivity::AgentDecision(mut row) => {
                let stage = match row.decision {
                    AgentDecisionStage::Prompt { .. } => b"prompt".as_slice(),
                    AgentDecisionStage::Resolved { .. } => b"resolved".as_slice(),
                    AgentDecisionStage::Feedback { .. } => b"feedback".as_slice(),
                };
                let masked = !outside
                    && row.decision.rewrite_text(|text| {
                        if let std::borrow::Cow::Owned(safe) =
                            airk_core::workbench_packet::redact_agent_diagnostic(text)
                        {
                            *text = safe;
                            true
                        } else {
                            false
                        }
                    });
                if ((outside || !row.decision.has_safe_text()) && row.decision.clear_text())
                    || masked
                {
                    gaps.push(Gap {
                        kind: if outside {
                            GapKind::OutOfRoot
                        } else {
                            GapKind::CaptureTruncated
                        },
                        count: Some(1),
                    });
                }
                (
                    [stage, Incarnation::from(row.decision_id).as_bytes()].concat(),
                    Origin::Host,
                    Observation::AgentDecision(row),
                    None,
                )
            }
            HostActivity::ClientOutput {
                mut statement,
                truncated,
            } => {
                ensure!(
                    statement
                        .as_ref()
                        .is_none_or(|s| s.len() <= MAX_HOST_STATEMENT_BYTES),
                    "host statement exceeds the recording limit"
                );
                // A free-form path has no qualified source locator. Keep the fact of
                // output while withholding its text whenever scope or secret safety is unknown.
                let withheld = truncated
                    || statement.as_deref().is_some_and(|s| {
                        s.contains(['/', '\\', '\0'])
                            || airk_core::workbench_packet::detect_secret_text(s).is_some()
                    });
                if outside || withheld {
                    statement = None;
                    gaps.push(Gap {
                        kind: if outside {
                            GapKind::OutOfRoot
                        } else {
                            GapKind::CaptureTruncated
                        },
                        count: Some(1),
                    });
                }
                (
                    b"client-output".to_vec(),
                    Origin::ClientStream,
                    Observation::AgentStatement {
                        statement_text: statement,
                    },
                    None,
                )
            }
            HostActivity::TreeDrained { .. } => unreachable!("settled above"),
        };
        let id = correlate(handle.session(), b"host-process-observation", &key)?;
        // A decision observes a permission exchange, independent of the indexed publication.
        let publication = match event {
            Observation::AgentDecision(_) => None,
            _ => publication,
        };
        let result = self.append_host_at_capture(
            handle,
            HostObservation {
                id,
                at_ms: observed.observed_at_ms,
                publication,
                gaps,
                event,
                origin,
                execution: invocation,
            },
            |mut draft, capture| {
                if capture == Capture::Outline {
                    match &mut draft.event {
                        Observation::AgentStatement { statement_text } => *statement_text = None,
                        Observation::AgentDecision(row) => {
                            row.decision.clear_text();
                        }
                        _ => {}
                    }
                }
                draft
            },
        )?;
        Ok(match result {
            WriteResult::RecordingOff => None,
            WriteResult::Accepted(receipt) => Some(receipt.capture),
        })
    }
}

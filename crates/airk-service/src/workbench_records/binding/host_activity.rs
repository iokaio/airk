// SPDX-License-Identifier: Apache-2.0
//! Convert facts from the attested parent process into existing trail observations.
use super::*;
use airk_core::workbench_records::Capture;
use airk_ipc::workbench_recording::{HostActivity, MAX_HOST_STATEMENT_BYTES, TimedHostActivity};

impl Registry {
    pub(crate) fn append_process_activity(
        &self,
        handle: TurnHandle,
        process: Incarnation,
        observed: TimedHostActivity,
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
        let execution = framed_digest(b"airk.workbench.host-process/1", &[process.as_bytes()]);
        let mut gaps = Vec::new();
        let (key, origin, event, invocation) = match observed.activity {
            HostActivity::Launch => (
                b"launch".as_slice(),
                Origin::Host,
                Observation::CommandLaunch {
                    execution_id: handle.session(),
                    command_text: None,
                },
                Some(execution),
            ),
            HostActivity::Exit { termination } => (
                b"exit".as_slice(),
                Origin::Host,
                Observation::CommandExit {
                    execution_id: handle.session(),
                    termination,
                },
                Some(execution),
            ),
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
                    b"client-output".as_slice(),
                    Origin::ClientStream,
                    Observation::AgentStatement {
                        statement_text: statement,
                    },
                    None,
                )
            }
        };
        let id = correlate(handle.session(), b"host-process-observation", key)?;
        let result = self.append_host_at_capture(
            handle,
            HostObservation {
                id,
                at_ms: observed.observed_at_ms,
                publication: None,
                gaps,
                event,
                origin,
                execution: invocation,
            },
            |mut draft, capture| {
                if capture == Capture::Outline
                    && let Observation::AgentStatement { statement_text } = &mut draft.event
                {
                    *statement_text = None;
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

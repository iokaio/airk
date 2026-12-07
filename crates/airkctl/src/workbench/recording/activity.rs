// SPDX-License-Identifier: Apache-2.0
//! Ordered observations on the attested parent process route.
use super::{Code, Command, Recorder, sync, wire};
use airk_core::workbench_records::{AgentDecision, Capture};
use std::collections::VecDeque;
use wire::{HostActivity, HostActivityBinding, TimedHostActivity};

pub(super) struct ProcessActivity {
    binding: HostActivityBinding,
    pending: VecDeque<TimedHostActivity>,
    output: Option<TimedHostActivity>,
    exit: Option<TimedHostActivity>,
    drained: Option<TimedHostActivity>,
    acknowledgement: Option<sync::Receiver<Result<Option<Capture>, Code>>>,
    capture: Option<Capture>,
    disabled: bool,
}

fn timed(activity: HostActivity) -> TimedHostActivity {
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    TimedHostActivity {
        observed_at_ms: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
        activity,
    }
}

impl ProcessActivity {
    pub(super) fn new(binding: HostActivityBinding) -> Self {
        Self {
            binding,
            pending: VecDeque::new(),
            output: None,
            exit: None,
            drained: None,
            acknowledgement: None,
            capture: None,
            disabled: false,
        }
    }

    pub(super) fn launched(&mut self) {
        self.pending.push_back(timed(HostActivity::Launch));
    }

    pub(super) fn decision(&mut self, decision: AgentDecision) {
        if !self.disabled {
            self.pending
                .push_back(timed(HostActivity::AgentDecision(decision)));
        }
    }

    pub(super) fn output(&mut self, text: &str) {
        if self.disabled || text.is_empty() {
            return;
        }
        let observation = self.output.get_or_insert_with(|| {
            timed(HostActivity::ClientOutput {
                statement: (self.capture == Some(Capture::FullText)).then(String::new),
                truncated: self.capture.is_none(),
            })
        });
        let HostActivity::ClientOutput {
            statement,
            truncated,
        } = &mut observation.activity
        else {
            return;
        };
        if let Some(retained) = statement {
            if retained.len().saturating_add(text.len()) <= wire::MAX_HOST_STATEMENT_BYTES {
                retained.push_str(text);
            } else {
                *statement = None;
                *truncated = true;
            }
        }
    }

    pub(super) fn exited(&mut self, termination: airk_core::agent_assist::receipt::Termination) {
        self.exit = Some(timed(HostActivity::Exit { termination }));
    }

    /// Decision 88: the whole process tree drained. Sent after the exit so the
    /// service settles the write-folder witness last.
    pub(super) fn tree_drained(&mut self, confirmed: bool) {
        self.drained = Some(timed(HostActivity::TreeDrained { confirmed }));
    }

    /// A full recorder queue leaves the unsent fact for the next tick. Vendor I/O
    /// proceeds independently. The final statement precedes the witnessed OS exit.
    pub(super) fn flush(&mut self, recorder: &Recorder, finished: bool) -> bool {
        if let Some(reply) = &self.acknowledgement {
            match reply.try_recv() {
                Ok(Ok(Some(capture))) => self.capture = Some(capture),
                Err(sync::TryRecvError::Empty) => return false,
                Ok(Ok(None) | Err(_)) | Err(sync::TryRecvError::Disconnected) => {
                    self.disabled = true
                }
            }
            self.acknowledgement = None;
        }
        if self.disabled {
            self.pending.clear();
            self.output = None;
            return true;
        }
        if finished && let Some(mut output) = self.output.take() {
            if self.capture != Some(Capture::FullText)
                && let TimedHostActivity {
                    activity:
                        HostActivity::ClientOutput {
                            statement,
                            truncated,
                        },
                    ..
                } = &mut output
            {
                *statement = None;
                *truncated = false;
            }
            self.pending.push_back(output);
        }
        if finished && let Some(exit) = self.exit.take() {
            self.pending.push_back(exit);
        }
        if finished && let Some(drained) = self.drained.take() {
            self.pending.push_back(drained);
        }
        let Some(observation) = self.pending.pop_front() else {
            return true;
        };
        let (send, receive) = sync::sync_channel(1);
        match recorder
            .0
            .try_send(Command::Activity(self.binding, observation, send))
        {
            Ok(()) => self.acknowledgement = Some(receive),
            Err(tokio::sync::mpsc::error::TrySendError::Full(Command::Activity(
                _,
                observation,
                _,
            ))) => self.pending.push_front(observation),
            Err(_) => self.disabled = true,
        }
        false
    }
}

// SPDX-License-Identifier: Apache-2.0
//! Three ordered private observations at most for one attested parent process.
use super::{Code, Command, Recorder, sync, wire};
use airk_core::workbench_records::Capture;
use wire::{HostActivity, HostActivityBinding, TimedHostActivity};

pub(super) struct ProcessActivity {
    binding: HostActivityBinding,
    launch: Option<TimedHostActivity>,
    output: Option<TimedHostActivity>,
    exit: Option<TimedHostActivity>,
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
            launch: None,
            output: None,
            exit: None,
            acknowledgement: None,
            capture: None,
            disabled: false,
        }
    }

    pub(super) fn launched(&mut self) {
        self.launch = Some(timed(HostActivity::Launch));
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
            self.output = None;
            return true;
        }
        let slot = if self.launch.is_some() {
            &mut self.launch
        } else if finished && self.output.is_some() {
            if self.capture != Some(Capture::FullText)
                && let Some(TimedHostActivity {
                    activity:
                        HostActivity::ClientOutput {
                            statement,
                            truncated,
                        },
                    ..
                }) = &mut self.output
            {
                *statement = None;
                *truncated = false;
            }
            &mut self.output
        } else if finished && self.exit.is_some() {
            &mut self.exit
        } else {
            return true;
        };
        let observation = slot.take().expect("selected pending observation");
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
            ))) => *slot = Some(observation),
            Err(_) => self.disabled = true,
        }
        false
    }
}

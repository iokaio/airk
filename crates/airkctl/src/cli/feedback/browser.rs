// SPDX-License-Identifier: Apache-2.0
//! Browser drafts belong to one helper. Only its foreground console can release a review.
mod console;
#[cfg(test)]
mod tests;

use super::{Outcome, Review};
use airk_core::{
    identity::Incarnation,
    workbench_owner::{
        WorkbenchFeedbackHandoff as FeedbackHandoff, WorkbenchFeedbackResult,
        WorkbenchOwnerOutcome as Reply,
    },
};
use std::{
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

const STALE: &str = "feedback_review_stale";
const BUSY: &str = "feedback_review_busy";
const LIFETIME: Duration = Duration::from_secs(300);
type Failure = &'static str;

enum Stage {
    Prepared,
    Waiting,
    WaitingDuplicate,
    Posting,
    Finished {
        outcome: String,
        message: String,
        issue_url: Option<String>,
        handoff: Option<FeedbackHandoff>,
    },
    Invalid,
}

struct Entry {
    id: Incarnation,
    review: Review,
    expires: Instant,
    stage: Mutex<Stage>,
}

impl Entry {
    fn waiting(&self) -> bool {
        Instant::now() < self.expires
            && self
                .stage
                .lock()
                .is_ok_and(|s| matches!(*s, Stage::Waiting | Stage::WaitingDuplicate))
    }

    // Linearize local confirmation against invalidation on replacement or disconnect.
    fn release(&self, duplicate: bool) -> bool {
        let Ok(mut stage) = self.stage.lock() else {
            return false;
        };
        if matches!(
            (&*stage, duplicate),
            (Stage::Waiting, false) | (Stage::WaitingDuplicate, true)
        ) && Instant::now() < self.expires
        {
            *stage = Stage::Posting;
            true
        } else {
            false
        }
    }

    fn confirm_and_deliver(
        &self,
        code: &str,
        answer: &str,
        deliver: impl FnOnce(super::Confirmed<'_>) -> Outcome,
    ) -> Result<Outcome, Failure> {
        let confirmed =
            super::confirm(&self.review, false, code, answer).ok_or("feedback_cancelled")?;
        if !self.release(false) {
            return Err(STALE);
        }
        let outcome = deliver(confirmed);
        if outcome == Outcome::DuplicateRisk {
            let mut stage = self.stage.lock().map_err(|_| STALE)?;
            if !matches!(*stage, Stage::Posting) || Instant::now() >= self.expires {
                return Err(STALE);
            }
            *stage = Stage::WaitingDuplicate;
        }
        Ok(outcome)
    }

    fn confirm_duplicate(
        &self,
        code: &str,
        answer: &str,
        deliver: impl FnOnce(super::Confirmed<'_>) -> Outcome,
    ) -> Result<Outcome, Failure> {
        if answer.strip_prefix("duplicate ") != Some(code) {
            return Err("feedback_cancelled");
        }
        if !self.release(true) {
            return Err(STALE);
        }
        let digest = self.review.digest();
        let confirmed =
            super::confirm_owner(&self.review, Some(&digest)).map_err(|_| "feedback_redacted")?;
        Ok(deliver(confirmed))
    }

    fn finish(&self, result: Result<Outcome, Failure>) {
        if let Ok(mut stage) = self.stage.lock()
            && (matches!(*stage, Stage::Posting)
                || (matches!(*stage, Stage::Waiting | Stage::WaitingDuplicate) && result.is_err()))
        {
            let handoff =
                result
                    .as_ref()
                    .is_ok_and(Outcome::offers_handoff)
                    .then(|| FeedbackHandoff {
                        tracker_url: self.review.tracker().new_issue(),
                        prefilled_url: self.review.prefill(),
                    });
            let message = result
                .as_ref()
                .map_or_else(|code| *code, |outcome| outcome.description())
                .into();
            let outcome = result
                .as_ref()
                .map_or_else(|code| *code, |outcome| outcome.status())
                .into();
            let issue_url = match result {
                Ok(Outcome::Posted(url)) => Some(url),
                _ => None,
            };
            *stage = Stage::Finished {
                outcome,
                message,
                issue_url,
                handoff,
            };
        }
    }

    fn invalidate(&self) -> Result<(), Failure> {
        let mut stage = self.stage.lock().map_err(|_| STALE)?;
        if matches!(*stage, Stage::Posting) {
            return Err(BUSY);
        }
        *stage = Stage::Invalid;
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct BrowserFeedback {
    entry: Option<Arc<Entry>>,
    job: Option<JoinHandle<()>>,
}

impl BrowserFeedback {
    pub(crate) fn settled(&self) -> bool {
        self.job.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub(crate) fn close(&mut self) {
        if let Some(entry) = self.entry.take()
            && let Ok(mut stage) = entry.stage.lock()
        {
            *stage = Stage::Invalid;
        }
    }

    pub(crate) fn invalidate(&mut self) -> Result<(), Failure> {
        if let Some(entry) = &self.entry {
            entry.invalidate()?;
        }
        self.entry = None;
        Ok(())
    }

    pub(crate) fn prepare(&mut self, review_id: Incarnation, review: Review, now: Instant) {
        self.entry = Some(Arc::new(Entry {
            id: review_id,
            review,
            expires: now + LIFETIME,
            stage: Mutex::new(Stage::Prepared),
        }));
    }

    pub(crate) fn request_review(
        &mut self,
        review_id: Incarnation,
        now: Instant,
    ) -> Result<Reply, Failure> {
        let entry = self.current(review_id)?.clone();
        if now >= entry.expires {
            return Err(STALE);
        }
        if !entry.review.redactions().is_empty() {
            return Err("feedback_redacted");
        }
        if !self.settled() {
            return Err(BUSY);
        }
        let mut stage = entry.stage.lock().map_err(|_| STALE)?;
        if !matches!(*stage, Stage::Prepared) {
            return Err(STALE);
        }
        let console = console::Console::open().map_err(|_| "feedback_interactive_required")?;
        let pending = entry.clone();
        *stage = Stage::Waiting;
        self.job = Some(
            std::thread::Builder::new()
                .name("feedback-review".into())
                .spawn(move || pending.finish(console.review(&pending)))
                .map_err(|_| {
                    *stage = Stage::Invalid;
                    "feedback_unavailable"
                })?,
        );
        Ok(Reply::FeedbackReviewPending { review_id })
    }

    pub(crate) fn status(&self, review_id: Incarnation, now: Instant) -> Result<Reply, Failure> {
        let entry = self.current(review_id)?;
        let stage = entry.stage.lock().map_err(|_| STALE)?;
        match &*stage {
            Stage::Posting => Ok(Reply::FeedbackReviewPending { review_id }),
            Stage::Waiting | Stage::WaitingDuplicate if now < entry.expires => {
                Ok(Reply::FeedbackReviewPending { review_id })
            }
            Stage::Finished {
                outcome,
                issue_url,
                message,
                handoff,
            } if now < entry.expires => Ok(Reply::FeedbackReviewFinished {
                review_id,
                result: Box::new(WorkbenchFeedbackResult {
                    status: outcome.clone(),
                    message: message.clone(),
                    issue_url: issue_url.clone(),
                }),
                handoff: handoff.clone(),
            }),
            _ => Err(STALE),
        }
    }

    fn current(&self, id: Incarnation) -> Result<&Arc<Entry>, Failure> {
        self.entry
            .as_ref()
            .filter(|entry| entry.id == id)
            .ok_or(STALE)
    }
}

impl Drop for BrowserFeedback {
    fn drop(&mut self) {
        self.close();
    }
}

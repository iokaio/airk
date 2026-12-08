// SPDX-License-Identifier: Apache-2.0
use super::{
    ControlMethod, Envelope, ManagementReply,
    mailbox::{self, Event, Turn},
};
use airk_core::identity::Sha256Digest;
use std::{sync::mpsc::TrySendError, time::Instant};

fn request(method: ControlMethod) -> Envelope {
    let (tx, _rx) = tokio::sync::oneshot::channel();
    Envelope::Request(Box::new(method), ManagementReply::Control(tx), None)
}

#[test]
fn blocked_maintenance_preserves_fifo_capacity_and_its_completion_slot() {
    let (sender, inbox) = mailbox::channel(2);
    let job = Sha256Digest::from_bytes([3; 32]);
    assert!(
        sender
            .try_send(request(ControlMethod::RequestEpoch))
            .is_ok()
    );
    assert!(
        sender
            .try_send(request(ControlMethod::Job { id: job }))
            .is_ok()
    );
    let Event::Request(observation) = inbox.next(mailbox::WaitFor::Maintenance, None) else {
        panic!("missing committed read")
    };
    assert!(
        matches!(&observation.request, Envelope::Request(method, ..) if matches!(**method, ControlMethod::Job {id} if id == job))
    );
    assert!(matches!(
        sender.try_send(request(ControlMethod::RequestEpoch)),
        Err(TrySendError::Full(_))
    ));
    inbox.settle_observation(Some(observation));
    assert!(matches!(
        inbox.next(mailbox::WaitFor::Maintenance, Some(Instant::now())),
        Event::Timeout
    ));
    inbox.completion().return_owner(Turn::WorkerStopped);
    assert!(matches!(
        inbox.next(mailbox::WaitFor::Maintenance, None),
        Event::Maintenance(Turn::WorkerStopped)
    ));
    assert!(
        matches!(inbox.try_recv(), Ok(Envelope::Request(method, ..)) if matches!(*method, ControlMethod::RequestEpoch))
    );
    assert!(
        matches!(inbox.try_recv(), Ok(Envelope::Request(method, ..)) if matches!(*method, ControlMethod::Job {id} if id == job))
    );
    drop(sender);
    assert!(matches!(
        inbox.next(mailbox::WaitFor::Requests, None),
        Event::Closed
    ));
}

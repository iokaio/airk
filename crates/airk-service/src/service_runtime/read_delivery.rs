// SPDX-License-Identifier: Apache-2.0
//! Keep the original read allowance and native service lifetime through delivery.

use airk_core::identity::{Sha256Digest, framed_digest};
use airk_mcp::read_attempt::{ReadDeliveryGuard, ReadDeliveryGuardFactory};
use anyhow::Context;
use std::{
    io,
    sync::{Arc, Weak, atomic::Ordering},
    task::Poll,
    time::Instant,
};
use tokio_util::sync::CancellationToken;

struct Delivery {
    state: Weak<super::State>,
    digest: Sha256Digest,
    deadline: Instant,
    cancellation: CancellationToken,
}

impl ReadDeliveryGuard for Delivery {
    fn bindings_digest(&self) -> Sha256Digest {
        self.digest
    }

    fn check_live(&self) -> io::Result<()> {
        if self.cancellation.is_cancelled() || Instant::now() >= self.deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "original native delivery deadline or cancellation",
            ));
        }
        if self
            .state
            .upgrade()
            .is_none_or(|state| state.draining.load(Ordering::Acquire))
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "native delivery service ended or draining",
            ));
        }
        Ok(())
    }

    fn poll(&self, effect: &mut dyn FnMut() -> Poll<io::Result<usize>>) -> Poll<io::Result<usize>> {
        match self.check_live() {
            Ok(()) => effect(),
            Err(error) => Poll::Ready(Err(error)),
        }
    }
}

pub(super) fn factory(state: &Arc<super::State>) -> ReadDeliveryGuardFactory {
    let digest = framed_digest(
        b"airk.read-delivery-owner/1",
        &[state.instance.to_string().as_bytes()],
    );
    let state = Arc::downgrade(state);
    Arc::new(move |context| {
        state.upgrade().context("native delivery service ended")?;
        Ok(Arc::new(Delivery {
            state: state.clone(),
            digest,
            deadline: context.deadline(),
            cancellation: context.cancellation().clone(),
        }))
    })
}

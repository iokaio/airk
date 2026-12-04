// SPDX-License-Identifier: Apache-2.0
use super::*;
use airk_core::identity::Sha256Digest;
use std::task::Poll;
struct Guard {
    id: Sha256Digest,
    live: Arc<AtomicBool>,
}
impl ReadDeliveryGuard for Guard {
    fn bindings_digest(&self) -> Sha256Digest {
        self.id
    }
    fn check_live(&self) -> std::io::Result<()> {
        if self.live.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(std::io::Error::other("synthetic revoked guard"))
        }
    }
    fn poll(
        &self,
        effect: &mut dyn FnMut() -> Poll<std::io::Result<usize>>,
    ) -> Poll<std::io::Result<usize>> {
        match self.check_live() {
            Ok(()) => effect(),
            Err(error) => Poll::Ready(Err(error)),
        }
    }
}
#[test]
fn one_outer_guard_is_shared_and_cannot_be_replaced_by_another_binding_roster() -> anyhow::Result<()>
{
    let parent =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(5), Default::default());
    let child = parent.clone();
    let live = Arc::new(AtomicBool::new(true));
    child.retain_delivery_guard(Arc::new(Guard {
        id: Sha256Digest::from_bytes([1; 32]),
        live: live.clone(),
    }))?;
    assert!(
        parent
            .retain_delivery_guard(Arc::new(Guard {
                id: Sha256Digest::from_bytes([2; 32]),
                live: Arc::new(AtomicBool::new(true))
            }))
            .is_err()
    );
    live.store(false, Ordering::Release);
    let mut calls = 0;
    assert!(matches!(
        parent.poll_delivery(&mut || {
            calls += 1;
            Poll::Ready(Ok(1))
        }),
        Poll::Ready(Err(_))
    ));
    assert_eq!(calls, 0);
    Ok(())
}
#[test]
fn no_guard_still_honors_original_cancellation_at_actual_poll() {
    let context =
        ReadAttemptContext::new(Instant::now() + Duration::from_secs(5), Default::default());
    context.cancellation().cancel();
    let mut calls = 0;
    assert!(matches!(
        context.poll_delivery(&mut || {
            calls += 1;
            Poll::Ready(Ok(1))
        }),
        Poll::Ready(Err(_))
    ));
    assert_eq!(calls, 0);
}

// SPDX-License-Identifier: Apache-2.0
//! Native read budget conversion samples monotonic clocks conservatively.
pub mod member;
use airk_core::{
    identity::Incarnation,
    read_attempt::{MAX_READ_BUDGET, ReadAttemptBudget, ReadClock},
};
use airk_mcp::read_attempt::ReadAttemptContext;
use anyhow::Result;
use std::time::Instant;

fn same_attempt(left: ReadAttemptBudget, right: ReadAttemptBudget) -> bool {
    left.schema == right.schema
        && left.request_id == right.request_id
        && left.clock == right.clock
        && left.expires_monotonic_ns == right.expires_monotonic_ns
        && left.remaining_ns == right.remaining_ns
        && left.native_retry_expires_monotonic_ns == right.native_retry_expires_monotonic_ns
}

fn clock() -> ReadClock {
    #[cfg(unix)]
    {
        ReadClock::UnixMonotonic
    }
    #[cfg(windows)]
    {
        ReadClock::WindowsPerformanceCounter
    }
}

pub fn encode(context: &ReadAttemptContext, request_id: Incarnation) -> Result<ReadAttemptBudget> {
    // Tick first, Instant second: sampling overhead consumes rather than adds time.
    let ticks = airk_process::monotonic::now_ns()?;
    let now = Instant::now();
    encode_sampled(context, request_id, ticks, now)
}

fn encode_sampled(
    context: &ReadAttemptContext,
    request_id: Incarnation,
    ticks: u64,
    now: Instant,
) -> Result<ReadAttemptBudget> {
    anyhow::ensure!(
        !context.cancellation().is_cancelled(),
        "native read canceled"
    );
    let remaining = context
        .deadline()
        .saturating_duration_since(now)
        .min(context.read_ceiling());
    let remaining_ns = u64::try_from(remaining.as_nanos())?;
    anyhow::ensure!(remaining_ns > 0, "native read deadline expired");
    if let Some(captured) = context.captured_transport_attempt() {
        anyhow::ensure!(
            captured.request_id == request_id,
            "captured native read identity mismatch"
        );
        let actual = captured.remaining_at(clock(), ticks)?;
        anyhow::ensure!(!actual.is_zero(), "native read deadline expired");
        return Ok(ReadAttemptBudget {
            remaining_ns: remaining_ns.min(u64::try_from(actual.as_nanos())?),
            ..captured
        });
    }
    let original = context.wire_attempt();
    let expires_monotonic_ns = ticks
        .checked_add(remaining_ns)
        .ok_or_else(|| anyhow::anyhow!("native read deadline overflow"))?;
    let expires_monotonic_ns = if let Some(prior) = original {
        let actual = prior.remaining_at(clock(), ticks)?;
        anyhow::ensure!(
            !actual.is_zero() && prior.request_id == request_id,
            "original native read expired or identity changed"
        );
        expires_monotonic_ns.min(prior.expires_monotonic_ns)
    } else {
        expires_monotonic_ns
    };
    let native_retry_expires_monotonic_ns = context
        .native_retry_deadline()
        .map(|deadline| -> Result<_> {
            let allowance = u64::try_from(
                deadline
                    .saturating_duration_since(now)
                    .min(remaining)
                    .as_nanos(),
            )?;
            ticks
                .checked_add(allowance)
                .ok_or_else(|| anyhow::anyhow!("native settings deadline overflow"))
        })
        .transpose()?;
    Ok(ReadAttemptBudget {
        schema: 1,
        request_id,
        clock: clock(),
        expires_monotonic_ns,
        remaining_ns: remaining_ns.min(expires_monotonic_ns.saturating_sub(ticks)),
        native_retry_expires_monotonic_ns: native_retry_expires_monotonic_ns
            .map(|expiry| expiry.min(expires_monotonic_ns)),
    })
}

/// Decode a wire attempt whose tool is known at this entry point: refuses an
/// attempt longer than that tool's ceiling (`read_budget_for_tool`).
pub fn decode_for_tool(budget: ReadAttemptBudget, tool: &str) -> Result<ReadAttemptContext> {
    let now = Instant::now();
    let ticks = airk_process::monotonic::now_ns()?;
    budget.remaining_for_tool(tool, clock(), ticks)?;
    decode_sampled(budget, now, ticks)
}

/// Decode a wire attempt. The attempt may be an Answer's (up to its 605 s);
/// the context never outlives the wire expiry, whatever its ceiling.
pub fn decode(budget: ReadAttemptBudget) -> Result<ReadAttemptContext> {
    // Instant first, tick second: IPC/decoding and sampling overhead are charged.
    let now = Instant::now();
    let ticks = airk_process::monotonic::now_ns()?;
    decode_sampled(budget, now, ticks)
}

/// [`decode`] at a sample that the caller took and may already have judged the
/// attempt by: `now` first, then the monotonic `ticks`.
pub fn decode_sampled(
    budget: ReadAttemptBudget,
    now: Instant,
    ticks: u64,
) -> Result<ReadAttemptContext> {
    let remaining = budget.remaining_at(clock(), ticks)?;
    let mut context = ReadAttemptContext::new(now + remaining, Default::default())
        .with_read_ceiling(MAX_READ_BUDGET)
        .with_wire_attempt(budget)?
        .remote_admission();
    if let Some(deadline) = budget.native_retry_expires_monotonic_ns {
        let allowance = std::time::Duration::from_nanos(deadline.saturating_sub(ticks))
            .min(remaining)
            .min(std::time::Duration::from_secs(5));
        context = context.with_native_retry_deadline(now + allowance);
    }
    Ok(context)
}

pub fn supported(version: &str) -> bool {
    let parts = version
        .split('.')
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>();
    parts.is_ok_and(|parts| parts.len() == 3 && parts.as_slice() >= [1, 8, 14].as_slice())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod member_tests {
    use airk_core::service::{ScopedReadRef, WorkerIdentity};
    use std::sync::Arc;

    struct MemberFixture {
        worker: WorkerIdentity,
        scope: ScopedReadRef,
    }
    use super::*;
    use airk_core::{
        identity::Sha256Digest,
        index_catalog::{CatalogRevision, IndexId},
        scoped_reads::{SelectionOwnerKind, SelectionScopeRef},
    };

    fn consumer() -> MemberFixture {
        let service = Incarnation::from_bytes([1; 16]);
        MemberFixture {
            worker: WorkerIdentity {
                service,
                worker: Incarnation::from_bytes([2; 16]),
                project: Sha256Digest::from_bytes([3; 32]),
                fencing_generation: 1,
            },
            scope: ScopedReadRef {
                schema: 1,
                lease_generation: 1,
                index_id: IndexId::from_identity(Incarnation::from_bytes([4; 16])),
                selection: SelectionScopeRef {
                    owner: SelectionOwnerKind::Window,
                    grant_nonce: Incarnation::from_bytes([5; 16]),
                    service_instance: service,
                    scope_identity: Sha256Digest::from_bytes([6; 32]),
                    catalog_revision: CatalogRevision::INITIAL,
                },
                fingerprint: Sha256Digest::from_bytes([7; 32]),
            },
        }
    }

    #[test]
    fn status_phases_are_correlated_to_one_exact_member_exchange() -> Result<()> {
        use anyhow::Context as _;

        let owner = consumer();
        let channel = member::RedeemedChannel::from_token(Sha256Digest::from_bytes([84; 32]));
        let context = ReadAttemptContext::for_transport(Default::default());
        let wire = encode(&context, Incarnation::from_bytes([24; 16]))?;
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        let offer = member::offer_status(
            wire,
            channel,
            owner.worker,
            owner.scope,
            Arc::new(move |phase| {
                let _ = send.try_send(phase);
            }),
        )
        .context("private status offer")?;
        let different = ReadAttemptBudget {
            request_id: Incarnation::from_bytes([25; 16]),
            ..wire
        };
        assert!(member::status_observer(different, channel, owner.worker, owner.scope).is_none());
        let record = member::status_observer(wire, channel, owner.worker, owner.scope)
            .context("worker could not find the status observer")?;
        record("worker_status_admitted");
        assert_eq!(receive.try_recv()?, "worker_status_admitted");
        drop(offer);
        assert!(member::status_observer(wire, channel, owner.worker, owner.scope).is_none());
        Ok(())
    }

    #[test]
    fn member_capture_only_returns_metadata_from_the_accepted_live_submission() -> Result<()> {
        use airk_mcp::read_attempt::MemberReadCapture;
        let expected = consumer();
        let channel = member::RedeemedChannel::from_token(Sha256Digest::from_bytes([81; 32]));
        let other_channel = member::RedeemedChannel::from_token(Sha256Digest::from_bytes([82; 32]));
        let capture = MemberReadCapture::new(
            expected.scope.index_id,
            expected.worker.project,
            expected.scope.fingerprint,
            false,
        );
        let context = ReadAttemptContext::for_transport(Default::default())
            .with_member_capture(capture.clone());
        let wire = encode(&context, Incarnation::from_bytes([24; 16]))?;
        let offer = member::offer(
            &context,
            wire,
            channel,
            expected.worker,
            expected.scope,
            "airk_file_info",
        )?
        .unwrap();
        offer.deliver();
        assert!(!capture.has_local_delivery());
        assert!(
            member::claim(
                wire,
                other_channel,
                expected.worker,
                expected.scope,
                "airk_file_info"
            )
            .is_none()
        );
        let mut foreign = expected.scope;
        foreign.lease_generation += 1;
        assert!(member::claim(wire, channel, expected.worker, foreign, "airk_file_info").is_none());
        assert!(
            member::claim(
                wire,
                channel,
                expected.worker,
                expected.scope,
                "airk_search"
            )
            .is_none()
        );
        let stale = ReadAttemptBudget {
            remaining_ns: wire.remaining_ns - 1,
            ..wire
        };
        assert!(
            member::claim(
                stale,
                channel,
                expected.worker,
                expected.scope,
                "airk_file_info"
            )
            .is_none()
        );
        let submitted = member::claim(
            wire,
            channel,
            expected.worker,
            expected.scope,
            "airk_file_info",
        )
        .unwrap();
        assert!(!Arc::ptr_eq(&submitted, &capture));
        assert!(
            member::claim(
                wire,
                channel,
                expected.worker,
                expected.scope,
                "airk_file_info"
            )
            .is_none()
        );
        offer.deliver();
        assert!(capture.has_local_delivery());

        let canceled = capture.submission();
        let context = ReadAttemptContext::for_transport(Default::default())
            .with_member_capture(canceled.clone());
        let offer = member::offer(
            &context,
            wire,
            channel,
            expected.worker,
            expected.scope,
            "airk_file_info",
        )?
        .unwrap();
        context.cancellation().cancel();
        assert!(
            member::claim(
                wire,
                channel,
                expected.worker,
                expected.scope,
                "airk_file_info"
            )
            .is_none()
        );
        offer.deliver();
        assert!(!canceled.has_local_delivery());
        let stopped = capture.submission();
        let context = ReadAttemptContext::for_transport(Default::default())
            .with_member_capture(stopped.clone());
        let offer = member::offer(
            &context,
            wire,
            channel,
            expected.worker,
            expected.scope,
            "airk_file_info",
        )?
        .unwrap();
        let _accepted = member::claim(
            wire,
            channel,
            expected.worker,
            expected.scope,
            "airk_file_info",
        )
        .unwrap();
        context.cancellation().cancel();
        offer.deliver();
        assert!(!stopped.has_local_delivery());
        Ok(())
    }
}

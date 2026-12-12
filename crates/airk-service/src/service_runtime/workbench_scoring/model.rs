// SPDX-License-Identifier: Apache-2.0
//! The admitted CPU classifier, shared by the scoring lanes.

use airk_core::workbench_scoring::{
    GTE_CONFIG, GTE_SECOND_LANE_MIN_CPUS, GTE_TOKENIZER, GTE_WEIGHTS, GteCatalog, GteRoute,
    ReadRefusal,
};
use airk_retrieval::workbench_scoring::{GteClassifier, GteCompiler, GtePair};
use anyhow::{Result, ensure};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

pub(super) struct Bundle {
    weights: &'static [u8],
    config: &'static [u8],
    tokenizer: &'static [u8],
}

impl Bundle {
    pub(super) fn load(deadline: Instant) -> Result<Self, ReadRefusal> {
        Self::from_source(deadline, airk_host::bundled_assets::gte_asset)
    }

    fn from_source(
        deadline: Instant,
        mut verified_asset: impl FnMut(&str) -> Result<&'static [u8]>,
    ) -> Result<Self, ReadRefusal> {
        let catalog = GteCatalog::decode(super::CATALOG).map_err(|_| ReadRefusal::Integrity)?;
        let mut assets = HashMap::new();
        for file in catalog.files {
            if Instant::now() >= deadline {
                return Err(ReadRefusal::TimedOut);
            }
            let bytes = verified_asset(&file.path).map_err(|_| ReadRefusal::Integrity)?;
            assets.insert(file.path, bytes);
        }
        Ok(Self {
            weights: assets[GTE_WEIGHTS],
            config: assets[GTE_CONFIG],
            tokenizer: assets[GTE_TOKENIZER],
        })
    }
}

pub(super) const MAX_SCORING_BUDGET: Duration = Duration::from_secs(12);

fn request_budget(pairs: &[GtePair]) -> Duration {
    if pairs.iter().any(|pair| pair.input_ids.len() > 256) {
        MAX_SCORING_BUDGET
    } else {
        Duration::from_secs(6)
    }
}

pub(super) use airk_core::workbench_scoring::{
    GTE_EXTRA_LANE_BYTES as EXTRA_LANE_BYTES, GTE_FIRST_LANE_BYTES as FIRST_LANE_BYTES,
};

pub(super) fn admit_lanes<R>(
    lanes: usize,
    mut reserve: impl FnMut(u64) -> Option<R>,
) -> Result<(usize, R), ReadRefusal> {
    if lanes == 2
        && let Some(charge) = reserve(FIRST_LANE_BYTES + EXTRA_LANE_BYTES)
    {
        return Ok((2, charge));
    }
    reserve(FIRST_LANE_BYTES)
        .map(|charge| (1, charge))
        .ok_or(ReadRefusal::InsufficientHostMemory)
}

pub(super) fn preferred_lanes(
    logical_cpus: usize,
    preset: airk_core::service_resources::ResourcePreset,
) -> usize {
    let minimum_cpus = if preset == airk_core::service_resources::ResourcePreset::Responsive {
        2 * GTE_SECOND_LANE_MIN_CPUS
    } else {
        GTE_SECOND_LANE_MIN_CPUS
    };
    if logical_cpus >= minimum_cpus && candle_core::utils::get_num_threads() >= 2 {
        2
    } else {
        1
    }
}

pub(in crate::service_runtime) struct Resident {
    model: GteClassifier,
    compiler: GteCompiler,
    lanes: usize,
    // Drop after weights and tokenizer, including on revocation.
    _reservation: Option<airk_kernel::service_resources::OptionalReservation>,
}

impl Resident {
    pub(super) fn open(
        bundle: Bundle,
        lanes: usize,
        reservation: Option<airk_kernel::service_resources::OptionalReservation>,
    ) -> Result<Self, ReadRefusal> {
        let compiler =
            GteCompiler::from_verified(bundle.tokenizer).map_err(|_| ReadRefusal::Integrity)?;
        let model = GteClassifier::from_verified(bundle.config, bundle.weights)
            .map_err(|_| ReadRefusal::Integrity)?;
        Ok(Self {
            model,
            compiler,
            lanes,
            _reservation: reservation,
        })
    }

    pub(super) fn score(
        &self,
        query: &str,
        input: &[String],
        stop: &CancellationToken,
        select_deadline: impl FnOnce(Duration) -> Instant,
    ) -> Result<Scored, ReadRefusal> {
        let route = GteRoute::Cpu;
        if input.is_empty() || input.len() > route.max_pairs() {
            return Err(ReadRefusal::Budget);
        }
        let query = self
            .compiler
            .query(query)
            .map_err(|_| ReadRefusal::Budget)?;
        let pairs = input
            .iter()
            .map(|text| self.compiler.pair(&query, text, route))
            .collect::<Result<Vec<_>>>()
            .map_err(|_| ReadRefusal::Budget)?;
        let deadline = select_deadline(request_budget(&pairs));
        let expired = || stop.is_cancelled() || Instant::now() >= deadline;
        let run = |pair: &GtePair| {
            self.model.forward(&pair.input_ids, || {
                if expired() {
                    Err(ReadRefusal::TimedOut)
                } else {
                    Ok(())
                }
            })
        };
        let logits = score_prefix(&pairs, expired, vec![run; self.lanes])?;
        let passage_tokens = pairs[..logits.len()]
            .iter()
            .map(|p| p.scored_passage_tokens)
            .collect();
        Ok(Scored {
            logits,
            passage_tokens,
            query_tokens: query.scored_tokens,
        })
    }

    #[cfg(all(test, feature = "gte-model-tests"))]
    pub(super) fn qualify_long_pair(
        &self,
        check: impl FnMut() -> Result<(), ReadRefusal> + Send,
    ) -> Result<f32, ReadRefusal> {
        let query = self
            .compiler
            .query("Question")
            .map_err(|_| ReadRefusal::Budget)?;
        let pair = self
            .compiler
            .pair(&query, &" z".repeat(600), GteRoute::Cpu)
            .map_err(|_| ReadRefusal::Budget)?;
        assert_eq!(pair.input_ids.len(), 512);
        self.model.forward(&pair.input_ids, check)
    }

    pub(super) fn qualify_pair(
        &self,
        query: &str,
        passage: &str,
        expected_ids: &[i64],
        deadline: Instant,
    ) -> Result<f32> {
        let query = self.compiler.query(query)?;
        let pair = self.compiler.pair(&query, passage, GteRoute::Cpu)?;
        ensure!(
            pair.input_ids == expected_ids
                && query.scored_tokens.is_none()
                && pair.scored_passage_tokens.is_none(),
            "gte tokenizer differs from the frozen pair"
        );
        self.model
            .forward(&pair.input_ids, || {
                if Instant::now() >= deadline {
                    Err(ReadRefusal::TimedOut)
                } else {
                    Ok(())
                }
            })
            .map_err(|reason| anyhow::anyhow!("gte frozen pair refused: {reason:?}"))
    }
}

/// The scored rank-order prefix of one request.
pub(super) struct Scored {
    pub(super) logits: Vec<f32>,
    /// For each scored pair: the leading passage tokens scored, when the
    /// passage was shortened.
    pub(super) passage_tokens: Vec<Option<u32>>,
    /// The leading query tokens scored, when the query was shortened.
    pub(super) query_tokens: Option<u32>,
}

/// Run `pairs` in rank order until `expired` reports the deadline, and
/// return the finished prefix. Each lane takes the next
/// unstarted pair and runs it on the shared model.
/// The deadline also terminates the pairs in flight, which then fail; those
/// are dropped, and the prefix is the leading run of finished pairs. A
/// failure before the deadline refuses the request, and no finished leading
/// pair is a timeout.
fn score_prefix<P, R>(
    pairs: &[P],
    expired: impl Fn() -> bool + Sync,
    runners: Vec<R>,
) -> Result<Vec<f32>, ReadRefusal>
where
    P: Sync,
    R: FnMut(&P) -> Result<f32, ReadRefusal> + Send,
{
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    };

    let next = AtomicUsize::new(0);
    let stop = AtomicBool::new(false);
    let slots: Vec<Mutex<Option<Result<f32, ReadRefusal>>>> =
        pairs.iter().map(|_| Mutex::new(None)).collect();
    let work = |mut run: R| {
        while !stop.load(Ordering::Acquire) && !expired() {
            let index = next.fetch_add(1, Ordering::AcqRel);
            let Some(pair) = pairs.get(index) else {
                break;
            };
            let outcome = run(pair);
            if matches!(outcome, Err(ReadRefusal::TimedOut)) && expired() {
                break;
            }
            if outcome.is_err() {
                stop.store(true, Ordering::Release);
            }
            *slots[index]
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(outcome);
        }
    };
    let mut runners = runners.into_iter();
    let first = runners.next().ok_or(ReadRefusal::Runtime)?;
    std::thread::scope(|scope| {
        for run in runners {
            scope.spawn(|| work(run));
        }
        work(first);
    });
    let mut logits = Vec::with_capacity(pairs.len());
    for slot in slots {
        match slot
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
        {
            Some(Ok(logit)) => logits.push(logit),
            Some(Err(reason)) => return Err(reason),
            None => break,
        }
    }
    if logits.is_empty() {
        return Err(ReadRefusal::TimedOut);
    }
    Ok(logits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gte_memory_boundaries_and_release() -> anyhow::Result<()> {
        use airk_core::{identity::Incarnation, service_resources::ResourceConfiguration};
        use airk_kernel::service_resources::Resources;

        let limits = ResourceConfiguration {
            memory_bytes: Some(8 << 30),
            ..Default::default()
        };
        for (available, lanes) in [
            (None, 0),
            (Some((1536 << 20) - 1), 0),
            (Some(1536 << 20), 1),
            (Some((1792 << 20) - 1), 1),
            (Some(1792 << 20), 2),
        ] {
            let resources = Resources::new(limits.clone(), 8, Some(16 << 30))?;
            let before = resources.snapshot().memory_reserved_bytes;
            let result = admit_lanes(2, |bytes| {
                resources
                    .reserve_optional(Incarnation::from_bytes([1; 16]), bytes, available)
                    .ok()
            });
            if lanes == 0 {
                assert!(matches!(result, Err(ReadRefusal::InsufficientHostMemory)));
            } else {
                let (policy, charge) = result.unwrap();
                assert_eq!(policy, lanes);
                let expected = if lanes == 2 { 1536 } else { 1280 };
                assert_eq!(
                    resources.snapshot().memory_reserved_bytes - before,
                    expected << 20
                );
                drop(charge);
            }
            assert_eq!(resources.snapshot().memory_reserved_bytes, before);
        }
        Ok(())
    }

    #[test]
    fn gte_memory_limit_accounts_for_embedding_and_releases_a_failed_open() -> anyhow::Result<()> {
        use airk_core::{identity::Incarnation, service_resources::ResourceConfiguration};
        use airk_kernel::service_resources::Resources;
        let limits = ResourceConfiguration {
            memory_bytes: Some(8 << 30),
            ..Default::default()
        };
        let resources = Resources::new(limits, 8, Some(16 << 30))?;
        let snapshot = resources.snapshot();
        // The kernel already includes the resident embedding engine in its base charge.
        let room = snapshot.memory_limit_bytes
            - snapshot.memory_reserved_bytes
            - snapshot.query_headroom_bytes;
        assert!(room >= FIRST_LANE_BYTES + EXTRA_LANE_BYTES);
        let other = resources.reserve_optional(
            Incarnation::from_bytes([1; 16]),
            room - FIRST_LANE_BYTES,
            Some(16 << 30),
        )?;
        let occupied = resources.snapshot().memory_reserved_bytes;
        let (policy, charge) = admit_lanes(2, |bytes| {
            resources
                .reserve_optional(Incarnation::from_bytes([2; 16]), bytes, Some(16 << 30))
                .ok()
        })
        .map_err(|r| anyhow::anyhow!("{r:?}"))?;
        assert_eq!(policy, 1);
        let invalid = Bundle {
            config: b"{}",
            weights: &[],
            tokenizer: &[],
        };
        assert!(matches!(
            Resident::open(invalid, policy, Some(charge)),
            Err(ReadRefusal::Integrity)
        ));
        assert_eq!(resources.snapshot().memory_reserved_bytes, occupied);
        drop(other);
        assert_eq!(
            resources.snapshot().memory_reserved_bytes,
            snapshot.memory_reserved_bytes
        );
        Ok(())
    }

    #[test]
    fn gte_request_budget_uses_the_longest_compiled_pair() {
        let pair = |tokens| GtePair {
            input_ids: vec![0; tokens],
            scored_passage_tokens: None,
        };
        assert_eq!(
            request_budget(&[pair(24), pair(256), pair(100)]),
            Duration::from_secs(6)
        );
        assert_eq!(
            request_budget(&[pair(24), pair(257), pair(256)]),
            Duration::from_secs(12)
        );
    }

    #[test]
    fn gte_expired_load_never_requests_model_bytes() {
        assert!(matches!(
            Bundle::from_source(Instant::now(), |_| panic!("expired asset read")),
            Err(ReadRefusal::TimedOut)
        ));
    }

    #[test]
    fn the_deadline_keeps_the_scored_prefix_in_rank_order() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        // An injected clock: `ticks` counts deadline checks, and the deadline
        // passes at `expires_at`.
        let run = |expires_at: usize, fail_at: Option<usize>| {
            let ticks = AtomicUsize::new(0);
            let ran = AtomicUsize::new(0);
            let result = score_prefix(
                &[0.5_f32, 0.25, 0.75, 0.125],
                || ticks.fetch_add(1, Ordering::SeqCst) + 1 > expires_at,
                vec![|logit: &f32| {
                    if fail_at == Some(ran.fetch_add(1, Ordering::SeqCst) + 1) {
                        Err(ReadRefusal::TimedOut)
                    } else {
                        Ok(*logit)
                    }
                }],
            );
            (result, ran.load(Ordering::SeqCst))
        };
        // No deadline: every pair, in the order offered.
        assert_eq!(run(usize::MAX, None), (Ok(vec![0.5, 0.25, 0.75, 0.125]), 4));
        // The deadline passes after two pairs: the third never starts.
        assert_eq!(run(2, None), (Ok(vec![0.5, 0.25]), 2));
        // The deadline terminates the third pair in flight: the prefix stands.
        assert_eq!(run(3, Some(3)), (Ok(vec![0.5, 0.25]), 3));
        // A failure before the deadline refuses the whole request.
        assert_eq!(run(usize::MAX, Some(2)), (Err(ReadRefusal::TimedOut), 2));
        // Nothing finished before the deadline is a timeout, not a score.
        assert_eq!(run(0, None), (Err(ReadRefusal::TimedOut), 0));
        assert_eq!(run(1, Some(1)), (Err(ReadRefusal::TimedOut), 1));
    }

    #[test]
    fn side_by_side_sessions_keep_rank_order_and_only_the_leading_finished_pairs() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let pairs = [0.5_f32, 0.25, 0.75, 0.125, 0.625, 0.375, 0.875, 0.0625];
        // Three sessions, no deadline: the logits come back in rank order
        // whichever session scored each pair.
        let all = score_prefix(
            &pairs,
            || false,
            (0..3).map(|_| |logit: &f32| Ok(*logit)).collect(),
        );
        assert_eq!(all, Ok(pairs.to_vec()));
        // The deadline arrives while the second pair is in flight. Later
        // pairs that another session finished are not part of the prefix.
        let expired = AtomicBool::new(false);
        let prefix = score_prefix(
            &pairs,
            || expired.load(Ordering::SeqCst),
            (0..2)
                .map(|_| {
                    |logit: &f32| {
                        if *logit == 0.25 {
                            expired.store(true, Ordering::SeqCst);
                            Err(ReadRefusal::TimedOut)
                        } else {
                            Ok(*logit)
                        }
                    }
                })
                .collect(),
        );
        assert_eq!(prefix, Ok(vec![0.5]));
    }
}

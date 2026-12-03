// SPDX-License-Identifier: Apache-2.0
//! CUDA arena planning for the fixed-width Qwen export.

use airk_core::workbench_scoring::MemoryFitRefusal;
use std::num::NonZeroUsize;

const GIB: u64 = 1 << 30;
// Initial 0.6B scratch estimates. Native evidence fixes the release profile's
// arena and host working set. Retain headroom inside and outside that arena.
const FIXED_BYTES: u64 = 2 * GIB;
const ROW_BYTES: u64 = GIB;
const ARENA_MARGIN: u64 = GIB / 2;
const DEVICE_MARGIN: u64 = 2 * GIB;
const MAX_ROWS: u64 = 8;

pub(super) fn cuda_host_fit(
    available_physical: u64,
    working_set: u64,
) -> Result<(), MemoryFitRefusal> {
    use airk_core::workbench_scoring::HOST_MEMORY_SAFETY_MARGIN;
    if available_physical.saturating_sub(HOST_MEMORY_SAFETY_MARGIN) < working_set {
        Err(MemoryFitRefusal::InsufficientHostMemory)
    } else {
        Ok(())
    }
}

pub(super) struct CudaBatch {
    pub(super) arena: u64,
    pub(super) rows: NonZeroUsize,
}

pub(super) fn cuda_batch(device_free: u64, configured_arena: u64) -> Option<CudaBatch> {
    let arena = configured_arena.min(device_free.saturating_sub(DEVICE_MARGIN));
    let rows = arena.saturating_sub(FIXED_BYTES + ARENA_MARGIN) / ROW_BYTES;
    Some(CudaBatch {
        arena,
        rows: NonZeroUsize::new(rows.min(MAX_ROWS) as usize)?,
    })
}

pub(super) fn sequential<T, E>(
    rows: usize,
    chunk: NonZeroUsize,
    mut run: impl FnMut(std::ops::Range<usize>) -> Result<Vec<T>, E>,
) -> Result<Vec<T>, E> {
    let mut all = Vec::with_capacity(rows);
    for start in (0..rows).step_by(chunk.get()) {
        let end = start.saturating_add(chunk.get()).min(rows);
        all.extend(run(start..end)?);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn larger_arena_fits_more_rows_and_smaller_fit_reduces_chunk() {
        let measured = cuda_batch(8 * GIB, 5 * GIB).expect("measured fit");
        assert_eq!(measured.rows.get(), 2);
        assert_eq!(measured.arena, 5 * GIB);
        let smaller = cuda_batch(6 * GIB, 5 * GIB).expect("smaller fit");
        assert_eq!(smaller.rows.get(), 1);
        assert_eq!(smaller.arena, 4 * GIB);
        assert!(cuda_batch(5 * GIB, 5 * GIB).is_none());
    }

    #[test]
    fn cuda_fit_uses_live_physical_ram_and_keeps_margin_above_measured_demand() {
        let working_set = 3 * GIB;
        let required = 5 * GIB;
        assert_eq!(
            cuda_host_fit(4 << 30, working_set),
            Err(MemoryFitRefusal::InsufficientHostMemory)
        );
        assert_eq!(
            cuda_host_fit(required - 1, working_set),
            Err(MemoryFitRefusal::InsufficientHostMemory)
        );
        assert_eq!(cuda_host_fit(required, working_set), Ok(()));
        assert_eq!(cuda_host_fit(32 << 30, working_set), Ok(()));
    }

    #[test]
    fn maximum_request_preserves_unbatched_candidate_order_and_ties() -> Result<(), ()> {
        let scores = [3, 5, 5, -1, 4, 4, 2, 3];
        let fit = cuda_batch(8 * GIB, 5 * GIB).expect("measured fit");
        let mut calls = Vec::new();
        let result = sequential(scores.len(), fit.rows, |range| {
            calls.push(range.clone());
            Ok::<_, ()>(scores[range].to_vec())
        })?;
        assert_eq!(calls, [0..2, 2..4, 4..6, 6..8]);
        assert_eq!(result, scores);
        let mut rank: Vec<_> = (0..result.len()).collect();
        rank.sort_by_key(|&index| (std::cmp::Reverse(result[index]), index));
        assert_eq!(rank, [1, 2, 4, 5, 0, 7, 6, 3]);
        Ok(())
    }
}

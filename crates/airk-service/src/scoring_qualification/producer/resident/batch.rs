// SPDX-License-Identifier: Apache-2.0
//! CUDA arena planning for the fixed-width Qwen export.

use airk_core::workbench_scoring::MemoryFitRefusal;
use std::num::NonZeroUsize;

const GIB: u64 = 1 << 30;
// The 12 GiB arena completed two 1,024-token rows at a measured 11.2 GB
// dedicated peak. Budget the graph and scratch separately, with a further
// GiB inside the arena and at least two GiB outside it.
const FIXED_BYTES: u64 = 5 * GIB;
const ROW_BYTES: u64 = 3 * GIB;
const ARENA_MARGIN: u64 = GIB;
const DEVICE_MARGIN: u64 = 2 * GIB;
const MEASURED_ROWS: u64 = 2;
// Keep measured maximum staging/runtime demand plus OS headroom. The
// qualification ceiling is a reporting limit, never a runtime RAM cap.
pub(super) const MEASURED_CUDA_HOST_BYTES: u64 = 12_595_552_256;
pub(super) const CUDA_HOST_MARGIN_BYTES: u64 = 2 * GIB;

pub(super) fn cuda_host_fit(available_physical: u64) -> Result<(), MemoryFitRefusal> {
    if available_physical.saturating_sub(CUDA_HOST_MARGIN_BYTES) < MEASURED_CUDA_HOST_BYTES {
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
        rows: NonZeroUsize::new(rows.min(MEASURED_ROWS) as usize)?,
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
    fn measured_arena_fits_two_rows_and_smaller_fit_reduces_chunk() {
        let measured = cuda_batch(16 * GIB, 12 * GIB).expect("measured fit");
        assert_eq!(measured.rows.get(), 2);
        assert_eq!(measured.arena, 12 * GIB);
        let smaller = cuda_batch(12 * GIB, 12 * GIB).expect("smaller fit");
        assert_eq!(smaller.rows.get(), 1);
        assert_eq!(smaller.arena, 10 * GIB);
        assert!(cuda_batch(11 * GIB - 1, 12 * GIB).is_none());
    }

    #[test]
    fn cuda_fit_uses_live_physical_ram_and_keeps_margin_above_measured_demand() {
        let required = MEASURED_CUDA_HOST_BYTES + CUDA_HOST_MARGIN_BYTES;
        assert_eq!(
            cuda_host_fit(8 << 30),
            Err(MemoryFitRefusal::InsufficientHostMemory)
        );
        assert_eq!(
            cuda_host_fit(required - 1),
            Err(MemoryFitRefusal::InsufficientHostMemory)
        );
        assert_eq!(cuda_host_fit(required), Ok(()));
        assert_eq!(cuda_host_fit(32 << 30), Ok(()));
    }

    #[test]
    fn maximum_request_preserves_unbatched_candidate_order_and_ties() -> Result<(), ()> {
        let scores = [3, 5, 5, -1, 4, 4, 2, 3];
        let fit = cuda_batch(16 * GIB, 12 * GIB).expect("measured fit");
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

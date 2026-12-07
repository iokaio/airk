// SPDX-License-Identifier: Apache-2.0
//! FP16 GPU route admission, a bounded synthetic provider proof, and logits.

use airk_core::workbench_scoring::{GteRoute, ReadRefusal};
use airk_retrieval::{
    cuda::{
        CudaDevice, DriverMismatch, PlacementObservation, PrerequisiteMismatch,
        PrerequisiteMissing, UntrustedLibraryLocation, is_device_capacity_failure,
    },
    native_inference::ServiceComputeScope,
    workbench_scoring::GteBatch,
};
use ort::{
    execution_providers::{ArenaExtendStrategy, CUDAExecutionProvider},
    session::{RunOptions, Session, builder::SessionBuilder},
    value::TensorRef,
};
use serde::Serialize;
use std::{collections::BTreeMap, sync::Arc, time::Instant};

const CUDA_PROVIDER: &str = "CUDAExecutionProvider";
const ARENA_BYTES: u64 = 2 << 30;
// A6000 setup measured about 0.3 GiB outside the arena. Reserve 0.5 GiB.
const HEADROOM_BYTES: u64 = 512 << 20;
const EXPECTED_NODE_COUNT: usize = 969;
const MAX_CPU_HELPERS: usize = 9;
const CPU_HELPERS: &[&str] = &["Concat", "Equal", "Gather", "Unsqueeze", "Where"];

#[derive(Serialize)]
pub(super) struct Placement {
    provider: &'static str,
    gpu_nodes: usize,
    cpu_shape_helpers: BTreeMap<String, usize>,
}

pub(super) struct GpuSession {
    session: Option<Session>,
    placement: Placement,
    device: Arc<CudaDevice>,
}

/// anyhow's `is` sees context layers; the source chain sees wrapped causes.
fn caused_by<T: std::error::Error + Send + Sync + 'static>(error: &anyhow::Error) -> bool {
    error.is::<T>() || error.chain().any(|cause| cause.is::<T>())
}

/// The last GPU admission error chain, for the verification command's
/// diagnostics. Status and reads still carry only the typed reason.
static LAST_ADMISSION_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(super) fn last_admission_error() -> Option<String> {
    LAST_ADMISSION_ERROR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

fn library_refusal(error: anyhow::Error) -> ReadRefusal {
    *LAST_ADMISSION_ERROR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(format!("{error:#}"));
    if caused_by::<PrerequisiteMissing>(&error) {
        ReadRefusal::PrerequisiteMissing
    } else if caused_by::<PrerequisiteMismatch>(&error) {
        ReadRefusal::PrerequisiteMismatch
    } else if caused_by::<UntrustedLibraryLocation>(&error) {
        ReadRefusal::UntrustedLibraryLocation
    } else if caused_by::<DriverMismatch>(&error) {
        ReadRefusal::DriverMismatch
    } else {
        ReadRefusal::ProviderUnavailable
    }
}

fn device_refusal(error: anyhow::Error, deadline: Instant) -> ReadRefusal {
    if error.is::<DriverMismatch>() {
        ReadRefusal::DriverMismatch
    } else if is_device_capacity_failure(&error) {
        ReadRefusal::InsufficientDiscreteMemory
    } else if Instant::now() >= deadline {
        ReadRefusal::TimedOut
    } else {
        ReadRefusal::Runtime
    }
}

impl GpuSession {
    pub(super) fn open(
        builder: SessionBuilder,
        graph: &[u8],
        route: GteRoute,
        lease: Arc<airk_store::service::ServiceLease>,
        options: &RunOptions,
        deadline: Instant,
    ) -> Result<Self, ReadRefusal> {
        // SAFETY: this thread retains the actual exclusive service lease until
        // loading and the synchronous warmup have settled. The selected device
        // holds the same lease for the session lifetime.
        let _scope = unsafe { ServiceComputeScope::enter() }.map_err(|_| ReadRefusal::Runtime)?;
        let runtime =
            airk_host::gpu_runtime::admit_workbench(lease, deadline).map_err(library_refusal)?;
        let adapter = runtime
            .discover_adapters(deadline)
            .map_err(library_refusal)?
            .into_iter()
            .find(|adapter| adapter.ordinal == 0)
            .ok_or(ReadRefusal::DriverMismatch)?;
        let device = runtime
            .device(adapter.uuid, deadline)
            .map_err(library_refusal)?;
        let reservation = device
            .reserve_cold_load(ARENA_BYTES, HEADROOM_BYTES, deadline)
            .map_err(|error| device_refusal(error, deadline))?;
        let provider = CUDAExecutionProvider::default()
            .with_device_id(device.ordinal())
            .with_tf32(false)
            .with_arena_extend_strategy(ArenaExtendStrategy::SameAsRequested)
            .with_memory_limit(ARENA_BYTES as usize)
            .build()
            .error_on_failure();
        let mut session = builder
            .with_execution_providers([provider])
            .map_err(|error| {
                library_refusal(anyhow::anyhow!("CUDA session registration: {error}"))
            })?
            .commit_from_memory(graph)
            .map_err(|error| {
                library_refusal(anyhow::anyhow!("CUDA session registration: {error}"))
            })?;
        let native = (|| {
            let placement = device
                .verified_placement(&session)
                .map_err(|_| ReadRefusal::ProviderPlacement)?;
            let placement = validate_placement(EXPECTED_NODE_COUNT, MAX_CPU_HELPERS, placement)?;
            if Instant::now() >= deadline {
                return Err(ReadRefusal::TimedOut);
            }

            // Force the largest admitted allocation before accepting source text.
            let rows = route.max_pairs();
            let width = route.max_pair_tokens();
            let mut ids = vec![100_i64; rows * width];
            for pair in ids.chunks_exact_mut(width) {
                pair[0] = 50281;
                pair[width / 2] = 50282;
                pair[width - 1] = 50282;
            }
            let batch = GteBatch {
                rows,
                width,
                input_ids: ids,
                attention_mask: vec![1; rows * width],
            };
            Self::run_batch(&mut session, route, &batch, options)?;
            Ok(placement)
        })();
        let settled = reservation
            .settle()
            .map_err(|error| device_refusal(error, deadline));
        if device.poisoned() {
            // A failed native synchronization leaves the allocations in use
            // unknowable. Keep this one bounded session until process teardown.
            std::mem::forget(session);
            return Err(native
                .err()
                .or(settled.err())
                .unwrap_or(ReadRefusal::Runtime));
        }
        let placement = native?;
        settled?;
        Ok(Self {
            session: Some(session),
            placement,
            device,
        })
    }

    pub(super) fn placement(&self) -> &Placement {
        &self.placement
    }

    pub(super) fn score(
        &mut self,
        route: GteRoute,
        batch: &GteBatch,
        options: &RunOptions,
        deadline: Instant,
    ) -> Result<Vec<f32>, ReadRefusal> {
        // SAFETY: the device holds the actual service lease through this call.
        let _scope = unsafe { ServiceComputeScope::enter() }.map_err(|_| ReadRefusal::Runtime)?;
        let session = self.session.as_mut().ok_or(ReadRefusal::Runtime)?;
        // The cold claim forced the largest arena. Check current device
        // identity and keep non-arena headroom for each bounded use.
        let reservation = self
            .device
            .reserve_warm_work(0, HEADROOM_BYTES, deadline)
            .map_err(|error| device_refusal(error, deadline))?;
        let score = Self::run_batch(session, route, batch, options);
        let settled = reservation
            .settle()
            .map_err(|error| device_refusal(error, deadline));
        let score = score?;
        settled?;
        Ok(score)
    }

    fn run_batch(
        session: &mut Session,
        route: GteRoute,
        batch: &GteBatch,
        options: &RunOptions,
    ) -> Result<Vec<f32>, ReadRefusal> {
        let GteBatch {
            rows,
            width,
            input_ids,
            attention_mask,
        } = batch;
        if !(1..=route.max_pairs()).contains(rows)
            || !(4..=route.max_pair_tokens()).contains(width)
            || input_ids.len() != rows * width
            || attention_mask.len() != input_ids.len()
            || attention_mask.chunks_exact(*width).any(|row| {
                let actual = row.partition_point(|&value| value == 1);
                actual < 4 || row[actual..].iter().any(|&value| value != 0)
            })
        {
            return Err(ReadRefusal::Budget);
        }
        let ids = TensorRef::from_array_view(([*rows, *width], input_ids.as_slice()))
            .map_err(|_| ReadRefusal::Runtime)?;
        let mask = TensorRef::from_array_view(([*rows, *width], attention_mask.as_slice()))
            .map_err(|_| ReadRefusal::Runtime)?;
        let outputs = session
            .run_with_options(
                ort::inputs![
                    "input_ids" => ids,
                    "attention_mask" => mask,
                ],
                options,
            )
            .map_err(|_| ReadRefusal::Runtime)?;
        let logits = outputs.get("logits").ok_or(ReadRefusal::Runtime)?;
        let (shape, values) = logits
            .try_extract_tensor::<half::f16>()
            .map(|(shape, values)| (shape, values.iter().map(|value| value.to_f32()).collect()))
            .or_else(|_| {
                logits
                    .try_extract_tensor::<f32>()
                    .map(|(shape, values)| (shape, values.to_vec()))
            })
            .map_err(|_| ReadRefusal::Runtime)?;
        if shape.as_ref() != [*rows as i64, 1]
            || values.len() != *rows
            || values.iter().any(|value| !value.is_finite())
        {
            return Err(ReadRefusal::Runtime);
        }
        Ok(values)
    }
}

impl Drop for GpuSession {
    fn drop(&mut self) {
        // SAFETY: the device retains the service lease during native release.
        // A failed enter means this thread already holds the compute scope.
        let _scope = unsafe { ServiceComputeScope::enter() }.ok();
        if self.device.poisoned() {
            std::mem::forget(self.session.take());
        } else {
            drop(self.session.take());
        }
    }
}

fn validate_placement(
    expected_nodes: usize,
    max_cpu_helpers: usize,
    observation: PlacementObservation,
) -> Result<Placement, ReadRefusal> {
    if !observation.complete
        || observation.nodes.len() != expected_nodes
        || observation.reported_nodes != expected_nodes as u64
    {
        return Err(ReadRefusal::ProviderPlacement);
    }
    let mut cpu_ops = BTreeMap::new();
    let mut math = false;
    for node in observation.nodes {
        if node.ep == "CPUExecutionProvider" && CPU_HELPERS.contains(&node.op.as_str()) {
            *cpu_ops.entry(node.op).or_insert(0) += 1;
        } else if node.ep != CUDA_PROVIDER {
            return Err(ReadRefusal::ProviderPlacement);
        } else if matches!(
            node.op.as_str(),
            "MatMul" | "FusedMatMul" | "Gemm" | "Attention" | "MultiHeadAttention"
        ) {
            math = true;
        }
    }
    let cpu_count: usize = cpu_ops.values().sum();
    if !math || cpu_count > max_cpu_helpers {
        return Err(ReadRefusal::ProviderPlacement);
    }
    Ok(Placement {
        provider: CUDA_PROVIDER,
        gpu_nodes: expected_nodes - cpu_count,
        cpu_shape_helpers: cpu_ops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proof(cpu_op: &str) -> PlacementObservation {
        let node = |name: &str, provider: &str, op: &str| airk_retrieval::cuda::PlacedNode {
            subgraph_index: 0,
            name: name.into(),
            domain: String::new(),
            op: op.into(),
            ep: provider.into(),
        };
        PlacementObservation {
            scope: "test witness",
            complete: true,
            shim_status: 0,
            ort_error_code: 0,
            reported_nodes: 2,
            reported_string_bytes: 0,
            nodes: vec![
                node("matrix", "CUDAExecutionProvider", "FusedMatMul"),
                node("helper", "CPUExecutionProvider", cpu_op),
            ],
        }
    }

    #[test]
    fn layered_admission_errors_keep_their_typed_prerequisite_reason() {
        let missing = anyhow::Error::new(PrerequisiteMissing)
            .context("cudnn64_9.dll")
            .context("CUDA closure admission");
        assert_eq!(library_refusal(missing), ReadRefusal::PrerequisiteMissing);
        let mismatch = anyhow::Error::new(PrerequisiteMismatch).context("cublas64_12.dll");
        assert_eq!(library_refusal(mismatch), ReadRefusal::PrerequisiteMismatch);
        let location = anyhow::anyhow!("elevated search").context(UntrustedLibraryLocation);
        assert_eq!(
            library_refusal(location),
            ReadRefusal::UntrustedLibraryLocation
        );
        assert_eq!(
            library_refusal(anyhow::anyhow!("provider registration failed")),
            ReadRefusal::ProviderUnavailable
        );
    }

    #[test]
    fn placement_requires_gpu_math_and_only_bounded_cpu_shape_helpers() {
        let accepted = validate_placement(2, 1, proof("Gather")).unwrap();
        assert_eq!(accepted.gpu_nodes, 1);
        assert_eq!(
            accepted.cpu_shape_helpers,
            BTreeMap::from([("Gather".into(), 1)])
        );
        for op in [
            "MatMul",
            "Gelu",
            "Attention",
            "Softmax",
            "LayerNormalization",
        ] {
            assert!(matches!(
                validate_placement(2, 1, proof(op)),
                Err(ReadRefusal::ProviderPlacement)
            ));
        }
        assert!(matches!(
            validate_placement(3, 1, proof("Gather")),
            Err(ReadRefusal::ProviderPlacement)
        ));
        assert!(matches!(
            validate_placement(2, 0, proof("Gather")),
            Err(ReadRefusal::ProviderPlacement)
        ));
    }
}

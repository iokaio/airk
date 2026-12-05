// SPDX-License-Identifier: Apache-2.0
//! FP16 GPU route admission, a bounded synthetic provider proof, and logits.

use airk_core::workbench_scoring::{GteRoute, ReadRefusal};
use airk_process::directory::OpenedDirectory;
use airk_retrieval::workbench_scoring::GteBatch;
use ort::{
    execution_providers::{ArenaExtendStrategy, CUDAExecutionProvider},
    session::{RunOptions, Session, builder::SessionBuilder},
    value::TensorRef,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
    time::Instant,
};

mod cuda;
#[cfg(windows)]
mod windows_libraries;

const CUDA_PROVIDER: &str = "CUDAExecutionProvider";
const DEVICE_ADMISSION_BYTES: u64 = 2 << 30;
const PLACEMENT_TRACE_BYTES: u64 = 8 << 20;
const EXPECTED_NODE_COUNT: usize = 969;
const MAX_CPU_HELPERS: usize = 9;
const CPU_HELPERS: &[&str] = &["Concat", "Equal", "Gather", "Unsqueeze", "Where"];

#[derive(Serialize)]
pub(super) struct Placement {
    provider: &'static str,
    gpu_nodes: usize,
    cpu_shape_helpers: BTreeMap<String, usize>,
}

/// The native session settles before releasing the driver mapping.
pub(super) struct GpuSession {
    session: Session,
    placement: Placement,
    _driver: cuda::Driver,
    #[cfg(windows)]
    _windows_libraries: windows_libraries::VendorSearch,
}

impl GpuSession {
    pub(super) fn open(
        builder: SessionBuilder,
        graph: &[u8],
        route: GteRoute,
        scratch_root: &Path,
        options: &RunOptions,
        deadline: Instant,
    ) -> Result<Self, ReadRefusal> {
        #[cfg(windows)]
        let windows_libraries = windows_libraries::VendorSearch::admit()?;
        let driver = cuda::Driver::open()?;
        if driver.probe(0)? < DEVICE_ADMISSION_BYTES {
            return Err(ReadRefusal::InsufficientDiscreteMemory);
        }
        let trace = tempfile::Builder::new()
            .prefix("gte-placement-")
            .tempdir_in(scratch_root)
            .map_err(|_| ReadRefusal::ProviderPlacement)?;
        let directory =
            OpenedDirectory::open(trace.path()).map_err(|_| ReadRefusal::ProviderPlacement)?;
        let provider = CUDAExecutionProvider::default()
            .with_device_id(0)
            .with_tf32(false)
            .with_arena_extend_strategy(ArenaExtendStrategy::SameAsRequested)
            .with_memory_limit(DEVICE_ADMISSION_BYTES as usize)
            .build()
            .error_on_failure();
        let mut session = builder
            .with_profiling(trace.path().join("ort"))
            .map_err(|_| ReadRefusal::ProviderPlacement)?
            .with_execution_providers([provider])
            .map_err(|_| ReadRefusal::ProviderUnavailable)?
            .commit_from_memory(graph)
            .map_err(|_| ReadRefusal::ProviderUnavailable)?;
        if Instant::now() >= deadline {
            return Err(ReadRefusal::TimedOut);
        }
        // A single largest admitted tensor forces placement and allocation
        // before accepting user text. Its useful work also warms the session.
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
        let output = Self::run_batch(&mut session, route, &batch, options);
        let report = session
            .end_profiling()
            .map_err(|_| ReadRefusal::ProviderPlacement)?;
        output.map_err(|_| ReadRefusal::ProviderPlacement)?;
        let path = Path::new(&report);
        let name = path.file_name().ok_or(ReadRefusal::ProviderPlacement)?;
        if path.parent() != Some(trace.path()) || !name.to_string_lossy().starts_with("ort_") {
            return Err(ReadRefusal::ProviderPlacement);
        }
        let file = directory
            .open_regular_file(name)
            .map_err(|_| ReadRefusal::ProviderPlacement)?;
        if file
            .metadata()
            .map_err(|_| ReadRefusal::ProviderPlacement)?
            .len()
            > PLACEMENT_TRACE_BYTES
        {
            return Err(ReadRefusal::ProviderPlacement);
        }
        let events = serde_json::from_reader(file.take(PLACEMENT_TRACE_BYTES))
            .map_err(|_| ReadRefusal::ProviderPlacement)?;
        let placement = validate_placement(EXPECTED_NODE_COUNT, MAX_CPU_HELPERS, events)?;
        if Instant::now() >= deadline {
            return Err(ReadRefusal::TimedOut);
        }
        Ok(Self {
            session,
            placement,
            _driver: driver,
            #[cfg(windows)]
            _windows_libraries: windows_libraries,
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
    ) -> Result<Vec<f32>, ReadRefusal> {
        Self::run_batch(&mut self.session, route, batch, options)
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

#[derive(Deserialize)]
struct TraceEvent {
    cat: String,
    name: String,
    args: Option<NodeArgs>,
}

#[derive(Deserialize)]
struct NodeArgs {
    provider: Option<String>,
    op_name: Option<String>,
    node_index: Option<String>,
}

fn validate_placement(
    expected_nodes: usize,
    max_cpu_helpers: usize,
    events: Vec<TraceEvent>,
) -> Result<Placement, ReadRefusal> {
    let mut cpu_ops = BTreeMap::new();
    let mut math = false;
    let mut nodes = BTreeSet::new();
    let mut runs = 0;
    for event in events {
        if event.cat == "Session" && event.name == "model_run" {
            runs += 1;
        }
        if event.cat != "Node" {
            continue;
        }
        let Some(NodeArgs {
            provider: Some(provider),
            op_name: Some(op),
            node_index: Some(node),
        }) = event.args
        else {
            return Err(ReadRefusal::ProviderPlacement);
        };
        if !event.name.ends_with("_kernel_time") || !nodes.insert(node) {
            return Err(ReadRefusal::ProviderPlacement);
        }
        if provider == "CPUExecutionProvider" && CPU_HELPERS.contains(&op.as_str()) {
            *cpu_ops.entry(op).or_insert(0) += 1;
        } else if provider != CUDA_PROVIDER {
            return Err(ReadRefusal::ProviderPlacement);
        } else if matches!(
            op.as_str(),
            "MatMul" | "FusedMatMul" | "Gemm" | "Attention" | "MultiHeadAttention"
        ) {
            math = true;
        }
    }
    let cpu_count: usize = cpu_ops.values().sum();
    if runs != 1 || !math || cpu_count > max_cpu_helpers || nodes.len() != expected_nodes {
        return Err(ReadRefusal::ProviderPlacement);
    }
    Ok(Placement {
        provider: CUDA_PROVIDER,
        gpu_nodes: nodes.len() - cpu_count,
        cpu_shape_helpers: cpu_ops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proof(cpu_op: &str) -> Vec<TraceEvent> {
        let trace = serde_json::json!([
            {"cat":"Session","name":"model_run"},
            {"cat":"Node","name":"gpu_kernel_time","args":{
                "provider":"CUDAExecutionProvider","op_name":"FusedMatMul","node_index":"10"
            }},
            {"cat":"Node","name":"cpu_kernel_time","args":{
                "provider":"CPUExecutionProvider","op_name":cpu_op,"node_index":"11"
            }}
        ]);
        serde_json::from_value(trace).unwrap()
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

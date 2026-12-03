// SPDX-License-Identifier: Apache-2.0
//! Private unsigned, offline scorer exercise. This module cannot admit a production offer.

use super::{Route, force_profile, probe, selected_offer};
use airk_core::{
    arbiter::CompilerProfile,
    identity::Sha256Digest,
    workbench_scoring::{Backend, Target, Vendor},
};
use airk_retrieval::arbiter::compiler::{Candidate, Compiler, focus::compiler_profile};
use anyhow::{Context, Result, ensure};
use ort::{
    execution_providers::{
        ArbitrarilyConfigurableExecutionProvider, ArenaExtendStrategy, CUDAExecutionProvider,
        WebGPUExecutionProvider,
    },
    logging::LogLevel,
    session::{Session, builder::GraphOptimizationLevel},
    value::Tensor,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{self, Command},
};

// The statically linked Dawn D3D12 provider uses the SDK DirectX GUIDs.
#[link(name = "dxguid")]
unsafe extern "system" {}

const WIDTH: usize = 1024;
const PAIRS: &str = include_str!("../../../../../scripts/workbench-scoring/smoke-pairs.json");
const WITNESS: &str = include_str!("../../../../../scripts/workbench-scoring/smoke-tensors.json");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Pair {
    id: String,
    question: String,
    relevant: String,
    control: String,
}

#[derive(Deserialize)]
struct Witness {
    fixture_sha256: Sha256Digest,
    tokenizer_sha256: Sha256Digest,
    rows: Vec<WitnessRow>,
}

#[derive(Deserialize)]
struct WitnessRow {
    id: String,
    tensor_sha256: Sha256Digest,
}

#[derive(Deserialize)]
struct ExportReceipt {
    backend: String,
    outputs: Vec<Output>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Output {
    file: String,
    bytes: u64,
    sha256: Sha256Digest,
}

fn hold(path: &Path) -> Result<File> {
    ensure!(
        !std::fs::symlink_metadata(path)?.is_symlink(),
        "Scoring smoke input is a symlink"
    );
    Ok(OpenOptions::new().read(true).share_mode(1).open(path)?)
}

fn graph_inputs(
    directory: &Path,
    expected: Sha256Digest,
) -> Result<(ExportReceipt, Vec<File>, Vec<u8>)> {
    let mut pinned = hold(&directory.join("export-receipt.json"))?;
    let mut bytes = Vec::new();
    (&mut pinned).take(65_537).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 65_536
            && Sha256Digest::from_bytes(Sha256::digest(&bytes).into()) == expected,
        "Scoring smoke export receipt pin mismatch"
    );
    let receipt: ExportReceipt = serde_json::from_slice(&bytes)?;
    let mut handles = vec![pinned];
    let mut tokenizer = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for output in &receipt.outputs {
        let is_weight = output.file.strip_prefix("weights-").is_some_and(|suffix| {
            suffix.len() == 6
                && suffix.as_bytes()[..2].iter().all(u8::is_ascii_digit)
                && suffix.ends_with(".bin")
        });
        ensure!(
            (is_weight
                || matches!(
                    output.file.as_str(),
                    "model.onnx" | "tokenizer.json" | "LICENSE"
                ))
                && names.insert(output.file.as_str())
                && (1..=(1 << 30)).contains(&output.bytes),
            "Scoring smoke output roster differs"
        );
        let mut file = hold(&directory.join(&output.file))?;
        ensure!(
            file.metadata()?.len() == output.bytes,
            "Scoring smoke output length differs"
        );
        let sha = if output.file == "tokenizer.json" {
            ensure!(
                output.bytes <= 64 << 20,
                "Scoring smoke tokenizer exceeds bound"
            );
            file.read_to_end(&mut tokenizer)?;
            Sha256::digest(&tokenizer)
        } else {
            let mut digest = Sha256::new();
            io::copy(&mut file, &mut digest)?;
            digest.finalize()
        };
        ensure!(
            Sha256Digest::from_bytes(sha.into()) == output.sha256,
            "Scoring smoke output hash differs"
        );
        handles.push(file);
    }
    ensure!(
        names.contains("model.onnx")
            && names.contains("tokenizer.json")
            && names.contains("LICENSE")
            && names.contains("weights-00.bin")
            && (4..=19).contains(&names.len()),
        "Incomplete scoring smoke closure"
    );
    Ok((receipt, handles, tokenizer))
}

fn observe_physical_adapter() -> Result<serde_json::Value> {
    let python =
        std::env::var_os("AIRK_WB_SMOKE_PYTHON").context("missing WDDM observer interpreter")?;
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/cuda-component-execution/wddm_capacity_snapshot.py");
    let pid = process::id();
    let sample = Command::new(python)
        .args(["-I", "-B"])
        .arg(script)
        .args(["--pid", &pid.to_string()])
        .output()?;
    ensure!(
        sample.status.success(),
        "The NVIDIA WDDM process observation failed: {}",
        String::from_utf8_lossy(&sample.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&sample.stdout)?;
    ensure!(
        value["requested_pid"] == pid
            && value["dxgi"]["vendor"] == 0x10de
            && value["dxgi"]["device"] == 0x2230
            && value["wddm_bytes"]["process"]["DedicatedUsage"]
                .as_u64()
                .unwrap_or(0)
                > 0,
        "GPU scoring did not retain observable allocations on this NVIDIA adapter"
    );
    Ok(value)
}

#[test]
#[ignore = "private Windows GPU scorer input; approved local fixture and native static GPU closure required"]
fn score_frozen_pairs_in_service() -> Result<()> {
    let receipt_digest = std::env::var("AIRK_WB_SMOKE_EXPORT_SHA256")?.parse::<Sha256Digest>()?;
    let output =
        PathBuf::from(std::env::var_os("AIRK_WB_SMOKE_EXPORT").context("missing export path")?);
    let output = output.canonicalize()?;
    let (receipt, _held, tokenizer) = graph_inputs(&output, receipt_digest)?;
    let backend = match receipt.backend.as_str() {
        "cuda" => Backend::Cuda,
        "webgpu" => Backend::D3d12,
        _ => anyhow::bail!("unsupported Windows scoring smoke backend"),
    };
    let target = Target::WindowsX64;
    let vendors = probe::vendors();
    ensure!(
        vendors.contains(&Vendor::Nvidia),
        "Scoring smoke requires an NVIDIA display device"
    );
    let routes = [Route {
        offer: Some(receipt_digest),
        ..Route::pending(Vendor::Nvidia, backend, false)
    }];
    let enrolled = match backend {
        Backend::Cuda => selected_offer(target, &vendors, &routes, true),
        Backend::D3d12 => {
            ensure!(
                selected_offer(target, &vendors, &routes, true).is_none(),
                "NVIDIA production route chose WebGPU"
            );
            force_profile(
                target,
                &vendors,
                &routes,
                Vendor::Nvidia,
                backend,
                receipt_digest,
            )
        }
        _ => unreachable!(),
    };
    ensure!(
        enrolled == Some(receipt_digest),
        "Scoring smoke selection refused"
    );

    let fixture: Vec<Pair> = serde_json::from_str(PAIRS)?;
    let witness: Witness = serde_json::from_str(WITNESS)?;
    ensure!(
        witness.fixture_sha256 == Sha256Digest::from_bytes(Sha256::digest(PAIRS.as_bytes()).into())
            && witness.tokenizer_sha256
                == Sha256Digest::from_bytes(Sha256::digest(&tokenizer).into())
            && witness.rows.len() == fixture.len() * 2,
        "Frozen scoring witness binding differs"
    );
    let mut expected = witness.rows.iter();
    let mut profile: CompilerProfile = serde_json::from_slice(&compiler_profile(&tokenizer)?)?;
    profile.max_tokens = WIDTH;
    let profile = serde_json::to_vec(&profile)?;
    let compiler = Compiler::from_verified(&profile, &tokenizer)?;
    let mut ids = Vec::new();
    let mut mask = Vec::new();
    let mut positions = Vec::new();
    for pair in &fixture {
        for (suffix, text) in [("relevant", &pair.relevant), ("control", &pair.control)] {
            let candidate = Candidate {
                id: format!("{}-{suffix}", pair.id),
                text: text.clone(),
            };
            let row = expected.next().context("missing scoring tensor witness")?;
            ensure!(
                row.id == candidate.id,
                "Scoring tensor witness order differs"
            );
            let input = compiler.compile("", &pair.question, &[candidate])?;
            let mut hash = Sha256::new();
            for value in input
                .input_ids
                .iter()
                .chain(&input.attention_mask)
                .chain(&input.position_ids)
            {
                hash.update(value.to_le_bytes());
            }
            ensure!(
                Sha256Digest::from_bytes(hash.finalize().into()) == row.tensor_sha256,
                "Native scoring tensors differ from the independent reference"
            );
            ensure!(
                input.input_ids.len() == WIDTH
                    && input.attention_mask.len() == WIDTH
                    && input.position_ids.len() == WIDTH
                    && input.attention_mask.last() == Some(&1)
                    && input.candidate_positions == [2152, 9693],
                "Unexpected Workbench scoring compiler output"
            );
            ids.extend(input.input_ids);
            mask.extend(input.attention_mask);
            positions.extend(input.position_ids);
        }
    }

    let receipt_dir =
        PathBuf::from(std::env::var_os("AIRK_WB_SMOKE_RECEIPTS").context("missing receipt path")?);
    ensure!(
        receipt_dir.is_absolute() && receipt_dir.is_dir(),
        "Scoring smoke receipt directory is invalid"
    );
    let provider = match backend {
        Backend::Cuda => CUDAExecutionProvider::default()
            .with_device_id(0)
            .with_memory_limit(12 << 30)
            .with_arena_extend_strategy(ArenaExtendStrategy::SameAsRequested)
            .build(),
        Backend::D3d12 => WebGPUExecutionProvider::default()
            // ORT 1.30 prefixes provider options as it registers the WebGPU EP.
            .with_arbitrary_config("dawnBackendType", "D3D12")
            .with_arbitrary_config("powerPreference", "high-performance")
            .with_arbitrary_config("enableInt64", "1")
            .with_arbitrary_config("deviceId", "0")
            .build(),
        _ => unreachable!(),
    };
    let provider_name = match backend {
        Backend::Cuda => "CUDAExecutionProvider",
        Backend::D3d12 => "WebGpuExecutionProvider",
        _ => unreachable!(),
    };
    // WebGPU logs while registering provider options, before commit_from_file
    // would otherwise create the Rust wrapper's lazy ORT environment.
    ort::environment::get_environment()?.set_log_level(LogLevel::Info);
    let mut session = Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::Disable)?
        .with_memory_pattern(backend != Backend::Cuda)?
        .with_log_level(LogLevel::Verbose)?
        .with_log_verbosity(1)?
        .with_config_entry("session.disable_cpu_ep_fallback", "1")?
        .with_execution_providers([provider.error_on_failure()])?
        .with_profiling(receipt_dir.join("scorer-ort"))?
        .commit_from_file(output.join("model.onnx"))?;
    let shape = [fixture.len() * 2, WIDTH];
    let inputs = [
        Tensor::from_array((shape, ids))?,
        Tensor::from_array((shape, mask))?,
        Tensor::from_array((shape, positions))?,
    ];

    let mut observed = Vec::new();
    for _ in 0..2 {
        let result = session.run(ort::inputs![
            "input_ids" => &inputs[0], "attention_mask" => &inputs[1], "position_ids" => &inputs[2]
        ])?;
        let (dimensions, scores) = result
            .get("scores")
            .context("missing scores")?
            .try_extract_tensor::<f32>()?;
        ensure!(
            dimensions[..] == [(fixture.len() * 2) as i64, 2],
            "Scoring output shape differs"
        );
        ensure!(
            scores.iter().all(|score| score.is_finite()),
            "Nonfinite score"
        );
        observed.push(scores.to_vec());
    }
    // Keep the model session live while the existing read-only WDDM observer
    // binds this worker PID to the physical NVIDIA adapter.
    let observation = observe_physical_adapter()?;
    let observed_dedicated = observation["wddm_bytes"]["process"]["DedicatedUsage"]
        .as_u64()
        .context("missing dedicated process allocation sample")?;
    let limit = if backend == Backend::Cuda {
        12 << 30
    } else {
        5 << 30
    };
    ensure!(
        observed_dedicated <= limit,
        "Scoring dedicated-memory sample exceeds the profile's device ceiling: {observed_dedicated} > {limit}"
    );
    let trace_path = PathBuf::from(session.end_profiling()?);
    ensure!(
        trace_path.parent() == Some(receipt_dir.as_path()),
        "Unexpected scoring trace path"
    );
    ensure!(
        std::fs::metadata(&trace_path)?.len() <= 64 << 20,
        "Scoring trace exceeds limit"
    );
    let trace: Vec<serde_json::Value> = serde_json::from_reader(File::open(&trace_path)?)?;
    let mut kernels = 0;
    for event in &trace {
        if event["cat"] == "Node"
            && let Some(assigned) = event["args"]["provider"].as_str()
        {
            let operator = event["args"]["op_name"].as_str().unwrap_or_default();
            if !matches!(operator, "MemcpyFromHost" | "MemcpyToHost") {
                ensure!(
                    assigned == provider_name,
                    "Unexpected scoring assignment: {operator} on {assigned}"
                );
                kernels += 1;
            }
        }
    }
    ensure!(
        kernels > 0,
        "Scoring trace contains no provider assignments"
    );
    println!(
        "{}",
        serde_json::json!({
            "schema": "airk.private-workbench-scorer-smoke/1",
            "profile": receipt_digest,
            "provider": provider_name,
            "wddm": observation,
            "model": output.join("model.onnx"),
            "fixture_sha256": Sha256Digest::from_bytes(Sha256::digest(PAIRS.as_bytes()).into()),
            "native_compiler_sha256": Sha256Digest::from_bytes(Sha256::digest(profile).into()),
            "pairs": fixture.iter().map(|pair| &pair.id).collect::<Vec<_>>(),
            "cold_warm_logits": observed,
            "profile_trace": trace_path,
            "profiled_kernel_events": kernels,
            "release_qualification": false,
        })
    );
    for scores in &observed {
        for row in scores.as_chunks::<4>().0 {
            ensure!(
                f64::from(row[1]) - f64::from(row[0]) > f64::from(row[3]) - f64::from(row[2]),
                "Scoring smoke relevant passage did not outrank its control"
            );
        }
    }
    Ok(())
}

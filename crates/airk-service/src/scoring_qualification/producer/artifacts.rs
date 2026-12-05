// SPDX-License-Identifier: Apache-2.0

use super::{HeldFile, ReleaseLock, read};
use airk_core::{
    identity::Sha256Digest,
    runtime_metadata::{SPLIT_INSTALL_MANIFEST_SCHEMA, SplitRuntimeMetadata},
    workbench_scoring::{
        AssetRole, Backend, Catalog, FilePin, PUBLISHER, PackageBinding, Profile, SOURCE_REVISION,
        Target, raw_digest,
    },
};
use airk_installer::runtime_install::InstallManifest;
use airk_process::directory::OpenedDirectory;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

const METADATA: &str = "runtime/airk-runtime.json";
const SCORING_RUNTIME: &str = "runtime/scoring-runtime.json";
const SIGNER_POLICY: &str = include_str!("../../../../../scripts/signing-identity.json");
const COMPILER_LOCK: &[u8] = include_bytes!("../../../../../Cargo.lock");
const SOURCE_LOCK: &str =
    include_str!("../../../../../scripts/workbench-scoring/qwen-06b-source-lock.json");
const STATIC_ORT_LOCK: &[u8] =
    include_bytes!("../../../../../scripts/static-onnx-runtime-lock.json");
const EXPORTER: &[u8] = include_bytes!("../../../../../scripts/workbench-scoring/export_qwen.py");
const GRAPH_BUILDER: &[u8] =
    include_bytes!("../../../../../scripts/workbench-scoring/qwen_graph.py");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Signing {
    schema: String,
    target: Target,
    commit: String,
    cargo_lock_sha256: Sha256Digest,
    source_install_sha256: Sha256Digest,
    install_manifest_sha256: Sha256Digest,
    components: BTreeMap<String, Component>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Component {
    schema: String,
    platform: String,
    target: Target,
    identity: String,
    team_id: Option<String>,
    azure: Value,
    source_sha256: Sha256Digest,
    binary_sha256: Sha256Digest,
    commit: String,
    cargo_lock_sha256: Sha256Digest,
    notarization: Option<Value>,
    verification: Signature,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Signature {
    trust: String,
    timestamp_present: bool,
    signer_thumbprint: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Build {
    schema: u32,
    source: Source,
    profile: String,
    runtime: SplitRuntimeMetadata,
    rustc: String,
    static_ort: Map<String, Value>,
    static_imports: Map<String, Value>,
    airkctl_static_imports: Map<String, Value>,
    embedded_model_smoke: Map<String, Value>,
    admin_assets: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    sha256: Sha256Digest,
    files: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WindowsScoringRuntime {
    schema: String,
    sealed_sha256: Sha256Digest,
    provider_build_sha256: Sha256Digest,
    catalog_sha256: Sha256Digest,
    files: BTreeMap<String, FilePin>,
}

fn valid_digest(value: &Value) -> bool {
    value
        .as_str()
        .and_then(|value| value.parse::<Sha256Digest>().ok())
        .is_some_and(nonzero)
}

fn safe_imports(imports: &Map<String, Value>) -> bool {
    imports.get("schema") == Some(&json!(1))
        && imports.get("external_onnxruntime_imports") == Some(&json!(false))
        && imports
            .get("stdout")
            .and_then(Value::as_str)
            .is_some_and(|stdout| {
                let text = stdout.to_ascii_lowercase();
                !text.is_empty()
                    && ![
                        "onnxruntime.dll",
                        "onnxruntime_providers_",
                        "directml.dll",
                        "winml.dll",
                        "windows.ai.machinelearning.dll",
                        "amdhip64.dll",
                        "rocm",
                    ]
                    .iter()
                    .any(|name| text.contains(name))
            })
}

pub(super) struct Pair {
    images: [(PathBuf, HeldFile); 2],
    provider_files: Vec<(PathBuf, HeldFile)>,
}

impl Pair {
    pub(super) fn verify(
        root: &OpenedDirectory,
        signing: &[u8],
        build: &[u8],
        install: &[u8],
        binding: &PackageBinding,
        review: &ReleaseLock,
        running: bool,
    ) -> Result<Self> {
        let signing: Signing = serde_json::from_slice(signing)?;
        let install_sha256 = raw_digest(install);
        let install: InstallManifest = serde_json::from_slice(install)?;
        let build_sha256 = raw_digest(build);
        let build: Build = serde_json::from_slice(build)?;
        let metadata_bytes = read(root, METADATA)?;
        let metadata = SplitRuntimeMetadata::decode(&metadata_bytes)?;
        let scoring_runtime_bytes = read(root, SCORING_RUNTIME)?;
        let scoring_runtime: WindowsScoringRuntime =
            serde_json::from_slice(&scoring_runtime_bytes)?;
        let version = binding
            .release_tag
            .strip_prefix('v')
            .context("release version")?;
        metadata.validate_target(version, "windows", "x86_64")?;
        let static_lock: Value = serde_json::from_slice(STATIC_ORT_LOCK)?;
        let ort_version = static_lock["ort_version"]
            .as_str()
            .context("ORT lock version")?;
        ensure!(
            version == env!("CARGO_PKG_VERSION")
                && binding.target == Target::WindowsX64
                && install.schema == SPLIT_INSTALL_MANIFEST_SCHEMA
                && install.version == version
                && install.os == metadata.os
                && install.arch == metadata.arch
                && build.runtime == metadata
                && build.schema == 2
                && build.profile == "release"
                && (1..=1_000_000).contains(&build.source.files)
                && nonzero(build.source.sha256)
                && build.source.sha256 == review.source_inputs_sha256
                && build
                    .rustc
                    .lines()
                    .any(|line| line == "host: x86_64-pc-windows-msvc")
                && build.rustc.len() <= 16_384
                && review.static_ort_lock_sha256 == raw_digest(STATIC_ORT_LOCK)
                && scoring_runtime.schema == "airk.workbench.windows-runtime/1"
                && scoring_runtime.catalog_sha256 == binding.catalog_sha256
                && scoring_runtime.provider_build_sha256 == review.static_ort_receipt_sha256
                && nonzero(scoring_runtime.provider_build_sha256)
                && nonzero(scoring_runtime.sealed_sha256)
                && json!({
                    "target": Target::WindowsX64,
                    "build_receipt_sha256": scoring_runtime.provider_build_sha256,
                    "static_link_closure_sha256": scoring_runtime.sealed_sha256,
                    "static_link_supplement_sha256": null,
                    "static_link_recovery_sha256": null,
                    "verified_inputs_sha256": raw_digest(&scoring_runtime_bytes),
                })
                .as_object()
                    == Some(&build.static_ort)
                && safe_imports(&build.static_imports)
                && safe_imports(&build.airkctl_static_imports)
                && build.airkctl_static_imports.get("inference_symbols") == Some(&json!(false))
                && build.embedded_model_smoke.get("schema") == Some(&json!(1))
                && build.embedded_model_smoke.get("source") == Some(&json!("embedded"))
                && build.embedded_model_smoke.get("engine")
                    == Some(&json!(format!("onnxruntime-cpu/{ort_version}")))
                && build.embedded_model_smoke.get("dimensions") == Some(&json!(384))
                && build.embedded_model_smoke.get("repeat_equal") == Some(&json!(true))
                && ["legacy_identity", "pipeline_digest"]
                    .into_iter()
                    .all(|name| {
                        build
                            .embedded_model_smoke
                            .get(name)
                            .and_then(Value::as_str)
                            .and_then(|value| value.parse::<Sha256Digest>().ok())
                            .is_some_and(nonzero)
                    })
                && build.admin_assets.get("inventory_sha256")
                    == Some(&json!(metadata.admin_inventory_sha256))
                && build
                    .admin_assets
                    .get("bundle_sha256")
                    .is_some_and(valid_digest)
                && build_sha256 == binding.build_sha256,
            "Windows C7 build receipt or inventory differs"
        );
        let inventory = |name: &str, digest: Sha256Digest| {
            install
                .files
                .get(name)
                .is_some_and(|value| value == &digest.to_string())
        };
        let service = metadata.service_relative_path()?;
        let client = metadata.cli_relative_path()?;
        ensure!(
            inventory("airk-build.json", binding.build_sha256)
                && inventory("airk-runtime.json", raw_digest(&metadata_bytes))
                && inventory("scoring-runtime.json", raw_digest(&scoring_runtime_bytes))
                && !scoring_runtime.files.is_empty()
                && scoring_runtime.files.len() <= 128
                && scoring_runtime
                    .files
                    .iter()
                    .all(|(path, pin)| { pin.validate().is_ok() && inventory(path, pin.sha256) })
                && inventory(service, binding.service.sha256)
                && inventory(client, binding.client.sha256)
                && metadata.airk_sha256 == binding.service.sha256
                && metadata.airkctl_sha256 == binding.client.sha256,
            "Windows native pair differs from the build and installation inventories"
        );
        let lock = raw_digest(COMPILER_LOCK);
        ensure!(
            signing.schema == "airk-service-pair-signing/1"
                && signing.target == binding.target
                && signing.commit == binding.source_commit
                && signing.cargo_lock_sha256 == lock
                && signing.install_manifest_sha256 == install_sha256
                && nonzero(signing.source_install_sha256)
                && signing.source_install_sha256 != install_sha256
                && signing.components.len() == 2,
            "signed pair receipt differs from the reviewed source and final inventory"
        );
        let policy: Value = serde_json::from_str(SIGNER_POLICY)?;
        let windows = &policy["windows"];
        let azure = json!({
            "account": windows["artifact_signing"]["account"],
            "endpoint": windows["artifact_signing"]["endpoint"],
            "identity_eku": windows["identity_eku"],
            "profile": windows["artifact_signing"]["certificate_profile"],
            "publisher": windows["publisher"],
        });
        let hold = |name: &str, expected: &FilePin, running: bool| -> Result<_> {
            let component = signing
                .components
                .get(name)
                .context("absent signed component")?;
            ensure!(
                component.schema == "airk-native-signing/1"
                    && component.platform == "Windows"
                    && component.target == binding.target
                    && component.commit == binding.source_commit
                    && component.cargo_lock_sha256 == lock
                    && component.azure == azure
                    && component.team_id.is_none()
                    && component.notarization.is_none()
                    && component.identity.len() == 40
                    && component
                        .identity
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit())
                    && component
                        .verification
                        .signer_thumbprint
                        .eq_ignore_ascii_case(&component.identity)
                    && component.verification.trust == "authenticode_valid"
                    && component.verification.timestamp_present
                    && nonzero(component.source_sha256)
                    && component.source_sha256 != expected.sha256
                    && component.binary_sha256 == expected.sha256,
                "Windows component lacks the exact Authenticode verification receipt: {name}"
            );
            let path = Path::new("runtime").join(name);
            let mut file = HeldFile::open(root, &path, true)?;
            file.authenticate(expected, running)?;
            Ok((path, file))
        };
        let images = [
            hold(service, &binding.service, running)?,
            hold(client, &binding.client, false)?,
        ];
        let mut provider_files = Vec::new();
        if running {
            let manifest = PathBuf::from(SCORING_RUNTIME);
            let mut open = HeldFile::open(root, &manifest, false)?;
            open.authenticate(&super::pin(&scoring_runtime_bytes), false)?;
            provider_files.push((manifest, open));
            for (name, pin) in &scoring_runtime.files {
                let path = Path::new("runtime").join(name);
                ensure!(
                    !Path::new(name).is_absolute()
                        && Path::new(name)
                            .components()
                            .all(|component| matches!(component, std::path::Component::Normal(_))),
                    "scoring provider path is outside the held runtime"
                );
                let mut file = HeldFile::open(root, &path, false)?;
                file.authenticate(pin, false)?;
                provider_files.push((path, file));
            }
        }
        let pair = Self {
            images,
            provider_files,
        };
        pair.recheck(root)?;
        Ok(pair)
    }

    #[cfg(all(windows, target_arch = "x86_64", feature = "workbench-scoring-windows"))]
    pub(super) fn paths(&self) -> [&Path; 2] {
        [&self.images[0].0, &self.images[1].0]
    }

    pub(super) fn recheck(&self, root: &OpenedDirectory) -> Result<()> {
        for (path, file) in &self.images {
            file.recheck(root, path, true)?;
        }
        for (path, file) in &self.provider_files {
            file.recheck(root, path, false)?;
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct ExportFile {
    file: String,
    bytes: u64,
    sha256: Sha256Digest,
}

#[derive(Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct SourceFile {
    file: String,
    bytes: u64,
    sha256: Sha256Digest,
    git_blob: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PromptPins {
    prefix: Sha256Digest,
    suffix: Sha256Digest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportReceipt {
    publisher: String,
    revision: String,
    backend: String,
    bits: u8,
    block: u32,
    quantized_parameters: u64,
    opset: u32,
    nodes: u32,
    graph_initializers: u32,
    source_roster_sha256: Sha256Digest,
    prompt_sha256: PromptPins,
    source_pins: Vec<SourceFile>,
    exporter: Vec<ExportFile>,
    outputs: Vec<ExportFile>,
    command: Vec<String>,
    tools: BTreeMap<String, String>,
    elapsed_seconds: f64,
}

#[derive(Deserialize)]
struct SourceLock {
    publisher: String,
    revision: String,
    files: Vec<SourceFile>,
}

fn accepted_exporter(provider: Backend) -> Result<[ExportFile; 2]> {
    let graph = if provider == Backend::Cpu {
        (GRAPH_BUILDER.len() as u64, raw_digest(GRAPH_BUILDER))
    } else {
        // The verified CUDA and WebGPU exports precede the CPU-only padding trim.
        (
            11_293,
            "a43f7793cfcb1ead0d03d2b1d8d9062213182a875c01cf2478919f68ffcd9a10".parse()?,
        )
    };
    Ok([
        ExportFile {
            file: "export_qwen.py".into(),
            bytes: EXPORTER.len() as u64,
            sha256: raw_digest(EXPORTER),
        },
        ExportFile {
            file: "qwen_graph.py".into(),
            bytes: graph.0,
            sha256: graph.1,
        },
    ])
}

pub(super) fn verify_export(bytes: &[u8], profile: &Profile) -> Result<()> {
    let report: ExportReceipt = serde_json::from_slice(bytes)?;
    let source: SourceLock = serde_json::from_str(SOURCE_LOCK)?;
    let (backend, bits) = match profile.runtime.backend {
        Backend::Cpu => ("cpu", 4),
        Backend::Cuda => ("cuda", 8),
        Backend::D3d12 => ("webgpu", 4),
        _ => anyhow::bail!("unsupported Windows scoring provider"),
    };
    ensure!(
        report.publisher == PUBLISHER
            && report.publisher == source.publisher
            && report.revision == SOURCE_REVISION
            && report.revision == source.revision
            && report.backend == backend
            && report.bits == bits
            && report.source_pins == source.files
            && report.source_roster_sha256 == raw_digest(SOURCE_LOCK.as_bytes())
            && report.prompt_sha256.prefix
                == "b09144c543bfe3e0dcde88b2bf54986c50060c9f31d9fe98916e1b7f1ad3b80b".parse()?
            && report.prompt_sha256.suffix
                == "5ca215121bd0820099042d7d3949d5b77533e17ad13bb8e6104d37029e7ea54d".parse()?
            && report.block == 32
            && report.quantized_parameters == 440_401_920
            && report.opset == 21
            && report.nodes > 0
            && report.graph_initializers > 0
            && !report.command.is_empty()
            && report.tools.len() == 3
            && ["onnx", "numpy", "torch"].iter().all(|name| report
                .tools
                .get(*name)
                .is_some_and(|value| !value.is_empty()))
            && report.elapsed_seconds.is_finite()
            && report.elapsed_seconds >= 0.0,
        "export differs from the pinned checkpoint, prompt or quantized graph recipe"
    );
    ensure!(
        report.exporter == accepted_exporter(profile.runtime.backend)?
            && profile.exporter_sha256 == raw_digest(&serde_json::to_vec(&report.exporter)?),
        "exporter implementation differs from profile and receipt"
    );
    for file in &source.files {
        ensure!(
            profile.source.iter().any(|input| input.name == file.file
                && input.pin
                    == FilePin {
                        bytes: file.bytes,
                        sha256: file.sha256
                    }),
            "wrong profile checkpoint pin: {}",
            file.file
        );
    }
    let names: std::collections::BTreeSet<_> = report
        .outputs
        .iter()
        .map(|file| file.file.as_str())
        .collect();
    ensure!(
        names.len() == report.outputs.len()
            && names.contains("model.onnx")
            && names.contains("tokenizer.json")
            && names.contains("LICENSE")
            && names.contains("QWEN-ATTRIBUTION.txt")
            && names.iter().any(|name| name.starts_with("weights-"))
            && profile.assets.len() == names.len() + 1
            && profile
                .assets
                .iter()
                .filter(|row| row.asset.role == AssetRole::Compiler)
                .count()
                == 1,
        "scoring profile does not contain exactly the approved export and compiler"
    );
    for file in &report.outputs {
        let role = match file.file.as_str() {
            "model.onnx" => AssetRole::Model,
            "tokenizer.json" => AssetRole::Tokenizer,
            "LICENSE" | "QWEN-ATTRIBUTION.txt" => AssetRole::Notice,
            name if name
                .strip_prefix("weights-")
                .and_then(|s| s.strip_suffix(".bin"))
                .is_some_and(|s| s.len() == 2 && s.bytes().all(|byte| byte.is_ascii_digit())) =>
            {
                AssetRole::ExternalWeights
            }
            _ => anyhow::bail!("unexpected release export asset: {}", file.file),
        };
        ensure!(
            profile.assets.iter().any(|row| row.asset.name == file.file
                && row.asset.role == role
                && row.asset.bytes == file.bytes
                && row.asset.sha256 == file.sha256),
            "wrong profile export pin: {}",
            file.file
        );
    }
    Ok(())
}

pub(super) fn verify_release_parts(catalog: &Catalog) -> Result<()> {
    const RELEASE: &str = "https://github.com/iokaio/airk/releases/download/scoring-models-wb2-r1/";
    let mut seen_urls = BTreeMap::new();
    for part in catalog
        .profiles
        .iter()
        .flat_map(|profile| &profile.assets)
        .flat_map(|asset| &asset.parts)
    {
        ensure!(
            primary_part(&part.url)
                && matches!(part.backup_urls.as_slice(), [backup] if release_part(backup, RELEASE)),
            "scoring part requires the reviewed Hugging Face primary and matching release backup"
        );
        let pin = (part.bytes, part.sha256);
        for url in std::iter::once(&part.url).chain(&part.backup_urls) {
            ensure!(
                seen_urls
                    .insert(url.as_str(), pin)
                    .is_none_or(|previous| previous == pin),
                "shared release part URL has conflicting length or digest"
            );
        }
    }
    Ok(())
}

fn primary_part(url: &str) -> bool {
    url.starts_with("https://huggingface.co/iokaio/airk-arbiter-models/resolve/")
        && matches!(
            airk_core::workbench_scoring::download_origin(url),
            Ok(airk_core::workbench_scoring::DownloadOrigin::HuggingFace)
        )
}

fn release_part(url: &str, release: &str) -> bool {
    url.starts_with(release)
        && matches!(
            airk_core::workbench_scoring::download_origin(url),
            Ok(airk_core::workbench_scoring::DownloadOrigin::GitHubRelease)
        )
}

pub(super) fn nonzero(digest: Sha256Digest) -> bool {
    digest.as_bytes().iter().any(|byte| *byte != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_current_official_release_part_urls_are_admitted() {
        assert!(primary_part(
            "https://huggingface.co/iokaio/airk-arbiter-models/resolve/22e683669bc0f0bd69640a1354a6d0aebcfeede5/weights-01.bin",
        ));
        assert!(!primary_part(
            "https://huggingface.co/iokaio/airk-arbiter-models/resolve/main/weights-01.bin",
        ));
        let release = "https://github.com/iokaio/airk/releases/download/v1.8.213/";
        assert!(release_part(
            "https://github.com/iokaio/airk/releases/download/v1.8.213/weights-01.bin",
            release
        ));
        for url in [
            "https://github.com/iokaio/airk/releases/download/v1.8.212/weights-01.bin",
            "https://github.com/iokaio/airk/releases/download/v1.8.213/../weights-01.bin",
            "https://github.com/another/airk/releases/download/v1.8.213/weights-01.bin",
            "https://huggingface.co/iokaio/airk-arbiter-models/resolve/22e683669bc0f0bd69640a1354a6d0aebcfeede5/weights-01.bin",
        ] {
            assert!(!release_part(url, release), "{url}");
        }
    }

    #[test]
    fn export_verifies_full_checkpoint_prompt_and_asset_closure() -> Result<()> {
        let fixture: Value = serde_json::from_str(include_str!("../fixtures/resident.json"))?;
        let mut profile = Catalog::decode(&serde_json::to_vec(&fixture["catalog"])?)?
            .profiles
            .remove(0);
        profile
            .assets
            .iter_mut()
            .find(|asset| asset.asset.role == AssetRole::ExternalWeights)
            .unwrap()
            .asset
            .name = "weights-00.bin".into();
        let exporter = accepted_exporter(Backend::Cuda)?;
        profile.exporter_sha256 = raw_digest(&serde_json::to_vec(&exporter)?);
        let outputs: Vec<_> = profile.assets.iter().filter(|row| row.asset.role != AssetRole::Compiler)
            .map(|row| json!({"file":row.asset.name,"bytes":row.asset.bytes,"sha256":row.asset.sha256})).collect();
        let source: Value = serde_json::from_str(SOURCE_LOCK)?;
        let receipt = json!({
            "publisher":PUBLISHER,"revision":SOURCE_REVISION,
            "backend":"cuda","bits":8,"block":32,"quantized_parameters":440_401_920_u64,
            "opset":21,"nodes":400,"graph_initializers":200,"elapsed_seconds":1.0,
            "source_roster_sha256":raw_digest(SOURCE_LOCK.as_bytes()),
            "source_pins":source["files"],"exporter":exporter,"outputs":outputs,
            "command":["export_qwen.py"],"tools":{"onnx":"fixture","numpy":"fixture","torch":"fixture"},
            "prompt_sha256":{
                "prefix":"b09144c543bfe3e0dcde88b2bf54986c50060c9f31d9fe98916e1b7f1ad3b80b",
                "suffix":"5ca215121bd0820099042d7d3949d5b77533e17ad13bb8e6104d37029e7ea54d"
            }
        });
        verify_export(&serde_json::to_vec(&receipt)?, &profile)?;
        let mut altered = receipt.clone();
        altered["source_pins"][3]["git_blob"] = json!("ffffffffffffffffffffffffffffffffffffffff");
        assert!(verify_export(&serde_json::to_vec(&altered)?, &profile).is_err());
        altered = receipt.clone();
        altered["prompt_sha256"]["suffix"] = json!(raw_digest(b"fake prompt"));
        assert!(verify_export(&serde_json::to_vec(&altered)?, &profile).is_err());
        let mut extra = profile.assets[0].clone();
        extra.asset.name = "extra-license".into();
        profile.assets.push(extra);
        assert!(verify_export(&serde_json::to_vec(&receipt)?, &profile).is_err());
        Ok(())
    }

    #[test]
    fn pair_receipt_binds_exact_components_and_reviewed_build() -> Result<()> {
        let runtime = tempfile::tempdir()?;
        std::fs::create_dir(runtime.path().join("runtime"))?;
        let version = env!("CARGO_PKG_VERSION");
        let source = raw_digest(b"reviewed source inputs");
        let host = Target::WindowsX64;
        let service = super::super::pin(b"final signed service");
        let client = super::super::pin(b"final signed client");
        let admin = raw_digest(b"reviewed admin bundle");
        let metadata = json!({
            "schema":4,"version":version,"os":"windows","arch":"x86_64",
            "airk_sha256":service.sha256,"airkctl_sha256":client.sha256,
            "i1_protocol":1,"i2_contract":2,"admin_inventory_sha256":admin
        });
        let metadata_bytes = serde_json::to_vec(&metadata)?;
        std::fs::write(runtime.path().join(METADATA), &metadata_bytes)?;
        std::fs::write(
            runtime.path().join("runtime/airksvc.exe"),
            b"final signed service",
        )?;
        std::fs::write(
            runtime.path().join("runtime/airk.exe"),
            b"final signed client",
        )?;
        let imports =
            json!({"schema":1,"stdout":"KERNEL32.dll","external_onnxruntime_imports":false});
        let mut client_imports = imports.clone();
        client_imports["inference_symbols"] = json!(false);
        let notice = super::super::pin(b"approved notice");
        let provider_manifest = serde_json::to_vec(&json!({
            "schema":"airk.workbench.windows-runtime/1","sealed_sha256":source,
            "provider_build_sha256":source,"catalog_sha256":admin,
            "files":{"scoring-notice.txt":notice}
        }))?;
        std::fs::write(runtime.path().join(SCORING_RUNTIME), &provider_manifest)?;
        let manifest_sha = raw_digest(&provider_manifest);
        let ort = json!({"target":host,"build_receipt_sha256":source,
            "static_link_closure_sha256":source,"static_link_supplement_sha256":null,
            "static_link_recovery_sha256":null,"verified_inputs_sha256":manifest_sha});
        let build = serde_json::to_vec(&json!({
            "schema":2,"source":{"sha256":source,"files":100},"profile":"release","runtime":metadata,
            "rustc":"rustc test\nhost: x86_64-pc-windows-msvc", "static_ort":ort,
            "static_imports":imports, "airkctl_static_imports":client_imports,
            "embedded_model_smoke":{"schema":1,"source":"embedded","engine":"onnxruntime-cpu/1.30.0",
                "dimensions":384,"repeat_equal":true,"legacy_identity":admin,"pipeline_digest":admin},
            "admin_assets":{"inventory_sha256":admin,"bundle_sha256":admin}
        }))?;
        let build_sha256 = raw_digest(&build);
        let inventory = serde_json::to_vec(&json!({
            "schema":2,"version":version,"os":"windows","arch":"x86_64",
            "files":{"airk-build.json":build_sha256,"airk-runtime.json":raw_digest(&metadata_bytes),
                "airksvc.exe":service.sha256,"airk.exe":client.sha256,"scoring-runtime.json":manifest_sha,"scoring-notice.txt":notice.sha256}
        }))?;
        let commit = "a".repeat(40);
        let tree = "b".repeat(40);
        let policy: Value = serde_json::from_str(SIGNER_POLICY)?;
        let win = &policy["windows"];
        let azure = json!({"account":win["artifact_signing"]["account"],
            "endpoint":win["artifact_signing"]["endpoint"],"identity_eku":win["identity_eku"],
            "profile":win["artifact_signing"]["certificate_profile"],"publisher":win["publisher"]});
        let lock = raw_digest(COMPILER_LOCK);
        let component = |original, installed| {
            json!({
                "schema":"airk-native-signing/1","platform":"Windows","target":host,
                "identity":commit,"team_id":null,"azure":azure,
                "source_sha256":original,"binary_sha256":installed,"commit":commit,
                "cargo_lock_sha256":lock,"notarization":null,
                "verification":{"trust":"authenticode_valid","timestamp_present":true,"signer_thumbprint":commit}
            })
        };
        let mut signed = json!({
            "schema":"airk-service-pair-signing/1","target":host,"commit":commit,"cargo_lock_sha256":lock,
            "source_install_sha256":source,"install_manifest_sha256":raw_digest(&inventory),
            "components":{"airksvc.exe":component(source,service.sha256),
                "airk.exe":component(source,client.sha256)}
        });
        let binding = PackageBinding {
            release_tag: format!("v{version}"),
            source_commit: commit,
            source_tree: tree,
            run_id: 1,
            run_attempt: 1,
            target: host,
            service,
            client,
            build_sha256,
            catalog_sha256: admin,
        };
        let marker = super::super::pin(b"fixture evidence");
        let reviewed: ReleaseLock = serde_json::from_value(json!({
            "schema":"airk.workbench.scoring-release-lock/1","release_qualification":true,
            "target":host,"release_tag":binding.release_tag,"source_commit":binding.source_commit,
            "source_tree":binding.source_tree,"catalog_sha256":admin,"source_inputs_sha256":source,
            "static_ort_lock_sha256":raw_digest(STATIC_ORT_LOCK),
            "static_ort_receipt_sha256":source,
            "export_cuda":marker,"export_d3d12":marker,"frozen_suite":marker,
            "publisher_fp16_reference":marker,"review":marker,"frozen_tolerances":marker,
            "comparison_policy":{"frozen_definition":marker,"max_ndcg_loss_ppm":10,
                "max_first_useful_rank_increase_milli":0,"min_top_8_agreement_ppm":999990,
                "min_screen_context_agreement_ppm":999990,"max_additional_critical_passages_lost":0}
        }))?;
        let dir = OpenedDirectory::open(runtime.path())?;
        let pair = Pair::verify(
            &dir,
            &serde_json::to_vec(&signed)?,
            &build,
            &inventory,
            &binding,
            &reviewed,
            false,
        )?;
        pair.recheck(&dir)?;
        drop(pair);
        signed["components"]["airk.exe"]["verification"]["timestamp_present"] = json!(false);
        assert!(
            Pair::verify(
                &dir,
                &serde_json::to_vec(&signed)?,
                &build,
                &inventory,
                &binding,
                &reviewed,
                false,
            )
            .is_err()
        );
        Ok(())
    }
}

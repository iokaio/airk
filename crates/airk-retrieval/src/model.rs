// SPDX-License-Identifier: Apache-2.0
//! Deliberately provisioned local embedding adapters; no runtime asset downloads.
use crate::{minilm::MiniLmModel, vector::LocalModel};
use airk_core::{
    embedding::{EmbeddingCache, EmbeddingDescriptor, lookup_embedding, store_embedding},
    identity::{Sha256Digest, framed_digest},
    model_objects::{ModelAssetName, ModelAssetSource, ModelObjectRef, ModelObjectSet},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Read,
    path::Path,
};

/// Materialize a catalog-authenticated safetensors envelope once on the CPU.
/// Learned tensors widen one at a time. MiniLM position IDs retain integer precision.
#[cfg(feature = "local-inference")]
pub fn materialize_fp32(
    verified_weights: &[u8],
) -> Result<std::collections::HashMap<String, candle_core::Tensor>> {
    use candle_core::{DType, Device, safetensors::SliceSafetensors};
    let input = SliceSafetensors::new(verified_weights)?;
    let mut weights = std::collections::HashMap::new();
    for (name, _) in input.tensors() {
        let tensor = input.load(&name, &Device::Cpu)?;
        let value = match tensor.dtype() {
            DType::F16 => tensor.to_dtype(DType::F32)?,
            DType::I64 if name == "embeddings.position_ids" && tensor.dims() == [1, 512] => tensor,
            _ => anyhow::bail!("unexpected tensor type or dimensions for {name}"),
        };
        weights.insert(name, value);
    }
    ensure!(!weights.is_empty(), "empty checkpoint");
    Ok(weights)
}

pub(crate) struct DirectoryAssets<'a>(pub &'a Path);
impl ModelAssetSource for DirectoryAssets<'_> {
    fn read_asset(&self, name: ModelAssetName, maximum: u64) -> Result<Vec<u8>> {
        read_asset(self.0, name.filename(), maximum.min(name.maximum_bytes()))
    }
}

pub(crate) struct ObjectAssets<'a> {
    pub(crate) collection: &'a Path,
    pub(crate) set: &'a ModelObjectSet,
}
impl ModelAssetSource for ObjectAssets<'_> {
    fn read_asset(&self, name: ModelAssetName, maximum: u64) -> Result<Vec<u8>> {
        ensure!(
            self.set.shared.is_none(),
            "shared model requires its scoped installed source"
        );
        let reference = self
            .set
            .assets
            .get(&name)
            .context("model object asset missing")?;
        ensure!(
            reference.bytes <= maximum.min(name.maximum_bytes()),
            "model object asset exceeds read budget"
        );
        let directory = self.collection.join("objects").join("models");
        for ancestor in directory
            .ancestors()
            .filter(|path| !path.as_os_str().is_empty())
        {
            let metadata = fs::symlink_metadata(ancestor)?;
            ensure!(
                metadata.is_dir() && !metadata.file_type().is_symlink(),
                "linked model object ancestor"
            );
        }
        let bytes = read_asset(&directory, &reference.sha256.to_string(), reference.bytes)?;
        ensure!(
            bytes.len() as u64 == reference.bytes
                && Sha256Digest::from_bytes(Sha256::digest(&bytes).into()) == reference.sha256,
            "model object digest or length mismatch"
        );
        Ok(bytes)
    }
}

pub(crate) fn verified_source_asset(
    source: &dyn ModelAssetSource,
    name: ModelAssetName,
    maximum: u64,
    digest: &str,
) -> Result<Vec<u8>> {
    ensure!(valid_digest(digest), "invalid asset SHA-256");
    let bytes = source.read_asset(name, maximum)?;
    ensure!(
        bytes.len() as u64 <= maximum && format!("{:x}", Sha256::digest(&bytes)) == digest,
        "local model asset digest mismatch: {}",
        name.filename()
    );
    Ok(bytes)
}
#[cfg(feature = "local-inference")]
pub(crate) fn verified_source_bytes<'a>(
    source: &'a dyn ModelAssetSource,
    name: ModelAssetName,
    maximum: u64,
    digest: &str,
) -> Result<std::borrow::Cow<'a, [u8]>> {
    ensure!(valid_digest(digest), "invalid asset SHA-256");
    let maximum = maximum.min(name.maximum_bytes());
    let bytes = match source.borrowed_asset(name, maximum)? {
        Some(bytes) => std::borrow::Cow::Borrowed(bytes),
        None => std::borrow::Cow::Owned(source.read_asset(name, maximum)?),
    };
    ensure!(
        bytes.len() as u64 <= maximum && format!("{:x}", Sha256::digest(&bytes)) == digest,
        "local model asset digest mismatch: {}",
        name.filename()
    );
    Ok(bytes)
}
#[cfg(all(test, feature = "local-inference"))]
mod borrowed_asset_tests;

/// CPU pipeline identity used by collection metadata and the native worker.
pub fn minilm_runtime() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| {
        format!(
            "{}/{}/airk-minilm-fp16-f32/1",
            airk_core::embedding::CANDLE_ENGINE_ID,
            airk_core::embedding::CANDLE_ENGINE_VERSION
        )
    })
}
pub const MAX_MODEL_BYTES: u64 = 268_435_456;
pub const MAX_TOKENIZER_BYTES: u64 = 4_194_304;
pub const MAX_INPUT_BYTES: usize = 16_384;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MiniLmManifest {
    pub schema: u32,
    pub name: String,
    pub license: String,
    pub source: String,
    pub revision: String,
    pub model_sha256: String,
    pub config_sha256: String,
    pub tokenizer_sha256: String,
    pub license_sha256: String,
    pub dimensions: usize,
    pub max_tokens: usize,
    pub pooling: String,
    pub input_ids: String,
    pub attention_mask: String,
    pub token_type_ids: Option<String>,
    pub output: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct ModelInfo {
    pub identity: String,
    pub name: String,
    pub license: String,
    pub backend: &'static str,
    pub dimensions: usize,
    pub max_tokens: Option<usize>,
    pub max_input_bytes: Option<usize>,
}

pub enum EmbeddingModel {
    Remote(Box<crate::remote_model::RemoteModel>),
    WordVectors(LocalModel),
    MiniLm(Box<MiniLmModel>),
}

/// Untruncated token offsets for one bounded planning slice. Special tokens have
/// no source span and are accounted for separately by the model adapter.
#[derive(Serialize, Deserialize)]
pub struct PlanningTokens {
    pub offsets: Vec<(usize, usize)>,
    pub special_tokens: usize,
}

impl PlanningTokens {
    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty() && self.special_tokens == 0
    }
    pub fn len(&self) -> usize {
        self.offsets.len() + self.special_tokens
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EmbeddingCacheStats {
    /// Artifacts admitted by the applied vector policy, independent of model enablement.
    pub vector_eligible_artifacts: u64,
    /// Artifacts deliberately retained without vectors by the applied policy.
    pub vector_excluded_artifacts: u64,
    /// Inputs resolved from another exact input in this build, including no-vector outcomes.
    pub vector_reused_inputs: u64,
    /// Distinct positive inputs inserted into the graph in this build.
    pub vector_graph_nodes: u64,
    /// Distinct outcomes in the private per-build exact-input registry.
    pub vector_registry_rows: u64,
    /// Allocated registry SQLite pages in bytes, not physical disk I/O.
    pub vector_registry_bytes: u64,
    /// Application cache file opens, including verification and compaction.
    pub cache_file_opens: u64,
    /// Bytes read through the cache adapter, not physical device I/O.
    pub cache_read_bytes: u64,
    /// Bytes written through the cache adapter, including staged replacements.
    pub cache_written_bytes: u64,
    pub cache_record_verification_bytes: u64,
    pub cache_index_verification_bytes: u64,
    pub cache_full_pack_verification_bytes: u64,
    pub cache_syncs: u64,
    /// Reuses of an already authenticated pack index within this update.
    pub cache_index_hits: u64,
    pub cache_index_peak_bytes: u64,
    pub cache_packs_written: u64,
    pub cache_packs_reused: u64,
    pub cache_compacted_records: u64,
    /// Final pack sealing, verification and compaction outside per-input stores.
    pub cache_finalize_us: u64,
    /// Semantic units emitted before embedding cache lookup.
    pub vector_units: u64,
    /// Exact covered source-body bytes, excluding repeated written context.
    pub vector_body_bytes: u64,
    /// Planning wall time excluding synchronous embedding/publication callbacks.
    pub vector_planning_us: u64,
    /// Logical inputs presented, including cache hits and blank inputs.
    pub inputs: u64,
    /// Inputs whose effective model text is whitespace-only.
    pub blank_inputs: u64,
    /// Repeated nonblank exact inputs within bounded MiniLM batches.
    pub duplicate_inputs: u64,
    /// Successful MiniLM plan executions, excluding cache hits and blank inputs.
    pub actual_forwards: u64,
    /// Distinct executed inputs; cache hits and blanks are not tokenized again.
    pub tokenized_inputs: u64,
    /// Tokens including specials, before token truncation, within the byte prefix.
    pub input_tokens: u64,
    /// Unmasked tokens in executed inputs, including specials.
    pub embedded_tokens: u64,
    /// Masked slots in executed tensors, including any unused batch rows.
    pub padding_tokens: u64,
    /// Executed inputs clipped by the byte or model token bound.
    pub truncated_inputs: u64,
    pub plan_compilations: u64,
    /// Compilation is nested within inference wall time.
    pub plan_compile_us: u64,
    /// Peak declared template/plan allocation, not measured process RSS.
    pub plan_cache_peak_bytes: u64,
    pub hits: u64,
    pub misses: u64,
    /// Legacy logical uncached evaluations, including blanks and duplicate misses.
    /// This is not a count of neural model executions; use actual_forwards.
    pub inferences: u64,
    pub no_vector: u64,
    /// Wall time for each disjoint phase; inference includes worker scheduling.
    pub cache_lookup_us: u64,
    pub cache_store_us: u64,
    pub inference_us: u64,
    pub graph_insert_us: u64,
    pub model_load_us: u64,
    pub workers: usize,
    pub batches: u64,
}

impl EmbeddingCacheStats {
    pub(crate) fn add_execution(&mut self, execution: &Self) {
        self.actual_forwards += execution.actual_forwards;
        self.tokenized_inputs += execution.tokenized_inputs;
        self.input_tokens += execution.input_tokens;
        self.embedded_tokens += execution.embedded_tokens;
        self.padding_tokens += execution.padding_tokens;
        self.truncated_inputs += execution.truncated_inputs;
        self.plan_compilations += execution.plan_compilations;
        self.plan_compile_us += execution.plan_compile_us;
        self.plan_cache_peak_bytes = self
            .plan_cache_peak_bytes
            .max(execution.plan_cache_peak_bytes);
    }
}

pub struct EmbeddingCacheContext<'a> {
    pub cache: Option<&'a dyn EmbeddingCache>,
    /// Full rebuild skips lookup, but verifies/stores recomputed entries.
    pub bypass: bool,
    pub stats: &'a mut EmbeddingCacheStats,
    pub max_workers: usize,
    pub working_memory_bytes: usize,
}

/// Match the MiniLM adapter's bounded UTF-8 prefix before its early blank return.
pub(crate) fn minilm_input_is_blank(text: &str) -> bool {
    minilm_input_prefix(text).trim().is_empty()
}

/// Keep worker messages bounded while counting byte and token truncation once per input.
pub(crate) fn remote_minilm_batch<T>(
    texts: &[&str],
    mut forward: impl FnMut(&[&str]) -> Result<(Vec<T>, EmbeddingCacheStats)>,
) -> Result<(Vec<T>, EmbeddingCacheStats)> {
    ensure!(
        !texts.is_empty() && texts.len() <= crate::embedding_batch::MAX_BATCH_CHUNKS,
        "invalid remote MiniLM batch size"
    );
    if texts.iter().all(|text| text.len() <= MAX_INPUT_BYTES) {
        return forward(texts);
    }
    // The worker reports an aggregate count. Keep byte-truncated inputs together so
    // those which also exceed the token limit are counted exactly once.
    let mut results = Vec::with_capacity(texts.len());
    let mut stats = EmbeddingCacheStats::default();
    for group in texts.chunk_by(|a, b| (a.len() > MAX_INPUT_BYTES) == (b.len() > MAX_INPUT_BYTES)) {
        let (vectors, observed) = if group[0].len() > MAX_INPUT_BYTES {
            let prefixes: Vec<_> = group.iter().map(|text| minilm_input_prefix(text)).collect();
            let (vectors, mut observed) = forward(&prefixes)?;
            observed.truncated_inputs = group.len() as u64;
            (vectors, observed)
        } else {
            forward(group)?
        };
        stats.workers = stats.workers.max(observed.workers);
        stats.add_execution(&observed);
        results.extend(vectors);
    }
    Ok((results, stats))
}

pub(crate) fn minilm_input_prefix(text: &str) -> &str {
    let mut end = text.len().min(MAX_INPUT_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

pub(crate) fn read_asset(directory: &Path, name: &str, maximum: u64) -> Result<Vec<u8>> {
    let path = directory.join(name);
    let metadata = fs::symlink_metadata(&path).context("local model asset missing")?;
    ensure!(
        metadata.is_file() && !metadata.file_type().is_symlink(),
        "local model asset must be a regular unlinked file"
    );
    ensure!(
        metadata.len() <= maximum,
        "local model asset exceeds byte limit"
    );
    let mut bytes = Vec::new();
    let mut input = File::open(path)?;
    ensure!(
        input.metadata()?.len() == metadata.len(),
        "local model asset changed before read"
    );
    (&mut input).take(maximum + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= maximum,
        "local model asset exceeds byte limit"
    );
    ensure!(
        bytes.len() as u64 == metadata.len() && input.metadata()?.len() == metadata.len(),
        "local model asset changed while reading"
    );
    Ok(bytes)
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn minilm_manifest(bytes: &[u8]) -> Result<(MiniLmManifest, String)> {
    let manifest: MiniLmManifest =
        serde_json::from_slice(bytes).context("invalid MiniLM model manifest")?;
    ensure!(
        manifest.schema == 3
            && (1..=2048).contains(&manifest.dimensions)
            && (8..=512).contains(&manifest.max_tokens),
        "unsupported MiniLM embedding dimensions or context size"
    );
    ensure!(
        manifest.pooling == "attention-mask-mean-l2",
        "unsupported MiniLM pooling specification"
    );
    for value in [
        &manifest.name,
        &manifest.license,
        &manifest.source,
        &manifest.revision,
    ] {
        ensure!(
            !value.trim().is_empty() && value.len() <= 2048,
            "model provenance fields are required and bounded"
        );
    }
    for digest in [
        &manifest.model_sha256,
        &manifest.config_sha256,
        &manifest.tokenizer_sha256,
        &manifest.license_sha256,
    ] {
        ensure!(valid_digest(digest), "invalid model asset SHA-256");
    }
    let mut names = std::collections::BTreeSet::new();
    for name in [&manifest.input_ids, &manifest.attention_mask]
        .into_iter()
        .chain(manifest.token_type_ids.iter())
    {
        ensure!(
            !name.is_empty() && name.len() <= 128 && names.insert(name),
            "invalid or duplicate MiniLM input name"
        );
    }
    ensure!(
        !manifest.output.is_empty() && manifest.output.len() <= 128,
        "invalid MiniLM output name"
    );
    let identity = minilm_identity(&manifest, minilm_runtime())?;
    Ok((manifest, identity))
}

const MINILM_METADATA_PLATFORMS: [(&str, &str); 4] = [
    ("x86_64", "windows"),
    ("aarch64", "macos"),
    ("x86_64", "macos"),
    ("x86_64", "linux"),
];
/// Metadata-only runtime recognition AFTER complete descriptor/set admission.
pub(crate) fn runtime_from_authenticated_minilm_descriptor(
    descriptor: &EmbeddingDescriptor,
) -> Result<&'static str> {
    let runtime = minilm_runtime();
    for (arch, os) in MINILM_METADATA_PLATFORMS {
        if descriptor.inference
            == framed_digest(
                b"airk-inference/1",
                &[runtime.as_bytes(), arch.as_bytes(), os.as_bytes()],
            )
        {
            return Ok(runtime);
        }
    }
    anyhow::bail!("authenticated MiniLM metadata runtime is unrecognized")
}

fn minilm_identity(manifest: &MiniLmManifest, runtime: &str) -> Result<String> {
    let mut digest = Sha256::new();
    digest.update(runtime.as_bytes());
    digest.update(serde_json::to_vec(manifest)?);
    Ok(format!("{:x}", digest.finalize()))
}
fn authenticated_minilm_descriptor(
    manifest: &MiniLmManifest,
    set: &ModelObjectSet,
) -> Result<(EmbeddingDescriptor, String)> {
    let current = descriptor_from_manifest(DescriptorManifest::MiniLm(manifest))?;
    let identity = minilm_identity(manifest, minilm_runtime())?;
    if current.identity()? == set.pipeline_digest && identity == set.legacy_identity {
        return Ok((current, identity));
    }
    // Read-only compatibility metadata only. These exact historical/current
    // platform identities never authorize opening a model or relabel old vectors.
    let runtime = minilm_runtime();
    {
        let identity = minilm_identity(manifest, runtime)?;
        ensure!(identity == set.legacy_identity, "model identity differs");
        for (arch, os) in MINILM_METADATA_PLATFORMS {
            let descriptor =
                descriptor_for_platform(DescriptorManifest::MiniLm(manifest), runtime, arch, os)?;
            if descriptor.identity()? == set.pipeline_digest {
                return Ok((descriptor, identity));
            }
        }
    }
    anyhow::bail!(
        "model metadata disagrees with authenticated pipeline; rebuild the index with airk index --full"
    )
}
/// Metadata comparison only; opening still requires the strict active catalog.
pub fn minilm_descriptor_uses_current_runtime(descriptor: &EmbeddingDescriptor) -> bool {
    descriptor.inference
        == framed_digest(
            b"airk-inference/1",
            &[
                minilm_runtime().as_bytes(),
                std::env::consts::ARCH.as_bytes(),
                std::env::consts::OS.as_bytes(),
            ],
        )
}

enum VerifiedManifest {
    Word(crate::vector::ModelManifest),
    MiniLm(Box<MiniLmManifest>, String),
}

fn inspect_assets(directory: &Path) -> Result<VerifiedManifest> {
    inspect_source_assets(&DirectoryAssets(directory))
}

fn inspect_source_assets(source: &dyn ModelAssetSource) -> Result<VerifiedManifest> {
    let bytes = source.read_asset(ModelAssetName::ModelJson, 16_384)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)?;
    if value["schema"] == 1 {
        let model = LocalModel::open_assets(source)?;
        return Ok(VerifiedManifest::Word(model.manifest));
    }
    let (manifest, identity) = minilm_manifest(&bytes)?;
    verified_source_asset(
        source,
        ModelAssetName::ConfigJson,
        ModelAssetName::ConfigJson.maximum_bytes(),
        &manifest.config_sha256,
    )?;
    verified_source_asset(
        source,
        ModelAssetName::ModelFp16Safetensors,
        MAX_MODEL_BYTES,
        &manifest.model_sha256,
    )?;
    verified_source_asset(
        source,
        ModelAssetName::TokenizerJson,
        MAX_TOKENIZER_BYTES,
        &manifest.tokenizer_sha256,
    )?;
    verified_source_asset(
        source,
        ModelAssetName::License,
        65_536,
        &manifest.license_sha256,
    )?;
    Ok(VerifiedManifest::MiniLm(Box::new(manifest), identity))
}

/// Inspect and verify all assets without compiling an inference plan.
pub fn inspect(directory: &Path) -> Result<ModelInfo> {
    Ok(match inspect_assets(directory)? {
        VerifiedManifest::Word(manifest) => ModelInfo {
            identity: manifest.sha256,
            name: manifest.name,
            license: manifest.license,
            backend: "local-word-vectors/mean/l2-normalized",
            dimensions: manifest.dimensions,
            max_tokens: None,
            max_input_bytes: None,
        },
        VerifiedManifest::MiniLm(manifest, identity) => ModelInfo {
            identity,
            backend: minilm_runtime(),
            name: manifest.name,
            license: manifest.license,
            dimensions: manifest.dimensions,
            max_tokens: Some(manifest.max_tokens),
            max_input_bytes: Some(MAX_INPUT_BYTES),
        },
    })
}

/// Verify the complete cache pipeline without compiling MiniLM inference.
/// Returns the same descriptor as an opened model with these verified assets.
pub fn inspect_cache_descriptor(directory: &Path) -> Result<EmbeddingDescriptor> {
    match inspect_assets(directory)? {
        VerifiedManifest::Word(manifest) => {
            descriptor_from_manifest(DescriptorManifest::Word(&manifest))
        }
        VerifiedManifest::MiniLm(manifest, _) => {
            descriptor_from_manifest(DescriptorManifest::MiniLm(&manifest))
        }
    }
}

/// Build metadata from fixed, trusted asset references. Actual provisioning and
/// inference must still verify asset bytes against these references.
pub fn plan_from_asset_references(
    bytes: &[u8],
    assets: BTreeMap<ModelAssetName, ModelObjectRef>,
) -> Result<ModelObjectSet> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= 16384,
        "model metadata exceeds bound"
    );
    let schema = serde_json::from_slice::<serde_json::Value>(bytes)?["schema"].as_u64();
    let (descriptor, legacy_identity) = match schema {
        Some(1) => {
            let manifest: crate::vector::ModelManifest = serde_json::from_slice(bytes)?;
            (
                descriptor_from_manifest(DescriptorManifest::Word(&manifest))?,
                manifest.sha256,
            )
        }
        Some(3) => {
            let (manifest, identity) = minilm_manifest(bytes)?;
            (
                descriptor_from_manifest(DescriptorManifest::MiniLm(&manifest))?,
                identity,
            )
        }
        _ => anyhow::bail!("unsupported model metadata schema"),
    };
    let set = ModelObjectSet {
        version: 2,
        engine_id: if assets.contains_key(&ModelAssetName::VocabularyJson) {
            airk_core::embedding::WORD_ENGINE_ID
        } else {
            airk_core::embedding::CANDLE_ENGINE_ID
        }
        .to_owned(),
        shared: None,
        pipeline_digest: descriptor.identity()?,
        legacy_identity,
        assets,
    };
    struct Metadata<'a>(&'a [u8]);
    impl ModelAssetSource for Metadata<'_> {
        fn read_asset(&self, name: ModelAssetName, maximum: u64) -> Result<Vec<u8>> {
            ensure!(
                name == ModelAssetName::ModelJson && self.0.len() as u64 <= maximum,
                "metadata planner requested model payload"
            );
            Ok(self.0.to_vec())
        }
    }
    ensure!(
        descriptor_from_asset_metadata(&Metadata(bytes), &set)? == descriptor,
        "model metadata/reference mismatch"
    );
    Ok(set)
}

/// Plan a complete, verified asset set without filesystem staging or inference.
pub fn inspect_asset_plan(source: &dyn ModelAssetSource) -> Result<ModelObjectSet> {
    let (descriptor, legacy_identity, names) = match inspect_source_assets(source)? {
        VerifiedManifest::Word(manifest) => (
            descriptor_from_manifest(DescriptorManifest::Word(&manifest))?,
            manifest.sha256,
            vec![ModelAssetName::ModelJson, ModelAssetName::VocabularyJson],
        ),
        VerifiedManifest::MiniLm(manifest, identity) => (
            descriptor_from_manifest(DescriptorManifest::MiniLm(&manifest))?,
            identity,
            vec![
                ModelAssetName::ModelJson,
                ModelAssetName::ModelFp16Safetensors,
                ModelAssetName::ConfigJson,
                ModelAssetName::TokenizerJson,
                ModelAssetName::License,
            ],
        ),
    };
    let mut assets = BTreeMap::new();
    for name in names {
        let bytes = source.read_asset(name, name.maximum_bytes())?;
        ensure!(
            bytes.len() as u64 <= name.maximum_bytes(),
            "model asset exceeds planning bound"
        );
        assets.insert(
            name,
            ModelObjectRef {
                sha256: Sha256Digest::from_bytes(Sha256::digest(&bytes).into()),
                bytes: bytes.len() as u64,
            },
        );
    }
    let set = ModelObjectSet {
        version: 2,
        engine_id: if assets.contains_key(&ModelAssetName::VocabularyJson) {
            airk_core::embedding::WORD_ENGINE_ID
        } else {
            airk_core::embedding::CANDLE_ENGINE_ID
        }
        .to_owned(),
        shared: None,
        pipeline_digest: descriptor.identity()?,
        legacy_identity,
        assets,
    };
    ensure!(
        descriptor_from_asset_metadata(source, &set)? == descriptor,
        "model asset source changed during planning"
    );
    Ok(set)
}

/// Product setup selects the exact CPU default. Only the private native
/// evaluation owner may admit another exact sealed manifest for comparison.
pub fn require_selected_model_manifest(manifest: &[u8]) -> Result<()> {
    let schema = serde_json::from_slice::<serde_json::Value>(manifest)?["schema"].as_u64();
    ensure!(
        matches!(schema, Some(1 | 3)),
        "unsupported model metadata schema"
    );
    if schema == Some(3) {
        let (definition, _) = minilm_manifest(manifest)?;
        #[cfg(all(feature = "local-inference", feature = "test-support"))]
        if crate::native_inference::evaluation_model_lease(manifest).is_some() {
            return Ok(());
        }
        crate::model_catalog::approved_manifest(&definition)?;
        ensure!(
            definition == crate::model_catalog::selected_profile()?.manifest,
            "model selection differs from the bundled MiniLM profile for this CPU; use bundled model setup"
        );
    }
    Ok(())
}
pub fn inspect_object_plan(directory: &Path) -> Result<ModelObjectSet> {
    for ancestor in directory
        .ancestors()
        .filter(|path| !path.as_os_str().is_empty())
    {
        let metadata = fs::symlink_metadata(ancestor)?;
        ensure!(
            metadata.is_dir() && !metadata.file_type().is_symlink(),
            "linked model source ancestor"
        );
    }
    // New installations must use the same CPU-selected pipeline as automatic
    // setup. Retained metadata remains readable for upgrade/retirement, but an
    // obsolete or edited MiniLM manifest must never be acknowledged as installed
    // and then silently replaced by the bundled default at the next index.
    let manifest = read_asset(directory, "model.json", 16_384)?;
    let schema = serde_json::from_slice::<serde_json::Value>(&manifest)?["schema"].as_u64();
    require_selected_model_manifest(&manifest)?;
    let descriptor = inspect_cache_descriptor(directory)?;
    let info = inspect(directory)?;
    let names: &[ModelAssetName] = match schema {
        Some(1) => &[ModelAssetName::ModelJson, ModelAssetName::VocabularyJson],
        Some(3) => &[
            ModelAssetName::ModelJson,
            ModelAssetName::ModelFp16Safetensors,
            ModelAssetName::ConfigJson,
            ModelAssetName::TokenizerJson,
            ModelAssetName::License,
        ],
        _ => anyhow::bail!("unsupported model object schema"),
    };
    let mut assets = BTreeMap::new();
    for name in names {
        let bytes = DirectoryAssets(directory).read_asset(*name, name.maximum_bytes())?;
        assets.insert(
            *name,
            ModelObjectRef {
                sha256: Sha256Digest::from_bytes(Sha256::digest(&bytes).into()),
                bytes: bytes.len() as u64,
            },
        );
    }
    ensure!(
        inspect_cache_descriptor(directory)? == descriptor
            && inspect(directory)?.identity == info.identity,
        "model changed during object planning"
    );
    let set = ModelObjectSet {
        version: 2,
        engine_id: if assets.contains_key(&ModelAssetName::VocabularyJson) {
            airk_core::embedding::WORD_ENGINE_ID
        } else {
            airk_core::embedding::CANDLE_ENGINE_ID
        }
        .to_owned(),
        shared: None,
        pipeline_digest: descriptor.identity()?,
        legacy_identity: info.identity,
        assets,
    };
    set.validate()?;
    Ok(set)
}

pub fn inspect_objects_cache_descriptor(
    collection: &Path,
    set: &ModelObjectSet,
) -> Result<EmbeddingDescriptor> {
    set.validate()?;
    let source = ObjectAssets { collection, set };
    let (descriptor, identity) = match inspect_source_assets(&source)? {
        VerifiedManifest::Word(manifest) => (
            descriptor_from_manifest(DescriptorManifest::Word(&manifest))?,
            manifest.sha256,
        ),
        VerifiedManifest::MiniLm(manifest, _) => authenticated_minilm_descriptor(&manifest, set)?,
    };
    ensure!(
        descriptor.identity()? == set.pipeline_digest && identity == set.legacy_identity,
        "model objects disagree with authenticated pipeline; rebuild the index with airk index --full"
    );
    Ok(descriptor)
}

/// Derive the cache descriptor from authenticated, bounded model metadata only.
///
/// The caller supplies receipt-bound (or newly verified) object references. This
/// checks model.json against its object digest and binds every declared asset
/// digest to that set. It deliberately does not read the weights, tokenizer or
/// vocabulary: opening the model still verifies those bytes before cache use.
pub fn descriptor_from_objects_metadata(
    collection: &Path,
    set: &ModelObjectSet,
) -> Result<EmbeddingDescriptor> {
    set.validate()?;
    descriptor_from_asset_metadata(&ObjectAssets { collection, set }, set)
}

pub fn descriptor_from_asset_metadata(
    source: &dyn ModelAssetSource,
    set: &ModelObjectSet,
) -> Result<EmbeddingDescriptor> {
    set.validate()?;
    let bytes = source.read_asset(ModelAssetName::ModelJson, 16_384)?;
    let reference = &set.assets[&ModelAssetName::ModelJson];
    ensure!(
        bytes.len() as u64 == reference.bytes
            && Sha256Digest::from_bytes(Sha256::digest(&bytes).into()) == reference.sha256,
        "model metadata asset differs from captured reference"
    );
    let schema = serde_json::from_slice::<serde_json::Value>(&bytes)?["schema"].as_u64();
    let check_asset = |name: ModelAssetName, declared: &str| -> Result<()> {
        let reference = set
            .assets
            .get(&name)
            .context("model metadata asset missing")?;
        ensure!(
            reference.sha256.to_string() == declared,
            "model metadata disagrees with authenticated asset: {}",
            name.filename()
        );
        Ok(())
    };
    let (descriptor, identity) = match schema {
        Some(1) => {
            ensure!(set.assets.len() == 2, "model metadata asset set mismatch");
            let manifest: crate::vector::ModelManifest = serde_json::from_slice(&bytes)?;
            ensure!(
                (1..=airk_core::embedding::MAX_EMBEDDING_DIMENSIONS).contains(&manifest.dimensions)
                    && !manifest.name.trim().is_empty()
                    && !manifest.license.trim().is_empty(),
                "unsupported local embedding metadata"
            );
            check_asset(ModelAssetName::VocabularyJson, &manifest.sha256)?;
            (
                descriptor_from_manifest(DescriptorManifest::Word(&manifest))?,
                manifest.sha256,
            )
        }
        Some(3) => {
            ensure!(set.assets.len() == 5, "model metadata asset set mismatch");
            let (manifest, _) = minilm_manifest(&bytes)?;
            check_asset(ModelAssetName::ConfigJson, &manifest.config_sha256)?;
            check_asset(ModelAssetName::ModelFp16Safetensors, &manifest.model_sha256)?;
            check_asset(ModelAssetName::TokenizerJson, &manifest.tokenizer_sha256)?;
            check_asset(ModelAssetName::License, &manifest.license_sha256)?;
            authenticated_minilm_descriptor(&manifest, set)?
        }
        _ => anyhow::bail!("unsupported model metadata schema"),
    };
    ensure!(
        descriptor.identity()? == set.pipeline_digest && identity == set.legacy_identity,
        "model metadata disagrees with authenticated pipeline; rebuild the index with airk index --full"
    );
    Ok(descriptor)
}

#[cfg(test)]
mod object_metadata_tests;

impl EmbeddingModel {
    #[cfg(feature = "local-inference")]
    pub fn open_native_assets(source: &dyn ModelAssetSource, set: &ModelObjectSet) -> Result<Self> {
        crate::native_inference::require_service_compute()?;
        set.validate()?;
        let bytes = source.read_asset(ModelAssetName::ModelJson, 16_384)?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        let model = match value["schema"].as_u64() {
            Some(1) => Self::WordVectors(LocalModel::open_assets(source)?),
            Some(3) => Self::MiniLm(Box::new(MiniLmModel::open_assets(source, &bytes)?)),
            _ => anyhow::bail!("unsupported local embedding model schema"),
        };
        ensure!(
            model.identity() == set.legacy_identity
                && model.cache_descriptor()?.identity()? == set.pipeline_digest,
            "embedded model disagrees with authenticated pipeline"
        );
        Ok(model)
    }
    pub fn open_shared(source: &dyn ModelAssetSource, set: &ModelObjectSet) -> Result<Self> {
        Ok(Self::Remote(Box::new(
            crate::remote_model::RemoteModel::open(source, set)?,
        )))
    }
    pub(crate) fn planning_context_tokens(&self) -> Option<usize> {
        match self {
            Self::Remote(model) => model.info.max_tokens,
            Self::WordVectors(_) => None,
            Self::MiniLm(model) => Some(model.manifest.max_tokens),
        }
    }

    pub fn planning_tokens(&self, text: &str) -> Result<PlanningTokens> {
        ensure!(
            text.len() <= MAX_INPUT_BYTES,
            "vector planning input exceeds byte bound"
        );
        match self {
            Self::Remote(model) => model.planning_tokens(text),
            Self::MiniLm(model) => model.planning_tokens(text),
            Self::WordVectors(_) => {
                let mut offsets = Vec::new();
                let mut start = None;
                for (index, character) in text.char_indices() {
                    if character.is_alphanumeric() || character == '_' {
                        start.get_or_insert(index);
                    } else if let Some(start) = start.take() {
                        offsets.push((start, index));
                    }
                }
                if let Some(start) = start {
                    offsets.push((start, text.len()));
                }
                Ok(PlanningTokens {
                    offsets,
                    special_tokens: 0,
                })
            }
        }
    }

    pub fn open_objects(collection: &Path, set: &ModelObjectSet) -> Result<Self> {
        set.validate()?;
        let source = ObjectAssets { collection, set };
        let bytes = source.read_asset(ModelAssetName::ModelJson, 16_384)?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        let model = match value["schema"].as_u64() {
            Some(1) => Self::WordVectors(LocalModel::open_assets(&source)?),
            Some(3) => Self::MiniLm(Box::new(MiniLmModel::open_retained(
                collection, set, &bytes,
            )?)),
            _ => anyhow::bail!("unsupported local embedding model schema"),
        };
        ensure!(
            model.identity() == set.legacy_identity
                && model.cache_descriptor()?.identity()? == set.pipeline_digest,
            "model objects disagree with authenticated pipeline; rebuild the index with airk index --full"
        );
        Ok(model)
    }
    pub fn open(directory: &Path) -> Result<Self> {
        let bytes = read_asset(directory, "model.json", 16_384)?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        match value["schema"].as_u64() {
            Some(1) => Ok(Self::WordVectors(LocalModel::open(directory)?)),
            Some(3) => Ok(Self::MiniLm(Box::new(MiniLmModel::open(
                directory, &bytes,
            )?))),
            _ => anyhow::bail!("unsupported local embedding model schema"),
        }
    }
    pub fn identity(&self) -> &str {
        match self {
            Self::Remote(model) => &model.info.identity,
            Self::WordVectors(model) => &model.manifest.sha256,
            Self::MiniLm(model) => &model.identity,
        }
    }
    pub fn dimensions(&self) -> usize {
        match self {
            Self::Remote(model) => model.info.dimensions,
            Self::WordVectors(model) => model.manifest.dimensions,
            Self::MiniLm(model) => model.manifest.dimensions,
        }
    }
    pub fn specification(&self) -> &'static str {
        match self {
            Self::Remote(model) => model.info.backend,
            Self::WordVectors(_) => "local-word-vectors/mean/l2-normalized",
            Self::MiniLm(_) => minilm_runtime(),
        }
    }
    pub fn asset_names(&self) -> &'static [&'static str] {
        match self {
            Self::Remote(model) if model.is_minilm() => &[
                "model.json",
                "model.fp16.safetensors",
                "config.json",
                "tokenizer.json",
                "LICENSE",
            ],
            Self::Remote(_) => &["model.json", "vocabulary.json"],
            Self::WordVectors(_) => &["model.json", "vocabulary.json"],
            Self::MiniLm(_) => &[
                "model.json",
                "model.fp16.safetensors",
                "config.json",
                "tokenizer.json",
                "LICENSE",
            ],
        }
    }
    #[cfg(all(feature = "local-inference", feature = "test-support"))]
    pub fn evaluation_inputs(&self, text: &str) -> Result<serde_json::Value> {
        match self {
            Self::MiniLm(model) => model.evaluation_inputs(text),
            _ => anyhow::bail!("native encoder input capture requires the actual MiniLM adapter"),
        }
    }
    pub fn embed_text(&self, text: &str) -> Result<Option<Vec<f32>>> {
        match self {
            Self::Remote(model) => model.embed_text(text),
            Self::WordVectors(model) => model.embed_text(text),
            Self::MiniLm(model) => model.embed_text(text),
        }
    }

    /// Execute the same bounded, cache-aware batches for incremental current
    /// updates as for a fresh build. Scheduling does not change input identity.
    pub fn embed_batch(
        &self,
        texts: &[&str],
        context: &mut EmbeddingCacheContext<'_>,
    ) -> Result<Vec<Option<Vec<f32>>>> {
        crate::embedding_batch::embed(
            self,
            texts,
            &self.cache_descriptor()?,
            context.cache,
            context.bypass,
            context.stats,
            context.max_workers,
            context.working_memory_bytes,
        )
    }

    /// Complete pipeline identity, separate from the legacy model display identity.
    pub fn cache_descriptor(&self) -> Result<EmbeddingDescriptor> {
        if let Self::Remote(model) = self {
            return Ok(model.descriptor.clone());
        }
        descriptor_from_manifest(match self {
            Self::Remote(_) => unreachable!("shared descriptor handled above"),
            Self::WordVectors(model) => DescriptorManifest::Word(&model.manifest),
            Self::MiniLm(model) => DescriptorManifest::MiniLm(&model.manifest),
        })
    }

    pub fn plan_cache_peak_bytes(&self) -> Result<u64> {
        match self {
            Self::Remote(model) => model.plan_cache_peak_bytes(),
            Self::WordVectors(_) => Ok(0),
            Self::MiniLm(model) => model.plan_cache_peak_bytes(),
        }
    }

    pub fn embed_cached(
        &self,
        text: &str,
        descriptor: &EmbeddingDescriptor,
        cache: Option<&dyn EmbeddingCache>,
        bypass: bool,
        stats: &mut EmbeddingCacheStats,
    ) -> Result<Option<Vec<f32>>> {
        let started = std::time::Instant::now();
        airk_core::embedding::embedding_key(descriptor, text.as_bytes())?;
        stats.plan_cache_peak_bytes = stats
            .plan_cache_peak_bytes
            .max(self.plan_cache_peak_bytes()?);
        stats.inputs += 1;
        let is_minilm = matches!(self, Self::MiniLm(_))
            || matches!(self, Self::Remote(model) if model.is_minilm());
        let blank = if is_minilm {
            minilm_input_is_blank(text)
        } else {
            text.trim().is_empty()
        };
        stats.blank_inputs += u64::from(blank);
        if is_minilm && blank {
            stats.inferences += 1;
            stats.no_vector += 1;
            return Ok(None);
        }
        if let Some(cache) = cache.filter(|_| !bypass) {
            if let Some(vector) = lookup_embedding(cache, descriptor, text.as_bytes())? {
                stats.hits += 1;
                stats.cache_lookup_us += crate::embedding_batch::elapsed_us(started);
                return Ok(Some(vector));
            }
            stats.misses += 1;
        }
        stats.cache_lookup_us += crate::embedding_batch::elapsed_us(started);
        stats.inferences += 1;
        let started = std::time::Instant::now();
        let vector = match self {
            Self::Remote(model) => {
                let (vector, execution) = model.embed_text_measured(text, 1 << 30)?;
                stats.add_execution(&execution);
                vector
            }
            Self::WordVectors(model) => model.embed_text(text)?,
            Self::MiniLm(model) => {
                let (vector, execution) = model.embed_text_measured(text, 1 << 30)?;
                stats.add_execution(&execution);
                vector
            }
        };
        stats.inference_us += crate::embedding_batch::elapsed_us(started);
        let started = std::time::Instant::now();
        if let Some(vector) = &vector {
            if let Some(cache) = cache {
                store_embedding(cache, descriptor, text.as_bytes(), vector.clone())?;
            }
        } else {
            stats.no_vector += 1;
        }
        stats.cache_store_us += crate::embedding_batch::elapsed_us(started);
        Ok(vector)
    }
}

#[derive(Clone, Copy)]
enum DescriptorManifest<'a> {
    Word(&'a crate::vector::ModelManifest),
    MiniLm(&'a MiniLmManifest),
}

fn descriptor_from_manifest(source: DescriptorManifest<'_>) -> Result<EmbeddingDescriptor> {
    descriptor_for_platform(
        source,
        minilm_runtime(),
        std::env::consts::ARCH,
        std::env::consts::OS,
    )
}
/// The shipped preprocessing identity is part of every MiniLM vector and cache key.
fn minilm_preprocessing(max_tokens: usize) -> Result<Sha256Digest> {
    let policy = "tokenizers-0.23.2/fancy-regex/utf8-boundary-prefix/trim-empty-none/raw-wordpiece/right-truncate-reserve-specials/template-once/right-pad-type0/buckets-32-64-128-256/1";
    Ok(framed_digest(
        b"airk-preprocessing/1",
        &[&serde_json::to_vec(&(MAX_INPUT_BYTES, max_tokens, policy))?],
    ))
}

fn descriptor_for_platform(
    source: DescriptorManifest<'_>,
    minilm_runtime: &str,
    arch: &str,
    os: &str,
) -> Result<EmbeddingDescriptor> {
    let (manifest, tokenizer, preprocessing, pooling, runtime, dimensions) = match source {
        DescriptorManifest::Word(manifest) => (
            serde_json::to_vec(manifest)?,
            serde_json::to_vec(&(
                "unicode-alphanumeric-or-underscore/split/unicode-lowercase/1",
                std::char::UNICODE_VERSION,
            ))?,
            framed_digest(
                b"airk-preprocessing/1",
                &[b"exact-utf8/no-truncation/unknown-token-skip/1"],
            ),
            b"sum-f64/l2-f64/cast-f32/zero-or-empty-none/1".to_vec(),
            b"airk-local-word-vectors/1".to_vec(),
            manifest.dimensions,
        ),
        DescriptorManifest::MiniLm(manifest) => (
            serde_json::to_vec(manifest)?,
            manifest.tokenizer_sha256.as_bytes().to_vec(),
            minilm_preprocessing(manifest.max_tokens)?,
            manifest.pooling.as_bytes().to_vec(),
            minilm_runtime.as_bytes().to_vec(),
            manifest.dimensions,
        ),
    };
    let digest = |domain: &[u8], value: &[u8]| framed_digest(domain, &[value]);
    let descriptor = EmbeddingDescriptor {
        version: 1,
        model: digest(b"airk-model-manifest/1", &manifest),
        tokenizer: digest(b"airk-tokenizer/1", &tokenizer),
        preprocessing,
        pooling: digest(b"airk-pooling/1", &pooling),
        normalization: digest(
            b"airk-normalization/1",
            match source {
                DescriptorManifest::Word(_) => b"l2-f64-to-f32/zero-norm-none/1",
                DescriptorManifest::MiniLm(_) => b"l2-f64-to-f32/zero-norm-error/1",
            },
        ),
        inference: framed_digest(
            b"airk-inference/1",
            &[&runtime, arch.as_bytes(), os.as_bytes()],
        ),
        dimensions: dimensions as u32,
    };
    descriptor.validate()?;
    Ok(descriptor)
}

impl airk_core::EmbeddingProvider for EmbeddingModel {
    fn specification(&self) -> &str {
        self.identity()
    }
    fn embed(&self, text: &[String]) -> Result<Vec<Vec<f32>>> {
        ensure!(text.len() <= 1000, "embedding batch exceeds 1000 texts");
        text.iter()
            .map(|text| {
                self.embed_text(text)?
                    .context("local embedding has no usable input")
            })
            .collect()
    }
}

/// Metadata-only active-catalog fence. Historical descriptors stay readable but
/// cannot advertise usable vectors merely because their engine version is current.
pub fn minilm_asset_metadata_uses_active_catalog(
    source: &dyn ModelAssetSource,
    set: &ModelObjectSet,
) -> Result<bool> {
    let descriptor = descriptor_from_asset_metadata(source, set)?;
    if !minilm_descriptor_uses_current_runtime(&descriptor) {
        return Ok(false);
    }
    let bytes = source.read_asset(ModelAssetName::ModelJson, 16384)?;
    let reference = &set.assets[&ModelAssetName::ModelJson];
    ensure!(
        bytes.len() as u64 == reference.bytes
            && Sha256Digest::from_bytes(Sha256::digest(&bytes).into()) == reference.sha256,
        "active model metadata changed after descriptor authentication"
    );
    let (manifest, _) = minilm_manifest(&bytes)?;
    #[cfg(all(feature = "local-inference", feature = "test-support"))]
    if crate::native_inference::evaluation_model_lease(&bytes).is_some() {
        // Only the existing actual owner/thread-local exact-manifest scope;
        // no request field, environment role or unowned metadata grants this.
        return Ok(true);
    }
    let active = crate::model_catalog::contains_active_manifest(&manifest)?;
    if active {
        ensure!(
            crate::model_catalog::contains_active_asset_references(set)?,
            "active model asset lengths or digests differ from the catalog"
        );
    }
    Ok(active)
}

pub fn minilm_object_metadata_uses_active_catalog(
    collection: &Path,
    set: &ModelObjectSet,
) -> Result<bool> {
    minilm_asset_metadata_uses_active_catalog(&ObjectAssets { collection, set }, set)
}

/// Refusal-only metadata classification after a genuine missing shared model.
/// True is never admission: full authenticated model.json remains required.
pub fn minilm_asset_references_may_be_active(set: &ModelObjectSet) -> Result<bool> {
    crate::model_catalog::contains_active_asset_references(set)
}

#[cfg(test)]
mod tests {
    use super::*;
    use airk_core::{embedding::CachedEmbedding, identity::Sha256Digest};
    use std::{collections::BTreeMap, sync::Mutex};

    fn unlinked_tempdir() -> Result<tempfile::TempDir> {
        // macOS presents the default temporary directory through /var.
        // Object planning intentionally rejects symlinked model ancestors.
        Ok(tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?)
    }

    #[test]
    fn new_model_install_rejects_obsolete_or_edited_minilm_before_reading_weights() -> Result<()> {
        let directory = unlinked_tempdir()?;
        for obsolete_weights in [false, true] {
            let mut manifest = crate::model_catalog::selected_profile()?.manifest;
            if obsolete_weights {
                manifest.model_sha256 =
                    "6fd5d72fe4589f189f8ebc006442dbb529bb7ce38f8082112682524616046452".into();
            } else {
                manifest.max_tokens = 128;
            }
            fs::write(
                directory.path().join("model.json"),
                serde_json::to_vec(&manifest)?,
            )?;
            let error = inspect_object_plan(directory.path()).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("semantic_model_upgrade_required")
            );
        }
        Ok(())
    }

    #[test]
    fn immutable_objects_preserve_pipeline_without_source_directory_or_scratch_copies() -> Result<()>
    {
        let source = unlinked_tempdir()?;
        let collection = unlinked_tempdir()?;
        let vocabulary = br#"{"original":[1.0,0.0],"beacon":[0.0,1.0]}"#;
        fs::write(source.path().join("vocabulary.json"), vocabulary)?;
        fs::write(
            source.path().join("model.json"),
            serde_json::to_vec(&crate::vector::ModelManifest {
                schema: 1,
                name: "original immutable fixture".into(),
                license: "Apache-2.0".into(),
                sha256: format!("{:x}", Sha256::digest(vocabulary)),
                dimensions: 2,
            })?,
        )?;
        let expected = EmbeddingModel::open(source.path())?.embed_text("original beacon")?;
        let set = inspect_object_plan(source.path())?;
        let directory = collection.path().join("objects/models");
        fs::create_dir_all(&directory)?;
        for (name, reference) in &set.assets {
            fs::copy(
                source.path().join(name.filename()),
                directory.join(reference.sha256.to_string()),
            )?;
        }
        source.close()?;
        assert_eq!(
            inspect_objects_cache_descriptor(collection.path(), &set)?.identity()?,
            set.pipeline_digest
        );
        assert_eq!(
            EmbeddingModel::open_objects(collection.path(), &set)?.embed_text("original beacon")?,
            expected
        );
        assert!(!collection.path().join("model").exists());
        let mut forged = set.clone();
        forged.pipeline_digest = Sha256Digest::from_bytes([8; 32]);
        assert!(EmbeddingModel::open_objects(collection.path(), &forged).is_err());
        let reference = &set.assets[&ModelAssetName::VocabularyJson];
        fs::write(
            directory.join(reference.sha256.to_string()),
            vec![b'x'; reference.bytes as usize],
        )?;
        assert!(EmbeddingModel::open_objects(collection.path(), &set).is_err());
        let other = tempfile::tempdir()?;
        assert!(EmbeddingModel::open_objects(other.path(), &set).is_err());
        Ok(())
    }

    #[derive(Default)]
    struct Cache(Mutex<BTreeMap<Sha256Digest, CachedEmbedding>>);
    impl EmbeddingCache for Cache {
        fn lookup(&self, key: &Sha256Digest) -> Result<Option<CachedEmbedding>> {
            Ok(self.0.lock().unwrap().get(key).cloned())
        }
        fn store(&self, entry: &CachedEmbedding) -> Result<()> {
            self.0.lock().unwrap().insert(entry.key, entry.clone());
            Ok(())
        }
    }

    #[test]
    fn actual_model_cache_avoids_inference_and_full_bypass_matches() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let vocabulary = br#"{"original":[1.0,0.0],"fixture":[0.0,1.0]}"#;
        fs::write(directory.path().join("vocabulary.json"), vocabulary)?;
        let mut manifest = crate::vector::ModelManifest {
            schema: 1,
            name: "original fixture".into(),
            license: "Apache-2.0".into(),
            sha256: format!("{:x}", Sha256::digest(vocabulary)),
            dimensions: 2,
        };
        fs::write(
            directory.path().join("model.json"),
            serde_json::to_vec(&manifest)?,
        )?;
        let model = EmbeddingModel::open(directory.path())?;
        let descriptor = model.cache_descriptor()?;
        let tokenizer_contract = serde_json::to_vec(&(
            "unicode-alphanumeric-or-underscore/split/unicode-lowercase/1",
            std::char::UNICODE_VERSION,
        ))?;
        assert_eq!(
            descriptor.tokenizer,
            framed_digest(b"airk-tokenizer/1", &[&tokenizer_contract]),
            "cache identity binds the actual Rust Unicode tables"
        );
        assert_eq!(inspect_cache_descriptor(directory.path())?, descriptor);
        assert_eq!(inspect(directory.path())?.identity, model.identity());
        let cache = Cache::default();
        let mut stats = EmbeddingCacheStats::default();
        let cold = model.embed_cached(
            "original fixture",
            &descriptor,
            Some(&cache),
            false,
            &mut stats,
        )?;
        assert!(cold.is_some());
        assert_eq!((stats.hits, stats.misses, stats.inferences), (0, 1, 1));
        assert_eq!(
            model.embed_cached(
                "original fixture",
                &descriptor,
                Some(&cache),
                false,
                &mut stats
            )?,
            cold
        );
        assert_eq!((stats.hits, stats.misses, stats.inferences), (1, 1, 1));
        assert_eq!(
            model.embed_cached(
                "original fixture",
                &descriptor,
                Some(&cache),
                true,
                &mut stats
            )?,
            cold
        );
        assert_eq!(stats.inferences, 2);
        model.embed_cached(
            "original fixture\n",
            &descriptor,
            Some(&cache),
            false,
            &mut stats,
        )?;
        assert_eq!(stats.misses, 2, "exact byte differences cannot hit");
        for _ in 0..2 {
            assert!(
                model
                    .embed_cached("unknown", &descriptor, Some(&cache), false, &mut stats)?
                    .is_none()
            );
        }
        assert_eq!(stats.no_vector, 2);
        assert_eq!(
            stats.inferences, 5,
            "no-vector outcome is not fabricated or cached as a vector"
        );
        assert_eq!(stats.inputs, 6);
        assert_eq!(
            stats.actual_forwards, 0,
            "word vectors execute no MiniLM plan"
        );
        assert_eq!(stats.blank_inputs, 0);
        assert_eq!(stats.duplicate_inputs, 0);
        manifest.name = "different manifest".into();
        fs::write(
            directory.path().join("model.json"),
            serde_json::to_vec(&manifest)?,
        )?;
        assert_ne!(
            EmbeddingModel::open(directory.path())?.cache_descriptor()?,
            descriptor
        );
        assert_eq!(
            inspect_cache_descriptor(directory.path())?,
            EmbeddingModel::open(directory.path())?.cache_descriptor()?
        );
        assert_eq!(
            EmbeddingModel::open(directory.path())?.identity(),
            model.identity(),
            "legacy word identity remains vocabulary digest"
        );
        let renamed = inspect_cache_descriptor(directory.path())?;
        manifest.license = "Original additional provenance".into();
        fs::write(
            directory.path().join("model.json"),
            serde_json::to_vec(&manifest)?,
        )?;
        assert_ne!(inspect_cache_descriptor(directory.path())?, renamed);
        cache
            .0
            .lock()
            .unwrap()
            .values_mut()
            .for_each(|entry| entry.vector[0] = 123.0);
        assert!(
            model
                .embed_cached(
                    "original fixture",
                    &descriptor,
                    Some(&cache),
                    false,
                    &mut stats
                )
                .is_err()
        );
        Ok(())
    }
    fn manifest() -> MiniLmManifest {
        MiniLmManifest {
            schema: 3,
            config_sha256: "f".repeat(64),
            name: "original fixture".into(),
            license: "Apache-2.0".into(),
            source: "https://example.invalid/original-fixture".into(),
            revision: "original-v1".into(),
            model_sha256: "a".repeat(64),
            tokenizer_sha256: "b".repeat(64),
            license_sha256: "c".repeat(64),
            dimensions: 2,
            max_tokens: 8,
            pooling: "attention-mask-mean-l2".into(),
            input_ids: "input_ids".into(),
            attention_mask: "attention_mask".into(),
            token_type_ids: None,
            output: "last_hidden_state".into(),
        }
    }
    #[test]
    fn model_identity_binds_tokenizer_context_pooling_provenance_and_runtime() -> Result<()> {
        let mut spec = manifest();
        let (_, original) = minilm_manifest(&serde_json::to_vec(&spec)?)?;
        spec.tokenizer_sha256 = "d".repeat(64);
        assert_ne!(minilm_manifest(&serde_json::to_vec(&spec)?)?.1, original);
        spec = manifest();
        spec.max_tokens = 16;
        assert_ne!(minilm_manifest(&serde_json::to_vec(&spec)?)?.1, original);
        spec = manifest();
        spec.license = "different license declaration".into();
        assert_ne!(minilm_manifest(&serde_json::to_vec(&spec)?)?.1, original);
        spec.pooling = "unqualified pooling".into();
        assert!(minilm_manifest(&serde_json::to_vec(&spec)?).is_err());
        spec = manifest();
        spec.max_tokens = 513;
        assert!(minilm_manifest(&serde_json::to_vec(&spec)?).is_err());
        spec = manifest();
        spec.attention_mask = spec.input_ids.clone();
        assert!(minilm_manifest(&serde_json::to_vec(&spec)?).is_err());
        Ok(())
    }

    #[test]
    fn minilm_pipeline_inspection_verifies_assets_without_compiling_fake_model() -> Result<()> {
        let directory = tempfile::tempdir()?;
        // Original opaque assets exercise inspection only, not MiniLM execution.
        let assets: [(&str, &[u8]); 4] = [
            (
                "model.fp16.safetensors",
                b"original non-MiniLM inspection fixture",
            ),
            (
                "tokenizer.json",
                b"original non-tokenizer inspection fixture",
            ),
            ("LICENSE", b"original fixture license"),
            ("config.json", b"original config"),
        ];
        for (name, bytes) in assets {
            fs::write(directory.path().join(name), bytes)?;
        }
        let mut spec = manifest();
        spec.config_sha256 = format!("{:x}", Sha256::digest(assets[3].1));
        spec.model_sha256 = format!("{:x}", Sha256::digest(assets[0].1));
        spec.tokenizer_sha256 = format!("{:x}", Sha256::digest(assets[1].1));
        spec.license_sha256 = format!("{:x}", Sha256::digest(assets[2].1));
        let write = |value: &MiniLmManifest| -> Result<()> {
            fs::write(
                directory.path().join("model.json"),
                serde_json::to_vec(value)?,
            )?;
            Ok(())
        };
        write(&spec)?;
        let original = inspect_cache_descriptor(directory.path())?;
        assert_eq!(
            original,
            descriptor_from_manifest(DescriptorManifest::MiniLm(&spec))?
        );
        assert_eq!(
            inspect(directory.path())?.identity,
            minilm_manifest(&serde_json::to_vec(&spec)?)?.1
        );
        let mut changed = spec.clone();
        changed.max_tokens = 16;
        write(&changed)?;
        let context = inspect_cache_descriptor(directory.path())?;
        assert_ne!(context.preprocessing, original.preprocessing);
        assert_eq!(context.tokenizer, original.tokenizer);
        for changed in [
            MiniLmManifest {
                name: "changed name".into(),
                ..spec.clone()
            },
            MiniLmManifest {
                revision: "changed revision".into(),
                ..spec.clone()
            },
            MiniLmManifest {
                source: "https://example.invalid/changed".into(),
                ..spec.clone()
            },
            MiniLmManifest {
                token_type_ids: Some("token_types".into()),
                ..spec.clone()
            },
            MiniLmManifest {
                output: "different_output".into(),
                ..spec.clone()
            },
        ] {
            write(&changed)?;
            assert_ne!(inspect_cache_descriptor(directory.path())?, original);
            assert_eq!(
                inspect_cache_descriptor(directory.path())?,
                descriptor_from_manifest(DescriptorManifest::MiniLm(&changed))?
            );
        }
        write(&spec)?;
        for (name, bytes) in assets {
            fs::write(directory.path().join(name), b"corrupt")?;
            assert!(
                inspect_cache_descriptor(directory.path()).is_err(),
                "asset {name} must verify before a cache identity is trusted"
            );
            fs::write(directory.path().join(name), bytes)?;
        }
        Ok(())
    }
    #[test]
    fn asset_verification_is_bounded_and_does_not_accept_changed_bytes() -> Result<()> {
        let directory = tempfile::tempdir()?;
        fs::write(
            directory.path().join("model.fp16.safetensors"),
            b"original fixture",
        )?;
        let hash = format!("{:x}", Sha256::digest(b"original fixture"));
        assert!(
            verified_source_asset(
                &DirectoryAssets(directory.path()),
                ModelAssetName::ModelFp16Safetensors,
                15,
                &hash
            )
            .is_err()
        );
        assert_eq!(
            verified_source_asset(
                &DirectoryAssets(directory.path()),
                ModelAssetName::ModelFp16Safetensors,
                16,
                &hash
            )?,
            b"original fixture"
        );
        fs::write(
            directory.path().join("model.fp16.safetensors"),
            b"altered fixture!",
        )?;
        assert!(
            verified_source_asset(
                &DirectoryAssets(directory.path()),
                ModelAssetName::ModelFp16Safetensors,
                16,
                &hash
            )
            .is_err()
        );
        Ok(())
    }
}

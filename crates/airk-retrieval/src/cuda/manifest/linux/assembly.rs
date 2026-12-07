// SPDX-License-Identifier: Apache-2.0
//! Data-only build assembly. Live module and device authority belongs to the native loader.
use super::*;

/// Reuse a checked scientific ELF closure for packaging without adding fitted variants.
pub fn encode_empty_product(scientific: &[u8], expected: Sha256Digest) -> Result<Vec<u8>> {
    ensure!(
        digest(scientific) == expected,
        "scientific descriptor digest differs"
    );
    let Descriptor::Scientific { closure, .. } = Descriptor::parse(scientific)? else {
        anyhow::bail!("original scientific ELF closure required");
    };
    let result = serde_json::to_vec(&Descriptor::Product {
        closure,
        requirements: [],
    })?;
    ensure!(
        Descriptor::parse(&result)?.is_product(),
        "invalid product ELF closure"
    );
    Ok(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoticeInventory {
    originals: Vec<NoticeFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoticeFile {
    component: String,
    archive_sha256: Sha256Digest,
    original_path: String,
    staged_name: String,
    bytes: u64,
    sha256: Sha256Digest,
}

fn digest(bytes: &[u8]) -> Sha256Digest {
    Sha256Digest::from_bytes(Sha256::digest(bytes).into())
}

fn pin(doc: &serde_json::Value, path: &str) -> Result<Sha256Digest> {
    let hash: Sha256Digest = doc
        .pointer(path)
        .and_then(|s| s.as_str())
        .context("missing Linux producer digest")?
        .parse()?;
    ensure!(hash != ZERO, "empty Linux producer digest");
    Ok(hash)
}

/// Encode the public provenance from preserved native producer receipts and original notice inventory.
/// The seven slices are the completed static aggregate, provider ELF build, source configure, protected
/// bootstrap, frozen ORT archives, NVIDIA archives, and component notice inventory respectively.
pub fn encode_build_provenance(receipts: [&[u8]; 7]) -> Result<Vec<u8>> {
    ensure!(
        receipts.iter().all(|r| r.len() <= 8 << 20),
        "Linux producer receipt capacity"
    );
    let [
        aggregate,
        elf,
        configure,
        bootstrap,
        archives,
        distributions,
        notices,
    ] = receipts;
    let core: serde_json::Value = serde_json::from_slice(aggregate)?;
    let provider: serde_json::Value = serde_json::from_slice(elf)?;
    let cfg: serde_json::Value = serde_json::from_slice(configure)?;
    let boot: serde_json::Value = serde_json::from_slice(bootstrap)?;
    let source: serde_json::Value = serde_json::from_slice(archives)?;
    let nv: serde_json::Value = serde_json::from_slice(distributions)?;
    ensure!(
        core["success"] == true
            && provider["success"] == true
            && cfg["configured"] == true
            && boot["built"] == true
            && pin(&core, "/graph")? == pin(&provider, "/graph")?
            && pin(&core, "/bootstrap")? == digest(bootstrap)
            && pin(&core, "/configure")? == digest(configure)
            && pin(&provider, "/configure")? == digest(configure)
            && pin(&core, "/graph")? == pin(&cfg, "/ninja_sha256")?
            && pin(&boot, "/bootstrap")? == pin(&cfg, "/source/bootstrap_sha256")?
            && pin(&boot, "/original_env")? == pin(&cfg, "/source/unprotected_env_sha256")?,
        "Linux producer stages are incomplete or have different consumed pins"
    );
    ensure!(
        cfg["command"]["argv"]
            .as_array()
            .context("missing CMake arguments")?
            .iter()
            .any(|arg| arg.as_str() == Some("-DCMAKE_CUDA_ARCHITECTURES=86")),
        "Linux producer is not the SM86 recipe"
    );
    ensure!(
        core["symbols"]
            .as_array()
            .is_some_and(|list| list.iter().any(|v| v == "airk_ort_bootstrap_linux_cuda_v1"))
            && boot["symbols"]
                .as_array()
                .is_some_and(|list| list.iter().any(|v| v == "airk_ort_bootstrap_linux_cuda_v1")),
        "native bootstrap export absent"
    );
    let ort = pin(&source, "/source_archive/sha256")?;
    ensure!(
        ort == pin(&cfg, "/source/archive_sha256")?,
        "Linux ORT source differs"
    );
    let mut components = BTreeMap::from([("onnxruntime".to_owned(), ort)]);
    for (name, row) in source["dependency_archives"]
        .as_object()
        .context("missing ORT archives")?
    {
        ensure!(
            components
                .insert(name.clone(), pin(row, "/sha256")?)
                .is_none(),
            "duplicate ORT component"
        );
    }
    for row in nv["packages"]
        .as_array()
        .context("missing NVIDIA archives")?
    {
        let package = row["name"]
            .as_str()
            .and_then(|n| n.split_once("-linux-x86_64-"))
            .context("invalid NVIDIA archive name")?
            .0;
        ensure!(
            components
                .insert(package.to_owned(), pin(row, "/sha256")?)
                .is_none(),
            "duplicate CUDA component"
        );
    }
    let notices: NoticeInventory = serde_json::from_slice(notices)?;
    ensure!(
        (1..=512).contains(&notices.originals.len()),
        "invalid original notice count"
    );
    let mut original_legal = Vec::with_capacity(notices.originals.len());
    for row in notices.originals {
        ensure!(
            components.get(&row.component) == Some(&row.archive_sha256)
                && !row.original_path.is_empty()
                && row.original_path.len() <= 1024
                && !row.original_path.starts_with('/')
                && !row.original_path.contains('\\')
                && row
                    .original_path
                    .split('/')
                    .all(|c| !c.is_empty() && c != "." && c != ".."),
            "original legal source does not belong to a frozen dependency"
        );
        original_legal.push(OriginalNotice {
            component: row.component,
            source_sha256: row.archive_sha256,
            asset: Asset {
                name: row.staged_name,
                role: AssetRole::Notice,
                bytes: row.bytes,
                sha256: row.sha256,
            },
        });
    }
    let projection: BTreeMap<String, Sha256Digest> =
        serde_json::from_value(cfg["source"]["linux_sources"].clone())?;
    let posix_env = "source/onnxruntime/core/platform/posix/env.cc";
    ensure!(
        projection.len() == 6
            && projection.values().all(|v| *v != ZERO)
            && projection.get(posix_env) == Some(&pin(&boot, "/projected_env")?),
        "Linux bootstrap source differs from configured Env"
    );
    let stable_source_bytes = serde_json::to_vec(&projection)?;
    let value = Provenance {
        schema: "airk.native.linux-cuda-build-provenance/1".into(),
        target: TARGET.into(),
        static_core_build: digest(aggregate),
        ort_commit: "f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7".into(),
        source_archive_sha256: ort,
        source_projection_sha256: airk_core::identity::framed_digest(
            b"airk.native.linux-cuda-source-projection/1",
            &[&stable_source_bytes],
        ),
        cuda_version: "12.8.1".into(),
        cudnn_version: "9.10.2.21".into(),
        architectures: vec![[8, 6]],
        provider_shared_sha256: pin(&provider, "/shared/sha256")?,
        provider_cuda_sha256: pin(&provider, "/provider/sha256")?,
        aggregate_static_sha256: pin(&core, "/static/sha256")?,
        components,
        legal: original_legal,
    };
    let raw = serde_json::to_vec(&value)?;
    ensure!(raw.len() <= 1 << 20, "Linux public provenance capacity");
    Ok(raw)
}

/// Producer request for the decision 76 Linux product descriptor. Python
/// assembles it from verified receipts; this owner inspects the actual ELF
/// images and emits the only descriptor and provenance bytes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProductInput {
    schema: String,
    static_core_receipt_sha256: Sha256Digest,
    aggregate_static_sha256: Sha256Digest,
    architectures: String,
    source_archive_sha256: Sha256Digest,
    source_projection: BTreeMap<String, Sha256Digest>,
    components: BTreeMap<String, Sha256Digest>,
    notices: Vec<NoticeFile>,
    payload: BTreeMap<String, std::path::PathBuf>,
}

/// Emitted descriptor (`airk-cuda-runtime.json`) and public provenance bytes.
pub struct ProductOutput {
    pub descriptor: Vec<u8>,
    pub provenance: Vec<u8>,
}

fn inspect_payload(name: &str, path: &std::path::Path, deadline: Instant) -> Result<ElfFile> {
    use std::io::{Read, Seek, SeekFrom};
    ensure!(payload_name(name), "unexpected Linux CUDA payload name");
    let mut file = std::fs::File::open(path).with_context(|| format!("open {path:?}"))?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && (1..=2u64 << 30).contains(&meta.len()),
        "Linux CUDA payload type or size"
    );
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        crate::cuda::in_time(deadline)?;
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    ensure!(
        file.metadata()?.len() == meta.len(),
        "Linux CUDA payload changed"
    );
    file.seek(SeekFrom::Start(0))?;
    let image = crate::cuda::elf::inspect(&mut file, meta.len(), deadline)?;
    ensure!(
        image.soname.as_deref() == Some(name),
        "Linux CUDA payload SONAME differs from its name"
    );
    Ok(ElfFile {
        name: name.to_owned(),
        soname: image.soname,
        bytes: meta.len(),
        sha256: Sha256Digest::from_bytes(hasher.finalize().into()),
        needed: image.needed,
    })
}

/// Order payload images so every payload dependency maps first and the CUDA
/// provider maps last, after the shared provider bridge.
fn payload_order(files: &[ElfFile]) -> Result<Vec<String>> {
    let names: BTreeSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
    let mut placed: Vec<String> = Vec::with_capacity(files.len());
    while placed.len() < files.len() {
        let next = files
            .iter()
            .filter(|f| !placed.contains(&f.name))
            .filter(|f| f.name != PROVIDER || placed.len() + 1 == files.len())
            .find(|f| {
                f.needed
                    .iter()
                    .filter(|n| names.contains(n.as_str()))
                    .all(|n| placed.contains(n))
            })
            .context("circular Linux CUDA payload dependency")?;
        placed.push(next.name.clone());
    }
    Ok(placed)
}

/// Encode the Linux product descriptor and provenance from a producer request.
pub fn encode_product(raw: &[u8]) -> Result<ProductOutput> {
    ensure!(raw.len() <= 4 << 20, "Linux product input capacity");
    let input: ProductInput = serde_json::from_slice(raw)?;
    ensure!(
        input.schema == "airk.native.linux-cuda-product-input/1"
            && input.architectures == "86-real;86-virtual"
            && input.static_core_receipt_sha256 != ZERO
            && input.aggregate_static_sha256 != ZERO
            && input.components.get("onnxruntime") == Some(&input.source_archive_sha256)
            && !input.source_projection.is_empty()
            && input.source_projection.values().all(|v| *v != ZERO),
        "invalid Linux CUDA product request"
    );
    ensure!(
        input.payload.len() == REQUIRED_PAYLOAD.len()
            && REQUIRED_PAYLOAD
                .iter()
                .all(|n| input.payload.contains_key(*n)),
        "Linux CUDA product payload roster differs"
    );
    let deadline = Instant::now() + std::time::Duration::from_secs(600);
    let mut files = Vec::with_capacity(input.payload.len());
    for (name, path) in &input.payload {
        files.push(inspect_payload(name, path, deadline)?);
    }
    let load_order = payload_order(&files)?;
    let mut original_legal = Vec::with_capacity(input.notices.len());
    for row in input.notices {
        ensure!(
            input.components.get(&row.component) == Some(&row.archive_sha256)
                && !row.original_path.is_empty()
                && row.original_path.len() <= 1024
                && !row.original_path.starts_with('/')
                && !row.original_path.contains('\\')
                && row
                    .original_path
                    .split('/')
                    .all(|c| !c.is_empty() && c != "." && c != ".."),
            "original legal source does not belong to a frozen dependency"
        );
        original_legal.push(OriginalNotice {
            component: row.component,
            source_sha256: row.archive_sha256,
            asset: Asset {
                name: row.staged_name,
                role: AssetRole::Notice,
                bytes: row.bytes,
                sha256: row.sha256,
            },
        });
    }
    let provider = |name: &str| -> Result<Sha256Digest> {
        Ok(files
            .iter()
            .find(|f| f.name == name)
            .context("missing provider")?
            .sha256)
    };
    let provenance = Provenance {
        schema: "airk.native.linux-cuda-build-provenance/1".into(),
        target: TARGET.into(),
        static_core_build: input.static_core_receipt_sha256,
        ort_commit: "f2c39fe2f838cf35ce7da92824f5a5e3ee6e88a7".into(),
        source_archive_sha256: input.source_archive_sha256,
        source_projection_sha256: airk_core::identity::framed_digest(
            b"airk.native.linux-cuda-source-projection/1",
            &[&serde_json::to_vec(&input.source_projection)?],
        ),
        cuda_version: "12.8.1".into(),
        cudnn_version: "9.10.2.21".into(),
        architectures: vec![[8, 6]],
        provider_shared_sha256: provider(SHARED)?,
        provider_cuda_sha256: provider(PROVIDER)?,
        aggregate_static_sha256: input.aggregate_static_sha256,
        components: input.components,
        legal: original_legal,
    };
    let provenance = serde_json::to_vec(&provenance)?;
    ensure!(
        provenance.len() <= 1 << 20,
        "Linux public provenance capacity"
    );
    let closure = Closure {
        target: TARGET.into(),
        ort_version: "1.30.0".into(),
        static_core_build: input.static_core_receipt_sha256,
        provenance: Asset {
            name: "airk-linux-cuda-build-provenance.json".into(),
            role: AssetRole::Notice,
            bytes: provenance.len() as u64,
            sha256: digest(&provenance),
        },
        files,
        load_order,
        system_imports: HOST_LIBRARIES.iter().map(|n| (*n).to_owned()).collect(),
    };
    let descriptor = serde_json::to_vec(&Descriptor::Product {
        closure,
        requirements: [],
    })?;
    let parsed = Descriptor::parse(&descriptor)?;
    ensure!(parsed.is_product(), "invalid Linux product descriptor");
    parsed.verify_provenance(&provenance)?;
    Ok(ProductOutput {
        descriptor,
        provenance,
    })
}
#[cfg(test)]
mod product_tests {
    use super::*;

    fn row(name: &str, needed: &[&str]) -> ElfFile {
        ElfFile {
            name: name.into(),
            soname: Some(name.into()),
            bytes: 1,
            sha256: Sha256Digest::from_bytes([1; 32]),
            needed: needed.iter().map(|n| (*n).to_owned()).collect(),
        }
    }

    #[test]
    fn payload_order_maps_dependencies_first_and_the_cuda_provider_last() -> Result<()> {
        let files = [
            row(
                PROVIDER,
                &["libcublas.so.12", "libcudart.so.12", "libc.so.6"],
            ),
            row("libcublas.so.12", &["libcublasLt.so.12", "libc.so.6"]),
            row(SHARED, &[]),
            row("libcublasLt.so.12", &[]),
            row("libcudart.so.12", &[]),
        ];
        let order = payload_order(&files)?;
        let position = |n: &str| order.iter().position(|v| v == n).unwrap();
        assert_eq!(order.last().map(String::as_str), Some(PROVIDER));
        assert!(position("libcublasLt.so.12") < position("libcublas.so.12"));
        assert_eq!(order.len(), files.len());
        let cycle = [
            row("libcublas.so.12", &["libcublasLt.so.12"]),
            row("libcublasLt.so.12", &["libcublas.so.12"]),
        ];
        assert!(payload_order(&cycle).is_err());
        Ok(())
    }

    #[test]
    fn product_request_refuses_other_architectures_and_unknown_fields() {
        let base = serde_json::json!({
            "schema": "airk.native.linux-cuda-product-input/1",
            "static_core_receipt_sha256": "1".repeat(64),
            "aggregate_static_sha256": "1".repeat(64),
            "architectures": "86",
            "source_archive_sha256": "1".repeat(64),
            "source_projection": {"a": "1".repeat(64)},
            "components": {"onnxruntime": "1".repeat(64)},
            "notices": [],
            "payload": {}
        });
        assert!(encode_product(&serde_json::to_vec(&base).unwrap()).is_err());
        let mut extra = base.clone();
        extra["architectures"] = "86-real;86-virtual".into();
        extra["unexpected"] = true.into();
        assert!(encode_product(&serde_json::to_vec(&extra).unwrap()).is_err());
        let mut empty = base;
        empty["architectures"] = "86-real;86-virtual".into();
        let Err(error) = encode_product(&serde_json::to_vec(&empty).unwrap()) else {
            panic!("accepted an empty payload roster");
        };
        assert!(error.to_string().contains("payload roster"), "{error}");
    }
}

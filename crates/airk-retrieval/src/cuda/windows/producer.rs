// SPDX-License-Identifier: Apache-2.0
//! Build-only Decision 76 producer for the Windows CUDA runtime descriptor.
//!
//! It reads the exact signed provider images and the approved machine
//! prerequisites through the loader's own PE parser, then emits the
//! `airk.native.cuda-runtime-manifest/2` descriptor and its public provenance.
//! Both outputs pass the same validators the protected loader runs at startup.
use super::*;

const CUDA_PROVIDER: &str = "onnxruntime_providers_cuda.dll";
const SHARED_PROVIDER: &str = "onnxruntime_providers_shared.dll";

/// One image the producer inspects. `name` is the descriptor row name.
pub struct ProducerImage {
    pub name: String,
    pub path: PathBuf,
}

/// The inputs for one Windows product descriptor.
pub struct ProducerRequest {
    /// The identity compiled in as `AIRK_STATIC_CUDA_BUILD_SHA256`.
    pub static_core_build: Sha256Digest,
    /// Public provenance JSON without its `files` member; the producer adds it.
    pub provenance: serde_json::Value,
    /// The two signed AIRK provider images and every machine prerequisite.
    pub images: Vec<ProducerImage>,
}

/// The emitted descriptor and provenance bytes, with the descriptor digest
/// that the service build pins as `AIRK_APPROVED_CUDA_MANIFEST_SHA256`.
pub struct ProducerOutput {
    pub descriptor: Vec<u8>,
    pub descriptor_sha256: Sha256Digest,
    pub provenance: Vec<u8>,
}

fn inspect(image: &ProducerImage, deadline: Instant) -> Result<manifest::RuntimeFile> {
    use std::io::Read;
    let file = File::open(&image.path).with_context(|| format!("open {:?}", image.path))?;
    ensure!(
        file.metadata()?.is_file(),
        "producer image must be a regular file"
    );
    let mut hash = Sha256::new();
    let bytes = std::io::copy(&mut (&file).take(2 << 30), &mut hash)?;
    let (imports, delay_imports) = super::pe::imports_file(&file, deadline)?;
    Ok(manifest::RuntimeFile {
        name: image.name.to_ascii_lowercase(),
        bytes,
        sha256: Sha256Digest::from_bytes(hash.finalize().into()),
        imports: imports
            .into_iter()
            .map(|v| v.to_ascii_lowercase())
            .collect(),
        delay_imports: delay_imports
            .into_iter()
            .map(|v| v.to_ascii_lowercase())
            .collect(),
    })
}

/// Order eager imports before their importers. Ties keep the request order,
/// and the CUDA provider is always last.
fn load_order(files: &[manifest::RuntimeFile]) -> Result<Vec<String>> {
    let names: BTreeSet<_> = files.iter().map(|row| row.name.as_str()).collect();
    let mut placed = BTreeSet::new();
    let mut order = Vec::with_capacity(files.len());
    while order.len() < files.len() {
        let next = files
            .iter()
            .filter(|row| !placed.contains(row.name.as_str()))
            .filter(|row| row.name != CUDA_PROVIDER || placed.len() + 1 == files.len())
            .find(|row| {
                row.imports
                    .iter()
                    .filter(|import| names.contains(import.as_str()))
                    .all(|import| placed.contains(import.as_str()))
            })
            .context("CUDA closure has an import cycle")?;
        placed.insert(next.name.as_str());
        order.push(next.name.clone());
    }
    Ok(order)
}

pub fn encode(request: ProducerRequest, deadline: Instant) -> Result<ProducerOutput> {
    let mut files = Vec::with_capacity(request.images.len());
    for image in &request.images {
        files.push(inspect(image, deadline)?);
    }
    ensure!(
        files.iter().any(|row| row.name == SHARED_PROVIDER)
            && files.iter().any(|row| row.name == CUDA_PROVIDER),
        "the signed provider pair is required"
    );
    let names: BTreeSet<_> = files.iter().map(|row| row.name.clone()).collect();
    let system_imports: BTreeSet<String> = files
        .iter()
        .flat_map(|row| row.imports.iter().chain(&row.delay_imports))
        .filter(|name| !names.contains(*name))
        .cloned()
        .collect();
    let load_order = load_order(&files)?;

    let mut provenance = request.provenance;
    let object = provenance
        .as_object_mut()
        .context("provenance template must be an object")?;
    ensure!(
        !object.contains_key("files"),
        "the producer owns the provenance file roster"
    );
    object.insert(
        "files".into(),
        serde_json::to_value(
            files
                .iter()
                .map(|row| provenance::PublicFile {
                    name: row.name.clone(),
                    bytes: row.bytes,
                    sha256: row.sha256,
                })
                .collect::<Vec<_>>(),
        )?,
    );
    let provenance = serde_json::to_vec_pretty(&provenance)?;
    let product = manifest::ProductRuntimeManifest {
        schema: "airk.native.cuda-runtime-manifest/2".into(),
        ort_version: "1.30.0".into(),
        static_core_build: request.static_core_build,
        provenance: airk_core::workbench_scoring::Asset {
            name: provenance::NAME.into(),
            role: airk_core::workbench_scoring::AssetRole::Notice,
            bytes: provenance.len() as u64,
            sha256: Sha256Digest::from_bytes(Sha256::digest(&provenance).into()),
        },
        files,
        load_order,
        system_imports,
        requirements: [],
    };
    product.validate()?;
    super::vendors::validate_product(&product)?;
    provenance::validate_product(&provenance, &product)?;
    let descriptor = serde_json::to_vec_pretty(&product)?;
    let manifest::RuntimeDescriptor::Product(_) = manifest::RuntimeDescriptor::parse(&descriptor)?
    else {
        anyhow::bail!("emitted descriptor did not parse as a product descriptor");
    };
    Ok(ProducerOutput {
        descriptor_sha256: Sha256Digest::from_bytes(Sha256::digest(&descriptor).into()),
        descriptor,
        provenance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, imports: &[&str]) -> manifest::RuntimeFile {
        manifest::RuntimeFile {
            name: name.into(),
            bytes: 1,
            sha256: Sha256Digest::from_bytes([1; 32]),
            imports: imports.iter().map(|v| (*v).to_owned()).collect(),
            delay_imports: BTreeSet::new(),
        }
    }

    #[test]
    fn load_order_puts_dependencies_first_and_the_cuda_provider_last() -> Result<()> {
        let files = [
            row(
                CUDA_PROVIDER,
                &[SHARED_PROVIDER, "cublas64_12.dll", "kernel32.dll"],
            ),
            row("cublas64_12.dll", &["cublaslt64_12.dll"]),
            row(SHARED_PROVIDER, &["kernel32.dll"]),
            row("cublaslt64_12.dll", &[]),
        ];
        // Each step takes the first eligible row in request order. The shared
        // provider is ready at once, while cublas waits for cublaslt, so the
        // shared provider comes first. The CUDA provider is always last.
        assert_eq!(
            load_order(&files)?,
            [
                SHARED_PROVIDER,
                "cublaslt64_12.dll",
                "cublas64_12.dll",
                CUDA_PROVIDER
            ]
        );
        let cycle = [row("a.dll", &["b.dll"]), row("b.dll", &["a.dll"])];
        assert!(load_order(&cycle).is_err());
        Ok(())
    }
}

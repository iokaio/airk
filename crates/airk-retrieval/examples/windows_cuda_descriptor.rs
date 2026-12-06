// SPDX-License-Identifier: Apache-2.0
//! Emit the Decision 76 Windows CUDA descriptor and public provenance.
//!
//! Usage: windows_cuda_descriptor <request.json> <output-directory>
//!
//! The request names the static core build identity, the provenance members
//! other than `files`, and each image (two signed AIRK providers plus the
//! approved CUDA and cuDNN machine prerequisites). The output directory
//! receives `airk-cuda-runtime.json` and `airk-cuda-build-provenance.json`,
//! and stdout receives the descriptor SHA-256 for the service build pin.
#[cfg(all(
    windows,
    target_arch = "x86_64",
    feature = "test-support",
    feature = "gpu-cuda"
))]
fn main() -> anyhow::Result<()> {
    use airk_retrieval::cuda::windows_producer::{ProducerImage, ProducerRequest, encode};
    use anyhow::{Context, ensure};
    use std::{
        io::Read,
        path::PathBuf,
        time::{Duration, Instant},
    };

    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Image {
        name: String,
        path: PathBuf,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        static_core_build: airk_core::identity::Sha256Digest,
        provenance: serde_json::Value,
        images: Vec<Image>,
    }

    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    ensure!(
        arguments.len() == 2,
        "usage: windows_cuda_descriptor <request.json> <output-directory>"
    );
    let mut raw = Vec::new();
    std::fs::File::open(&arguments[0])
        .context("open request")?
        .take((1 << 20) + 1)
        .read_to_end(&mut raw)?;
    ensure!(raw.len() <= 1 << 20, "request exceeds its bound");
    let request: Request = serde_json::from_slice(&raw)?;
    let output = PathBuf::from(&arguments[1]);
    ensure!(output.is_dir(), "output directory must exist");
    let descriptor = output.join("airk-cuda-runtime.json");
    let provenance = output.join("airk-cuda-build-provenance.json");
    ensure!(
        !descriptor.exists() && !provenance.exists(),
        "refusing to replace existing descriptor outputs"
    );
    let produced = encode(
        ProducerRequest {
            static_core_build: request.static_core_build,
            provenance: request.provenance,
            images: request
                .images
                .into_iter()
                .map(|image| ProducerImage {
                    name: image.name,
                    path: image.path,
                })
                .collect(),
        },
        Instant::now() + Duration::from_secs(300),
    )?;
    std::fs::write(&provenance, &produced.provenance)?;
    std::fs::write(&descriptor, &produced.descriptor)?;
    println!("{}", produced.descriptor_sha256);
    Ok(())
}

#[cfg(not(all(
    windows,
    target_arch = "x86_64",
    feature = "test-support",
    feature = "gpu-cuda"
)))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("Windows x86-64 and the gpu-cuda and test-support features are required")
}

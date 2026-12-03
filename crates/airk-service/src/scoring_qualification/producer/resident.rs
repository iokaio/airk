// SPDX-License-Identifier: Apache-2.0
//! Exact-image admission for the staging service command.

use super::{
    BUILD, CATALOG, CUDA, EVIDENCE, HeldFile, INSTALL, IndependentPins, Invocation,
    MAX_RECEIPT_BYTES, RELEASE_LOCK, ReleaseLock, SIGNING, WEBGPU,
    artifacts::{self, Pair},
    pin, quality,
};
use airk_core::{
    identity::Sha256Digest,
    runtime_metadata::SplitRuntimeMetadata,
    workbench_scoring::{Catalog, FilePin, PackageBinding, Target, raw_digest},
};
use airk_process::{
    directory::OpenedDirectory,
    signature::{self, Claim, Verdict},
};
use anyhow::{Context, Result, ensure};
use clap::Parser;
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

const METADATA: &str = "runtime/airk-runtime.json";
const MAX_FROZEN_BYTES: u64 = 256 << 20;

#[derive(Parser)]
#[command(disable_help_flag = true, disable_version_flag = true)]
pub(crate) struct Args {
    #[arg(long)]
    signed_dir: PathBuf,
    #[arg(long)]
    input_dir: PathBuf,
    #[arg(long)]
    scratch_dir: PathBuf,
    #[arg(long)]
    output: PathBuf,
    #[arg(long)]
    signing_sha256: Sha256Digest,
    #[arg(long)]
    build_sha256: Sha256Digest,
    #[arg(long)]
    catalog_sha256: Sha256Digest,
    #[arg(long)]
    release_lock_sha256: Sha256Digest,
    #[arg(long)]
    source_commit: String,
    #[arg(long)]
    source_tree: String,
    #[arg(long)]
    run_id: u64,
    #[arg(long)]
    run_attempt: u32,
}

type Held = (PathBuf, HeldFile);

fn read_held(
    root: &OpenedDirectory,
    files: &mut Vec<Held>,
    path: &str,
    maximum: u64,
) -> Result<Vec<u8>> {
    let path = PathBuf::from(path);
    let mut file = HeldFile::open(root, &path, false)?;
    let bytes = file.bytes(maximum)?;
    file.recheck(root, &path, false)?;
    files.push((path, file));
    Ok(bytes)
}

pub(super) struct Run {
    signed_root: OpenedDirectory,
    input_root: OpenedDirectory,
    signed_files: Vec<Held>,
    inputs: Vec<Held>,
    pair: Pair,
    catalog: Catalog,
    binding: PackageBinding,
    lock: ReleaseLock,
}

fn require_pin(bytes: &[u8], expected: &FilePin, label: &str) -> Result<()> {
    ensure!(
        pin(bytes) == *expected,
        "reviewed qualification input differs: {label}"
    );
    Ok(())
}

impl Run {
    fn admit(args: &Args, compiled_catalog: &[u8]) -> Result<Self> {
        let invocation = Invocation {
            source_commit: args.source_commit.clone(),
            source_tree: args.source_tree.clone(),
            run_id: args.run_id,
            run_attempt: args.run_attempt,
        };
        let pins = IndependentPins {
            signing: args.signing_sha256,
            build: args.build_sha256,
            catalog: args.catalog_sha256,
            release_lock: args.release_lock_sha256,
        };
        let signed_root = OpenedDirectory::open(&args.signed_dir)?;
        let input_root = OpenedDirectory::open(&args.input_dir)?;
        let mut signed_files = Vec::new();
        let mut inputs = Vec::new();
        let signing = read_held(&signed_root, &mut signed_files, SIGNING, 65_536)?;
        let build = read_held(&signed_root, &mut signed_files, BUILD, 65_536)?;
        let install = read_held(&signed_root, &mut signed_files, INSTALL, MAX_RECEIPT_BYTES)?;
        let metadata = read_held(&signed_root, &mut signed_files, METADATA, 4096)?;
        let catalog = read_held(&input_root, &mut inputs, CATALOG, MAX_RECEIPT_BYTES)?;
        let lock = read_held(&input_root, &mut inputs, RELEASE_LOCK, MAX_RECEIPT_BYTES)?;
        ensure!(
            raw_digest(&signing) == pins.signing
                && raw_digest(&build) == pins.build
                && raw_digest(&catalog) == pins.catalog
                && raw_digest(&lock) == pins.release_lock
                && catalog == compiled_catalog,
            "signed Windows candidate or its exact embedded scoring catalog differs from staging pins"
        );
        let lock: ReleaseLock = serde_json::from_slice(&lock)?;
        lock.validate(&invocation, pins.catalog)?;
        let catalog = Catalog::decode(&catalog)?;
        ensure!(
            catalog.target == Target::WindowsX64 && catalog.release_tag == lock.release_tag,
            "scoring catalog belongs to another release or target"
        );
        artifacts::verify_release_parts(&catalog)?;
        let metadata = SplitRuntimeMetadata::decode(&metadata)?;
        let service = Path::new("runtime").join(metadata.service_relative_path()?);
        let client = Path::new("runtime").join(metadata.cli_relative_path()?);
        let length = |path: &Path| -> Result<u64> {
            Ok(HeldFile::open(&signed_root, path, true)?.observed_len())
        };
        let binding = PackageBinding {
            release_tag: lock.release_tag.clone(),
            source_commit: invocation.source_commit,
            source_tree: invocation.source_tree,
            run_id: invocation.run_id,
            run_attempt: invocation.run_attempt,
            target: Target::WindowsX64,
            service: FilePin {
                bytes: length(&service)?,
                sha256: metadata.airk_sha256,
            },
            client: FilePin {
                bytes: length(&client)?,
                sha256: metadata.airkctl_sha256,
            },
            build_sha256: pins.build,
            catalog_sha256: pins.catalog,
        };
        let pair = Pair::verify(
            &signed_root,
            &signing,
            &build,
            &install,
            &binding,
            &lock,
            true,
        )?;
        let identity = signature::identity().map_err(anyhow::Error::msg)?;
        let paths = pair.paths().map(|relative| args.signed_dir.join(relative));
        ensure!(
            signature::verify(
                Claim::Windows {
                    publisher: &identity.windows_publisher,
                    identity_eku: &identity.windows_identity_eku,
                },
                &[&paths[0], &paths[1]],
            )
            .map_err(anyhow::Error::msg)?
                == Verdict::Signed,
            "native qualification requires the approved Authenticode-signed pair"
        );
        pair.recheck(&signed_root)?;
        let cuda = read_held(&input_root, &mut inputs, CUDA, MAX_RECEIPT_BYTES)?;
        let d3d12 = read_held(&input_root, &mut inputs, WEBGPU, MAX_RECEIPT_BYTES)?;
        require_pin(&cuda, &lock.export_cuda, CUDA)?;
        require_pin(&d3d12, &lock.export_d3d12, WEBGPU)?;
        for profile in &catalog.profiles {
            artifacts::verify_export(
                match profile.runtime.backend {
                    airk_core::workbench_scoring::Backend::Cuda => &cuda,
                    airk_core::workbench_scoring::Backend::D3d12 => &d3d12,
                    _ => anyhow::bail!("unsupported provider in Windows qualification"),
                },
                profile,
            )?;
        }
        Ok(Self {
            signed_root,
            input_root,
            signed_files,
            inputs,
            pair,
            catalog,
            binding,
            lock,
        })
    }

    fn frozen_input(&mut self, name: &str, expected: &FilePin) -> Result<Vec<u8>> {
        expected.validate()?;
        let bytes = read_held(&self.input_root, &mut self.inputs, name, MAX_FROZEN_BYTES)?;
        require_pin(&bytes, expected, name)?;
        Ok(bytes)
    }

    fn recheck(&self) -> Result<()> {
        self.pair.recheck(&self.signed_root)?;
        for (root, files) in [
            (&self.signed_root, &self.signed_files),
            (&self.input_root, &self.inputs),
        ] {
            for (path, file) in files {
                file.recheck(root, path, false)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn execute(
    compiled_catalog: &[u8],
    argv: impl IntoIterator<Item = OsString>,
) -> Result<()> {
    let args = Args::try_parse_from(argv)?;
    ensure!(
        [
            &args.signed_dir,
            &args.input_dir,
            &args.scratch_dir,
            &args.output
        ]
        .into_iter()
        .all(|path| path.is_absolute())
            && args.output.file_name() == Some(OsStr::new(EVIDENCE)),
        "qualification requires absolute custody paths and the windows-evidence.json output"
    );
    let parent = OpenedDirectory::open(
        args.output
            .parent()
            .context("qualification receipt parent")?,
    )?;
    let scratch = OpenedDirectory::open(&args.scratch_dir)?;
    ensure!(
        parent.identity()? != scratch.identity()? && args.scratch_dir.read_dir()?.next().is_none(),
        "qualification requires a fresh isolated scratch directory"
    );
    let mut run = Run::admit(&args, compiled_catalog)?;
    let suite = run.frozen_input("frozen-suite.json", &run.lock.frozen_suite.clone())?;
    let reference = run.frozen_input(
        "publisher-fp16-reference.json",
        &run.lock.publisher_fp16_reference.clone(),
    )?;
    run.frozen_input("review.json", &run.lock.review.clone())?;
    let tolerances = run.frozen_input(
        "frozen-tolerances.json",
        &run.lock.frozen_tolerances.clone(),
    )?;
    run.recheck()?;
    quality::check_inputs(&suite, &reference, &tolerances)?;
    crate::windows_scoring_candidate::verify_runtime()?;
    anyhow::bail!(
        "scoring_native_suite_unavailable: the exact {} candidate and {} profile inputs passed admission, but the native quality execution and resource observer have not produced a qualification receipt",
        run.binding.release_tag,
        run.catalog.profiles.len()
    )
}

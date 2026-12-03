// SPDX-License-Identifier: Apache-2.0
//! Exact-image admission and native execution for the staging command.

mod batch;
pub(crate) mod memory;
mod scorer;
pub(crate) use scorer::Resident;
mod smoke;

#[cfg(all(test, feature = "workbench-scoring-smoke"))]
mod development;

use super::{
    BUILD, CATALOG, EVIDENCE, HeldFile, INSTALL, IndependentPins, Invocation, MAX_RECEIPT_BYTES,
    RELEASE_LOCK, ReleaseLock, SIGNING,
    artifacts::{self, Pair},
    evidence, pin, quality,
};
use airk_core::{
    identity::Sha256Digest,
    runtime_metadata::SplitRuntimeMetadata,
    workbench_scoring::{
        Backend, Catalog, Disposition, FilePin, MemoryClass, PackageBinding, Target, raw_digest,
    },
};
use airk_process::{
    directory::OpenedDirectory,
    signature::{self, Claim, Verdict},
};
use airk_retrieval::arbiter::compiler::Candidate;
use anyhow::{Context, Result, ensure};
use clap::Parser;
use std::io::Write;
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
        for profile in &catalog.profiles {
            let (name, expected) = lock.export(profile.runtime.backend)?;
            let export = read_held(&input_root, &mut inputs, name, MAX_RECEIPT_BYTES)?;
            require_pin(&export, expected, name)?;
            artifacts::verify_export(&export, profile)?;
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

pub(crate) fn catalog_for_offers(compiled_catalog: &[u8]) -> Result<Catalog> {
    let catalog = Catalog::decode(compiled_catalog)?;
    ensure!(
        catalog.target == Target::WindowsX64
            && catalog.release_tag == concat!("v", env!("CARGO_PKG_VERSION")),
        "embedded scoring catalog belongs to a different service release"
    );
    artifacts::verify_release_parts(&catalog)?;
    Ok(catalog)
}

fn shared_memory_fields(
    class: MemoryClass,
    budget: u64,
    headroom: u64,
) -> (Option<u64>, Option<u64>) {
    let shared = class == MemoryClass::Shared;
    (shared.then_some(budget), shared.then_some(headroom))
}

#[cfg(test)]
#[test]
fn shared_budget_fields_are_only_present_for_shared_adapters() {
    for class in [MemoryClass::Host, MemoryClass::Discrete] {
        assert_eq!(shared_memory_fields(class, 300, 200), (None, None));
    }
    assert_eq!(
        shared_memory_fields(MemoryClass::Shared, 300, 200),
        (Some(300), Some(200))
    );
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
    let frozen = quality::Frozen::decode(&suite, &reference, &tolerances)?;
    crate::windows_scoring_candidate::verify_runtime()?;
    let mut scored = Vec::with_capacity(run.catalog.profiles.len());
    for profile in &run.catalog.profiles {
        // A signed staging command always selects each declared physical fit.
        // The NVIDIA D3D12 override exists only in the development test.
        let profile_sha256 = profile.digest()?;
        let assets: Vec<_> = profile
            .assets
            .iter()
            .map(|part| part.asset.clone())
            .collect();
        let assets = scorer::AssetSet::admit(
            &args
                .input_dir
                .join("assets")
                .join(profile_sha256.to_string()),
            &assets,
            None,
        )?;
        let mut cases = frozen
            .suite
            .cases
            .iter()
            .map(|case| {
                let candidates: Vec<_> = case
                    .passages
                    .iter()
                    .map(|passage| Candidate {
                        id: passage.id.clone(),
                        text: passage.text.clone(),
                    })
                    .collect();
                assets.compile(&case.query, &candidates, &profile.limits)
            })
            .collect::<Result<Vec<_>>>()?;
        let quality_cases = cases.len();
        let (smoke_fixture, smoke_cases) = smoke::prepare(&assets, &profile.limits)?;
        cases.extend(smoke_cases);
        let max = cases[..quality_cases]
            .iter()
            .find(|case| case.tensor_sha256.len() == usize::from(profile.limits.max_candidates))
            .context("frozen resource suite lacks the reviewed maximum batch")?;
        let observation = scorer::run(
            scorer::Selection::Fitted(profile.runtime.backend),
            &profile.fit,
            &profile.limits,
            &assets,
            &cases,
            max,
            &args.scratch_dir,
        )?;
        let smoke = smoke::observe(
            &observation.tensors[quality_cases..],
            &observation.logits[quality_cases..],
            smoke_fixture.len(),
        )?;
        let smoke_pin = quality::pin(&smoke)?;
        let arm = frozen.evaluate(&observation.logits[..quality_cases])?;
        write_receipt(
            &scratch,
            &format!("native-{}.json", profile.profile_id),
            &ObservationReceipt {
                profile_sha256,
                resources: &observation.resources,
                logits: &observation.logits,
                tensor_sha256: &observation.tensors,
                quality: &arm,
            },
        )?;
        scored.push((profile, profile_sha256, observation, arm, smoke_pin));
    }

    let (_, cuda_sha, _, cuda, _) = scored
        .iter()
        .find(|(profile, _, _, _, _)| profile.runtime.backend == Backend::Cuda)
        .context("CUDA W8 reference not measured")?;
    let fp16 = frozen.fp16()?;
    let mut rows = Vec::with_capacity(scored.len());
    for (profile, digest, observed, arm, smoke_pin) in &scored {
        let is_cuda = profile.runtime.backend == Backend::Cuda;
        let measured = (profile.runtime.backend == Backend::D3d12)
            .then(|| {
                quality::comparisons(
                    arm,
                    cuda,
                    *cuda_sha,
                    &fp16,
                    run.lock.publisher_fp16_reference.sha256,
                    &run.lock.comparison_policy,
                )
            })
            .transpose()?;
        let noted_gap = measured
            .as_ref()
            .map(|comparison| comparison.disposition())
            .transpose()?
            == Some(Disposition::QualifiedWithNotedGap);
        let cases = quality::pin(&arm.observations)?;
        let resources = &observed.resources;
        let (shared_system_budget_bytes, minimum_shared_headroom_bytes) = shared_memory_fields(
            profile.fit.memory_class(),
            resources.before.available_shared,
            resources.minimum_shared_headroom_bytes,
        );
        let parity = frozen.native_parity(
            profile.runtime.backend,
            &observed.prompts[..frozen.suite.cases.len()],
            &observed.tensors[..frozen.suite.cases.len()],
            &observed.logits[..frozen.suite.cases.len()],
        )?;
        rows.push(evidence::Row {
            profile_sha256: *digest,
            export_sha256: run.lock.export(profile.runtime.backend)?.1.sha256,
            adapter: profile.fit.clone(),
            runtime: profile.runtime.clone(),
            quality: evidence::Quality {
                suite_sha256: run.lock.frozen_suite.sha256,
                case_results: cases.clone(),
                repositories: arm.repositories.clone(),
                comparison_policy: measured
                    .as_ref()
                    .map(|comparison| comparison.policy.clone()),
                comparisons: measured
                    .map(|comparison| comparison.references.into())
                    .unwrap_or_default(),
                noted_gap,
            },
            native: evidence::Native {
                smoke_observation: smoke_pin.clone(),
                smoke_pairs_sha256: raw_digest(evidence::SMOKE_PAIRS),
                smoke_tensors_sha256: raw_digest(evidence::SMOKE_TENSORS),
                parity_reference: run.lock.frozen_tolerances.clone(),
                publisher_parity_reference: is_cuda
                    .then_some(run.lock.publisher_fp16_reference.clone()),
                frozen_tolerances: run.lock.frozen_tolerances.clone(),
                resource_observations: quality::pin(resources)?,
                // These fields require the independently frozen native
                // tensor/logit witness and real installed control observations.
                // An in-process diagnostic cannot claim those gates.
                prompt_and_tensors_equal: parity.tensors,
                logits_within_tolerance: parity.logits,
                tie_and_ranking_parity: parity.ranking,
                passed_maximum_input_and_batch: true,
                foreground_and_control_preserved: false,
                cancellation_and_release_observed: false,
                lightweight_client_verified: true,
                shared_resident_loads: 0,
                all_off_loads: 0,
                all_off_network_requests: 0,
                device_free_before_bytes: resources.before.available_device,
                host_free_before_bytes: resources.before.available_host,
                shared_system_budget_bytes,
                minimum_shared_headroom_bytes,
                peak_device_bytes: resources.peak_device_bytes,
                peak_host_bytes: resources.peak_host_bytes,
                peak_disk_bytes: resources.peak_disk_bytes,
                warm_p95_ms: resources.warm_p95_ms,
                cold_p95_ms: resources.cold_p95_ms,
            },
        });
    }
    let receipt = evidence::Windows {
        schema: evidence::SCHEMA.into(),
        source_commit: run.binding.source_commit.clone(),
        source_tree: run.binding.source_tree.clone(),
        run_id: run.binding.run_id,
        run_attempt: run.binding.run_attempt,
        service: run.binding.service.clone(),
        client: run.binding.client.clone(),
        signing_sha256: args.signing_sha256,
        catalog_sha256: run.binding.catalog_sha256,
        build_sha256: run.binding.build_sha256,
        frozen_suite: run.lock.frozen_suite.clone(),
        publisher_fp16_reference: run.lock.publisher_fp16_reference.clone(),
        review: run.lock.review.clone(),
        rows,
    };
    write_receipt(&scratch, "measured-evidence.json", &receipt)?;
    receipt.validate(&run.binding, args.signing_sha256, &run.catalog, &run.lock)?;
    run.recheck()?;
    write_receipt(&parent, EVIDENCE, &receipt)
}

#[derive(serde::Serialize)]
struct ObservationReceipt<'a> {
    profile_sha256: Sha256Digest,
    resources: &'a scorer::Resources,
    logits: &'a [Vec<[f32; 2]>],
    tensor_sha256: &'a [Vec<Sha256Digest>],
    quality: &'a quality::Arm,
}

fn write_receipt(
    directory: &OpenedDirectory,
    name: &str,
    value: &impl serde::Serialize,
) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(
        bytes.len() as u64 <= MAX_FROZEN_BYTES,
        "native scoring observation exceeds its bound"
    );
    let mut file = directory.create_file(OsStr::new(name))?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    drop(file);
    directory.sync_all()?;
    Ok(())
}

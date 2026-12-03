// SPDX-License-Identifier: Apache-2.0

use airk_core::identity::Sha256Digest;
use airk_process::directory::OpenedDirectory;
use airk_service::scoring_qualification::producer::{IndependentPins, Invocation, produce_windows};
use anyhow::{Context, Result, ensure};
use clap::Parser;
use std::{ffi::OsStr, io::Write, path::PathBuf};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    signed_dir: PathBuf,
    #[arg(long)]
    evidence_dir: PathBuf,
    #[arg(long)]
    admission_sha256: Sha256Digest,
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
    #[arg(long)]
    output: PathBuf,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let invocation = Invocation {
        source_commit: args.source_commit,
        source_tree: args.source_tree,
        run_id: args.run_id,
        run_attempt: args.run_attempt,
    };
    let proof = produce_windows(
        &args.signed_dir,
        &args.evidence_dir,
        args.admission_sha256,
        invocation,
        IndependentPins {
            signing: args.signing_sha256,
            build: args.build_sha256,
            catalog: args.catalog_sha256,
            release_lock: args.release_lock_sha256,
        },
    )?;
    let bytes = serde_json::to_vec(&proof)?;
    ensure!(
        !bytes.is_empty() && bytes.len() <= 2 * 1024 * 1024,
        "qualification exceeds byte limit"
    );
    let name = OsStr::new("scoring-qualification.json");
    ensure!(
        args.output.file_name() == Some(name),
        "unexpected proof file name"
    );
    let directory = OpenedDirectory::open(args.output.parent().context("proof output parent")?)?;
    let mut output = directory.create_file(name)?;
    output.write_all(&bytes)?;
    output.sync_all()?;
    drop(output);
    directory.sync_all()?;
    Ok(())
}

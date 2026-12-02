// SPDX-License-Identifier: Apache-2.0
//! Opt-in qualification for the real CLI executable built with test-support.
use super::claude::Canary;
use airk_core::identity::Sha256Digest;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

struct Qualification {
    root: PathBuf,
    reserved: AtomicBool,
    audit: Canary,
}

static QUALIFICATION: OnceLock<Qualification> = OnceLock::new();

pub(super) fn begin() -> anyhow::Result<()> {
    let Some(root) = std::env::var_os("AIRK_WORKBENCH_ADMIT_CANARY_ROOT") else {
        return Ok(());
    };
    let root = PathBuf::from(root).canonicalize()?;
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../temp")
        .canonicalize()?;
    anyhow::ensure!(
        root != scratch && root.starts_with(scratch) && root.is_dir(),
        "invalid canary root"
    );
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join("attempted"))?;
    anyhow::ensure!(
        QUALIFICATION
            .set(Qualification {
                root,
                reserved: AtomicBool::new(false),
                audit: Canary::default(),
            })
            .is_ok(),
        "canary already configured"
    );
    Ok(())
}

pub(super) fn for_launch(cwd: &Path) -> anyhow::Result<Option<Canary>> {
    let Some(proof) = QUALIFICATION.get() else {
        return Ok(None);
    };
    anyhow::ensure!(
        cwd == proof.root && !proof.reserved.swap(true, Ordering::AcqRel),
        "canary launch refused"
    );
    Ok(Some(proof.audit.clone()))
}

pub(super) fn finish() -> anyhow::Result<()> {
    let Some(proof) = QUALIFICATION.get() else {
        return Ok(());
    };
    let frames = proof
        .audit
        .lock()
        .map_err(|_| anyhow::anyhow!("canary audit unavailable"))?;
    let input = frames.input.iter().map(|bytes| {
        let wire: Value = serde_json::from_slice(bytes)?;
        let attachment = wire["message"]["content"].as_array().and_then(|items| items.last())
            .and_then(|item| item["text"].as_str())
            .ok_or_else(|| anyhow::anyhow!("canary attachment unavailable"))?;
        Ok(json!({
            "attachment_bytes":attachment.len(),
            "attachment_sha256":Sha256Digest::from_bytes(Sha256::digest(attachment.as_bytes()).into()),
        }))
    }).collect::<anyhow::Result<Vec<_>>>()?;
    let vendor = frames.result.as_ref().map(|result| {
        json!({
            "is_error":result["is_error"], "num_turns":result["num_turns"],
            "total_cost_usd":result["total_cost_usd"], "modelUsage":result["modelUsage"],
            "usage":result["usage"],
        })
    });
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(proof.root.join("wire-receipt.json"))?;
    serde_json::to_writer(&mut file, &json!({"stdin":input,"vendor":vendor}))?;
    file.write_all(b"\n")?;
    Ok(())
}

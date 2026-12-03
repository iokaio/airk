// SPDX-License-Identifier: Apache-2.0

use super::*;
use std::fs;

#[test]
fn reviewed_inputs_are_required_before_a_proof_can_be_produced() -> Result<()> {
    let signed = tempfile::tempdir()?;
    let evidence = tempfile::tempdir()?;
    let invocation = || Invocation {
        source_commit: "a".repeat(40),
        source_tree: "b".repeat(40),
        run_id: 1,
        run_attempt: 1,
    };
    let mut admission = serde_json::json!({
        "schema": ADMISSION_SCHEMA,
        "release_tag": concat!("v", env!("CARGO_PKG_VERSION")),
        "source_commit": invocation().source_commit,
        "source_tree": invocation().source_tree,
        "target": Target::WindowsX64,
        "files": {}
    });
    let result = |digest| {
        produce_windows(
            signed.path(),
            evidence.path(),
            digest,
            invocation(),
            IndependentPins {
                signing: raw_digest(b"fixture signer"),
                build: raw_digest(b"fixture build"),
                catalog: raw_digest(b"fixture catalog"),
                release_lock: raw_digest(b"fixture review"),
            },
        )
    };
    let write = |value: &serde_json::Value| -> Result<Sha256Digest> {
        let bytes = serde_json::to_vec(&value)?;
        fs::write(evidence.path().join(ADMISSION), &bytes)?;
        Ok(raw_digest(&bytes))
    };
    let reviewed = write(&admission)?;
    assert!(result(Sha256Digest::from_bytes([1; 32])).is_err());
    assert!(
        result(reviewed)
            .unwrap_err()
            .to_string()
            .contains("different candidate")
    );
    let file = serde_json::to_value(pin(b"pinned test data"))?;
    for name in [SIGNING, BUILD, INSTALL, CATALOG, EVIDENCE, CUDA, WEBGPU] {
        admission["files"][name] = file.clone();
    }
    admission["source_commit"] = serde_json::json!("c".repeat(40));
    assert!(
        result(write(&admission)?)
            .unwrap_err()
            .to_string()
            .contains("different candidate")
    );
    admission["source_commit"] = serde_json::json!(invocation().source_commit);
    fs::write(evidence.path().join(CATALOG), b"substituted")?;
    assert!(
        result(write(&admission)?)
            .unwrap_err()
            .to_string()
            .contains("input pin differs")
    );
    assert!(!evidence.path().join("scoring-qualification.json").exists());
    Ok(())
}

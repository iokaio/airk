// SPDX-License-Identifier: Apache-2.0

use super::*;
use airk_core::workbench_scoring::FilePin;
use serde_json::Value;

const FIXTURE_ROOT: &str = include_str!("../fixtures/root.json");
const FIXTURE_BUNDLE: &[u8] = include_bytes!("../fixtures/valid.json");
const PROOF: &[u8] = br#"{"fictional":"Workbench scoring proof bytes"}"#;

fn expected() -> PackageBinding {
    let image = FilePin {
        bytes: 18,
        sha256: raw_digest(b"fixture executable"),
    };
    PackageBinding {
        release_tag: "v1.9.0".into(),
        source_commit: "a".repeat(40),
        source_tree: "b".repeat(40),
        run_id: 1234,
        run_attempt: 2,
        target: Target::WindowsX64,
        service: image.clone(),
        client: image,
        build_sha256: raw_digest(b"fixture build"),
        catalog_sha256: raw_digest(b"fixture catalog"),
    }
}

#[test]
fn pinned_root_decodes_and_rejects_synthetic_signer() -> Result<()> {
    let root = pinned_root()?;
    Verifier::new(&root)?;
    let error = authenticate(PROOF, FIXTURE_BUNDLE, &expected()).unwrap_err();
    assert!(error.to_string().contains("unapproved Rekor log key"));
    Ok(())
}

#[test]
fn offline_sigstore_checks_signed_workflow_and_expected_release() -> Result<()> {
    let root = TrustedRoot::from_json(FIXTURE_ROOT)?;
    let expected = expected();
    authenticate_with_root(PROOF, FIXTURE_BUNDLE, &expected, &root)?;
    let previous_main_workflow = authenticate_with_root(
        PROOF,
        include_bytes!("../fixtures/wrong-workflow.json"),
        &expected,
        &root,
    )
    .unwrap_err();
    assert!(
        matches!(
            previous_main_workflow.downcast_ref::<sigstore_verify::Error>(),
            Some(sigstore_verify::Error::IdentityMismatch { .. })
        ),
        "{previous_main_workflow:#}"
    );
    assert!(
        authenticate_with_root(
            PROOF,
            include_bytes!("../fixtures/wrong-repository.json"),
            &expected,
            &root,
        )
        .unwrap_err()
        .to_string()
        .contains("unapproved qualification Fulcio workflow claim")
    );
    let mut stale = expected.clone();
    stale.run_attempt += 1;
    assert!(
        authenticate_with_root(PROOF, FIXTURE_BUNDLE, &stale, &root)
            .unwrap_err()
            .to_string()
            .contains("expected package and run")
    );
    assert!(
        authenticate_with_root(b"modified proof", FIXTURE_BUNDLE, &expected, &root)
            .unwrap_err()
            .to_string()
            .contains("bind the exact proof")
    );
    Ok(())
}

#[test]
fn offline_sigstore_binds_rfc3161_time_to_the_dsse_signature() -> Result<()> {
    let root = TrustedRoot::from_json(FIXTURE_ROOT)?;
    let expected = expected();
    let bundle = include_bytes!("../fixtures/valid-rfc3161.json");
    authenticate_with_root(PROOF, bundle, &expected, &root)?;
    let mut altered: Value = serde_json::from_slice(bundle)?;
    let timestamp = &mut altered["verificationMaterial"]["timestampVerificationData"]["rfc3161Timestamps"]
        [0]["signedTimestamp"];
    let mut encoded = timestamp.as_str().unwrap().as_bytes().to_vec();
    let index = encoded.len() - 16;
    encoded[index] = if encoded[index] == b'A' { b'B' } else { b'A' };
    *timestamp = Value::String(String::from_utf8(encoded)?);
    assert!(
        authenticate_with_root(PROOF, &serde_json::to_vec(&altered)?, &expected, &root).is_err()
    );
    Ok(())
}

#[test]
fn offline_sigstore_refuses_tampered_or_incomplete_crypto_evidence() -> Result<()> {
    let root = TrustedRoot::from_json(FIXTURE_ROOT)?;
    let expected = expected();
    let valid: Value = serde_json::from_slice(FIXTURE_BUNDLE)?;
    for field in ["inclusionProof", "inclusionPromise"] {
        let mut altered = valid.clone();
        altered["verificationMaterial"]["tlogEntries"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(
            authenticate_with_root(PROOF, &serde_json::to_vec(&altered)?, &expected, &root)
                .is_err(),
            "accepted bundle without {field}"
        );
    }

    for path in [
        "/dsseEnvelope/signatures/0/sig",
        "/verificationMaterial/tlogEntries/0/canonicalizedBody",
        "/verificationMaterial/tlogEntries/0/inclusionPromise/signedEntryTimestamp",
        "/verificationMaterial/tlogEntries/0/inclusionProof/rootHash",
        "/verificationMaterial/certificate/rawBytes",
    ] {
        let mut altered = valid.clone();
        let field = altered.pointer_mut(path).unwrap();
        let mut b64 = field.as_str().unwrap().as_bytes().to_vec();
        b64[10] = if b64[10] == b'A' { b'B' } else { b'A' };
        *field = Value::String(String::from_utf8(b64)?);
        assert!(
            authenticate_with_root(PROOF, &serde_json::to_vec(&altered)?, &expected, &root)
                .is_err(),
            "accepted changed {path}"
        );
    }
    let mut altered = valid;
    let checkpoint = &mut altered["verificationMaterial"]["tlogEntries"][0]["inclusionProof"]["checkpoint"]
        ["envelope"];
    let signed = checkpoint.as_str().unwrap();
    let (first, sig_line) = signed.split_once("\n\n").unwrap();
    let (name, signature) = sig_line.trim_end().rsplit_once(' ').unwrap();
    let replacement = if signature.as_bytes()[20] == b'A' {
        "B"
    } else {
        "A"
    };
    *checkpoint = Value::String(format!(
        "{first}\n\n{name} {}{replacement}{}\n",
        &signature[..20],
        &signature[21..]
    ));
    assert!(
        authenticate_with_root(PROOF, &serde_json::to_vec(&altered)?, &expected, &root).is_err()
    );
    Ok(())
}

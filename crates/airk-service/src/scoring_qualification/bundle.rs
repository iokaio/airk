// SPDX-License-Identifier: Apache-2.0

use airk_core::{
    identity::Sha256Digest,
    workbench_scoring::{PackageBinding, Target, raw_digest},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use sigstore_verify::{
    IdentityMatcher, VerificationPolicy, Verifier,
    crypto::FulcioCiClaims,
    trust_root::TrustedRoot,
    types::{Bundle, KindVersion, SignatureContent, bundle::VerificationMaterialContent},
};
use std::time::{SystemTime, UNIX_EPOCH};

const ROOT_JSON: &str = include_str!("trusted-root.json");
const ROOT_SHA256: &str = "844a1c6de3986c9f02070266b25e0d1a2fa99ceccc89f6b9ad90aae47b62a16e";
const MEDIA_TYPE: &str = "application/vnd.dev.sigstore.bundle.v0.3+json";
const PAYLOAD_TYPE: &str = "application/vnd.in-toto+json";
const STATEMENT_TYPE: &str = "https://in-toto.io/Statement/v1";
const PREDICATE_TYPE: &str = "https://github.com/iokaio/airk/attestations/scoring-qualification/v1";
const SUBJECT: &str = "scoring-qualification.json";
const RELEASE_WORKFLOW: &str =
    "https://github.com/iokaio/airk/.github/workflows/github-release.yml@refs/heads/staging";
const REPOSITORY: &str = "https://github.com/iokaio/airk";
const ISSUER: &str = "https://token.actions.githubusercontent.com";
pub(super) const MAX_PROOF_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BundleHeader {
    media_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Statement {
    #[serde(rename = "_type")]
    statement_type: String,
    subject: [Subject; 1],
    predicate_type: String,
    predicate: Predicate,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subject {
    name: String,
    digest: SubjectDigest,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubjectDigest {
    sha256: Sha256Digest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Predicate {
    release_tag: String,
    target: Target,
    source_commit: String,
    source_tree: String,
    invocation_id: String,
}

fn pinned_root() -> Result<TrustedRoot> {
    ensure!(
        ROOT_JSON.len() == 5747 && raw_digest(ROOT_JSON.as_bytes()) == ROOT_SHA256.parse()?,
        "embedded Sigstore trust root differs from the approved pin"
    );
    TrustedRoot::from_json(ROOT_JSON).context("invalid embedded Sigstore trust root")
}

pub(super) fn authenticate(proof: &[u8], bundle: &[u8], expected: &PackageBinding) -> Result<()> {
    authenticate_with_root(proof, bundle, expected, &pinned_root()?)
}

fn authenticate_with_root(
    proof: &[u8],
    bundle_bytes: &[u8],
    expected: &PackageBinding,
    root: &TrustedRoot,
) -> Result<()> {
    ensure!(
        proof.len() <= MAX_PROOF_BYTES as usize && bundle_bytes.len() <= MAX_PROOF_BYTES as usize,
        "qualification proof exceeds byte limit"
    );
    let header: BundleHeader = serde_json::from_slice(bundle_bytes)?;
    ensure!(
        header.media_type == MEDIA_TYPE,
        "qualification requires a Sigstore v0.3 bundle"
    );
    let bundle = Bundle::from_json(std::str::from_utf8(bundle_bytes)?)?;
    let material = &bundle.verification_material;
    ensure!(
        matches!(
            &material.content,
            VerificationMaterialContent::Certificate(_)
        ),
        "qualification requires a single Fulcio signing certificate"
    );
    let SignatureContent::DsseEnvelope(envelope) = &bundle.content else {
        anyhow::bail!("qualification requires a DSSE envelope");
    };
    ensure!(
        envelope.payload_type == PAYLOAD_TYPE,
        "unexpected qualification DSSE payload type"
    );
    let statement: Statement = serde_json::from_slice(envelope.payload.as_bytes())?;
    let invocation = format!(
        "{REPOSITORY}/actions/runs/{}/attempts/{}",
        expected.run_id, expected.run_attempt
    );
    statement.require_binding(proof, expected, &invocation)?;

    ensure!(
        (1..=8).contains(&material.tlog_entries.len())
            && material
                .timestamp_verification_data
                .rfc3161_timestamps
                .len()
                <= 8,
        "missing or excessive qualification transparency evidence"
    );
    let policy = VerificationPolicy::new(IdentityMatcher::Uri(RELEASE_WORKFLOW.into()), ISSUER);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)?
        .as_secs()
        .try_into()?;
    // Restrict each checkpoint to the exact pinned log row named by the entry.
    // The library verifies the inclusion proof, signed checkpoint, bundle
    // consistency and signed time for every entry passed to it.
    for entry in &material.tlog_entries {
        let proof_entry = entry
            .inclusion_proof
            .as_ref()
            .context("missing Rekor inclusion proof")?;
        let checkpoint = proof_entry
            .checkpoint
            .checkpoint()
            .context("missing signed Rekor checkpoint")?;
        let log = root
            .tlogs
            .iter()
            .find(|log| log.log_id.key_id == entry.log_id.key_id)
            .context("unapproved Rekor log key")?;
        let origin = log
            .base_url
            .strip_prefix("https://")
            .context("invalid pinned Rekor origin")?;
        if entry.kind_version == KindVersion::HashedRekordV002 {
            ensure!(
                checkpoint.origin() == origin
                    && !material
                        .timestamp_verification_data
                        .rfc3161_timestamps
                        .is_empty(),
                "wrong Rekor v2 origin or missing RFC 3161 timestamp"
            );
        } else {
            ensure!(
                checkpoint
                    .origin()
                    .split_once(" - ")
                    .is_some_and(|(host, tree)| { host == origin && tree.parse::<u64>().is_ok() })
                    && entry.log_index == proof_entry.log_index
                    && checkpoint.tree_size() == proof_entry.tree_size,
                "Rekor v1 checkpoint origin, log index or tree size differs"
            );
        }
        ensure!(
            proof_entry.hashes.len() <= 64,
            "excessive Rekor inclusion path"
        );
        let mut scoped_root = root.clone();
        scoped_root.tlogs = vec![log.clone()];
        let mut scoped_bundle = bundle.clone();
        scoped_bundle.verification_material.tlog_entries = vec![entry.clone()];
        let verified = Verifier::new(&scoped_root)?.verify(proof, &scoped_bundle, &policy)?;
        ensure!(
            verified.certificate_verified()
                && verified.sct_verified()
                && verified.tlog_verified()
                && verified.identity_policy_checked(),
            "qualification is missing required Sigstore verification evidence"
        );
        let certificate = verified
            .certificate()
            .context("missing verified Fulcio signer")?;
        ensure!(
            verified.verified_timestamps().iter().any(|&time| {
                time.as_second() <= now
                    && (certificate.not_before..=certificate.not_after).contains(&time)
                    && log
                        .public_key
                        .valid_for
                        .is_none_or(|window| window.contains(time))
            }),
            "no approved authenticated signing time for qualification"
        );
        verify_workflow_claims(&certificate.ci_claims, expected, &invocation)?;
    }
    Ok(())
}

impl Statement {
    fn require_binding(
        self,
        proof: &[u8],
        expected: &PackageBinding,
        invocation: &str,
    ) -> Result<()> {
        let [subject] = self.subject;
        let predicate = self.predicate;
        ensure!(
            self.statement_type == STATEMENT_TYPE && self.predicate_type == PREDICATE_TYPE,
            "invalid scoring qualification statement or predicate type"
        );
        ensure!(
            subject.name == SUBJECT && subject.digest.sha256 == raw_digest(proof),
            "signed qualification subject does not bind the exact proof bytes"
        );
        ensure!(
            predicate.release_tag == expected.release_tag
                && predicate.target == expected.target
                && predicate.source_commit == expected.source_commit
                && predicate.source_tree == expected.source_tree
                && predicate.invocation_id == invocation,
            "signed qualification predicate does not bind the expected package and run"
        );
        Ok(())
    }
}

fn verify_workflow_claims(
    claims: &FulcioCiClaims,
    expected: &PackageBinding,
    invocation: &str,
) -> Result<()> {
    for (actual, required) in [
        (claims.runner_environment.as_deref(), "github-hosted"),
        (claims.source_repository_uri.as_deref(), REPOSITORY),
        (
            claims.source_repository_digest.as_deref(),
            expected.source_commit.as_str(),
        ),
        (claims.source_repository_identifier.as_deref(), "1418150478"),
        (
            claims.source_repository_owner_identifier.as_deref(),
            "152147161",
        ),
        (claims.build_trigger.as_deref(), "workflow_dispatch"),
        (claims.run_invocation_uri.as_deref(), invocation),
    ] {
        ensure!(
            actual == Some(required),
            "unapproved qualification Fulcio workflow claim"
        );
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn authenticate_resident_fixture(
    proof: &[u8],
    signed: &[u8],
    expected: &PackageBinding,
    fixture: &serde_json::Value,
) -> Result<()> {
    let branch = if RELEASE_WORKFLOW.ends_with("/staging") {
        "staging"
    } else {
        "main"
    };
    let root = TrustedRoot::from_json(&fixture["root"].to_string())?;
    ensure!(
        serde_json::from_slice::<serde_json::Value>(signed)? == fixture[branch],
        "wrong synthetic fixture bundle"
    );
    authenticate_with_root(proof, signed, expected, &root)
}

#[cfg(test)]
pub(super) fn resident_fixture_branch() -> &'static str {
    if RELEASE_WORKFLOW.ends_with("/staging") {
        "staging"
    } else {
        "main"
    }
}

#[cfg(test)]
mod tests;

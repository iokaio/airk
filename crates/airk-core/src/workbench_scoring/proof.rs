// SPDX-License-Identifier: Apache-2.0

use super::{
    Backend, Catalog, FilePin, MemoryClass, NamedPin, Target, nonzero, raw_digest, validate_pins,
};
use crate::identity::Sha256Digest;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const SCHEMA: &str = "airk.workbench.scoring-qualification/1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageBinding {
    pub release_tag: String,
    pub source_commit: String,
    pub source_tree: String,
    pub run_id: u64,
    pub run_attempt: u32,
    pub target: Target,
    pub service: FilePin,
    pub client: FilePin,
    pub build_sha256: Sha256Digest,
    pub catalog_sha256: Sha256Digest,
}

impl PackageBinding {
    fn validate(&self) -> Result<()> {
        let git_id = |value: &str| {
            value.len() == 40
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                && value.as_bytes().iter().any(|byte| *byte != b'0')
        };
        ensure!(
            git_id(&self.source_commit)
                && git_id(&self.source_tree)
                && self.run_id > 0
                && self.run_attempt > 0
                && nonzero(self.build_sha256),
            "invalid scoring release identity"
        );
        self.service.validate()?;
        self.client.validate()?;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QualificationRow {
    pub profile_id: String,
    pub profile_sha256: Sha256Digest,
    pub target: Target,
    pub backend: Backend,
    pub memory_class: MemoryClass,
    pub disposition: Disposition,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub measured_comparison: Option<MeasuredComparison>,
    pub evidence: Vec<NamedPin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Disposition {
    Qualified,
    QualifiedWithNotedGap,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonPolicy {
    pub frozen_definition: FilePin,
    pub max_ndcg_loss_ppm: u32,
    pub max_first_useful_rank_increase_milli: u32,
    pub min_top_8_agreement_ppm: u32,
    pub min_screen_context_agreement_ppm: u32,
    pub max_additional_critical_passages_lost: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub reference_sha256: Sha256Digest,
    pub case_results: FilePin,
    pub ndcg_at_8_delta_ppm: i32,
    pub first_useful_rank_delta_milli: i32,
    pub top_8_agreement_ppm: u32,
    pub screen_context_agreement_ppm: u32,
    pub critical_passages_lost_delta: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeasuredComparison {
    pub policy: ComparisonPolicy,
    pub references: [Comparison; 2],
}

impl MeasuredComparison {
    pub fn disposition(&self) -> Result<Disposition> {
        const PPM: u32 = 1_000_000;
        let policy = &self.policy;
        policy.frozen_definition.validate()?;
        ensure!(
            self.references[0].reference_sha256 != self.references[1].reference_sha256
                && policy.max_ndcg_loss_ppm <= PPM
                && policy.max_first_useful_rank_increase_milli <= 8000
                && policy.min_top_8_agreement_ppm <= PPM
                && policy.min_screen_context_agreement_ppm <= PPM,
            "invalid scoring comparison references or bounds"
        );
        let mut noted_gap = false;
        for row in &self.references {
            row.case_results.validate()?;
            ensure!(
                nonzero(row.reference_sha256)
                    && row.ndcg_at_8_delta_ppm.unsigned_abs() <= PPM
                    && row.first_useful_rank_delta_milli.unsigned_abs() <= 8000
                    && row.top_8_agreement_ppm <= PPM
                    && row.screen_context_agreement_ppm <= PPM,
                "invalid measured scoring comparison"
            );
            noted_gap |= i64::from(row.ndcg_at_8_delta_ppm) < -i64::from(policy.max_ndcg_loss_ppm)
                || i64::from(row.first_useful_rank_delta_milli)
                    > i64::from(policy.max_first_useful_rank_increase_milli)
                || row.top_8_agreement_ppm < policy.min_top_8_agreement_ppm
                || row.screen_context_agreement_ppm < policy.min_screen_context_agreement_ppm
                || i64::from(row.critical_passages_lost_delta)
                    > i64::from(policy.max_additional_critical_passages_lost);
        }
        Ok(if noted_gap {
            Disposition::QualifiedWithNotedGap
        } else {
            Disposition::Qualified
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Qualification {
    pub schema: String,
    pub binding: PackageBinding,
    pub rows: Vec<QualificationRow>,
}

impl Qualification {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= 2 * 1024 * 1024,
            "scoring qualification exceeds bound"
        );
        Ok(serde_json::from_slice(bytes)?)
    }
}

/// Check payload equality after the native owner authenticates the detached proof.
/// Structural equality alone grants neither an offer nor execution authority.
pub fn validate_qualification(
    catalog_bytes: &[u8],
    expected: &PackageBinding,
    qualification: Option<&Qualification>,
) -> Result<()> {
    expected.validate()?;
    let catalog = Catalog::decode(catalog_bytes)?;
    ensure!(
        raw_digest(catalog_bytes) == expected.catalog_sha256
            && catalog.release_tag == expected.release_tag
            && catalog.target == expected.target,
        "scoring catalog identity differs"
    );
    if catalog.profiles.is_empty() {
        ensure!(
            qualification.is_none(),
            "unexpected scoring qualification for absent offer"
        );
        return Ok(());
    }
    let proof = qualification.ok_or_else(|| anyhow::anyhow!("missing scoring qualification"))?;
    ensure!(
        proof.schema == SCHEMA && &proof.binding == expected,
        "stale or unsupported scoring qualification binding"
    );
    ensure!(proof.rows.len() <= 64, "excess scoring qualification rows");
    let profiles: BTreeMap<_, _> = catalog
        .profiles
        .iter()
        .map(|profile| (&profile.profile_id, profile))
        .collect();
    let mut seen = BTreeSet::new();
    for row in &proof.rows {
        ensure!(
            seen.insert(&row.profile_id),
            "duplicate scoring qualification row"
        );
        let profile = profiles
            .get(&row.profile_id)
            .ok_or_else(|| anyhow::anyhow!("extra scoring qualification row"))?;
        ensure!(
            row.target == expected.target,
            "cross-target scoring qualification row"
        );
        ensure!(
            row.backend == profile.runtime.backend,
            "cross-provider scoring qualification row"
        );
        ensure!(
            row.profile_sha256 == profile.digest()?,
            "stale scoring qualification profile digest"
        );
        ensure!(
            row.memory_class == profile.fit.memory_class(),
            "qualification memory class differs from its hardware fit"
        );
        match (row.backend, &row.measured_comparison) {
            (Backend::Cuda | Backend::Cpu, None) => ensure!(
                row.disposition == Disposition::Qualified,
                "CUDA and CPU qualification cannot declare a WebGPU comparison gap"
            ),
            (Backend::D3d12 | Backend::Metal | Backend::Vulkan, Some(comparison)) => ensure!(
                row.disposition == comparison.disposition()?,
                "qualification disposition differs from its measured comparison"
            ),
            _ => anyhow::bail!("qualification comparison belongs to another provider"),
        }
        validate_pins(&row.evidence)?;
    }
    ensure!(
        seen.len() == profiles.len(),
        "missing scoring qualification row"
    );
    ensure!(
        proof
            .rows
            .windows(2)
            .all(|rows| rows[0].profile_id < rows[1].profile_id),
        "unordered scoring qualification rows"
    );
    Ok(())
}

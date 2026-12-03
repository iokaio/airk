// SPDX-License-Identifier: Apache-2.0

use super::ReleaseLock;
use airk_core::{
    identity::Sha256Digest,
    workbench_scoring::{
        AdapterFit, Backend, Catalog, Comparison, ComparisonPolicy, Disposition, FilePin,
        MeasuredComparison, PackageBinding, Profile, Runtime, SHARED_MEMORY_SAFETY_MARGIN,
        raw_digest,
    },
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub(super) const SCHEMA: &str = "airk.workbench.windows-scoring-evidence/1";
const REPOSITORIES: [&str; 3] = ["ServiceWire", "askthefiles", "munarium"];
const PPM: u32 = 1_000_000;
pub(super) const SMOKE_PAIRS: &[u8] =
    include_bytes!("../../../../../scripts/workbench-scoring/smoke-pairs.json");
pub(super) const SMOKE_TENSORS: &[u8] =
    include_bytes!("../../../../../scripts/workbench-scoring/smoke-tensors.json");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Windows {
    pub(super) schema: String,
    pub(super) source_commit: String,
    pub(super) source_tree: String,
    pub(super) run_id: u64,
    pub(super) run_attempt: u32,
    pub(super) service: FilePin,
    pub(super) client: FilePin,
    pub(super) signing_sha256: Sha256Digest,
    pub(super) catalog_sha256: Sha256Digest,
    pub(super) build_sha256: Sha256Digest,
    pub(super) frozen_suite: FilePin,
    pub(super) publisher_fp16_reference: FilePin,
    pub(super) review: FilePin,
    pub(super) rows: Vec<Row>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    pub(super) profile_sha256: Sha256Digest,
    pub(super) export_sha256: Sha256Digest,
    pub(super) adapter: AdapterFit,
    pub(super) runtime: Runtime,
    pub(super) quality: Quality,
    pub(super) native: Native,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Quality {
    pub(super) suite_sha256: Sha256Digest,
    pub(super) case_results: FilePin,
    pub(super) repositories: Vec<Repository>,
    pub(super) comparisons: Vec<Comparison>,
    pub(super) comparison_policy: Option<ComparisonPolicy>,
    pub(super) noted_gap: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Repository {
    pub(super) name: String,
    pub(super) search_cases: u32,
    pub(super) screen_context_cases: u32,
    pub(super) ordinary_search_ndcg_at_8_ppm: u32,
    pub(super) scored_search_ndcg_at_8_ppm: u32,
    pub(super) ordinary_first_useful_rank_milli: u32,
    pub(super) scored_first_useful_rank_milli: u32,
    pub(super) ordinary_screen_context_ppm: u32,
    pub(super) scored_screen_context_ppm: u32,
    pub(super) critical_passages_lost: u32,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Native {
    pub(super) smoke_observation: FilePin,
    pub(super) smoke_pairs_sha256: Sha256Digest,
    pub(super) smoke_tensors_sha256: Sha256Digest,
    pub(super) parity_reference: FilePin,
    pub(super) publisher_parity_reference: Option<FilePin>,
    pub(super) frozen_tolerances: FilePin,
    pub(super) resource_observations: FilePin,
    pub(super) prompt_and_tensors_equal: bool,
    pub(super) logits_within_tolerance: bool,
    pub(super) tie_and_ranking_parity: bool,
    pub(super) passed_maximum_input_and_batch: bool,
    pub(super) foreground_and_control_preserved: bool,
    pub(super) cancellation_and_release_observed: bool,
    pub(super) lightweight_client_verified: bool,
    pub(super) shared_resident_loads: u32,
    pub(super) all_off_loads: u32,
    pub(super) all_off_network_requests: u32,
    pub(super) device_free_before_bytes: u64,
    pub(super) host_free_before_bytes: u64,
    pub(super) shared_system_budget_bytes: Option<u64>,
    pub(super) minimum_shared_headroom_bytes: Option<u64>,
    pub(super) peak_device_bytes: u64,
    pub(super) peak_host_bytes: u64,
    pub(super) peak_disk_bytes: u64,
    pub(super) warm_p95_ms: u32,
    pub(super) cold_p95_ms: u32,
}

impl Windows {
    pub(super) fn validate(
        &self,
        binding: &PackageBinding,
        signing_sha256: Sha256Digest,
        catalog: &Catalog,
        lock: &ReleaseLock,
    ) -> Result<Vec<(Disposition, Option<MeasuredComparison>)>> {
        ensure!(
            self.schema == SCHEMA
                && self.source_commit == binding.source_commit
                && self.source_tree == binding.source_tree
                && self.run_id == binding.run_id
                && self.run_attempt == binding.run_attempt
                && self.signing_sha256 == signing_sha256
                && self.catalog_sha256 == binding.catalog_sha256
                && self.build_sha256 == binding.build_sha256
                && self.rows.len() == catalog.profiles.len()
                && self.frozen_suite == lock.frozen_suite
                && self.publisher_fp16_reference == lock.publisher_fp16_reference
                && self.review == lock.review,
            "Windows scoring evidence is stale or does not cover the complete catalog"
        );
        self.frozen_suite.validate()?;
        self.publisher_fp16_reference.validate()?;
        self.review.validate()?;
        let cuda_profile = catalog
            .profiles
            .iter()
            .find(|profile| profile.runtime.backend == Backend::Cuda)
            .context("Windows comparison requires the CUDA W8 profile")?;
        ensure!(
            catalog
                .profiles
                .iter()
                .any(|profile| profile.runtime.backend == Backend::D3d12),
            "Windows comparison requires the D3D12 W4 profile"
        );
        let cuda_sha256 = cuda_profile.digest()?;
        let cuda_quality = &self
            .rows
            .iter()
            .find(|row| row.profile_sha256 == cuda_sha256)
            .context("missing observed CUDA comparison baseline")?
            .quality;
        let mut dispositions = Vec::with_capacity(catalog.profiles.len());
        for (row, profile) in self.rows.iter().zip(&catalog.profiles) {
            ensure!(
                row.profile_sha256 == profile.digest()?
                    && row.adapter == profile.fit
                    && row.runtime == profile.runtime,
                "Windows evidence crossed a profile, adapter, driver or provider"
            );
            let is_cuda = profile.runtime.backend == Backend::Cuda;
            let with_comparison = profile.runtime.backend == Backend::D3d12;
            ensure!(
                row.export_sha256 == lock.export(profile.runtime.backend)?.1.sha256
                    && row.native.frozen_tolerances == lock.frozen_tolerances
                    && row.quality.comparison_policy.as_ref()
                        == with_comparison.then_some(&lock.comparison_policy),
                "Windows evidence was obtained with another export"
            );
            ensure!(
                row.quality.suite_sha256 == self.frozen_suite.sha256,
                "quality measurements do not bind the frozen suite"
            );
            let comparison = row.quality.validate(
                !with_comparison,
                cuda_sha256,
                self.publisher_fp16_reference.sha256,
            )?;
            if let Some(comparison) = &comparison {
                row.quality
                    .same_cuda_baseline(cuda_quality, &comparison.references[0])?;
            }
            let disposition = if row.quality.noted_gap {
                Disposition::QualifiedWithNotedGap
            } else {
                Disposition::Qualified
            };
            dispositions.push((disposition, comparison));
            row.native.validate(profile)?;
            ensure!(
                row.native.parity_reference == row.quality.case_results
                    && row.native.publisher_parity_reference.as_ref()
                        == is_cuda.then_some(&self.publisher_fp16_reference),
                "native parity does not bind the approved references"
            );
        }
        Ok(dispositions)
    }
}

impl Quality {
    fn same_cuda_baseline(&self, cuda: &Self, comparison: &Comparison) -> Result<()> {
        ensure!(
            self.repositories.len() == cuda.repositories.len(),
            "different CUDA suite"
        );
        let mut cases = 0_i64;
        let mut ndcg = 0_i64;
        let mut rank = 0_i64;
        let mut critical = 0_i64;
        for (webgpu, cuda) in self.repositories.iter().zip(&cuda.repositories) {
            ensure!(
                webgpu.name == cuda.name
                    && webgpu.search_cases == cuda.search_cases
                    && webgpu.screen_context_cases == cuda.screen_context_cases
                    && webgpu.ordinary_search_ndcg_at_8_ppm == cuda.ordinary_search_ndcg_at_8_ppm
                    && webgpu.ordinary_first_useful_rank_milli
                        == cuda.ordinary_first_useful_rank_milli
                    && webgpu.ordinary_screen_context_ppm == cuda.ordinary_screen_context_ppm,
                "CUDA and WebGPU used different ordinary controls"
            );
            let count = i64::from(webgpu.search_cases);
            cases += count;
            ndcg += count
                * (i64::from(webgpu.scored_search_ndcg_at_8_ppm)
                    - i64::from(cuda.scored_search_ndcg_at_8_ppm));
            rank += count
                * (i64::from(webgpu.scored_first_useful_rank_milli)
                    - i64::from(cuda.scored_first_useful_rank_milli));
            critical +=
                i64::from(webgpu.critical_passages_lost) - i64::from(cuda.critical_passages_lost);
        }
        ensure!(
            cases > 0
                && ndcg / cases == i64::from(comparison.ndcg_at_8_delta_ppm)
                && rank / cases == i64::from(comparison.first_useful_rank_delta_milli)
                && critical == i64::from(comparison.critical_passages_lost_delta),
            "reported WebGPU-to-CUDA delta differs from the frozen repository measurements"
        );
        Ok(())
    }

    fn validate(
        &self,
        is_cuda: bool,
        cuda: Sha256Digest,
        publisher: Sha256Digest,
    ) -> Result<Option<MeasuredComparison>> {
        self.case_results.validate()?;
        ensure!(
            self.repositories.len() == REPOSITORIES.len(),
            "incomplete frozen suite"
        );
        let mut search_delta = 0i64;
        let mut first_rank_delta = 0i64;
        let mut context_delta = 0i64;
        for (row, repository) in self.repositories.iter().zip(REPOSITORIES) {
            ensure!(
                row.name == repository
                    && (1..=1_000_000).contains(&row.search_cases)
                    && (1..=1_000_000).contains(&row.screen_context_cases)
                    && row.ordinary_search_ndcg_at_8_ppm <= PPM
                    && row.scored_search_ndcg_at_8_ppm <= PPM
                    && (1000..=9000).contains(&row.ordinary_first_useful_rank_milli)
                    && (1000..=9000).contains(&row.scored_first_useful_rank_milli)
                    && row.ordinary_screen_context_ppm <= PPM
                    && row.scored_screen_context_ppm <= PPM
                    && row.critical_passages_lost == 0,
                "frozen ordinary comparison lost required evidence or is incomplete"
            );
            let delta = |scored: u32, ordinary: u32| i64::from(scored) - i64::from(ordinary);
            search_delta += i64::from(row.search_cases)
                * delta(
                    row.scored_search_ndcg_at_8_ppm,
                    row.ordinary_search_ndcg_at_8_ppm,
                );
            first_rank_delta += i64::from(row.search_cases)
                * delta(
                    row.scored_first_useful_rank_milli,
                    row.ordinary_first_useful_rank_milli,
                );
            context_delta += i64::from(row.screen_context_cases)
                * delta(
                    row.scored_screen_context_ppm,
                    row.ordinary_screen_context_ppm,
                );
        }
        ensure!(
            first_rank_delta <= 0
                && if is_cuda {
                    search_delta > 0 && context_delta > 0
                } else {
                    search_delta >= 0 && context_delta >= 0
                },
            "scoring does not meet the frozen ordinary Search and Context floor"
        );
        if is_cuda {
            ensure!(
                self.comparisons.is_empty() && self.comparison_policy.is_none() && !self.noted_gap,
                "unexpected CUDA reference-gap declaration"
            );
            return Ok(None);
        }
        let policy = self
            .comparison_policy
            .clone()
            .context("missing frozen WebGPU comparison limits")?;
        let [first, second] = self.comparisons.as_slice() else {
            anyhow::bail!("incomplete WebGPU head-to-head comparison");
        };
        ensure!(
            first.reference_sha256 == cuda && second.reference_sha256 == publisher,
            "WebGPU comparison has the wrong reference"
        );
        let observed = MeasuredComparison {
            policy,
            references: [first.clone(), second.clone()],
        };
        ensure!(
            (observed.disposition()? == Disposition::QualifiedWithNotedGap) == self.noted_gap,
            "WebGPU gap declaration differs from observed metrics"
        );
        Ok(Some(observed))
    }
}

impl Native {
    fn validate(&self, profile: &Profile) -> Result<()> {
        for pin in [
            &self.smoke_observation,
            &self.parity_reference,
            &self.frozen_tolerances,
            &self.resource_observations,
        ] {
            pin.validate()?;
        }
        let limits = &profile.limits;
        let gib = 1 << 30;
        let memory_limits = if profile.runtime.backend == Backend::Cpu {
            limits.min_free_host_bytes >= 4 * gib && limits.max_peak_host_bytes <= 2 * gib
        } else if profile.fit.unified {
            limits.min_free_host_bytes >= 5 * gib && limits.max_peak_host_bytes <= 3 * gib
        } else {
            let (min_device, min_host, peak_device, peak_host) =
                if profile.runtime.backend == Backend::Cuda {
                    (6, 4, 5, 3)
                } else {
                    (4, 4, 3, 3)
                };
            limits.min_free_device_bytes >= min_device * gib
                && limits.min_free_host_bytes >= min_host * gib
                && limits.max_peak_device_bytes <= peak_device * gib
                && limits.max_peak_host_bytes <= peak_host * gib
        };
        ensure!(
            memory_limits,
            "reviewed profile memory limits exceed the native fit policy"
        );
        limits
            .memory_fit(
                profile.fit.memory_class(),
                self.device_free_before_bytes,
                self.host_free_before_bytes,
                self.shared_system_budget_bytes,
            )
            .map_err(|reason| anyhow::anyhow!("scoring native memory fit refused: {reason:?}"))?;
        let valid_device_charge = if profile.runtime.backend == Backend::Cpu {
            self.device_free_before_bytes == 0
                && self.peak_device_bytes == 0
                && self.shared_system_budget_bytes.is_none()
                && self.minimum_shared_headroom_bytes.is_none()
        } else if profile.fit.unified {
            self.device_free_before_bytes == 0
                && self.peak_device_bytes == 0
                && self
                    .minimum_shared_headroom_bytes
                    .is_some_and(|headroom| headroom >= SHARED_MEMORY_SAFETY_MARGIN)
        } else {
            self.shared_system_budget_bytes.is_none()
                && self.minimum_shared_headroom_bytes.is_none()
                && (1..=limits.max_peak_device_bytes).contains(&self.peak_device_bytes)
        };
        ensure!(
            self.smoke_pairs_sha256 == raw_digest(SMOKE_PAIRS)
                && self.smoke_tensors_sha256 == raw_digest(SMOKE_TENSORS)
                && self.prompt_and_tensors_equal
                && self.logits_within_tolerance
                && self.tie_and_ranking_parity
                && self.passed_maximum_input_and_batch
                && self.foreground_and_control_preserved
                && self.cancellation_and_release_observed
                && self.lightweight_client_verified
                && self.shared_resident_loads == 1
                && self.all_off_loads == 0
                && self.all_off_network_requests == 0
                && valid_device_charge
                && (1..=limits.max_peak_host_bytes).contains(&self.peak_host_bytes)
                && (1..=limits.peak_disk_bytes).contains(&self.peak_disk_bytes)
                && (1..=limits.warm_ms).contains(&self.warm_p95_ms)
                && (1..=limits.cold_ms).contains(&self.cold_p95_ms),
            "Windows native qualification or operating limits failed"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn fixture() -> Value {
        let sha = |value: u8| Sha256Digest::from_bytes([value; 32]);
        let pin = json!({"bytes":8, "sha256":sha(1)});
        let repositories = REPOSITORIES.map(|name| {
            json!({
                "name":name,"search_cases":8,"screen_context_cases":4,
                "ordinary_search_ndcg_at_8_ppm":500000,"scored_search_ndcg_at_8_ppm":500000,
                "ordinary_first_useful_rank_milli":2000,"scored_first_useful_rank_milli":2000,
                "ordinary_screen_context_ppm":500000,"scored_screen_context_ppm":500000,
                "critical_passages_lost":0
            })
        });
        let compare = |reference| {
            json!({
                "reference_sha256":reference,"case_results":pin,"ndcg_at_8_delta_ppm":-90000,
                "first_useful_rank_delta_milli":0,"top_8_agreement_ppm":950000,
                "screen_context_agreement_ppm":950000,"critical_passages_lost_delta":0
            })
        };
        json!({
            "suite_sha256":sha(6),"case_results":pin,"repositories":repositories,
            "comparisons":[compare(sha(2)), compare(sha(3))],
            "comparison_policy":{
                "frozen_definition":pin,"max_ndcg_loss_ppm":50000,
                "max_first_useful_rank_increase_milli":0,"min_top_8_agreement_ppm":900000,
                "min_screen_context_agreement_ppm":900000,"max_additional_critical_passages_lost":0
            },
            "noted_gap":true
        })
    }

    #[test]
    fn webgpu_gap_is_recorded_and_cannot_override_the_ordinary_floor() -> Result<()> {
        let cuda = Sha256Digest::from_bytes([2; 32]);
        let publisher = Sha256Digest::from_bytes([3; 32]);
        let verify =
            |value| serde_json::from_value::<Quality>(value)?.validate(false, cuda, publisher);
        verify(fixture())?;

        let mut missing = fixture();
        missing["comparisons"].as_array_mut().unwrap().pop();
        assert!(
            verify(missing)
                .unwrap_err()
                .to_string()
                .contains("incomplete WebGPU")
        );
        let mut gap = fixture();
        gap["noted_gap"] = json!(false);
        assert!(
            verify(gap)
                .unwrap_err()
                .to_string()
                .contains("gap declaration")
        );
        let mut loss = fixture();
        loss["repositories"][0]["critical_passages_lost"] = json!(1);
        assert!(
            verify(loss)
                .unwrap_err()
                .to_string()
                .contains("lost required evidence")
        );
        let mut regression = fixture();
        regression["repositories"][0]["scored_screen_context_ppm"] = json!(499999);
        assert!(
            verify(regression)
                .unwrap_err()
                .to_string()
                .contains("ordinary Search and Context floor")
        );
        Ok(())
    }

    #[test]
    fn cuda_requires_a_measured_improvement_in_both_uses() -> Result<()> {
        let cuda = Sha256Digest::from_bytes([2; 32]);
        let publisher = Sha256Digest::from_bytes([3; 32]);
        let mut quality = fixture();
        quality["comparisons"] = json!([]);
        quality["comparison_policy"] = Value::Null;
        quality["noted_gap"] = json!(false);
        let verify =
            |value| serde_json::from_value::<Quality>(value)?.validate(true, cuda, publisher);
        assert!(verify(quality.clone()).is_err());
        quality["repositories"][0]["scored_search_ndcg_at_8_ppm"] = json!(500001);
        assert!(verify(quality.clone()).is_err());
        quality["repositories"][0]["scored_screen_context_ppm"] = json!(500001);
        verify(quality).map(|_| ())
    }

    #[test]
    fn shared_windows_native_admission_requires_measured_system_margin() -> Result<()> {
        let fixture: Value = serde_json::from_str(include_str!("../fixtures/resident.json"))?;
        let mut profile = Catalog::decode(&serde_json::to_vec(&fixture["catalog"])?)?
            .profiles
            .remove(0);
        profile.fit.unified = true;
        profile.runtime.backend = Backend::D3d12;
        profile.limits.min_free_device_bytes = 0;
        profile.limits.max_peak_device_bytes = 0;
        profile.limits.min_free_host_bytes = 5 << 30;
        profile.limits.max_peak_host_bytes = 3 << 30;
        let pin = json!({"bytes":8,"sha256":raw_digest(b"observed fixture")});
        let row = json!({
            "smoke_observation":pin,"smoke_pairs_sha256":raw_digest(SMOKE_PAIRS),
            "smoke_tensors_sha256":raw_digest(SMOKE_TENSORS),
            "parity_reference":pin,"publisher_parity_reference":null,"frozen_tolerances":pin,
            "resource_observations":pin,"prompt_and_tensors_equal":true,"logits_within_tolerance":true,
            "tie_and_ranking_parity":true,"passed_maximum_input_and_batch":true,
            "foreground_and_control_preserved":true,"cancellation_and_release_observed":true,
            "lightweight_client_verified":true,"shared_resident_loads":1,"all_off_loads":0,
            "all_off_network_requests":0,"device_free_before_bytes":0,"host_free_before_bytes":8_u64<<30,
            "shared_system_budget_bytes":5_u64<<30,"minimum_shared_headroom_bytes":2_u64<<30,
            "peak_device_bytes":0,"peak_host_bytes":3_u64<<30,"peak_disk_bytes":6_u64<<30,
            "warm_p95_ms":100,"cold_p95_ms":1000
        });
        let mut native: Native = serde_json::from_value(row)?;
        native.validate(&profile)?;
        native.shared_system_budget_bytes = Some((5 << 30) - 1);
        assert!(
            native
                .validate(&profile)
                .unwrap_err()
                .to_string()
                .contains("InsufficientSharedMemory")
        );
        native.shared_system_budget_bytes = None;
        assert!(
            native
                .validate(&profile)
                .unwrap_err()
                .to_string()
                .contains("SharedBudgetUnavailable")
        );
        native.shared_system_budget_bytes = Some(5 << 30);
        native.minimum_shared_headroom_bytes = Some((2 << 30) - 1);
        assert!(native.validate(&profile).is_err());
        Ok(())
    }

    #[test]
    fn reported_cuda_delta_is_checked_against_the_same_ordinary_control() -> Result<()> {
        let mut webgpu: Quality = serde_json::from_value(fixture())?;
        let mut cuda: Quality = serde_json::from_value(fixture())?;
        for row in &mut cuda.repositories {
            row.scored_search_ndcg_at_8_ppm += 90_000;
        }
        webgpu.same_cuda_baseline(&cuda, &webgpu.comparisons[0])?;
        webgpu.comparisons[0].ndcg_at_8_delta_ppm = 0;
        assert!(
            webgpu
                .same_cuda_baseline(&cuda, &webgpu.comparisons[0])
                .is_err()
        );
        Ok(())
    }
}

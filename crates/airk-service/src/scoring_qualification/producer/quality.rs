// SPDX-License-Identifier: Apache-2.0
//! Compare actual score readouts against the frozen ordinary and reference cuts.

use crate::scoring_qualification::producer::evidence::Repository as RepositoryMetrics;
use airk_core::{
    identity::Sha256Digest,
    workbench_scoring::{
        Backend, Comparison, ComparisonPolicy, FilePin, MeasuredComparison, raw_digest,
    },
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const SUITE: &str = "airk.workbench.scoring-frozen-suite/1";
const REFERENCE: &str = "airk.workbench.scoring-fp16-reference/1";
const TOLERANCES: &str = "airk.workbench.scoring-native-tolerances/1";
const PPM: f64 = 1_000_000.0;
const REPOS: [Repository; 3] = [
    Repository::ServiceWire,
    Repository::AskTheFiles,
    Repository::Munarium,
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Suite {
    schema: String,
    pub(super) cases: Vec<Case>,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Use {
    Search,
    ScreenContext,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Deserialize, Serialize)]
enum Repository {
    #[serde(rename = "ServiceWire")]
    ServiceWire,
    #[serde(rename = "askthefiles")]
    AskTheFiles,
    #[serde(rename = "munarium")]
    Munarium,
}

impl Repository {
    fn name(self) -> &'static str {
        match self {
            Self::ServiceWire => "ServiceWire",
            Self::AskTheFiles => "askthefiles",
            Self::Munarium => "munarium",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Case {
    pub(super) id: String,
    repository: Repository,
    purpose: Use,
    pub(super) query: String,
    pub(super) passages: Vec<Passage>,
    context_budget_bytes: Option<u32>,
    ordinary_context: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Passage {
    pub(super) id: String,
    locator: String,
    pub(super) text: String,
    packed_bytes: u32,
    grade: u8,
    required: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    schema: String,
    cases: BTreeMap<String, ReferenceCase>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReferenceCase {
    ranking: Vec<String>,
    selected_context: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tolerances {
    schema: String,
    cuda_max_logit_error: f64,
    d3d12_max_logit_error: f64,
    #[serde(default)]
    cpu_max_logit_error: Option<f64>,
    #[serde(default)]
    cpu: BTreeMap<String, NativeWitness>,
    #[serde(default)]
    cuda: BTreeMap<String, NativeWitness>,
    #[serde(default)]
    d3d12: BTreeMap<String, NativeWitness>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeWitness {
    tensor_sha256: Vec<Sha256Digest>,
    prompt_sha256: Vec<Sha256Digest>,
    logits: Vec<[f32; 2]>,
}

pub(super) struct NativeParity {
    pub(super) tensors: bool,
    pub(super) logits: bool,
    pub(super) ranking: bool,
}

pub(super) struct Frozen {
    pub(super) suite: Suite,
    reference: Reference,
    tolerances: Tolerances,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct CaseObservation {
    id: String,
    repository: Repository,
    purpose: Use,
    ranking: Vec<usize>,
    selected: Vec<usize>,
    ndcg_ppm: u32,
    first_useful_rank_milli: u32,
    context_ppm: u32,
    critical: u32,
}

#[derive(Serialize)]
pub(super) struct Arm {
    pub(super) observations: Vec<CaseObservation>,
    pub(super) repositories: Vec<RepositoryMetrics>,
}

impl Frozen {
    pub(super) fn decode(suite: &[u8], reference: &[u8], tolerances: &[u8]) -> Result<Self> {
        let suite: Suite = serde_json::from_slice(suite).context("frozen scoring case contract")?;
        let reference: Reference =
            serde_json::from_slice(reference).context("frozen FP16 per-case reference contract")?;
        let tolerances: Tolerances =
            serde_json::from_slice(tolerances).context("frozen native tolerance contract")?;
        ensure!(
            suite.schema == SUITE
                && reference.schema == REFERENCE
                && tolerances.schema == TOLERANCES
                && (6..=4096).contains(&suite.cases.len())
                && reference.cases.len() == suite.cases.len()
                && [
                    tolerances.cuda_max_logit_error,
                    tolerances.d3d12_max_logit_error
                ]
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0),
            "incomplete frozen scoring input closure"
        );
        let mut scopes = BTreeSet::new();
        let mut cases = BTreeSet::new();
        for case in &suite.cases {
            ensure!(
                !case.id.is_empty()
                    && case.id.len() <= 128
                    && cases.insert(case.id.as_str())
                    && !case.query.trim().is_empty()
                    && case.query.len() <= 16_384
                    && (1..=8).contains(&case.passages.len()),
                "invalid frozen scoring case"
            );
            scopes.insert((case.repository, case.purpose));
            let baseline = reference.cases.get(&case.id).context("FP16 case missing")?;
            let mut passages = BTreeMap::new();
            for passage in &case.passages {
                ensure!(
                    !passage.id.is_empty()
                        && passage.id.len() <= 128
                        && !passage.locator.is_empty()
                        && passage.locator.len() <= 4096
                        && !passage.text.trim().is_empty()
                        && passage.text.len() <= 8192
                        && passage.packed_bytes > 0
                        && passage.grade <= 3
                        && passages.insert(passage.id.as_str(), passage).is_none(),
                    "invalid or duplicate frozen passage"
                );
            }
            let ranked: BTreeSet<_> = baseline.ranking.iter().map(String::as_str).collect();
            ensure!(
                ranked.len() == baseline.ranking.len()
                    && ranked.iter().copied().eq(passages.keys().copied()),
                "FP16 reference crosses the frozen candidate boundary"
            );
            match (case.purpose, case.context_budget_bytes) {
                (Use::Search, None)
                    if case.ordinary_context.is_empty() && baseline.selected_context.is_empty() => {
                }
                (Use::ScreenContext, Some(budget)) if budget > 0 => {
                    check_pack(budget, &case.ordinary_context, &passages)?;
                    check_pack(budget, &baseline.selected_context, &passages)?;
                }
                _ => anyhow::bail!("frozen case has the wrong retrieval purpose or budget"),
            }
        }
        ensure!(
            scopes.len() == 6,
            "both scoring uses must cover all three repositories"
        );
        Ok(Self {
            suite,
            reference,
            tolerances,
        })
    }

    pub(super) fn evaluate(&self, logit_rows: &[Vec<[f32; 2]>]) -> Result<Arm> {
        ensure!(
            self.suite.cases.len() == logit_rows.len(),
            "scoring result case roster differs"
        );
        let mut observations = Vec::new();
        let mut ordinary = Vec::new();
        for (case, logits) in self.suite.cases.iter().zip(logit_rows) {
            ensure!(
                logits.len() == case.passages.len()
                    && logits.iter().flatten().all(|value| value.is_finite()),
                "scoring returned a partial or nonfinite logit row"
            );
            let mut ranking: Vec<_> = (0..case.passages.len()).collect();
            ordinary.push(case.observe(ranking.clone(), case.indices(&case.ordinary_context)?));
            let score = |index: usize| f64::from(logits[index][1]) - f64::from(logits[index][0]);
            ranking.sort_by(|left, right| {
                score(*right)
                    .partial_cmp(&score(*left))
                    .expect("finite checked logits")
                    .then(left.cmp(right))
            });
            let selected = case
                .context_budget_bytes
                .map(|budget| case.pack(&ranking, budget))
                .unwrap_or_default();
            observations.push(case.observe(ranking, selected));
        }
        let repositories = REPOS
            .into_iter()
            .map(|repo| summarize(repo, &ordinary, &observations))
            .collect();
        Ok(Arm {
            observations,
            repositories,
        })
    }

    pub(super) fn native_parity(
        &self,
        backend: Backend,
        prompts: &[Vec<Sha256Digest>],
        tensors: &[Vec<Sha256Digest>],
        logits: &[Vec<[f32; 2]>],
    ) -> Result<NativeParity> {
        let (expected, tolerance) = match backend {
            Backend::Cpu => (
                &self.tolerances.cpu,
                self.tolerances
                    .cpu_max_logit_error
                    .filter(|value| value.is_finite() && *value >= 0.0)
                    .context("independently frozen CPU tolerance is absent")?,
            ),
            Backend::Cuda => (&self.tolerances.cuda, self.tolerances.cuda_max_logit_error),
            Backend::D3d12 => (
                &self.tolerances.d3d12,
                self.tolerances.d3d12_max_logit_error,
            ),
            _ => anyhow::bail!("no frozen Windows witness for this provider"),
        };
        if expected.len() != self.suite.cases.len() {
            return Ok(NativeParity {
                tensors: false,
                logits: false,
                ranking: false,
            });
        }
        ensure!(
            prompts.len() == expected.len()
                && tensors.len() == expected.len()
                && logits.len() == expected.len(),
            "native witness result coverage differs"
        );
        let mut witness_logits = Vec::with_capacity(expected.len());
        let mut tensor_equal = true;
        let mut logit_equal = true;
        for (((case, prompts), tensors), logits) in self
            .suite
            .cases
            .iter()
            .zip(prompts)
            .zip(tensors)
            .zip(logits)
        {
            let witness = expected
                .get(&case.id)
                .context("native witness lacks the scored case")?;
            tensor_equal &= &witness.tensor_sha256 == tensors && &witness.prompt_sha256 == prompts;
            logit_equal &= witness.logits.len() == logits.len()
                && witness.logits.iter().zip(logits).all(|(expected, actual)| {
                    expected.iter().zip(actual).all(|(expected, actual)| {
                        (f64::from(*expected) - f64::from(*actual)).abs() <= tolerance
                    })
                });
            witness_logits.push(witness.logits.clone());
        }
        let witness = self.evaluate(&witness_logits)?;
        let scored = self.evaluate(logits)?;
        let ranking = witness
            .observations
            .iter()
            .zip(&scored.observations)
            .all(|(a, b)| a.ranking == b.ranking && a.selected == b.selected);
        Ok(NativeParity {
            tensors: tensor_equal,
            logits: logit_equal,
            ranking,
        })
    }

    pub(super) fn fp16(&self) -> Result<Vec<CaseObservation>> {
        self.suite
            .cases
            .iter()
            .map(|case| {
                let baseline = self
                    .reference
                    .cases
                    .get(&case.id)
                    .context("FP16 case missing")?;
                Ok(case.observe(
                    case.indices(&baseline.ranking)?,
                    case.indices(&baseline.selected_context)?,
                ))
            })
            .collect()
    }
}

pub(super) fn pin<T: Serialize>(value: &T) -> Result<FilePin> {
    let bytes = serde_json::to_vec(value)?;
    Ok(FilePin {
        bytes: bytes.len() as u64,
        sha256: raw_digest(&bytes),
    })
}

fn check_pack(budget: u32, selected: &[String], passages: &BTreeMap<&str, &Passage>) -> Result<()> {
    let mut seen = BTreeSet::new();
    let mut bytes = 0_u64;
    for id in selected {
        let passage = passages
            .get(id.as_str())
            .context("context contains a foreign passage")?;
        ensure!(seen.insert(id.as_str()), "repeated frozen context passage");
        bytes += u64::from(passage.packed_bytes);
    }
    ensure!(
        bytes <= u64::from(budget)
            && passages
                .values()
                .filter(|passage| passage.required)
                .all(|passage| seen.contains(passage.id.as_str())),
        "frozen context control exceeds its budget or loses required evidence"
    );
    Ok(())
}

impl Case {
    fn indices(&self, ids: &[String]) -> Result<Vec<usize>> {
        ids.iter()
            .map(|id| {
                self.passages
                    .iter()
                    .position(|passage| passage.id == *id)
                    .context("case candidate identity changed")
            })
            .collect()
    }

    fn pack(&self, ranking: &[usize], budget: u32) -> Vec<usize> {
        let mut remaining = budget;
        let mut picked = Vec::new();
        // Required passages keep their ordinary order. Optional passages
        // use the scored order and the original deterministic byte allowance.
        for i in (0..self.passages.len())
            .filter(|index| self.passages[*index].required)
            .chain(
                ranking
                    .iter()
                    .copied()
                    .filter(|index| !self.passages[*index].required),
            )
        {
            if let Some(available) = remaining.checked_sub(self.passages[i].packed_bytes) {
                remaining = available;
                picked.push(i);
            }
        }
        picked
    }

    fn observe(&self, ranking: Vec<usize>, selected: Vec<usize>) -> CaseObservation {
        let grade = |index: usize| self.passages[index].grade;
        let discounted = |indices: &[usize]| -> f64 {
            indices
                .iter()
                .take(8)
                .enumerate()
                .map(|(position, index)| {
                    f64::from((1_u32 << grade(*index)) - 1) / ((position + 2) as f64).log2()
                })
                .sum()
        };
        let mut ideal = ranking.clone();
        ideal.sort_by_key(|index| std::cmp::Reverse(grade(*index)));
        let ideal = discounted(&ideal);
        let selected_gain: u32 = selected.iter().map(|index| u32::from(grade(*index))).sum();
        let gain: u32 = self
            .passages
            .iter()
            .map(|passage| u32::from(passage.grade))
            .sum();
        let critical = match self.purpose {
            Use::Search => 0,
            Use::ScreenContext => self
                .passages
                .iter()
                .enumerate()
                .filter(|(index, passage)| passage.required && !selected.contains(index))
                .count() as u32,
        };
        let first = ranking
            .iter()
            .take(8)
            .position(|index| grade(*index) > 0)
            .map_or(9, |position| position + 1);
        CaseObservation {
            id: self.id.clone(),
            repository: self.repository,
            purpose: self.purpose,
            ndcg_ppm: ppm(if ideal == 0.0 {
                0.0
            } else {
                discounted(&ranking) / ideal
            }),
            first_useful_rank_milli: first as u32 * 1000,
            context_ppm: ppm(if gain == 0 {
                0.0
            } else {
                f64::from(selected_gain) / f64::from(gain)
            }),
            critical,
            ranking,
            selected,
        }
    }
}

fn ppm(fraction: f64) -> u32 {
    (fraction * PPM).round().clamp(0.0, PPM) as u32
}

fn summarize(
    repo: Repository,
    ordinary: &[CaseObservation],
    scored: &[CaseObservation],
) -> RepositoryMetrics {
    let mut search_cases = 0;
    let mut screen_context_cases = 0;
    let mut ndcg = [0u64; 2];
    let mut rank = [0u64; 2];
    let mut context = [0u64; 2];
    let mut critical = 0;
    for (ordinary, scored) in ordinary
        .iter()
        .zip(scored)
        .filter(|(_, row)| row.repository == repo)
    {
        match scored.purpose {
            Use::Search => {
                search_cases += 1;
                ndcg[0] += u64::from(ordinary.ndcg_ppm);
                ndcg[1] += u64::from(scored.ndcg_ppm);
                rank[0] += u64::from(ordinary.first_useful_rank_milli);
                rank[1] += u64::from(scored.first_useful_rank_milli);
            }
            Use::ScreenContext => {
                screen_context_cases += 1;
                context[0] += u64::from(ordinary.context_ppm);
                context[1] += u64::from(scored.context_ppm);
            }
        }
        critical += scored.critical;
    }
    let mean = |value: u64, count: u32| (value / u64::from(count)) as u32;
    RepositoryMetrics {
        name: repo.name().into(),
        search_cases,
        screen_context_cases,
        ordinary_search_ndcg_at_8_ppm: mean(ndcg[0], search_cases),
        scored_search_ndcg_at_8_ppm: mean(ndcg[1], search_cases),
        ordinary_first_useful_rank_milli: mean(rank[0], search_cases),
        scored_first_useful_rank_milli: mean(rank[1], search_cases),
        ordinary_screen_context_ppm: mean(context[0], screen_context_cases),
        scored_screen_context_ppm: mean(context[1], screen_context_cases),
        critical_passages_lost: critical,
    }
}

/// Use the rounded repository summaries in the signed CUDA comparison,
/// matching the producer's independent delta calculation.
pub(super) fn comparisons(
    w4: &Arm,
    w8: &Arm,
    w8_digest: Sha256Digest,
    fp16: &[CaseObservation],
    fp16_digest: Sha256Digest,
    policy: &ComparisonPolicy,
) -> Result<MeasuredComparison> {
    let mut versus_cuda = compare(w4, &w8.observations, w8_digest)?;
    let mut cases = 0_i64;
    let mut ndcg = 0_i64;
    let mut first = 0_i64;
    for (w4, w8) in w4.repositories.iter().zip(&w8.repositories) {
        ensure!(
            w4.name == w8.name && w4.search_cases == w8.search_cases,
            "native case cohorts differ"
        );
        let count = i64::from(w4.search_cases);
        cases += count;
        ndcg += count
            * (i64::from(w4.scored_search_ndcg_at_8_ppm)
                - i64::from(w8.scored_search_ndcg_at_8_ppm));
        first += count
            * (i64::from(w4.scored_first_useful_rank_milli)
                - i64::from(w8.scored_first_useful_rank_milli));
    }
    versus_cuda.ndcg_at_8_delta_ppm = (ndcg / cases) as i32;
    versus_cuda.first_useful_rank_delta_milli = (first / cases) as i32;
    Ok(MeasuredComparison {
        policy: policy.clone(),
        references: [versus_cuda, compare(w4, fp16, fp16_digest)?],
    })
}

fn compare(
    observed: &Arm,
    baseline: &[CaseObservation],
    reference_sha256: Sha256Digest,
) -> Result<Comparison> {
    ensure!(
        observed.observations.len() == baseline.len(),
        "native reference coverage differs"
    );
    let mut search = 0_i64;
    let mut context = 0_i64;
    let mut ndcg = 0_i64;
    let mut first = 0_i64;
    let mut critical = 0_i64;
    let mut rank_agreement = 0.0;
    let mut selection_agreement = 0.0;
    for (row, base) in observed.observations.iter().zip(baseline) {
        ensure!(
            row.id == base.id
                && row.purpose == base.purpose
                && row.ranking.len() == base.ranking.len(),
            "reference crosses a frozen scoring case"
        );
        match row.purpose {
            Use::Search => {
                search += 1;
                ndcg += i64::from(row.ndcg_ppm) - i64::from(base.ndcg_ppm);
                first += i64::from(row.first_useful_rank_milli)
                    - i64::from(base.first_useful_rank_milli);
                rank_agreement += row
                    .ranking
                    .iter()
                    .zip(&base.ranking)
                    .take(8)
                    .filter(|(a, b)| a == b)
                    .count() as f64
                    / row.ranking.len().min(8) as f64;
            }
            Use::ScreenContext => {
                context += 1;
                let a: BTreeSet<_> = row.selected.iter().collect();
                let b: BTreeSet<_> = base.selected.iter().collect();
                let union = a.union(&b).count();
                selection_agreement += if union == 0 {
                    1.0
                } else {
                    a.intersection(&b).count() as f64 / union as f64
                };
            }
        }
        critical += i64::from(row.critical) - i64::from(base.critical);
    }
    ensure!(
        search > 0 && context > 0,
        "comparison has no complete quality cohorts"
    );
    Ok(Comparison {
        reference_sha256,
        case_results: pin(&observed
            .observations
            .iter()
            .zip(baseline)
            .collect::<Vec<_>>())?,
        ndcg_at_8_delta_ppm: (ndcg / search) as i32,
        first_useful_rank_delta_milli: (first / search) as i32,
        top_8_agreement_ppm: ppm(rank_agreement / search as f64),
        screen_context_agreement_ppm: ppm(selection_agreement / context as f64),
        critical_passages_lost_delta: critical as i32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn fixture() -> (Value, Value, Value) {
        let mut cases = Vec::new();
        let mut reference = BTreeMap::new();
        for (index, repository) in ["ServiceWire", "askthefiles", "munarium"]
            .into_iter()
            .enumerate()
        {
            for (purpose, budget, context) in [
                ("search", None, vec![]),
                ("screen_context", Some(64), vec!["required"]),
            ] {
                let id = format!("{index}-{purpose}");
                cases.push(json!({
                    "id":id,"repository":repository,"purpose":purpose,"query":"Find the shipped route",
                    "passages":[{"id":"required","locator":"src/lib.rs:12",
                        "text":"original frozen excerpt", "packed_bytes":32, "grade":2,"required":true}],
                    "context_budget_bytes":budget,"ordinary_context":context
                }));
                reference.insert(
                    id,
                    json!({"ranking":["required"],"selected_context":context}),
                );
            }
        }
        (
            json!({"schema":SUITE,"cases":cases}),
            json!({"schema":REFERENCE,"cases":reference}),
            json!({"schema":TOLERANCES,"cuda_max_logit_error":0.1,"d3d12_max_logit_error":0.2}),
        )
    }

    #[test]
    fn reviewed_fixture_requires_both_uses_and_exact_candidate_identity() -> Result<()> {
        let (mut suite, mut reference, tolerance) = fixture();
        let check = |suite: &Value, reference: &Value| {
            Frozen::decode(
                &serde_json::to_vec(suite)?,
                &serde_json::to_vec(reference)?,
                &serde_json::to_vec(&tolerance)?,
            )
        };
        check(&suite, &reference)?;
        reference["cases"]["0-search"]["ranking"][0] = json!("foreign");
        assert!(
            check(&suite, &reference)
                .err()
                .expect("expected frozen input refusal")
                .to_string()
                .contains("candidate boundary")
        );
        reference["cases"]["0-search"]["ranking"][0] = json!("required");
        suite["cases"][1]["ordinary_context"] = json!([]);
        assert!(
            check(&suite, &reference)
                .err()
                .expect("expected frozen input refusal")
                .to_string()
                .contains("loses required evidence")
        );
        Ok(())
    }

    #[test]
    fn comparison_preserves_valid_webgpu_run_with_noted_reference_gap() -> Result<()> {
        let (suite, reference, tolerances) = fixture();
        let inputs = Frozen::decode(
            &serde_json::to_vec(&suite)?,
            &serde_json::to_vec(&reference)?,
            &serde_json::to_vec(&tolerances)?,
        )?;
        let logits = vec![vec![[0.0, 1.0]]; 6];
        let w8 = inputs.evaluate(&logits)?;
        let w4 = inputs.evaluate(&logits)?;
        let fp16 = inputs.fp16()?;
        let pins = vec![vec![Sha256Digest::from_bytes([4; 32])]; 6];
        let parity = inputs.native_parity(Backend::Cuda, &pins, &pins, &logits)?;
        assert!(!parity.tensors && !parity.logits && !parity.ranking);
        let policy = ComparisonPolicy {
            frozen_definition: pin(&tolerances)?,
            max_ndcg_loss_ppm: 50_000,
            max_first_useful_rank_increase_milli: 100,
            min_top_8_agreement_ppm: 950_000,
            min_screen_context_agreement_ppm: 950_000,
            max_additional_critical_passages_lost: 0,
        };
        let measured = comparisons(
            &w4,
            &w8,
            raw_digest(b"w8"),
            &fp16,
            raw_digest(b"fp16"),
            &policy,
        )?;
        assert_eq!(
            measured.disposition()?,
            airk_core::workbench_scoring::Disposition::Qualified
        );
        let mut w4 = w4;
        w4.observations[1].selected.clear();
        w4.observations[1].context_ppm = 0;
        let measured = comparisons(
            &w4,
            &w8,
            raw_digest(b"w8"),
            &fp16,
            raw_digest(b"fp16"),
            &policy,
        )?;
        assert_eq!(
            measured.disposition()?,
            airk_core::workbench_scoring::Disposition::QualifiedWithNotedGap
        );
        Ok(())
    }
}

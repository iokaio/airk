// SPDX-License-Identifier: Apache-2.0
//! Bounded frozen inputs for the Windows scoring qualification owner.

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

const SUITE: &str = "airk.workbench.scoring-frozen-suite/1";
const REFERENCE: &str = "airk.workbench.scoring-fp16-reference/1";
const TOLERANCES: &str = "airk.workbench.scoring-native-tolerances/1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Suite {
    schema: String,
    cases: Vec<Case>,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Use {
    Search,
    ScreenContext,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd, Deserialize)]
enum Repository {
    #[serde(rename = "ServiceWire")]
    ServiceWire,
    #[serde(rename = "askthefiles")]
    AskTheFiles,
    #[serde(rename = "munarium")]
    Munarium,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    repository: Repository,
    purpose: Use,
    query: String,
    passages: Vec<Passage>,
    context_budget_bytes: Option<u32>,
    ordinary_context: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Passage {
    id: String,
    locator: String,
    text: String,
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
}

pub(super) fn check_inputs(suite: &[u8], reference: &[u8], tolerances: &[u8]) -> Result<()> {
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
        let reference = reference.cases.get(&case.id).context("FP16 case missing")?;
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
        let ranked: BTreeSet<_> = reference.ranking.iter().map(String::as_str).collect();
        ensure!(
            ranked.len() == reference.ranking.len()
                && ranked.iter().copied().eq(passages.keys().copied()),
            "FP16 reference crosses the frozen candidate boundary"
        );
        match (case.purpose, case.context_budget_bytes) {
            (Use::Search, None)
                if case.ordinary_context.is_empty() && reference.selected_context.is_empty() => {}
            (Use::ScreenContext, Some(budget)) if budget > 0 => {
                check_pack(budget, &case.ordinary_context, &passages)?;
                check_pack(budget, &reference.selected_context, &passages)?;
            }
            _ => anyhow::bail!("frozen case has the wrong retrieval purpose or budget"),
        }
    }
    ensure!(
        scopes.len() == 6,
        "both scoring uses must cover all three repositories"
    );
    Ok(())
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
            check_inputs(
                &serde_json::to_vec(suite)?,
                &serde_json::to_vec(reference)?,
                &serde_json::to_vec(&tolerance)?,
            )
        };
        check(&suite, &reference)?;
        reference["cases"]["0-search"]["ranking"][0] = json!("foreign");
        assert!(
            check(&suite, &reference)
                .unwrap_err()
                .to_string()
                .contains("candidate boundary")
        );
        reference["cases"]["0-search"]["ranking"][0] = json!("required");
        suite["cases"][1]["ordinary_context"] = json!([]);
        assert!(
            check(&suite, &reference)
                .unwrap_err()
                .to_string()
                .contains("loses required evidence")
        );
        Ok(())
    }
}

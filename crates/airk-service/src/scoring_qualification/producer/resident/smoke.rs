// SPDX-License-Identifier: Apache-2.0
//! Compile and check the independent smoke witness with the admitted tokenizer.

use super::scorer::{AssetSet, Prepared};
use crate::scoring_qualification::producer::evidence::{SMOKE_PAIRS, SMOKE_TENSORS};
use airk_core::{
    identity::Sha256Digest,
    workbench_scoring::{Limits, raw_digest},
};
use airk_retrieval::arbiter::compiler::Candidate;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    pub(super) id: String,
    pub(super) question: String,
    pub(super) relevant: String,
    pub(super) control: String,
}

#[derive(Deserialize)]
struct Witness {
    fixture_sha256: Sha256Digest,
    tokenizer_sha256: Sha256Digest,
    rows: Vec<Row>,
}

#[derive(Deserialize)]
struct Row {
    id: String,
    tensor_sha256: Sha256Digest,
}

pub(super) fn prepare(assets: &AssetSet, limits: &Limits) -> Result<(Vec<Pair>, Vec<Prepared>)> {
    let fixture: Vec<Pair> = serde_json::from_slice(SMOKE_PAIRS)?;
    let witness: Witness = serde_json::from_slice(SMOKE_TENSORS)?;
    ensure!(
        !fixture.is_empty()
            && witness.fixture_sha256 == raw_digest(SMOKE_PAIRS)
            && witness.tokenizer_sha256 == assets.tokenizer_sha256
            && witness.rows.len() == fixture.len() * 2,
        "independent smoke witness identity differs"
    );
    let prepared = fixture
        .iter()
        .zip(witness.rows.as_chunks::<2>().0)
        .map(|(pair, rows)| {
            let candidates = [
                Candidate {
                    id: format!("{}-relevant", pair.id),
                    text: pair.relevant.clone(),
                },
                Candidate {
                    id: format!("{}-control", pair.id),
                    text: pair.control.clone(),
                },
            ];
            let prepared = assets.compile(&pair.question, &candidates, limits)?;
            ensure!(
                rows.iter()
                    .zip(&candidates)
                    .zip(&prepared.tensor_sha256)
                    .all(
                        |((expected, candidate), actual)| expected.id == candidate.id
                            && expected.tensor_sha256 == *actual
                    ),
                "admitted Qwen smoke tensors differ from the independent witness"
            );
            Ok(prepared)
        })
        .collect::<Result<_>>()?;
    Ok((fixture, prepared))
}

#[derive(Serialize)]
pub(super) struct Observation<'a> {
    tensors: &'a [Vec<Sha256Digest>],
    logits: &'a [Vec<[f32; 2]>],
}

pub(super) fn observe<'a>(
    tensors: &'a [Vec<Sha256Digest>],
    logits: &'a [Vec<[f32; 2]>],
    count: usize,
) -> Result<Observation<'a>> {
    ensure!(
        tensors.len() == count && logits.len() == count && logits.iter().all(|scores| {
            let margin = |score: [f32; 2]| f64::from(score[1]) - f64::from(score[0]);
            matches!(scores.as_slice(), [relevant, control] if margin(*relevant) > margin(*control))
        }),
        "native Qwen smoke relevant passage did not outrank its matched control"
    );
    Ok(Observation { tensors, logits })
}

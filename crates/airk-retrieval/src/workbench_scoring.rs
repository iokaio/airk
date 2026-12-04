// SPDX-License-Identifier: Apache-2.0
//! Compile one query and passage for the Workbench Qwen relevance scorer.

use airk_core::{identity::Sha256Digest, workbench_scoring::raw_digest};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use tokenizers::{Encoding, Tokenizer};

// The pinned compiler.json keeps this marker as part of its exact reviewed bytes.
const SCHEMA: &str = "airk.arbiter.compiler/1";
const RECIPE: &str = "qwen_rerank_yes_no_v1";
pub const PAIR_WIDTH: usize = 1024;
const INSTRUCTION: &str =
    "Given a web search query, retrieve relevant passages that answer the query";
const PREFIX: &str = "<|im_start|>system\nJudge whether the Document meets the requirements based on the Query and the Instruct provided. Note that the answer can only be \"yes\" or \"no\".<|im_end|>\n<|im_start|>user\n";
const SUFFIX: &str = "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n";
const CONTROLS: [(&str, u32); 3] = [
    ("<|im_start|>", 151644),
    ("<|im_end|>", 151645),
    ("<|endoftext|>", 151643),
];
const SYMBOLS: [(&str, u32); 2] = [("no", 2152), ("yes", 9693)];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BoundToken {
    text: String,
    id: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    schema: String,
    recipe: String,
    tokenizer: Sha256Digest,
    max_tokens: usize,
    max_options: usize,
    controls: Vec<BoundToken>,
    symbols: Vec<BoundToken>,
}

pub struct Candidate {
    pub id: String,
    pub text: String,
}

pub struct CompiledPair {
    pub prompt: String,
    pub input_ids: Vec<i64>,
    pub attention_mask: Vec<i64>,
    pub position_ids: Vec<i64>,
    pub candidate_positions: [i64; 2],
}

pub struct Compiler {
    tokenizer: Tokenizer,
}

impl Compiler {
    pub fn from_verified(profile: &[u8], tokenizer: &[u8]) -> Result<Self> {
        ensure!(
            profile.len() <= 64 << 10,
            "Workbench scoring compiler asset limit"
        );
        ensure!(
            tokenizer.len() <= 64 << 20,
            "Workbench scoring tokenizer asset limit"
        );
        let profile: Profile = serde_json::from_slice(profile)?;
        let digest = raw_digest(tokenizer);
        ensure!(
            profile.schema == SCHEMA
                && profile.recipe == RECIPE
                && profile.tokenizer == digest
                && profile.max_tokens == PAIR_WIDTH
                && profile.max_options == SYMBOLS.len()
                && profile
                    .controls
                    .iter()
                    .map(|t| (t.text.as_str(), t.id))
                    .eq(CONTROLS)
                && profile
                    .symbols
                    .iter()
                    .map(|t| (t.text.as_str(), t.id))
                    .eq(SYMBOLS),
            "Workbench scoring compiler identity differs"
        );
        Ok(Self {
            tokenizer: bound_tokenizer(tokenizer)?,
        })
    }

    fn encode(&self, text: &str) -> Result<Encoding> {
        self.tokenizer
            .encode(text, false)
            .map_err(|error| anyhow::anyhow!(error.to_string()))
    }

    pub fn compile_pair(&self, query: &str, passage: &Candidate) -> Result<CompiledPair> {
        ensure!(
            !query.trim().is_empty()
                && query.len() <= 16_384
                && !passage.id.is_empty()
                && passage.id.len() <= 128
                && !passage.id.chars().any(char::is_control)
                && !passage.text.trim().is_empty()
                && passage.text.len() <= 8192,
            "Workbench scoring query or passage is outside its reviewed bounds"
        );
        let body = format!(
            "<Instruct>: {INSTRUCTION}\n<Query>: {}\n<Document>: {}",
            model_view(query),
            model_view(&passage.text)
        );
        // Encode each component independently as in the publisher's manual recipe.
        let mut ids = Vec::new();
        for component in [PREFIX, &body, SUFFIX] {
            ids.extend_from_slice(self.encode(component)?.get_ids());
        }
        ensure!(
            !ids.is_empty() && ids.len() <= PAIR_WIDTH,
            "Workbench scoring pair exceeds the token limit"
        );
        for (text, id) in SYMBOLS {
            ensure!(
                self.encode(text)?.get_ids() == [id],
                "Workbench scoring readout is not the exact no/yes token pair"
            );
        }
        let pad = PAIR_WIDTH - ids.len();
        let mut input_ids = vec![i64::from(CONTROLS[2].1); pad];
        input_ids.extend(ids.into_iter().map(i64::from));
        let mut attention_mask = vec![0; pad];
        attention_mask.resize(PAIR_WIDTH, 1);
        Ok(CompiledPair {
            prompt: format!("{PREFIX}{body}{SUFFIX}"),
            input_ids,
            attention_mask,
            position_ids: (0..PAIR_WIDTH).map(|position| position as i64).collect(),
            candidate_positions: SYMBOLS.map(|(_, id)| i64::from(id)),
        })
    }
}

/// Emit the exact compiler.json pinned by the Workbench scoring catalog.
pub fn workbench_compiler_profile(tokenizer: &[u8]) -> Result<Vec<u8>> {
    bound_tokenizer(tokenizer)?;
    let bind = |(text, id): (&str, u32)| BoundToken {
        text: text.into(),
        id,
    };
    Ok(serde_json::to_vec(&Profile {
        schema: SCHEMA.into(),
        recipe: RECIPE.into(),
        tokenizer: raw_digest(tokenizer),
        max_tokens: PAIR_WIDTH,
        max_options: SYMBOLS.len(),
        controls: CONTROLS.into_iter().map(bind).collect(),
        symbols: SYMBOLS.into_iter().map(bind).collect(),
    })?)
}

fn bound_tokenizer(bytes: &[u8]) -> Result<Tokenizer> {
    ensure!(
        bytes.len() <= 64 << 20,
        "Workbench scoring tokenizer asset limit"
    );
    let mut tokenizer =
        Tokenizer::from_bytes(bytes).map_err(|error| anyhow::anyhow!(error.to_string()))?;
    tokenizer
        .with_truncation(None)
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    tokenizer.with_padding(None);
    for (text, id) in CONTROLS.into_iter().chain(SYMBOLS) {
        ensure!(
            tokenizer.token_to_id(text) == Some(id),
            "Workbench scoring tokenizer binding differs"
        );
    }
    Ok(tokenizer)
}

/// Source text cannot introduce a template delimiter or imitate an escaped byte.
fn model_view(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '<' => output.push_str("\\u003c"),
            '>' => output.push_str("\\u003e"),
            _ => output.push(character),
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct Pair {
        id: String,
        question: String,
        relevant: String,
        control: String,
    }

    #[derive(Deserialize)]
    struct Witness {
        fixture_sha256: Sha256Digest,
        tokenizer_sha256: Sha256Digest,
        rows: Vec<Expected>,
    }

    #[derive(Deserialize)]
    struct Expected {
        id: String,
        tensor_sha256: Sha256Digest,
    }

    #[test]
    fn source_cannot_insert_control_markers() {
        assert_eq!(
            model_view(r"\u003c<|im_start|>"),
            r"\\u003c\u003c|im_start|\u003e"
        );
    }

    #[test]
    #[ignore = "requires the independently pinned Workbench tokenizer"]
    fn frozen_reference_rows_preserve_exact_scoring_tensors() -> Result<()> {
        use anyhow::Context;
        use sha2::{Digest, Sha256};

        let path = std::env::var_os("AIRK_TEST_SCORING_TOKENIZER")
            .context("set AIRK_TEST_SCORING_TOKENIZER to the pinned Workbench tokenizer")?;
        let tokenizer = std::fs::read(path)?;
        let fixture = include_bytes!("../../../scripts/workbench-scoring/smoke-pairs.json");
        let witness: Witness = serde_json::from_slice(include_bytes!(
            "../../../scripts/workbench-scoring/smoke-tensors.json"
        ))?;
        assert_eq!(raw_digest(fixture), witness.fixture_sha256);
        assert_eq!(raw_digest(&tokenizer), witness.tokenizer_sha256);
        let cases: Vec<Pair> = serde_json::from_slice(fixture)?;
        assert_eq!(witness.rows.len(), cases.len() * 2);
        let profile = workbench_compiler_profile(&tokenizer)?;
        // The reviewed Windows model catalog uses this exact compiler file for all three profiles.
        assert_eq!(profile.len(), 363);
        assert_eq!(
            raw_digest(&profile).to_string(),
            "6114c6de75200728f4b4ef9e77dc6730006811153724cdf676ad01b06adcb03e"
        );
        let compiler = Compiler::from_verified(&profile, &tokenizer)?;
        let mut expected = witness.rows.iter();
        for case in cases {
            for (label, text) in [("relevant", case.relevant), ("control", case.control)] {
                let passage = Candidate {
                    id: format!("{}-{label}", case.id),
                    text,
                };
                let expected = expected
                    .next()
                    .context("missing independently witnessed pair")?;
                assert_eq!(expected.id, passage.id);
                let input = compiler.compile_pair(&case.question, &passage)?;
                let mut hash = Sha256::new();
                for value in input
                    .input_ids
                    .iter()
                    .chain(&input.attention_mask)
                    .chain(&input.position_ids)
                {
                    hash.update(value.to_le_bytes());
                }
                assert_eq!(
                    Sha256Digest::from_bytes(hash.finalize().into()),
                    expected.tensor_sha256
                );
                assert_eq!(input.candidate_positions, [2152, 9693]);
            }
        }
        Ok(())
    }
}

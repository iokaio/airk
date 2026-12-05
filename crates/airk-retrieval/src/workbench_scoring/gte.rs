// SPDX-License-Identifier: Apache-2.0
//! Compile intact ModernBERT cross-encoder pairs using the pinned tokenizer.

use airk_core::workbench_scoring::{GTE_MAX_PASSAGE_BYTES, GTE_MAX_QUERY_BYTES, GteRoute};
use anyhow::{Result, ensure};
use tokenizers::Tokenizer;

const PAD_ID: u32 = 50283;

pub struct GteCompiler {
    tokenizer: Tokenizer,
}

pub struct GteBatch {
    pub rows: usize,
    pub width: usize,
    pub input_ids: Vec<i64>,
    pub attention_mask: Vec<i64>,
}

impl GteCompiler {
    /// The model custodian authenticates the bytes against the embedded catalog.
    pub fn from_verified(tokenizer: &[u8]) -> Result<Self> {
        ensure!(
            tokenizer.len() <= 64 << 20,
            "gte tokenizer exceeds its byte bound"
        );
        let mut tokenizer =
            Tokenizer::from_bytes(tokenizer).map_err(|error| anyhow::anyhow!("{error}"))?;
        // The publisher serializes a fixed 8000-position policy. AIRK
        // refuses overflow and pads to the longest intact pair in this batch.
        tokenizer
            .with_truncation(None)
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        tokenizer.with_padding(None);
        for (token, id) in [("[CLS]", 50281), ("[SEP]", 50282), ("[PAD]", PAD_ID)] {
            ensure!(
                tokenizer.token_to_id(token) == Some(id),
                "gte tokenizer special token binding differs"
            );
        }
        Ok(Self { tokenizer })
    }

    pub fn compile(
        &self,
        query: &str,
        passages: &[impl AsRef<str>],
        route: GteRoute,
    ) -> Result<GteBatch> {
        ensure!(
            !query.trim().is_empty()
                && query.len() <= GTE_MAX_QUERY_BYTES
                && (1..=route.max_pairs()).contains(&passages.len()),
            "gte query or candidate count exceeds the scoring bounds"
        );
        let mut pairs = Vec::with_capacity(passages.len());
        let mut width = 0;
        for passage in passages {
            let passage = passage.as_ref();
            ensure!(
                !passage.trim().is_empty() && passage.len() <= GTE_MAX_PASSAGE_BYTES,
                "gte passage exceeds the scoring bounds"
            );
            let encoding = self
                .tokenizer
                .encode((query, passage), true)
                .map_err(|error| anyhow::anyhow!("{error}"))?;
            ensure!(
                (4..=route.max_pair_tokens()).contains(&encoding.len()),
                "gte pair exceeds the token bounds"
            );
            width = width.max(encoding.len());
            pairs.push(encoding);
        }
        let tokens = pairs.len() * width;
        ensure!(
            tokens <= route.max_total_tokens(),
            "gte batch exceeds the token budget"
        );
        let mut input_ids = Vec::with_capacity(tokens);
        let mut attention_mask = Vec::with_capacity(tokens);
        for (row, encoding) in pairs.iter().enumerate() {
            input_ids.extend(encoding.get_ids().iter().copied().map(i64::from));
            attention_mask.extend(encoding.get_attention_mask().iter().copied().map(i64::from));
            input_ids.resize((row + 1) * width, i64::from(PAD_ID));
            attention_mask.resize((row + 1) * width, 0);
        }
        Ok(GteBatch {
            rows: pairs.len(),
            width,
            input_ids,
            attention_mask,
        })
    }
}

#[cfg(all(test, feature = "gte-model-tests"))]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Reference {
        rows: Vec<Row>,
    }

    #[derive(Deserialize)]
    struct Row {
        query: String,
        passage: String,
        input_ids: Vec<i64>,
        attention_mask: Vec<i64>,
    }

    #[test]
    fn gte_matches_independent_paired_token_and_mask_witness() -> Result<()> {
        let payload = std::env::var_os("AIRK_TEST_GTE_PAYLOAD").ok_or_else(|| {
            anyhow::anyhow!("set AIRK_TEST_GTE_PAYLOAD to the verified gte model directory")
        })?;
        let tokenizer = std::fs::read(std::path::Path::new(&payload).join("tokenizer.json"))?;
        let reference: Reference = serde_json::from_slice(include_bytes!(
            "../../../../scripts/workbench-scoring/gte-reference.json"
        ))?;
        assert_eq!(reference.rows.len(), 4);
        let compiler = GteCompiler::from_verified(&tokenizer)?;
        for row in &reference.rows {
            let end = row
                .attention_mask
                .iter()
                .take_while(|&&mask| mask == 1)
                .count();
            let result = compiler.compile(&row.query, &[&row.passage], GteRoute::Cpu)?;
            assert_eq!(result.input_ids, row.input_ids[..end]);
            assert_eq!(result.attention_mask, row.attention_mask[..end]);
        }
        let [first, second, _, duplicate] = &reference.rows[..] else {
            unreachable!("reference row count checked above")
        };
        let batch = compiler.compile(
            &first.query,
            &[&first.passage, &second.passage, &duplicate.passage],
            GteRoute::Cpu,
        )?;
        assert_eq!(batch.width, 22);
        for (index, row) in [first, second, duplicate].into_iter().enumerate() {
            let range = index * batch.width..(index + 1) * batch.width;
            assert_eq!(batch.input_ids[range.clone()], row.input_ids[..batch.width]);
            assert_eq!(
                batch.attention_mask[range],
                row.attention_mask[..batch.width]
            );
        }
        let passes_byte_limit = " z".repeat(512);
        assert!(
            compiler
                .compile("Question", &[passes_byte_limit], GteRoute::Cpu)
                .is_err()
        );
        Ok(())
    }
}

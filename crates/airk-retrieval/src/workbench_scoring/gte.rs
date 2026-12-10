// SPDX-License-Identifier: Apache-2.0
//! Compile ModernBERT cross-encoder pairs using the pinned tokenizer.
//!
//! A pair longer than the compiled width is shortened for scoring only
//! (decision 86): the query keeps its first `GTE_MAX_QUERY_TOKENS` tokens and
//! the passage keeps the leading tokens that still fit. The caller keeps the
//! original text and discloses the shortened span.

use airk_core::workbench_scoring::{
    GTE_MAX_PASSAGE_BYTES, GTE_MAX_QUERY_BYTES, GTE_MAX_QUERY_TOKENS, GteRoute,
};
use anyhow::{Result, ensure};
use tokenizers::Tokenizer;

const CLS_ID: u32 = 50281;
const SEP_ID: u32 = 50282;
const PAD_ID: u32 = 50283;

pub struct GteCompiler {
    tokenizer: Tokenizer,
}

/// A tokenized query, shortened to its first `GTE_MAX_QUERY_TOKENS` tokens.
pub struct GteQuery {
    ids: Vec<u32>,
    /// The number of query tokens scored, when the query was shortened.
    pub scored_tokens: Option<u32>,
}

/// One `[CLS] query [SEP] passage [SEP]` pair at its natural width.
pub struct GtePair {
    pub input_ids: Vec<i64>,
    /// The number of leading passage tokens scored, when the passage was
    /// shortened to fit the compiled width or its byte bound.
    pub scored_passage_tokens: Option<u32>,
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
        // The publisher serializes a fixed 8000-position policy. AIRK owns
        // truncation and never pads: each pair runs at its natural width.
        tokenizer
            .with_truncation(None)
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        tokenizer.with_padding(None);
        for (token, id) in [("[CLS]", CLS_ID), ("[SEP]", SEP_ID), ("[PAD]", PAD_ID)] {
            ensure!(
                tokenizer.token_to_id(token) == Some(id),
                "gte tokenizer special token binding differs"
            );
        }
        Ok(Self { tokenizer })
    }

    fn ids(&self, text: &str) -> Result<Vec<u32>> {
        // The pinned template is `[CLS] A [SEP] B [SEP]` with independently
        // encoded sequences, so the two sides are encoded apart and joined.
        let encoding = self
            .tokenizer
            .encode(text, false)
            .map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(encoding.get_ids().to_vec())
    }

    pub fn query(&self, query: &str) -> Result<GteQuery> {
        ensure!(
            !query.trim().is_empty() && query.len() <= GTE_MAX_QUERY_BYTES,
            "gte query exceeds the scoring bounds"
        );
        let mut ids = self.ids(query)?;
        ensure!(!ids.is_empty(), "gte query has no tokens");
        let scored_tokens = (ids.len() > GTE_MAX_QUERY_TOKENS).then(|| {
            ids.truncate(GTE_MAX_QUERY_TOKENS);
            GTE_MAX_QUERY_TOKENS as u32
        });
        Ok(GteQuery { ids, scored_tokens })
    }

    pub fn pair(&self, query: &GteQuery, passage: &str, route: GteRoute) -> Result<GtePair> {
        ensure!(!passage.trim().is_empty(), "gte passage is empty");
        // A passage over the byte bound is cut at a character boundary before
        // tokenizing, which bounds the tokenizer's work.
        let mut end = passage.len().min(GTE_MAX_PASSAGE_BYTES);
        while !passage.is_char_boundary(end) {
            end -= 1;
        }
        let mut ids = self.ids(&passage[..end])?;
        ensure!(!ids.is_empty(), "gte passage has no tokens");
        let room = route.max_pair_tokens() - 3 - query.ids.len();
        let shortened = end < passage.len() || ids.len() > room;
        ids.truncate(room);
        let scored_passage_tokens = shortened.then_some(ids.len() as u32);
        let input_ids = std::iter::once(CLS_ID)
            .chain(query.ids.iter().copied())
            .chain(std::iter::once(SEP_ID))
            .chain(ids)
            .chain(std::iter::once(SEP_ID))
            .map(i64::from)
            .collect();
        Ok(GtePair {
            input_ids,
            scored_passage_tokens,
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

    fn compiler() -> Result<GteCompiler> {
        let payload = std::env::var_os("AIRK_TEST_GTE_PAYLOAD").ok_or_else(|| {
            anyhow::anyhow!("set AIRK_TEST_GTE_PAYLOAD to the verified gte model directory")
        })?;
        let tokenizer = std::fs::read(std::path::Path::new(&payload).join("tokenizer.json"))?;
        GteCompiler::from_verified(&tokenizer)
    }

    #[test]
    fn gte_matches_independent_paired_token_and_mask_witness() -> Result<()> {
        let reference: Reference = serde_json::from_slice(include_bytes!(
            "../../../../scripts/workbench-scoring/gte-reference.json"
        ))?;
        assert_eq!(reference.rows.len(), 4);
        let compiler = compiler()?;
        for row in &reference.rows {
            let end = row
                .attention_mask
                .iter()
                .take_while(|&&mask| mask == 1)
                .count();
            let query = compiler.query(&row.query)?;
            assert_eq!(query.scored_tokens, None);
            let pair = compiler.pair(&query, &row.passage, GteRoute::Cpu)?;
            assert_eq!(pair.input_ids, row.input_ids[..end]);
            assert_eq!(pair.scored_passage_tokens, None);
        }
        Ok(())
    }

    #[test]
    fn gte_compiles_all_frozen_panel_rows_at_their_natural_widths() -> Result<()> {
        #[derive(Deserialize)]
        struct Group {
            query: String,
            passages: [String; 3],
        }
        #[derive(Deserialize)]
        struct Pair {
            indices: [usize; 1],
            width: usize,
            input_ids: Vec<i64>,
            attention_mask: Vec<i64>,
        }
        let inputs: [Group; 10] = serde_json::from_slice(include_bytes!(
            "../../../../fixtures/inference-reference/gte-inputs.json"
        ))?;
        let expected: [Pair; 30] = serde_json::from_slice(include_bytes!(
            "../../../../scripts/workbench-scoring/gte-panel-tensors.json"
        ))?;
        let compiler = compiler()?;
        for (row, witness) in expected.iter().enumerate() {
            let group = &inputs[row / 3];
            let query = compiler.query(&group.query)?;
            let pair = compiler.pair(&query, &group.passages[row % 3], GteRoute::Cpu)?;
            assert_eq!(witness.indices, [row]);
            assert_eq!(pair.input_ids, witness.input_ids, "panel row {row}");
            assert_eq!(pair.input_ids.len(), witness.width);
            assert_eq!(witness.attention_mask, vec![1; witness.width]);
            assert_eq!(
                (query.scored_tokens, pair.scored_passage_tokens),
                (None, None)
            );
        }
        Ok(())
    }

    /// Independent expectations: " z" is one token (1182), "Question" is
    /// one token, and the pair template adds three special tokens.
    #[test]
    fn a_long_passage_keeps_its_leading_tokens_and_reports_how_many() -> Result<()> {
        let compiler = compiler()?;
        let query = compiler.query("Question")?;
        let whole = compiler.pair(&query, &" z".repeat(508), GteRoute::Cpu)?;
        assert_eq!(whole.input_ids.len(), 512);
        assert_eq!(whole.scored_passage_tokens, None);
        let long = compiler.pair(&query, &" z".repeat(512), GteRoute::Cpu)?;
        assert_eq!(long.input_ids, whole.input_ids);
        assert_eq!(long.scored_passage_tokens, Some(508));
        // Past the byte bound the passage is cut before tokenizing; a
        // multi-byte character at the cut is dropped whole.
        let bytes = "é".repeat(5000);
        let cut = compiler.pair(&query, &bytes, GteRoute::Cpu)?;
        assert!(cut.scored_passage_tokens.is_some());
        assert!(cut.input_ids.len() <= 512);
        assert_eq!(cut.input_ids.last(), Some(&50282));
        Ok(())
    }

    #[test]
    fn a_long_query_keeps_its_first_256_tokens_and_leaves_room_for_the_passage() -> Result<()> {
        let compiler = compiler()?;
        let short = compiler.query(&" z".repeat(256))?;
        assert_eq!(short.scored_tokens, None);
        let long = compiler.query(&" z".repeat(300))?;
        assert_eq!(long.scored_tokens, Some(256));
        let pair = compiler.pair(&long, &" z".repeat(400), GteRoute::Cpu)?;
        assert_eq!(pair.input_ids.len(), 512);
        assert_eq!(pair.scored_passage_tokens, Some(253));
        assert_eq!(pair.input_ids[257], 50282);
        assert!(compiler.query("  ").is_err());
        assert!(compiler.pair(&long, " ", GteRoute::Cpu).is_err());
        Ok(())
    }
}

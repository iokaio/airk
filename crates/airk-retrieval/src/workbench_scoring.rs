// SPDX-License-Identifier: Apache-2.0
//! Pair compilation and cancellable CPU inference for Workbench scoring.

mod gte;

pub use gte::{GteCompiler, GtePair, GteQuery};

use airk_core::workbench_scoring::{GteRoute, ReadRefusal};
use anyhow::{Result, ensure};
use candle_core::{D, DType, Device, Tensor};
use candle_nn::{
    Embedding, LayerNorm, Linear, VarBuilder, embedding, layer_norm_no_bias, linear, linear_no_bias,
};
use candle_transformers::models::modernbert::Config;
use std::collections::HashMap;

// The public ModernBert::forward spans all 22 blocks. Its private layer API
// has no cancellation hook. Keep the block boundaries here so a revoked read
// can settle its CPU calls before the next settings generation takes the lane.
struct Block {
    attn_norm: Option<LayerNorm>,
    qkv: Linear,
    attention_output: Linear,
    mlp_norm: LayerNorm,
    mlp_in: Linear,
    mlp_out: Linear,
    global: bool,
}

struct Rotary {
    cos: Tensor,
    sin: Tensor,
}

impl Rotary {
    fn new(head_width: usize, theta: f64) -> candle_core::Result<Self> {
        let freqs: Vec<f32> = (0..head_width)
            .step_by(2)
            .map(|i| 1.0 / theta.powf(i as f64 / head_width as f64) as f32)
            .collect();
        let inv = Tensor::from_vec(freqs, (1, head_width / 2), &Device::Cpu)?;
        let width = GteRoute::Cpu.max_pair_tokens();
        let positions = Tensor::arange(0u32, width as u32, &Device::Cpu)?
            .to_dtype(DType::F32)?
            .reshape((width, 1))?;
        let angle = positions.matmul(&inv)?;
        Ok(Self {
            cos: angle.cos()?,
            sin: angle.sin()?,
        })
    }

    fn apply(&self, input: &Tensor) -> candle_core::Result<Tensor> {
        candle_nn::rotary_emb::rope(&input.contiguous()?, &self.cos, &self.sin)
    }
}

/// Shared FP32 CPU classifier for already-admitted Workbench scoring.
pub struct GteClassifier {
    embeddings: Embedding,
    embedding_norm: LayerNorm,
    blocks: Vec<Block>,
    global_rope: Rotary,
    local_rope: Rotary,
    local_radius: usize,
    heads: usize,
    final_norm: LayerNorm,
    dense: Linear,
    head_norm: LayerNorm,
    classifier: Linear,
}

impl GteClassifier {
    /// Open authenticated checkpoint and configuration bytes on the shared Candle pool.
    pub fn from_verified(config: &[u8], weights: &[u8]) -> Result<Self> {
        let config = serde_json::from_slice(config)?;
        candle_core::utils::with_threadpool(|| {
            Self::load(config, crate::model::materialize_fp32(weights)?)
        })
    }

    fn load(config: Config, weights: HashMap<String, Tensor>) -> Result<Self> {
        ensure!(
            weights.len() == 138
                && weights
                    .values()
                    .all(|t| t.dtype() == DType::F32 && t.device().is_cpu()),
            "gte requires 138 CPU FP32 tensors"
        );
        let vb = VarBuilder::from_tensors(weights, DType::F32, &Device::Cpu);
        let width = config.hidden_size;
        let intermediate = config.intermediate_size;
        let norm = |prefix: VarBuilder| layer_norm_no_bias(width, config.layer_norm_eps, prefix);
        let embeddings = embedding(
            config.vocab_size,
            width,
            vb.pp("model.embeddings.tok_embeddings"),
        )?;
        let mut blocks = Vec::with_capacity(config.num_hidden_layers);
        for index in 0..config.num_hidden_layers {
            let layer = vb.pp(format!("model.layers.{index}"));
            blocks.push(Block {
                attn_norm: (index != 0)
                    .then(|| norm(layer.pp("attn_norm")))
                    .transpose()?,
                qkv: linear_no_bias(width, width * 3, layer.pp("attn.Wqkv"))?,
                attention_output: linear_no_bias(width, width, layer.pp("attn.Wo"))?,
                mlp_norm: norm(layer.pp("mlp_norm"))?,
                mlp_in: linear_no_bias(width, intermediate * 2, layer.pp("mlp.Wi"))?,
                mlp_out: linear_no_bias(intermediate, width, layer.pp("mlp.Wo"))?,
                global: index % config.global_attn_every_n_layers == 0,
            });
        }
        let head_width = width / config.num_attention_heads;
        Ok(Self {
            embeddings,
            embedding_norm: norm(vb.pp("model.embeddings.norm"))?,
            blocks,
            global_rope: Rotary::new(head_width, config.global_rope_theta)?,
            local_rope: Rotary::new(head_width, config.local_rope_theta)?,
            local_radius: config.local_attention / 2,
            heads: config.num_attention_heads,
            final_norm: norm(vb.pp("model.final_norm"))?,
            dense: linear_no_bias(width, width, vb.pp("head.dense"))?,
            head_norm: norm(vb.pp("head.norm"))?,
            classifier: linear(width, 1, vb.pp("classifier"))?,
        })
    }

    // Pairs contain only real tokens. The global mask is all zero in additive
    // form, and the masked mean reduces to the mean over the natural width.
    pub fn forward(
        &self,
        ids: &[i64],
        checkpoint: impl FnMut() -> Result<(), ReadRefusal> + Send,
    ) -> Result<f32, ReadRefusal> {
        candle_core::utils::with_threadpool(|| self.forward_on_pool(ids, checkpoint))
    }

    fn forward_on_pool(
        &self,
        ids: &[i64],
        mut checkpoint: impl FnMut() -> Result<(), ReadRefusal>,
    ) -> Result<f32, ReadRefusal> {
        checkpoint()?;
        let seq = ids.len();
        if !(4..=GteRoute::Cpu.max_pair_tokens()).contains(&seq) {
            return Err(ReadRefusal::Budget);
        }
        let numeric = |_: candle_core::Error| ReadRefusal::Runtime;
        let ids = Tensor::from_slice(ids, (1, seq), &Device::Cpu).map_err(numeric)?;
        let mask: Vec<f32> = (0..seq)
            .flat_map(|i| {
                (0..seq).map(move |j| {
                    if i.abs_diff(j) > self.local_radius {
                        f32::NEG_INFINITY
                    } else {
                        0.0
                    }
                })
            })
            .collect();
        let mask = Tensor::from_vec(mask, (seq, seq), &Device::Cpu).map_err(numeric)?;
        let mut xs = ids
            .apply(&self.embeddings)
            .and_then(|x| x.apply(&self.embedding_norm))
            .map_err(numeric)?;
        for block in &self.blocks {
            checkpoint()?;
            let rope = if block.global {
                &self.global_rope
            } else {
                &self.local_rope
            };
            xs = block
                .attention(&xs, self.heads, rope, &mask)
                .map_err(numeric)?;
            checkpoint()?;
            xs = block.mlp(&xs).map_err(numeric)?;
        }
        checkpoint()?;
        let logit = (|| {
            xs.apply(&self.final_norm)?
                .mean(1)?
                .apply(&self.dense)?
                .gelu_erf()?
                .apply(&self.head_norm)?
                .apply(&self.classifier)?
                .reshape(())?
                .to_scalar::<f32>()
        })()
        .map_err(numeric)?;
        checkpoint()?;
        if logit.is_finite() {
            Ok(logit)
        } else {
            Err(ReadRefusal::Runtime)
        }
    }
}

impl Block {
    fn attention(
        &self,
        xs: &Tensor,
        heads: usize,
        rope: &Rotary,
        local: &Tensor,
    ) -> candle_core::Result<Tensor> {
        let (batch, seq, width) = xs.dims3()?;
        let head_width = width / heads;
        let normalized = match &self.attn_norm {
            Some(norm) => xs.apply(norm)?,
            None => xs.clone(),
        };
        let qkv = normalized
            .apply(&self.qkv)?
            .reshape((batch, seq, 3, heads, head_width))?
            .permute((2, 0, 3, 1, 4))?;
        let q = (rope.apply(&qkv.get(0)?)? * (head_width as f64).powf(-0.5))?;
        let k = rope.apply(&qkv.get(1)?)?;
        let scores = q.matmul(&k.transpose(D::Minus2, D::Minus1)?)?;
        let scores = if self.global {
            scores
        } else {
            scores.broadcast_add(local)?
        };
        let attention = candle_nn::ops::softmax(&scores, D::Minus1)?;
        let output = attention
            .matmul(&qkv.get(2)?.contiguous()?)?
            .transpose(1, 2)?
            .reshape((batch, seq, width))?
            .apply(&self.attention_output)?;
        xs + output
    }

    fn mlp(&self, xs: &Tensor) -> candle_core::Result<Tensor> {
        let gates = xs
            .apply(&self.mlp_norm)?
            .apply(&self.mlp_in)?
            .chunk(2, D::Minus1)?;
        let update = (&gates[0].gelu_erf()? * &gates[1])?.apply(&self.mlp_out)?;
        xs + update
    }
}

#[cfg(all(test, feature = "gte-model-tests"))]
mod tests {
    use super::*;
    use airk_core::workbench_scoring::{
        GTE_CONFIG, GTE_TOKENIZER, GTE_WEIGHTS, GteCatalog, raw_digest,
    };
    use serde::Deserialize;
    use std::{fs, path::PathBuf, time::Instant};

    #[test]
    fn gte_native_cpu_classifier_matches_all_publisher_logits() -> Result<()> {
        #[derive(Deserialize)]
        struct Oracle {
            scores_in_panel_order: [f64; 30],
        }
        #[derive(Deserialize)]
        struct Group {
            query: String,
            passages: [String; 3],
        }
        #[derive(Deserialize)]
        struct Position {
            ordinary_rank: usize,
        }
        #[derive(Deserialize)]
        struct Ranking {
            ranked: [Position; 3],
        }
        let oracle: Oracle = serde_json::from_slice(include_bytes!(
            "../../../fixtures/inference-reference/gte-panel-fp32.json"
        ))?;
        let groups: [Group; 10] = serde_json::from_slice(include_bytes!(
            "../../../fixtures/inference-reference/gte-inputs.json"
        ))?;
        let orders: [Ranking; 10] = serde_json::from_slice(include_bytes!(
            "../../../fixtures/inference-reference/gte-scores.json"
        ))?;
        let cache = PathBuf::from(
            std::env::var_os("AIRK_TEST_GTE_PAYLOAD")
                .ok_or_else(|| anyhow::anyhow!("missing gte test cache"))?,
        );
        let catalog = GteCatalog::decode(include_bytes!(
            "../../../scripts/workbench-scoring/gte-catalog.json"
        ))?;
        let mut assets = HashMap::new();
        for file in catalog.files {
            let data = fs::read(cache.join(&file.path))?;
            ensure!(
                data.len() as u64 == file.bytes && raw_digest(&data) == file.sha256,
                "gte test asset differs: {}",
                file.path
            );
            assets.insert(file.path, data);
        }
        let compiler = GteCompiler::from_verified(&assets[GTE_TOKENIZER])?;
        let start = Instant::now();
        let model = GteClassifier::from_verified(&assets[GTE_CONFIG], &assets[GTE_WEIGHTS])?;
        let load_ms = start.elapsed().as_millis();
        drop(assets);
        let mut worst = (0.0, 0);
        let mut mismatches = Vec::new();
        let mut logits = Vec::with_capacity(30);
        for (group, input) in groups.iter().enumerate() {
            let query = compiler.query(&input.query)?;
            let mut observed = Vec::with_capacity(3);
            for (at, passage) in input.passages.iter().enumerate() {
                let row = group * 3 + at;
                let pair = compiler.pair(&query, passage, GteRoute::Cpu)?;
                let logit = model
                    .forward(&pair.input_ids, || Ok(()))
                    .map_err(|r| anyhow::anyhow!("row {row}: {r:?}"))?;
                logits.push(logit);
                let error = (f64::from(logit) - oracle.scores_in_panel_order[row]).abs();
                if error > worst.0 {
                    worst = (error, row);
                }
                observed.push((at + 1, logit));
            }
            observed.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let order: Vec<_> = observed.iter().map(|entry| entry.0).collect();
            if order != orders[group].ranked.each_ref().map(|r| r.ordinary_rank) {
                mismatches.push(group);
            }
        }
        eprintln!(
            "gte classifier: load_ms={load_ms}, fp32_max_error={}, worst_row={}, mismatched_groups={mismatches:?}, logits={logits:?}",
            worst.0, worst.1
        );
        assert!(worst.0 <= 0.02);
        assert!(mismatches.is_empty());
        Ok(())
    }
}

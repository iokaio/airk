// SPDX-License-Identifier: Apache-2.0
use super::*;
struct Borrowed([u8; 16]);
impl ModelAssetSource for Borrowed {
    fn read_asset(&self, _name: ModelAssetName, _maximum: u64) -> Result<Vec<u8>> {
        anyhow::bail!("weight copy is forbidden in this fixture")
    }
    fn borrowed_asset(&self, _name: ModelAssetName, _maximum: u64) -> Result<Option<&[u8]>> {
        Ok(Some(&self.0))
    }
}
#[test]
fn borrowed_weights_stay_bounded_and_digest_checked_without_fallback_copy() -> Result<()> {
    let source = Borrowed([3; 16]);
    let digest = format!("{:x}", Sha256::digest(source.0));
    let bytes = verified_source_bytes(&source, ModelAssetName::ModelFp16Safetensors, 16, &digest)?;
    assert!(matches!(bytes, std::borrow::Cow::Borrowed(_)));
    assert!(
        verified_source_bytes(&source, ModelAssetName::ModelFp16Safetensors, 15, &digest).is_err()
    );
    assert!(
        verified_source_bytes(
            &Borrowed([4; 16]),
            ModelAssetName::ModelFp16Safetensors,
            16,
            &digest
        )
        .is_err()
    );
    Ok(())
}

#[test]
#[cfg(feature = "local-inference")]
fn materialization_widens_binary16_and_preserves_position_ids() -> Result<()> {
    use candle_core::{DType, Device};
    let mut header = serde_json::to_vec(&serde_json::json!({
        "embeddings.position_ids": {"dtype": "I64", "shape": [1, 512], "data_offsets": [0, 4096]},
        "weight": {"dtype": "F16", "shape": [2], "data_offsets": [4096, 4100]}
    }))?;
    header.resize(header.len().next_multiple_of(8), b' ');
    let mut bytes = (header.len() as u64).to_le_bytes().to_vec();
    bytes.extend(header);
    for i in 0..512_i64 {
        bytes.extend(((1_i64 << 55) + i).to_le_bytes());
    }
    bytes.extend([0, 0x3c, 0, 0xc1]);
    let tensors = materialize_fp32(&bytes)?;
    let weight = &tensors["weight"];
    assert!(matches!(weight.device(), Device::Cpu));
    assert_eq!(weight.dtype(), DType::F32);
    assert_eq!(weight.to_vec1::<f32>()?, [1.0, -2.5]);
    let positions = &tensors["embeddings.position_ids"];
    assert_eq!(positions.dtype(), DType::I64);
    assert_eq!(positions.to_vec2::<i64>()?[0][511], (1_i64 << 55) + 511);
    bytes.pop();
    assert!(materialize_fp32(&bytes).is_err());
    Ok(())
}

#[test]
fn remote_transport_counts_overlapping_token_and_byte_truncation_once() -> Result<()> {
    let both = "b".repeat(MAX_INPUT_BYTES + 20);
    let unicode = format!("{}é", "u".repeat(MAX_INPUT_BYTES - 1));
    let inputs = ["tokens", &both, &unicode, "short"];
    let (rows, execution) = remote_minilm_batch(&inputs, |bounded| {
        assert!(bounded.iter().all(|text| text.len() <= MAX_INPUT_BYTES));
        let token_truncations = bounded
            .iter()
            .filter(|text| **text == "tokens" || text.starts_with('b'))
            .count();
        Ok((
            bounded.iter().map(|text| text.len()).collect(),
            EmbeddingCacheStats {
                actual_forwards: bounded.len() as u64,
                truncated_inputs: token_truncations as u64,
                workers: bounded.len(),
                ..Default::default()
            },
        ))
    })?;
    assert_eq!(rows, [6, MAX_INPUT_BYTES, MAX_INPUT_BYTES - 1, 5]);
    assert_eq!(execution.actual_forwards, 4);
    assert_eq!(execution.truncated_inputs, 3);
    assert_eq!(execution.workers, 2);
    Ok(())
}

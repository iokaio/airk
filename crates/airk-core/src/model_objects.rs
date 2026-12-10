// SPDX-License-Identifier: Apache-2.0
//! Neutral references to collection-owned, user-provisioned model assets.
use crate::identity::Sha256Digest;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_MODEL_OBJECT_SET_BYTES: usize = 16_384;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ModelAssetName {
    #[serde(rename = "model.json")]
    ModelJson,
    #[serde(rename = "vocabulary.json")]
    VocabularyJson,
    #[serde(rename = "model.fp16.safetensors")]
    ModelFp16Safetensors,
    #[serde(rename = "config.json")]
    ConfigJson,
    #[serde(rename = "tokenizer.json")]
    TokenizerJson,
    #[serde(rename = "LICENSE")]
    License,
}
impl ModelAssetName {
    pub fn filename(self) -> &'static str {
        match self {
            Self::ModelJson => "model.json",
            Self::VocabularyJson => "vocabulary.json",
            Self::ModelFp16Safetensors => "model.fp16.safetensors",
            Self::ConfigJson => "config.json",
            Self::TokenizerJson => "tokenizer.json",
            Self::License => "LICENSE",
        }
    }
    pub fn maximum_bytes(self) -> u64 {
        match self {
            Self::ModelJson | Self::ConfigJson => 16_384,
            Self::VocabularyJson | Self::ModelFp16Safetensors => 268_435_456,
            Self::TokenizerJson => 4_194_304,
            Self::License => 65_536,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelObjectRef {
    pub sha256: Sha256Digest,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelObjectSet {
    pub version: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub engine_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<SharedModelRef>,
    pub pipeline_digest: Sha256Digest,
    pub legacy_identity: String,
    pub assets: BTreeMap<ModelAssetName, ModelObjectRef>,
}
/// Content/owner identity only. Native adapters supply the trusted store root;
/// project configuration cannot choose an arbitrary filesystem model location.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedModelRef {
    pub owner: Sha256Digest,
    pub set: Sha256Digest,
}
impl ModelObjectSet {
    pub fn local_set(&self) -> Self {
        let mut set = self.clone();
        set.shared = None;
        set
    }
    pub fn shared_with(&self, owner: Sha256Digest) -> Result<Self> {
        let mut set = self.local_set();
        let digest = Sha256Digest::from_bytes(Sha256::digest(set.canonical_bytes()?).into());
        set.shared = Some(SharedModelRef { owner, set: digest });
        set.validate()?;
        Ok(set)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(self.version, 1 | 2),
            "unsupported model object set"
        );
        self.legacy_identity.parse::<Sha256Digest>()?;
        if let Some(shared) = &self.shared {
            ensure!(
                shared.owner != Sha256Digest::from_bytes([0; 32])
                    && shared.set
                        == Sha256Digest::from_bytes(
                            Sha256::digest(self.local_set().canonical_bytes()?).into()
                        ),
                "shared model reference owner or content mismatch"
            );
        }
        let names: BTreeSet<_> = self.assets.keys().copied().collect();
        ensure!(
            (names == BTreeSet::from([ModelAssetName::ModelJson, ModelAssetName::VocabularyJson])
                && ((self.version == 1 && self.engine_id.is_empty())
                    || (self.version == 2 && self.engine_id == crate::embedding::WORD_ENGINE_ID)))
                || (self.version == 2
                    && self.engine_id == crate::embedding::CANDLE_ENGINE_ID
                    && names
                        == BTreeSet::from([
                            ModelAssetName::ModelJson,
                            ModelAssetName::ModelFp16Safetensors,
                            ModelAssetName::ConfigJson,
                            ModelAssetName::TokenizerJson,
                            ModelAssetName::License
                        ])),
            "model asset set is incomplete or unsupported"
        );
        let mut lengths = BTreeMap::new();
        for (name, reference) in &self.assets {
            ensure!(
                reference.bytes > 0 && reference.bytes <= name.maximum_bytes(),
                "model asset size exceeds limit"
            );
            if let Some(prior) = lengths.insert(reference.sha256, reference.bytes) {
                ensure!(prior == reference.bytes, "conflicting model object lengths");
            }
        }
        Ok(())
    }
    pub fn canonical_bytes(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let bytes = serde_json::to_vec(self)?;
        ensure!(
            bytes.len() <= MAX_MODEL_OBJECT_SET_BYTES,
            "model object set exceeds byte limit"
        );
        Ok(bytes)
    }
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_MODEL_OBJECT_SET_BYTES,
            "model object set exceeds byte limit"
        );
        let value: Self = serde_json::from_slice(bytes)?;
        ensure!(
            value.canonical_bytes()? == bytes,
            "noncanonical model object set"
        );
        Ok(value)
    }
}

/// A pre-marker reference can identify an indexed revision without opening a retired weight.
#[derive(Clone, Debug)]
pub struct PreviousModelSet {
    pub pipeline_digest: Sha256Digest,
    pub shared: Option<SharedModelRef>,
    pub manifest: ModelObjectRef,
    pub weights: ModelObjectRef,
    pub tokenizer: ModelObjectRef,
    pub license: ModelObjectRef,
}

pub enum RecordedModelSet {
    Current(ModelObjectSet),
    Previous(PreviousModelSet),
}

impl RecordedModelSet {
    /// Stored collection metadata is canonical. Saved settings use ordinary JSON key order.
    pub fn decode(bytes: &[u8], canonical: bool) -> Result<Self> {
        ensure!(
            bytes.len() <= MAX_MODEL_OBJECT_SET_BYTES,
            "oversized model object set"
        );
        #[derive(Deserialize)]
        struct Header {
            version: u32,
            assets: BTreeMap<String, ModelObjectRef>,
        }
        let header: Header = serde_json::from_slice(bytes)?;
        if header.version != 1 || header.assets.contains_key("vocabulary.json") {
            let set: ModelObjectSet = serde_json::from_slice(bytes)?;
            let bound = set.canonical_bytes()?;
            ensure!(
                !canonical || bound == bytes,
                "noncanonical model object set"
            );
            return Ok(Self::Current(set));
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Prior {
            version: u32,
            shared: Option<SharedModelRef>,
            pipeline_digest: Sha256Digest,
            legacy_identity: Sha256Digest,
            assets: BTreeMap<String, ModelObjectRef>,
        }
        let mut prior: Prior = serde_json::from_slice(bytes)?;
        ensure!(prior.assets.len() == 4, "incomplete predecessor model set");
        let mut remove = |name: &str| {
            prior
                .assets
                .remove(name)
                .ok_or_else(|| anyhow::anyhow!("predecessor model asset missing: {name}"))
        };
        let manifest = remove("model.json")?;
        let tokenizer = remove("tokenizer.json")?;
        let license = remove("LICENSE")?;
        let (payload_name, weights) = prior.assets.pop_first().expect("four distinct assets");
        ensure!(
            payload_name.starts_with("model.")
                && payload_name.len() <= 64
                && payload_name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.')
                && !payload_name.contains("..")
                && serde_json::from_value::<ModelAssetName>(payload_name.clone().into()).is_err(),
            "invalid predecessor weight reference"
        );

        // Version 1 serialized the asset map in enum declaration order.
        let assets = [
            ("model.json", &manifest, 16_384u64),
            (&payload_name, &weights, 268_435_456),
            ("tokenizer.json", &tokenizer, 4_194_304),
            ("LICENSE", &license, 65_536),
        ];
        let mut lengths = BTreeMap::new();
        for (_, reference, maximum) in &assets {
            ensure!(
                (1..=*maximum).contains(&reference.bytes),
                "invalid predecessor asset length"
            );
            if let Some(previous) = lengths.insert(reference.sha256, reference.bytes) {
                ensure!(
                    previous == reference.bytes,
                    "conflicting predecessor asset lengths"
                );
            }
        }
        struct OrderedAssets<'a>(&'a [(&'a str, &'a ModelObjectRef, u64)]);
        impl Serialize for OrderedAssets<'_> {
            fn serialize<S: serde::Serializer>(
                &self,
                serializer: S,
            ) -> std::result::Result<S::Ok, S::Error> {
                use serde::ser::SerializeMap;
                let mut map = serializer.serialize_map(Some(self.0.len()))?;
                for (name, reference, _) in self.0 {
                    map.serialize_entry(name, reference)?;
                }
                map.end()
            }
        }
        #[derive(Serialize)]
        struct Seal<'a> {
            version: u32,
            #[serde(skip_serializing_if = "Option::is_none")]
            shared: Option<&'a SharedModelRef>,
            pipeline_digest: Sha256Digest,
            legacy_identity: Sha256Digest,
            assets: OrderedAssets<'a>,
        }
        let mut seal = Seal {
            version: prior.version,
            shared: None,
            pipeline_digest: prior.pipeline_digest,
            legacy_identity: prior.legacy_identity,
            assets: OrderedAssets(&assets),
        };
        if let Some(shared) = &prior.shared {
            ensure!(
                shared.owner != Sha256Digest::from_bytes([0; 32])
                    && shared.set
                        == Sha256Digest::from_bytes(
                            Sha256::digest(serde_json::to_vec(&seal)?).into()
                        ),
                "invalid predecessor shared model seal"
            );
            seal.shared = Some(shared);
        }
        ensure!(
            !canonical || serde_json::to_vec(&seal)? == bytes,
            "noncanonical predecessor model set"
        );
        Ok(Self::Previous(PreviousModelSet {
            pipeline_digest: prior.pipeline_digest,
            shared: prior.shared,
            manifest,
            weights,
            tokenizer,
            license,
        }))
    }
}

/// Implementations verify bytes before returning them. They never fetch assets.
pub trait ModelAssetSource {
    fn read_asset(&self, name: ModelAssetName, maximum: u64) -> Result<Vec<u8>>;
    /// Executable-owned immutable bytes may be borrowed without allocating a
    /// second graph buffer. Consumers still enforce exact bounds and digests.
    fn borrowed_asset(&self, _name: ModelAssetName, _maximum: u64) -> Result<Option<&[u8]>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn original() -> ModelObjectSet {
        ModelObjectSet {
            version: 1,
            engine_id: String::new(),
            shared: None,
            pipeline_digest: Sha256Digest::from_bytes([3; 32]),
            legacy_identity: Sha256Digest::from_bytes([4; 32]).to_string(),
            assets: BTreeMap::from([
                (
                    ModelAssetName::ModelJson,
                    ModelObjectRef {
                        sha256: Sha256Digest::from_bytes([1; 32]),
                        bytes: 12,
                    },
                ),
                (
                    ModelAssetName::VocabularyJson,
                    ModelObjectRef {
                        sha256: Sha256Digest::from_bytes([2; 32]),
                        bytes: 24,
                    },
                ),
            ]),
        }
    }
    #[test]
    fn bounded_exact_asset_sets_roundtrip_and_reject_unknown_names() -> Result<()> {
        let set = original();
        assert_eq!(ModelObjectSet::from_bytes(&set.canonical_bytes()?)?, set);
        let mut invalid = set.clone();
        invalid.assets.remove(&ModelAssetName::VocabularyJson);
        assert!(invalid.validate().is_err());
        let mut invalid = set.clone();
        invalid
            .assets
            .get_mut(&ModelAssetName::ModelJson)
            .unwrap()
            .bytes = 16_385;
        assert!(invalid.validate().is_err());
        let mut bytes = set.canonical_bytes()?;
        bytes.push(b' ');
        assert!(ModelObjectSet::from_bytes(&bytes).is_err());
        assert!(serde_json::from_str::<ModelAssetName>("\"../model.json\"").is_err());
        Ok(())
    }
    #[test]
    fn model_engine_marker_is_required_for_new_sets() -> Result<()> {
        let retained = original();
        let mut current = retained.clone();
        current.version = 2;
        assert!(current.validate().is_err());
        current.engine_id = crate::embedding::WORD_ENGINE_ID.into();
        let bytes = current.canonical_bytes()?;
        assert_eq!(ModelObjectSet::from_bytes(&bytes)?, current);
        assert!(
            matches!(RecordedModelSet::decode(&retained.canonical_bytes()?, true)?,
            RecordedModelSet::Current(prior) if prior == retained)
        );
        current.assets.remove(&ModelAssetName::VocabularyJson);
        let reference = current.assets[&ModelAssetName::ModelJson].clone();
        for name in [
            ModelAssetName::ConfigJson,
            ModelAssetName::ModelFp16Safetensors,
            ModelAssetName::TokenizerJson,
            ModelAssetName::License,
        ] {
            current.assets.insert(name, reference.clone());
        }
        assert!(current.validate().is_err());
        current.engine_id = crate::embedding::CANDLE_ENGINE_ID.into();
        assert_eq!(
            ModelObjectSet::from_bytes(&current.canonical_bytes()?)?,
            current
        );
        current.version = 1;
        assert!(current.validate().is_err());
        Ok(())
    }
    #[test]
    fn shared_model_reference_binds_exact_assets_and_has_no_filesystem_location() -> Result<()> {
        let local = original();
        assert!(serde_json::to_value(&local)?.get("shared").is_none());
        let shared = local.shared_with(Sha256Digest::from_bytes([7; 32]))?;
        assert_eq!(shared.local_set(), local);
        assert_eq!(
            ModelObjectSet::from_bytes(&shared.canonical_bytes()?)?,
            shared
        );
        let mut changed = shared.clone();
        changed
            .assets
            .get_mut(&ModelAssetName::ModelJson)
            .unwrap()
            .bytes += 1;
        assert!(changed.validate().is_err());
        changed = shared;
        changed.shared.as_mut().unwrap().set = Sha256Digest::from_bytes([8; 32]);
        assert!(changed.validate().is_err());
        assert!(
            local
                .shared_with(Sha256Digest::from_bytes([0; 32]))
                .is_err()
        );
        Ok(())
    }
}

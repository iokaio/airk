// SPDX-License-Identifier: Apache-2.0
//! Read-only native format preflight, shared by draft review and preparation.
#[cfg(any(unix, windows))]
use super::IndexSetupReceipt;
use super::IndexSetupRequest;
use airk_core::{
    catalog_management::catalog_operation_id,
    generated_files::GeneratedFilesDefault,
    identity::{Incarnation, Sha256Digest, framed_digest},
};
use anyhow::{Context, Result};
use std::{collections::BTreeMap, path::Path};

pub(crate) struct Metadata {
    pub(crate) owner: Vec<u8>,
    pub(crate) files: Vec<(&'static str, Vec<u8>)>,
    pub(crate) roots: Vec<u8>,
    /// A new index leaves generated files out. An index of an earlier version
    /// that is adopted gets only suggestions, and one that moves keeps what it
    /// had.
    generated_files: Option<Vec<u8>>,
    pub(crate) slot: String,
    pub(crate) configuration: Sha256Digest,
}
impl Metadata {
    #[cfg(any(unix, windows))]
    pub(crate) fn new(control: &Path, receipt: &IndexSetupReceipt) -> Result<Self> {
        receipt.validate()?;
        let mut metadata = Self::from_request(control, &receipt.request)?;
        if receipt.legacy_adoption.is_some() {
            metadata.generated_files = None;
        }
        if let Some(default) = receipt
            .generated_files
            .as_ref()
            .and_then(|moved| moved.default)
        {
            metadata.generated_files = Some(default.bytes()?);
        }
        Ok(metadata)
    }
    pub(crate) fn from_request(control: &Path, request: &IndexSetupRequest) -> Result<Self> {
        Self::format_request(control, request, false)
    }
    pub(super) fn format_request(
        control: &Path,
        request: &IndexSetupRequest,
        saved: bool,
    ) -> Result<Self> {
        request.validate()?;
        let aliases = request
            .sources
            .iter()
            .flat_map(|source| {
                source
                    .aliases
                    .iter()
                    .map(|alias| (alias.clone(), source.canonical_path.clone()))
            })
            .collect::<BTreeMap<_, _>>();
        let source = Path::new(&request.registration.root);
        let data = Path::new(&request.registration.data_root);
        if !saved {
            crate::roots::validate_planned_sources(source, data, &aliases)?;
        }
        let slot: Incarnation = catalog_operation_id(request.caller, &request.key)?;
        let owner =
            crate::service::data_scope::initial_owner_bytes(data, control, request.key.namespace)?;
        let files = crate::service::collection::initial_setup_metadata(
            data,
            &request.registration.root,
            &request.registration.collection,
            slot,
        )?;
        let roots = if saved {
            crate::roots::RootConfig::initial_saved_adoption_bytes(
                &request.registration.root,
                &aliases,
            )?
        } else {
            crate::roots::RootConfig::initial_setup_bytes(source, data, &aliases)?
        };
        let configuration = framed_digest(
            b"airk/catalog-source-configuration/1",
            &[
                request.registration.root.as_bytes(),
                &serde_json::to_vec(&aliases)?,
            ],
        );
        let metadata = Self {
            owner,
            files,
            roots,
            // The request of a move does not say what the index has.
            generated_files: (!saved && request.moves.is_none())
                .then(|| GeneratedFilesDefault::ON.bytes())
                .transpose()?,
            slot: slot.to_string(),
            configuration,
        };
        metadata.encoded_bytes()?;
        Ok(metadata)
    }
    pub(crate) fn collection_files(&self) -> Vec<(&str, &[u8])> {
        self.files
            .iter()
            .map(|(name, bytes)| (*name, bytes.as_slice()))
            .collect()
    }
    /// The settings beside the published data.
    pub(crate) fn slot_files(&self) -> Vec<(&str, &[u8])> {
        let mut files = vec![("roots.json", self.roots.as_slice())];
        if let Some(bytes) = &self.generated_files {
            files.push((GeneratedFilesDefault::FILE, bytes));
        }
        files
    }
    pub(crate) fn digest(&self, request: &IndexSetupRequest) -> Result<Sha256Digest> {
        Ok(framed_digest(
            b"airk/catalog-native-setup-encodings/1",
            &[&serde_json::to_vec(&(
                request.identity()?,
                &self.owner,
                &self.files,
                self.slot_files(),
                &self.slot,
                self.configuration,
                self.encoded_bytes()?,
            ))?],
        ))
    }
    pub(crate) fn collection_bytes(&self) -> Result<u64> {
        self.collection_files()
            .into_iter()
            .chain(self.slot_files())
            .map(|(_, bytes)| bytes.len() as u64)
            .try_fold(0_u64, |total, bytes| {
                total
                    .checked_add(bytes)
                    .context("setup metadata byte budget overflow")
            })
    }
    pub(crate) fn encoded_bytes(&self) -> Result<u64> {
        self.collection_bytes()?
            .checked_add(self.owner.len() as u64)
            .context("setup metadata byte budget overflow")
    }
}

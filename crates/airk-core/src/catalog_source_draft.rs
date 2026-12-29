// SPDX-License-Identifier: Apache-2.0
//! Public source-mutation selectors and complete native reviews. Selectors carry
//! no claimed filesystem/configuration proof or native executable identity.
use crate::{
    catalog_management::{
        CatalogOperation, CatalogPreview, CatalogRequest, MAX_PAGE_BYTES, MAX_PREVIEW_BYTES,
    },
    generated_files::{GeneratedFilesRefused, KeptFolders, MAX_KEPT},
    identity::Sha256Digest,
    index_catalog::{
        CatalogRevision, DenyId, IndexId, MAX_ATOMS, PathScope, ScopeAtom, SourceRootId,
        encoded_size, unique_bounded,
    },
    service_records::RequestKey,
    source_policy::validate_root_path,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceMutationSelection {
    AddRoot {
        alias: String,
        path: String,
    },
    RemoveRoot {
        alias: String,
    },
    TrimPath {
        source_root_id: SourceRootId,
        kind: PathScope,
        path: String,
    },
    UnblockPath {
        rule_id: DenyId,
    },
    /// Take back folders that AIRK left out for their size, leave these paths
    /// out instead and refresh the index, in one step.
    ReplaceSizeExclusions {
        removed: Vec<DenyId>,
        added: Vec<ScopeAtom>,
    },
    /// What the user chooses about generated files, which replaces the earlier
    /// choice as a whole. Size exclusions that meet a kept folder are taken back,
    /// and the refresh of the index is part of it.
    ChooseGeneratedFiles {
        on: bool,
        kept: Vec<KeptFolders>,
    },
    /// Explicit user retirement only. Confirmed-missing observations use a
    /// separate native event path and cannot be asserted by this public input.
    RetireIndex,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceMutationDraftSelection {
    pub key: RequestKey,
    pub expected_catalog_revision: CatalogRevision,
    pub index_id: IndexId,
    pub change: SourceMutationSelection,
}
impl SourceMutationDraftSelection {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.key.epoch <= i64::MAX as u64,
            "invalid source draft request epoch"
        );
        let alias = match &self.change {
            SourceMutationSelection::AddRoot { alias, path } => {
                validate_root_path(path)?;
                ensure!(
                    path.len() <= 4096 && !path.chars().any(char::is_control),
                    "invalid source draft path"
                );
                Some(alias)
            }
            SourceMutationSelection::RemoveRoot { alias } => Some(alias),
            SourceMutationSelection::TrimPath {
                source_root_id,
                kind,
                path,
            } => {
                ScopeAtom {
                    source_root_id: *source_root_id,
                    kind: *kind,
                    path: path.clone(),
                }
                .validate()?;
                None
            }
            SourceMutationSelection::ReplaceSizeExclusions { removed, added } => {
                ensure!(
                    !removed.is_empty() && !added.is_empty(),
                    "a replacement names what it takes back and what it leaves out"
                );
                unique_bounded(removed, MAX_ATOMS)?;
                unique_bounded(added, MAX_ATOMS)?;
                added.iter().try_for_each(ScopeAtom::validate)?;
                None
            }
            SourceMutationSelection::ChooseGeneratedFiles { kept, .. } => {
                ensure!(
                    kept.len() <= MAX_KEPT && encoded_size(kept, MAX_PAGE_BYTES / 2).is_ok(),
                    GeneratedFilesRefused::TooManyPlaces
                );
                None
            }
            SourceMutationSelection::UnblockPath { .. } | SourceMutationSelection::RetireIndex => {
                None
            }
        };
        if let Some(alias) = alias {
            ensure!(
                !alias.is_empty()
                    && alias.len() <= 64
                    && alias
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b)),
                "invalid source draft alias"
            );
        }
        encoded_size(self, MAX_PAGE_BYTES)?;
        Ok(())
    }
}
/// Whether the exclusion of a folder can follow it to another name or place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FolderTracking {
    Tracked,
    /// No folder lies at the path yet.
    NotThere,
    /// The drive does not say when the folder was created.
    NoCreationTime,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceMutationDraft {
    pub request: CatalogRequest,
    pub preview: CatalogPreview,
    pub preview_digest: Sha256Digest,
}
impl SourceMutationDraft {
    pub fn validate(&self) -> Result<()> {
        self.request.validate()?;
        ensure!(
            matches!(
                self.request.operation,
                CatalogOperation::BeginIndexSourceChange { .. }
                    | CatalogOperation::ChangeIndexPolicy { .. }
                    | CatalogOperation::RetireIndex { .. }
            ),
            "source draft requires a root change, policy change or index retirement"
        );
        ensure!(
            self.preview.request_digest == self.request.identity()?
                && self.preview.operation == self.request.operation
                && self.preview.catalog_revision == self.request.expected_catalog_revision
                && self.preview.next_revision == self.request.expected_catalog_revision.next()?
                && self.preview.authority_fence_required
                && self.preview.file_data_changes == self.request.operation.changes_derived_files()
                && self.preview.identity()? == self.preview_digest,
            "source draft review identity changed"
        );
        // A change of size exclusions names each folder in the change and in the
        // whole policy, and the review repeats both.
        let most = match &self.request.operation {
            CatalogOperation::ChangeIndexPolicy { change, .. } if change.refreshes() => {
                MAX_PREVIEW_BYTES
            }
            _ => MAX_PAGE_BYTES,
        };
        encoded_size(self, most)?;
        Ok(())
    }
}

#[cfg(test)]
mod policy_selection_tests {
    use super::*;
    use crate::{generated_files::FolderPlace, identity::Incarnation};

    #[test]
    fn a_choice_about_generated_files_has_its_own_form_and_says_what_is_too_much() -> Result<()> {
        let identity = Incarnation::from_bytes([71; 16]);
        let root = SourceRootId::from_identity(identity);
        let id = String::from(root);
        let encoded = serde_json::json!({"operation": "choose_generated_files", "on": true, "kept": [
            {"root": id, "path": "logs"}, {"root": id, "parent": "runs", "name": "logs"},
        ]});
        let change: SourceMutationSelection = serde_json::from_value(encoded.clone())?;
        assert_eq!(serde_json::to_value(&change)?, encoded);
        let mut selection = SourceMutationDraftSelection {
            key: RequestKey {
                namespace: identity,
                epoch: 1,
                nonce: identity,
            },
            expected_catalog_revision: CatalogRevision::INITIAL,
            index_id: IndexId::from_identity(identity),
            change,
        };
        selection.validate()?;
        for (places, length, fits) in [(64, 100, true), (65, 1, false), (64, 4_000, false)] {
            let kept = (0..places).map(|at| {
                let name = format!("{at:02}{}", "x".repeat(length));
                FolderPlace::folder(name).in_root(root)
            });
            selection.change = SourceMutationSelection::ChooseGeneratedFiles {
                on: true,
                kept: kept.collect(),
            };
            let refused = selection.validate().err();
            let refused = refused.map(|error| error.downcast::<GeneratedFilesRefused>());
            let refused = refused.transpose()?;
            let expected = (!fits).then_some(GeneratedFilesRefused::TooManyPlaces);
            assert_eq!(refused, expected, "{places} {length}");
        }
        Ok(())
    }

    #[test]
    fn trim_selection_is_root_relative_and_full_root_requires_subtree() -> Result<()> {
        let identity = Incarnation::from_bytes([71; 16]);
        let source = SourceRootId::from_identity(identity);
        let mut selection = SourceMutationDraftSelection {
            key: RequestKey {
                namespace: identity,
                epoch: 1,
                nonce: identity,
            },
            expected_catalog_revision: CatalogRevision::INITIAL,
            index_id: IndexId::from_identity(identity),
            change: SourceMutationSelection::TrimPath {
                source_root_id: source,
                kind: PathScope::Subtree,
                path: String::new(),
            },
        };
        selection.validate()?;
        selection.change = SourceMutationSelection::TrimPath {
            source_root_id: source,
            kind: PathScope::Exact,
            path: String::new(),
        };
        assert!(selection.validate().is_err());
        for path in [
            "../private",
            "private/../other",
            "/private",
            "private\\other",
            "private//other",
        ] {
            selection.change = SourceMutationSelection::TrimPath {
                source_root_id: source,
                kind: PathScope::Subtree,
                path: path.into(),
            };
            assert!(selection.validate().is_err(), "{path}");
        }
        Ok(())
    }
}

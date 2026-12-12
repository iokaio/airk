// SPDX-License-Identifier: Apache-2.0
//! Partial-scope transfer carries only the admitted locator metadata.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CitationOmission {
    OutsideScope,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum OmittedCitation {
    Admitted {
        ordinal: usize,
        locator: PortableLocator,
    },
    Withheld {
        ordinal: usize,
        reason: CitationOmission,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OmittedItem {
    pub origin_scope: Sha256Digest,
    pub kind: Kind,
    pub class: RecordClass,
    pub id: WorkbenchId,
    pub citations: Vec<OmittedCitation>,
}

impl OmittedItem {
    pub fn key(&self) -> Key {
        Key {
            origin_scope: self.origin_scope,
            kind: self.kind,
            id: self.id,
        }
    }

    pub(super) fn mark_used(
        &self,
        used: &mut BTreeMap<Sha256Digest, BTreeSet<Sha256Digest>>,
    ) -> Checked<()> {
        let limit = match (self.kind, self.class) {
            (Kind::Record, RecordClass::ReviewNote) => MAX_CITATIONS,
            (Kind::TrailEvent, RecordClass::Activity) => 1,
            _ => return Err(Refusal::BundleMalformed),
        };
        encoded_size(self, self.kind.limit()).map_err(|_| Refusal::BundleLimit)?;
        require(self.citations.len() <= limit, Refusal::BundleLimit)?;
        require(
            self.citations
                .iter()
                .any(|citation| matches!(citation, OmittedCitation::Withheld { .. })),
            Refusal::BundleMalformed,
        )?;
        used.entry(self.origin_scope).or_default();
        for (position, citation) in self.citations.iter().enumerate() {
            let ordinal = match citation {
                OmittedCitation::Admitted { ordinal, locator } => {
                    require(
                        crate::index_catalog::relative_path(&locator.source_relative_path, false)
                            .is_ok()
                            && !locator.source_relative_path.chars().any(char::is_control)
                            && locator
                                .lines
                                .is_none_or(|lines| lines.first > 0 && lines.last >= lines.first),
                        Refusal::BundleMalformed,
                    )?;
                    let origin = locator.origin_scope.ok_or(Refusal::BundleMalformed)?;
                    used.entry(origin).or_default().insert(locator.root_scope);
                    *ordinal
                }
                OmittedCitation::Withheld { ordinal, .. } => *ordinal,
            };
            require(ordinal == position, Refusal::BundleMalformed)?;
        }
        Ok(())
    }
}

pub(super) fn mark_used(
    used: &mut BTreeMap<Sha256Digest, BTreeSet<Sha256Digest>>,
    owner: Sha256Digest,
    locators: &[PortableLocator],
) {
    used.entry(owner).or_default();
    for locator in locators {
        used.entry(locator.origin(owner))
            .or_default()
            .insert(locator.root_scope);
    }
}

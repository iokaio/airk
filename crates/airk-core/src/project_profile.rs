// SPDX-License-Identifier: Apache-2.0
//! Structured project claims and the citations that support them.
//!
//! A claim says how well it is supported. That is separate from how its facts
//! were extracted, whether the index is current and whether a cited source
//! still matches. Text from an indexed file is data in every field here.
use crate::{
    DocumentLocation,
    evidence_report::{EvidenceCitation, StrictLocator, original_locator},
    location_selection::Location,
};
use anyhow::ensure;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::num::NonZeroU32;

/// Names, values and written references, in bytes.
pub const MAX_CLAIM_TEXT: usize = 1_024;

/// One section of an overview.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileFocus {
    Locations,
    Stack,
    Components,
    Interfaces,
    Dependencies,
    Deployment,
    Tests,
    Guidance,
    Requirements,
}

/// One kind of relationship that a change map can follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipFocus {
    Callers,
    Callees,
    Tests,
    Contracts,
    Consumers,
    Trace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectKind {
    Folder,
    Repository,
    /// An ordinary directory or document collection, offered for navigation.
    Directory,
    Component,
    File,
    Symbol,
    /// A heading, slide, table or cell. Its `location` says which.
    DocumentPart,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Subject {
    pub kind: SubjectKind,
    pub at: Location,
    /// The original locator, which keeps two subjects in one file apart.
    #[serde(
        default,
        deserialize_with = "locator",
        skip_serializing_if = "Option::is_none"
    )]
    pub location: Option<DocumentLocation>,
    #[serde(deserialize_with = "text")]
    pub name: String,
}

/// How well a claim is supported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimBasis {
    /// A saved source states or does it directly.
    Observed,
    /// A document defines it.
    Documented,
    /// A rule derived it from cited evidence.
    Inferred,
    /// The evidence does not establish it. The claim's gaps say why.
    Unknown,
}

/// The recognition rule that produced a claim. A new version invalidates
/// anything derived by the old one.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleRef {
    #[serde(deserialize_with = "rule_id")]
    pub id: String,
    pub version: NonZeroU32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Property {
    Language,
    Framework,
    Sdk,
    DeclaredVersion,
    ResolvedVersion,
    EntryPoint,
    BuildTarget,
    TestCommand,
    Prerequisite,
    GuidanceStatus,
    RequirementId,
}

/// Directed from the claim's subject to its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Contains,
    DependsOn,
    References,
    Imports,
    Calls,
    Declares,
    Produces,
    Consumes,
    Mentions,
    Tests,
    Documents,
    Supersedes,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub enum RelationTarget {
    Resolved {
        subject: Subject,
    },
    /// The source names something AIRK could not settle on one subject.
    Unresolved {
        #[serde(deserialize_with = "text")]
        written: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        candidates: Vec<Subject>,
    },
    /// The target lies outside the selection, so nothing about it is named.
    OutsideSelection {},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Statement {
    Property {
        property: Property,
        #[serde(deserialize_with = "text")]
        value: String,
    },
    Relation {
        relation: Relation,
        target: RelationTarget,
        /// The written condition on a conditional or dynamic relationship.
        #[serde(
            default,
            deserialize_with = "some_text",
            skip_serializing_if = "Option::is_none"
        )]
        condition: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaimGap {
    NoSupportingEvidence,
    Conflicting,
    Ambiguous,
    OutsideSelection,
    UnsupportedFormat,
    Budget,
}

/// One statement about one subject. Every basis except `Unknown` cites at least
/// one source, and `Unknown` gives at least one gap.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "UncheckedClaim")]
pub struct Claim {
    pub subject: Subject,
    pub statement: Statement,
    pub basis: ClaimBasis,
    pub rule: RuleRef,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub citations: Vec<EvidenceCitation>,
    /// Sources that disagree with the statement.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub counterevidence: Vec<EvidenceCitation>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<ClaimGap>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedClaim {
    subject: Subject,
    statement: Statement,
    basis: ClaimBasis,
    rule: RuleRef,
    #[serde(default)]
    citations: Vec<EvidenceCitation>,
    #[serde(default)]
    counterevidence: Vec<EvidenceCitation>,
    #[serde(default)]
    gaps: Vec<ClaimGap>,
}

impl TryFrom<UncheckedClaim> for Claim {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedClaim) -> anyhow::Result<Self> {
        let supported = match value.basis {
            ClaimBasis::Unknown => !value.gaps.is_empty(),
            ClaimBasis::Observed | ClaimBasis::Documented | ClaimBasis::Inferred => {
                !value.citations.is_empty()
            }
        };
        ensure!(supported, "a claim does not show what its basis requires");
        Ok(Self {
            subject: value.subject,
            statement: value.statement,
            basis: value.basis,
            rule: value.rule,
            citations: value.citations,
            counterevidence: value.counterevidence,
            gaps: value.gaps,
        })
    }
}

fn locator<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<DocumentLocation>, D::Error> {
    let location = StrictLocator::deserialize(deserializer)?;
    original_locator(&location, None).map_err(D::Error::custom)?;
    Ok(Some(location))
}

fn text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = String::deserialize(deserializer)?;
    if value.trim().is_empty() || value.len() > MAX_CLAIM_TEXT {
        return Err(D::Error::custom("claim text must contain 1..1024 bytes"));
    }
    Ok(value)
}

fn some_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    text(deserializer).map(Some)
}

fn rule_id<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = String::deserialize(deserializer)?;
    let legal =
        |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte);
    if value.is_empty() || value.len() > 64 || !value.bytes().all(legal) {
        return Err(D::Error::custom("invalid rule identity"));
    }
    Ok(value)
}

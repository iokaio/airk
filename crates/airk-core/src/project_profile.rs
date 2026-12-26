// SPDX-License-Identifier: Apache-2.0
//! Structured project claims and the citations that support them.
//!
//! A claim says how well it is supported. That is separate from how its facts
//! were extracted, whether the index is current and whether a cited source
//! still matches. Text from an indexed file is data in every field here.
use crate::{
    DocumentLocation,
    evidence_report::{EvidenceCitation, StrictLocator, original_locator},
    index_catalog::unique_bounded,
    location_selection::{Location, LocationSelector},
    result_page::ResultTotal,
    verification::SourceCheckState,
};
use anyhow::ensure;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::num::NonZeroU32;

/// Names, values and written references, in bytes.
pub const MAX_CLAIM_TEXT: usize = 1_024;

/// The overview operation and its reply shape. Its rules' versions are bound
/// beside it into every page token, so a new rule version ends old pages.
pub const PROFILE_SCHEMA: &str = "airk.profile/1";
/// Compact bytes of one briefing's `data`, citations and gaps included and the
/// envelope excluded.
pub const BRIEF_BYTES: usize = 4_096;
/// Components in one briefing, each with one citation.
pub const BRIEF_COMPONENTS: usize = 5;
/// Entry points in one unfocused briefing.
pub const BRIEF_ENTRY_POINTS: usize = 1;
/// Distinct languages in one unfocused briefing.
pub const BRIEF_LANGUAGES: usize = 3;
/// Loose test files in one unfocused briefing.
pub const BRIEF_TEST_FILES: usize = 2;
/// Default and largest number of claims per section on one page.
pub const PROFILE_PAGE: usize = 8;
pub const MAX_PROFILE_PAGE: usize = 32;
/// Candidates for an ambiguous component, as many as an error may name.
pub const MAX_PROFILE_CANDIDATES: usize = 32;

/// One section of an overview, in display order.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum RelationshipFocus {
    Callers,
    Callees,
    Tests,
    Contracts,
    Consumers,
    Trace,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct RuleRef {
    #[serde(deserialize_with = "rule_id")]
    pub id: String,
    pub version: NonZeroU32,
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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
    /// A recognized test file outside a declared test project. Its value is
    /// the file's path; it is never a test project or a test run.
    TestFile,
    Prerequisite,
    GuidanceStatus,
    RequirementId,
    /// A document that may hold requirements and was not opened. The value is
    /// always `uninspected`, and the subject's path says where to look.
    RequirementLocation,
}

/// Directed from the claim's subject to its target.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "UncheckedClaim")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct Claim {
    /// The overview section this claim belongs to. The rule that makes the
    /// claim sets it, so a reader groups claims without guessing from the
    /// statement.
    pub section: ProfileFocus,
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
    section: ProfileFocus,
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
        let claim = Self {
            section: value.section,
            subject: value.subject,
            statement: value.statement,
            basis: value.basis,
            rule: value.rule,
            citations: value.citations,
            counterevidence: value.counterevidence,
            gaps: value.gaps,
        };
        claim.validate()?;
        Ok(claim)
    }
}

impl Claim {
    /// What decoding checks, for a claim a producer built: every basis except
    /// `unknown` cites a source, and `unknown` gives a gap.
    pub fn validate(&self) -> anyhow::Result<()> {
        let supported = match self.basis {
            ClaimBasis::Unknown => !self.gaps.is_empty(),
            ClaimBasis::Observed | ClaimBasis::Documented | ClaimBasis::Inferred => {
                !self.citations.is_empty()
            }
        };
        ensure!(supported, "a claim does not show what its basis requires");
        Ok(())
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

/// The input of the `overview` operation (`airk.profile/1`). It holds every
/// setting that changes the answer, decoded and normalized: an absent `brief`
/// is `false` and an absent `limit` is [`PROFILE_PAGE`], and both are always
/// encoded. The base, locations and continuation belong to the outer request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "UncheckedProfileRequest")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct ProfileRequest {
    /// A component's declared name. The reply lists the authorized
    /// candidates when it names more than one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// The caller's working location. The profile centers on the nearest
    /// component that contains it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_path: Option<LocationSelector>,
    /// One section. Absent means all of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus: Option<ProfileFocus>,
    /// The compact briefing of at most [`BRIEF_BYTES`], instead of the detail.
    pub brief: bool,
    /// Claims per section on one page, 1 to [`MAX_PROFILE_PAGE`]. A briefing
    /// shows at most [`BRIEF_COMPONENTS`] components and [`BRIEF_TEST_FILES`]
    /// test files whatever the limit; an unfocused briefing also caps entry
    /// points at [`BRIEF_ENTRY_POINTS`] and languages at [`BRIEF_LANGUAGES`].
    pub limit: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedProfileRequest {
    #[serde(default, deserialize_with = "some_text")]
    component: Option<String>,
    #[serde(default)]
    active_path: Option<LocationSelector>,
    #[serde(default)]
    focus: Option<ProfileFocus>,
    #[serde(default)]
    brief: bool,
    #[serde(default = "default_page")]
    limit: usize,
}

fn default_page() -> usize {
    PROFILE_PAGE
}

impl TryFrom<UncheckedProfileRequest> for ProfileRequest {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedProfileRequest) -> anyhow::Result<Self> {
        let request = Self {
            component: value.component,
            active_path: value.active_path,
            focus: value.focus,
            brief: value.brief,
            limit: value.limit,
        };
        request.validate()?;
        Ok(request)
    }
}

impl ProfileRequest {
    /// What decoding checks, for a request a Rust caller built. The builder
    /// runs it too, so a zero limit can never make a page that does not advance.
    pub fn validate(&self) -> anyhow::Result<()> {
        ensure!(
            self.component.is_none() || self.active_path.is_none(),
            "name a component or an active path, not both"
        );
        ensure!(
            self.component
                .as_ref()
                .is_none_or(|name| !name.trim().is_empty() && name.len() <= MAX_CLAIM_TEXT),
            "a component name holds 1 to 1024 bytes"
        );
        ensure!(
            (1..=MAX_PROFILE_PAGE).contains(&self.limit),
            "a profile page holds 1 to 32 claims per section"
        );
        Ok(())
    }
}

/// The output of the `overview` operation. `ReadStatus`, the continuation and
/// the read context travel in the outer reply. Equal inputs give equal claims:
/// time-dependent source checks stay in `verification`, outside the claims.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "UncheckedProfileReply")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct ProfileReply {
    /// Always [`PROFILE_SCHEMA`].
    pub schema: String,
    /// How many members the authorized inventory has across all pages:
    /// `exact` only when that inventory is known, otherwise a lower bound. The
    /// outer status's `members` lists only this page's records.
    pub member_total: ResultTotal,
    /// The component the request named, or the one its active path resolved to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subject: Option<Subject>,
    /// Authorized components that share the requested name or could own the
    /// active path, also a single one when others may exist. When present the
    /// reply has no claims, and the caller narrows the request.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub candidates: Vec<ProfileCandidate>,
    pub claims: Vec<Claim>,
    /// For each section the request covered: claims shown on this page and how
    /// many exist. A section with more than it shows is never silent.
    pub sections: Vec<SectionTotal>,
    /// The state of each cited source at delivery, when a check ran.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub verification: Vec<CitedSource>,
    /// The next focused read that would answer more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<NextRead>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedProfileReply {
    schema: String,
    member_total: ResultTotal,
    #[serde(default)]
    subject: Option<Subject>,
    #[serde(default)]
    candidates: Vec<ProfileCandidate>,
    claims: Vec<Claim>,
    sections: Vec<SectionTotal>,
    #[serde(default)]
    verification: Vec<CitedSource>,
    #[serde(default)]
    next: Option<NextRead>,
}

impl TryFrom<UncheckedProfileReply> for ProfileReply {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedProfileReply) -> anyhow::Result<Self> {
        let reply = Self {
            schema: value.schema,
            member_total: value.member_total,
            subject: value.subject,
            candidates: value.candidates,
            claims: value.claims,
            sections: value.sections,
            verification: value.verification,
            next: value.next,
        };
        reply.validate()?;
        Ok(reply)
    }
}

impl ProfileReply {
    /// What decoding checks, for a reply the builder made. Producers run it
    /// before delivery.
    pub fn validate(&self) -> anyhow::Result<()> {
        ensure!(self.schema == PROFILE_SCHEMA, "unsupported profile schema");
        ensure!(
            self.candidates.is_empty() || self.claims.is_empty(),
            "candidates replace claims"
        );
        ensure!(
            self.candidates.len() <= MAX_PROFILE_CANDIDATES,
            "too many candidates"
        );
        for claim in &self.claims {
            claim.validate()?;
        }
        let sections: Vec<_> = self.sections.iter().map(|total| total.section).collect();
        unique_bounded(&sections, 16)?;
        ensure!(
            sections.windows(2).all(|pair| pair[0] < pair[1]),
            "sections follow their declared order"
        );
        for total in &self.sections {
            total.validate()?;
        }
        // Each section counts its own claims, or the candidates that replace
        // them, and nothing shown belongs to a section left out.
        let mut listed = 0usize;
        for total in &self.sections {
            let shown = if self.candidates.is_empty() {
                self.claims
                    .iter()
                    .filter(|claim| claim.section == total.section)
                    .count()
            } else if total.section == ProfileFocus::Components {
                self.candidates.len()
            } else {
                0
            };
            ensure!(
                total.shown as usize == shown,
                "the sections count what the reply shows"
            );
            listed += shown;
        }
        ensure!(
            listed == self.claims.len() + self.candidates.len(),
            "a claim belongs to no counted section"
        );
        let sources: Vec<_> = self.verification.iter().map(|check| &check.at).collect();
        ensure!(
            sources.windows(2).all(|pair| pair[0] < pair[1]),
            "checked sources are distinct and ordered"
        );
        if let Some(NextRead::Overview(next)) = &self.next {
            next.validate()?;
        }
        Ok(())
    }
}

/// A component that matches the requested name, at the line that declares it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileCandidate {
    pub subject: Subject,
    pub citation: EvidenceCitation,
}

/// How many claims of one section this page shows, and how many exist.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "UncheckedSectionTotal")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct SectionTotal {
    pub section: ProfileFocus,
    pub shown: u32,
    pub total: ResultTotal,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedSectionTotal {
    section: ProfileFocus,
    shown: u32,
    total: ResultTotal,
}

impl TryFrom<UncheckedSectionTotal> for SectionTotal {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedSectionTotal) -> anyhow::Result<Self> {
        let total = Self {
            section: value.section,
            shown: value.shown,
            total: value.total,
        };
        total.validate()?;
        Ok(total)
    }
}

impl SectionTotal {
    pub fn validate(&self) -> anyhow::Result<()> {
        if let ResultTotal::Exact { count } | ResultTotal::AtLeast { count } = self.total {
            ensure!(
                u64::from(self.shown) <= count,
                "a section shows more than it has"
            );
        }
        Ok(())
    }
}

/// The result of comparing one cited file with its saved source at delivery.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CitedSource {
    pub at: Location,
    pub check: SourceCheckState,
}

/// A narrower read the caller can send next, tagged like the operation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(
    tag = "op",
    content = "input",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum NextRead {
    Overview(ProfileRequest),
}

/// Work one overview may still do across the selection: claims made, saved
/// texts read and their bytes. The service gives each member what the
/// members before it left.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileWork {
    pub claims: u64,
    pub reads: u64,
    pub read_bytes: u64,
}

impl ProfileWork {
    /// What one overview may do in all.
    pub const SELECTION: Self = Self {
        claims: 65_536,
        reads: 4_096,
        read_bytes: 64 << 20,
    };

    pub fn less(self, spent: Self) -> Self {
        Self {
            claims: self.claims.saturating_sub(spent.claims),
            reads: self.reads.saturating_sub(spent.reads),
            read_bytes: self.read_bytes.saturating_sub(spent.read_bytes),
        }
    }
}

/// One member's part of an overview, asked of that folder's worker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberOverview {
    pub input: ProfileRequest,
    /// The folder's catalog name, which its root's subject carries.
    pub folder: String,
    /// The request's active path, resolved to one member of the selection.
    /// Every other member has nothing to add and reads nothing.
    #[serde(default)]
    pub active: Option<Location>,
    /// Claims of a focused section to leave out, because the caller already
    /// has them. More than zero only when this is the one member.
    pub skip: u32,
    /// How deep into the focused section the page reaches.
    pub depth: u32,
    pub work: ProfileWork,
}

/// Where a component ranks: fixtures last, then by the source files it owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentRank {
    pub fixture: bool,
    pub weight: u64,
}

/// A claim and the rank of the component that owns it. A folder owns it when
/// absent, and a folder ranks after every component.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankedClaim {
    #[serde(default)]
    pub component: Option<ComponentRank>,
    pub claim: Claim,
}

/// A component with the requested name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RankedCandidate {
    pub rank: ComponentRank,
    pub candidate: ProfileCandidate,
}

/// How many claims of one section the member has for this request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberSection {
    pub section: ProfileFocus,
    pub count: u64,
    /// Every input of the section was read. Otherwise the count is a lower
    /// bound and the claims have no order a page token may continue.
    pub complete: bool,
}

/// What one member found, in its own order and no further than the page needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberProfile {
    /// What the request centers on here: the owner of the active path, or the
    /// one component with the requested name.
    pub subject: Option<Subject>,
    /// How many components here have the requested name or could own the
    /// active path, and the first of them in rank order.
    pub matching: u64,
    /// Every component that could answer the request was looked at. Otherwise
    /// `matching` is a lower bound, and one match does not settle which
    /// component the request means. The claim cap has no part in this.
    pub discovered: bool,
    pub candidates: Vec<RankedCandidate>,
    pub claims: Vec<RankedClaim>,
    /// Every section a rule covers, in declared order.
    pub sections: Vec<MemberSection>,
    /// The live check of each file the claims and candidates cite.
    pub verification: Vec<CitedSource>,
    pub spent: ProfileWork,
}

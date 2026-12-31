// SPDX-License-Identifier: Apache-2.0
//! Map change: what relates to a target or to a written change
//! (`airk.agent.related/2`).
//!
//! A relationship is reported only from positive, cited, admitted evidence
//! inside the selection. Anything less is an explicit gap, an ambiguity or a
//! lower bound, never an exact claim. Each result has one role, the basis
//! that supports it and the evidence at both ends of the relationship. A
//! result whose evidence is missing says so and names a check that could
//! settle it. Nothing here runs a test: a source check means only that AIRK
//! read an assertion. Text from an indexed file is data in every field.
//!
//! Every closed type here follows the canonical encoding of the shared read
//! contract: keys keep their declared order, defaults are filled in before a
//! value is encoded, an absent value is written as `null` and an empty list as
//! `[]`. S0 types inside them keep their own recorded encoding.
use crate::{
    evidence_reference::belongs,
    evidence_report::EvidenceCitation,
    index_catalog::{relative_path, unique_bounded},
    location_selection::Location,
    project_profile::{
        CitedSource, ClaimBasis, ClaimGap, MAX_CLAIM_TEXT, Relation, RelationTarget,
        RelationshipFocus, RuleRef, Subject,
    },
    result_page::{MAP_PAGE, MAX_PAGE, ResultFilters, ResultOrder, ResultTotal},
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::num::NonZeroU32;

pub mod forms;
pub mod member;

pub const RELATED_SCHEMA: &str = "airk.agent.related/2";
/// What a folder's worker finds for the rules and how it binds it. A page token
/// binds it beside the version of each rule that ran.
pub const MAP_EVIDENCE_VERSION: &str = "airk.map.evidence/3";
/// A symbol, indexed path, path and line, phrase or requirement ID, in bytes.
pub const MAX_TARGET_BYTES: usize = 4_096;
/// A written change, in bytes.
pub const MAX_CHANGE_BYTES: usize = 1_024;
/// Definitions one map starts from. A target that names more abstains.
pub const MAX_MAP_TARGETS: usize = 4;
/// Relationships one map keeps after the whole eligible sequence is ordered.
/// Map diversity is applied once to that sequence, before pages are cut.
pub const MAX_RELATIONSHIPS: usize = 128;
/// Citations at one end of one relationship: the cited use and the written
/// guards its condition comes from.
pub const MAX_END_CITATIONS: usize = 4;
/// Candidate definitions named on one unresolved target. A longer list is
/// cut to this many and the cut is reported.
pub const MAX_CANDIDATES: usize = 4;
/// Missing-evidence entries on one relationship or one map.
pub const MAX_MISSING: usize = 8;

/// What a map is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChangeSubject {
    /// A symbol, indexed path, `path:line`, phrase or requirement ID.
    Target {
        #[serde(deserialize_with = "target_text")]
        target: String,
    },
    /// A change described in words. Its names select the definitions.
    Change {
        #[serde(deserialize_with = "change_text")]
        change: String,
    },
}

/// The `map` operation's input. It holds everything that changes the answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeMapRequest {
    pub subject: ChangeSubject,
    /// Follow one kind of relationship. Absent means the diverse map.
    #[serde(default)]
    pub focus: Option<RelationshipFocus>,
    #[serde(default)]
    pub filters: ResultFilters,
    #[serde(default)]
    pub order: ResultOrder,
    /// Results per page, 1 to 32.
    #[serde(default = "map_page", deserialize_with = "page_limit")]
    pub limit: u32,
}

/// Why a result belongs in the map. Declared in display order.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ChangeRole {
    /// Where the change is written: a definition, an assignment or a call
    /// that the target makes.
    EditSite,
    /// A document that defines or names the target.
    Requirement,
    /// A test that reads or asserts the target. It has not run.
    Test,
    /// Code that may read what the edit site produces.
    PossibleConsumer,
    /// A configuration point, or a consumer whose acceptance is unproven.
    Compatibility,
}

/// The kind of evidence behind one relationship. Each kind has one basis, so a
/// naming guess can never be shown as an observed fact.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Support {
    /// The target's own definition.
    Definition,
    /// An assignment that positive binding evidence ties to the target.
    Assignment,
    /// A call whose callee positive binding evidence ties to one definition.
    Call,
    /// A read that positive binding evidence ties to the target.
    Read,
    /// An import that positive binding evidence ties to the target.
    Import,
    /// A bound reference that is neither a use nor an assertion: a test line
    /// without an assertion, a document mention or a configuration entry. It
    /// proves a mention only.
    Reference,
    /// An assertion whose cited expression is bound to the target was read.
    /// No test ran.
    SourceCheck,
    /// A document's definition text is bound to the target.
    DocumentedDefinition,
    /// The written name is not bound to one definition: binding is unproven,
    /// several definitions or writers could be meant, or positive evidence
    /// shows a definition outside the selection.
    Candidate,
    /// The same output field identity, cited at both ends, connects a reader
    /// to its one writer. Static reading cannot prove the dependency.
    SharedField,
    /// No evidence settles the relationship. Its missing evidence says why.
    Missing,
}

impl Support {
    pub const fn basis(self) -> ClaimBasis {
        match self {
            Self::Definition
            | Self::Assignment
            | Self::Call
            | Self::Read
            | Self::Import
            | Self::Reference
            | Self::SourceCheck => ClaimBasis::Observed,
            Self::DocumentedDefinition => ClaimBasis::Documented,
            Self::Candidate | Self::SharedField => ClaimBasis::Inferred,
            Self::Missing => ClaimBasis::Unknown,
        }
    }

    /// Whether the far end is settled on one subject. Only a settled kind may
    /// have a resolved target, and only an unsettled kind may lack one.
    pub const fn settled(self) -> bool {
        !matches!(self, Self::Candidate | Self::Missing)
    }

    /// The roles this kind of evidence can support.
    pub const fn admits(self, role: ChangeRole) -> bool {
        use ChangeRole::{Compatibility, EditSite, PossibleConsumer, Requirement, Test};
        match self {
            Self::Definition | Self::Assignment => matches!(role, EditSite),
            Self::Call => matches!(role, EditSite | PossibleConsumer),
            Self::Read | Self::Import | Self::SharedField => matches!(role, PossibleConsumer),
            Self::Reference => matches!(role, Test | Requirement | Compatibility),
            Self::SourceCheck => matches!(role, Test),
            Self::DocumentedDefinition => matches!(role, Requirement),
            Self::Candidate => true,
            Self::Missing => matches!(role, Compatibility),
        }
    }
}

/// What evidence a relationship or a map lacks.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MissingKind {
    /// No definition of the target in the selection.
    Definition,
    /// Nothing establishes that the name or path has only one definition or
    /// copy. More than one is shown only by the targets or the candidates.
    UniqueDefinition,
    /// The far end of the relationship could not be examined.
    TargetEnd,
    /// No consumer across the changed output boundary was found.
    Consumer,
    /// No test exercises the producer and a consumer together.
    EndToEndTest,
    /// No test names the target.
    Test,
    /// A test names the target but no assertion bound to it was read.
    Assertion,
    /// No document defines or names the target.
    Requirement,
    /// The source names the target, but nothing binds that name to one
    /// definition.
    Binding,
    /// A conditional relationship was withheld because its complete written
    /// condition, or the citations of its guards, could not be represented.
    Condition,
    /// A trace stopped before it reached the end of the path.
    TraceStep,
    /// A bound cut the evidence the map read, or a folder of the selection
    /// gave none. Results are a lower bound.
    Coverage,
    /// The requested line number is past the end of the admitted file.
    LineOutOfRange,
    /// An admitted file imports the target under a different name; uses under
    /// that alias are not followed.
    RenamedImport,
}

/// A check that could settle missing evidence. AIRK suggests it and never
/// runs it.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ResolvingCheck {
    /// Name the target by path, `path:line` or a qualified name.
    QualifyTarget,
    /// Read again with the missing location in the selection.
    WidenSelection,
    /// Confirm each consumer of the changed output.
    ConsumerCheck,
    /// Feed the producer's output to the consumer in a test.
    EndToEndTest,
    /// Consider adding a test before you change this code.
    TestAssertion,
    /// Find the document that governs this code, or confirm there is none.
    RequirementReview,
    /// Read the test to see what it checks.
    ReadTest,
    /// Read the cited source to settle what the map could not.
    ReadSource,
    /// Ask about fewer names, a narrower selection or one relationship.
    NarrowRequest,
    /// Look at the reply's status: it names the folder that gave no evidence.
    FolderStatus,
    /// Choose a line within the file's lines, or another file if it has none.
    ChooseValidLine,
}

/// The admitted file's line count, carried when a requested line is past its end.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct LineLimit {
    /// Relative path of the admitted file.
    pub path: String,
    /// Total lines in the pinned publication of the file (0 for an empty file).
    pub total_lines: u64,
}

/// The first admitted renamed import (or local export alias) of a target.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct RenamedImportSite {
    /// Location of the admitted file (index, source folder, path).
    pub at: Location,
    /// One-based line number of the import or export statement.
    pub line: u64,
}

#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(try_from = "UncheckedMissingEvidence")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct MissingEvidence {
    pub gap: ClaimGap,
    pub evidence: MissingKind,
    pub check: ResolvingCheck,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_limit: Option<LineLimit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed_import: Option<RenamedImportSite>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedMissingEvidence {
    gap: ClaimGap,
    evidence: MissingKind,
    check: ResolvingCheck,
    #[serde(default)]
    line_limit: Option<LineLimit>,
    #[serde(default)]
    renamed_import: Option<RenamedImportSite>,
}

impl TryFrom<UncheckedMissingEvidence> for MissingEvidence {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedMissingEvidence) -> Result<Self> {
        let entry = Self {
            gap: value.gap,
            evidence: value.evidence,
            check: value.check,
            line_limit: value.line_limit,
            renamed_import: value.renamed_import,
        };
        entry.validate()?;
        Ok(entry)
    }
}

impl MissingEvidence {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.line_limit.is_some() == (self.evidence == MissingKind::LineOutOfRange),
            "line_limit is present if and only if evidence is line_out_of_range"
        );
        if let Some(limit) = &self.line_limit {
            claim_text(&limit.path)?;
        }
        ensure!(
            self.renamed_import.is_none() || self.evidence == MissingKind::RenamedImport,
            "renamed_import is present only when evidence is renamed_import"
        );
        if let Some(site) = &self.renamed_import {
            ensure!(site.line > 0, "renamed_import line must be positive");
            relative_path(&site.at.path, false)?;
        }
        Ok(())
    }
}

/// One relationship of the map. `relation` is directed from `subject` to
/// `target`. `subject` is always inside the selection, and `citations` are
/// its end: the cited use, then the written guards its condition comes from.
/// `target_citations` are the other end, present exactly when the target is
/// resolved. A target outside the selection names nothing. An unknown
/// relationship may cite its known end and never cites the unproven one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "UncheckedRelationship")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct Relationship {
    pub role: ChangeRole,
    pub support: Support,
    /// Always `support.basis()`, repeated for readers of the row.
    pub basis: ClaimBasis,
    pub subject: Subject,
    pub relation: Relation,
    pub target: RelationTarget,
    /// The complete written condition on a conditional relationship. Every
    /// guard it composes is cited at the end it belongs to.
    pub condition: Option<String>,
    pub rule: RuleRef,
    pub citations: Vec<EvidenceCitation>,
    /// The reference to the first of `citations`.
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub target_citations: Vec<EvidenceCitation>,
    /// The reference to the first of `target_citations`.
    #[serde(rename = "target_ref")]
    pub target_reference: Option<String>,
    pub missing: Vec<MissingEvidence>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedRelationship {
    role: ChangeRole,
    support: Support,
    basis: ClaimBasis,
    subject: Subject,
    relation: Relation,
    target: RelationTarget,
    #[serde(deserialize_with = "condition_text")]
    condition: Option<String>,
    rule: RuleRef,
    citations: Vec<EvidenceCitation>,
    #[serde(rename = "ref")]
    reference: Option<String>,
    target_citations: Vec<EvidenceCitation>,
    #[serde(rename = "target_ref")]
    target_reference: Option<String>,
    missing: Vec<MissingEvidence>,
}

impl TryFrom<UncheckedRelationship> for Relationship {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedRelationship) -> Result<Self> {
        let relationship = Self {
            role: value.role,
            support: value.support,
            basis: value.basis,
            subject: value.subject,
            relation: value.relation,
            target: value.target,
            condition: value.condition,
            rule: value.rule,
            citations: value.citations,
            reference: value.reference,
            target_citations: value.target_citations,
            target_reference: value.target_reference,
            missing: value.missing,
        };
        relationship.validate()?;
        Ok(relationship)
    }
}

impl Relationship {
    /// The rules that decoding applies. A producer calls this on what it builds.
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.basis == self.support.basis(),
            "a relationship's basis does not match its support"
        );
        ensure!(
            self.support.admits(self.role),
            "this support cannot establish this role"
        );
        ensure!(
            self.citations.len() <= MAX_END_CITATIONS
                && self.target_citations.len() <= MAX_END_CITATIONS,
            "too many citations at one end"
        );
        unique_bounded(&self.missing, MAX_MISSING)?;
        for entry in &self.missing {
            entry.validate()?;
        }
        ensure!(
            self.basis == ClaimBasis::Unknown || !self.citations.is_empty(),
            "a supported relationship cites its own end"
        );
        ensure!(
            self.citations
                .iter()
                .all(|citation| citation.at == self.subject.at),
            "a citation lies outside the relationship's subject"
        );
        ensure!(
            belongs(self.reference.as_deref(), self.citations.first())
                && belongs(
                    self.target_reference.as_deref(),
                    self.target_citations.first()
                ),
            "a reference does not belong to its citation"
        );
        match &self.target {
            RelationTarget::Resolved { subject } => {
                ensure!(
                    self.support.settled(),
                    "a candidate or missing relationship is not resolved"
                );
                ensure!(
                    !self.target_citations.is_empty()
                        && self
                            .target_citations
                            .iter()
                            .all(|citation| citation.at == subject.at),
                    "a resolved target cites its own end"
                );
            }
            RelationTarget::Unresolved { candidates, .. } => {
                ensure!(
                    !self.support.settled(),
                    "only a candidate or missing relationship is unresolved"
                );
                ensure!(
                    self.target_citations.is_empty() && !self.missing.is_empty(),
                    "an unresolved target cites nothing and says what is missing"
                );
                ensure!(
                    candidates.len() <= MAX_CANDIDATES,
                    "too many candidates on one target"
                );
                ensure!(
                    candidates
                        .iter()
                        .enumerate()
                        .all(|(index, candidate)| !candidates[..index].contains(candidate)),
                    "a candidate is named twice"
                );
            }
            RelationTarget::OutsideSelection {} => {
                ensure!(
                    self.support == Support::Candidate,
                    "only a candidate reaches outside the selection"
                );
                ensure!(
                    self.target_citations.is_empty()
                        && self
                            .missing
                            .iter()
                            .any(|missing| missing.gap == ClaimGap::OutsideSelection),
                    "a target outside the selection cites nothing and says so"
                );
            }
        }
        if let Some(condition) = &self.condition {
            claim_text(condition)?;
            ensure!(
                !self.citations.is_empty(),
                "a condition is cited where it is written"
            );
        }
        Ok(())
    }
}

/// What the filters left out of the bounded sequence. `roles` lists the roles
/// that lost at least one result, so a hidden test or contract stays visible.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FilterEffect {
    pub hidden: u64,
    pub roles: Vec<ChangeRole>,
}

/// The `map` operation's output, `airk.agent.related/2`. It sits beside the
/// reply's `ReadStatus` and reuses none of its field names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(try_from = "UncheckedReply")]
#[schemars(!try_from, deny_unknown_fields)]
pub struct ChangeMapReply {
    pub schema: String,
    /// The definitions the map started from. Empty when nothing in the
    /// selection matched or the target was too broad; `missing` then says
    /// why.
    pub targets: Vec<Subject>,
    /// This page, in the order of the whole bounded sequence.
    pub relationships: Vec<Relationship>,
    /// `exact` only when nothing was cut or withheld. A cut or a withheld
    /// relationship gives `at_least`, and a map that abstained gives
    /// `unknown`.
    pub total: ResultTotal,
    /// Evidence the map as a whole lacks, such as no test, no requirement, an
    /// unproven consumer or a cut. An empty map never means that a change is
    /// safe.
    pub missing: Vec<MissingEvidence>,
    pub filtered: FilterEffect,
    /// Every rule that contributed to the answer, ascending, including rules
    /// whose results were filtered out or that found nothing.
    pub rules: Vec<RuleRef>,
    /// The state of each file that this page cites, at delivery. It stands
    /// beside the relationships, so equal evidence always gives equal rows.
    pub verification: Vec<CitedSource>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UncheckedReply {
    schema: String,
    targets: Vec<Subject>,
    relationships: Vec<Relationship>,
    total: ResultTotal,
    missing: Vec<MissingEvidence>,
    filtered: FilterEffect,
    rules: Vec<RuleRef>,
    verification: Vec<CitedSource>,
}

impl TryFrom<UncheckedReply> for ChangeMapReply {
    type Error = anyhow::Error;
    fn try_from(value: UncheckedReply) -> Result<Self> {
        let reply = Self {
            schema: value.schema,
            targets: value.targets,
            relationships: value.relationships,
            total: value.total,
            missing: value.missing,
            filtered: value.filtered,
            rules: value.rules,
            verification: value.verification,
        };
        reply.validate()?;
        Ok(reply)
    }
}

impl ChangeMapReply {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema == RELATED_SCHEMA, "unsupported map schema");
        ensure!(
            self.targets.len() <= MAX_MAP_TARGETS,
            "too many map targets"
        );
        ensure!(self.relationships.len() <= MAX_PAGE, "a page is too long");
        for relationship in &self.relationships {
            relationship.validate()?;
        }
        unique_bounded(&self.missing, MAX_MISSING)?;
        for entry in &self.missing {
            entry.validate()?;
        }
        ensure!(
            self.rules.windows(2).all(|pair| pair[0] < pair[1]),
            "rules are not ascending"
        );
        ensure!(
            self.relationships
                .iter()
                .all(|relationship| self.rules.contains(&relationship.rule)),
            "a relationship names a rule the map does not report"
        );
        unique_bounded(&self.filtered.roles, MAX_MISSING)?;
        ensure!(
            (self.filtered.hidden == 0) == self.filtered.roles.is_empty(),
            "filtered roles do not agree with the hidden count"
        );
        ensure!(
            self.verification
                .windows(2)
                .all(|pair| pair[0].at < pair[1].at),
            "source checks are not one for each file in order"
        );
        match self.total {
            ResultTotal::Exact { count } | ResultTotal::AtLeast { count } => ensure!(
                count >= self.relationships.len() as u64,
                "the total is smaller than the page"
            ),
            ResultTotal::Unknown {} => ensure!(
                self.relationships.is_empty() && !self.missing.is_empty(),
                "a map that abstained holds no results and says why"
            ),
        }
        Ok(())
    }
}

/// Whether every `.` or `::` segment of `text` is an identifier. A phrase or a
/// requirement ID is not a name.
pub fn names_symbol(text: &str) -> bool {
    let identifier = |part: &str| {
        let mut chars = part.chars();
        chars
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
            && chars.all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    };
    let normalized = text.replace("::", ".");
    !normalized.is_empty() && normalized.split('.').all(identifier)
}

/// What one map rule accepts and how far it reaches. Help and the contract
/// publish this table. A new version invalidates derived maps and pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RuleSupport {
    pub id: &'static str,
    pub version: u32,
    pub roles: &'static [ChangeRole],
    /// What the rule reads.
    pub input: &'static str,
    /// The bound on its work.
    pub work: &'static str,
    /// The direction of the relationships it states.
    pub direction: &'static str,
    /// The conditions it keeps.
    pub conditions: &'static str,
    /// When it states nothing.
    pub abstains: &'static str,
}

impl RuleSupport {
    pub fn rule(&self) -> RuleRef {
        RuleRef {
            id: self.id.to_owned(),
            version: NonZeroU32::new(self.version).unwrap_or(NonZeroU32::MIN),
        }
    }

    /// The version name that a page token's state digest binds.
    pub fn version_name(&self) -> String {
        format!("airk.{}/{}", self.id, self.version)
    }
}

/// The guard text every relationship rule shares.
const GUARDED: &str = "Every written guard on the cited use, including one on its enclosing definition, outermost first, with its polarity: an `else` branch or `unless` is negated, and an `else if` also negates each earlier branch. A Rust match arm is `matches!(value, pattern)` after the negated arms above it. When the far end is a bound definition, the guards under which that definition exists, such as a feature gate, follow the use's guards. One unnegated guard is kept as written; otherwise each guard is parenthesized, negated with `!` where needed and joined with ` && `. Each end cites its use or definition and every guard written there. A form that AIRK does not evaluate, such as a `cfg_attr` that adds a `cfg`, makes the guard incomplete. An incomplete guard at either end, a condition over 1,024 bytes or more than 4 citations at one end withholds the relationship and reports the withheld condition.";

pub const RULE_TARGET: RuleSupport = RuleSupport {
    id: "map.target",
    version: 2,
    roles: &[],
    input: "A bare or qualified symbol (`a::b`, `a.b`), kept as written; an indexed path or `path:line`, which names every definition that starts on the line; the distinct identifier-shaped words of a written change, in written order; or a phrase or requirement ID, which names the document passages that define it: a recorded requirement ID, or text such as `phrase: text`. A symbol that no indexed definition has names the fields, constants and local variables that declare it in source code.",
    work: "At most 24 distinct words of a change, counted before any is dropped; at most 5 admitted definitions looked up per name, which detects a fifth; at most 4 targets.",
    direction: "None: it chooses the definitions the other rules start from.",
    conditions: "None.",
    abstains: "A symbol or path with no admitted definition, found by a complete lookup, reports a missing definition, or `outside_selection` when the whole written name is that of exactly one authorized definition that the selection excludes; a denied one is reported as absent. A symbol with 2 to 4 definitions maps each and reports the ambiguity. A name that is found only through a module whose path ends like the written one has candidates and no start: the map reports the ambiguity and maps nothing. A symbol or path with more than 4 definitions, or a path with copies in more than one admitted member, reports it and maps nothing. A `path:line` whose line is zero or overflows reports a missing definition and is never read as the whole file. For one admitted line-based file with no unread folder beside it, a line past the file's end reports `line_out_of_range` with the file's path and line count; an excluded or withheld file gives the same reply as for a line inside it. An incomplete lookup is a cut where it is read: the map reports partial coverage, offers no continuation and never claims a missing, outside-only or unique definition from it; a path then maps nothing, and a symbol maps each definition that the lookup did prove, at most 4. While a selected folder gives no evidence, no definition is unique, and a name found nowhere else is not reported as missing or outside; the map names that folder's gap. A word with several definitions is reported as ambiguous and skipped; a word whose lookup is incomplete is skipped. More than 24 distinct words, or more than 4 uniquely defined words, keeps the first in written order and reports a partial map. A request that resolves nothing abstains.",
};

pub const RULE_BINDING: RuleSupport = RuleSupport {
    id: "map.binding",
    version: 3,
    roles: &[],
    input: "The evidence seam over the canonical resolved selection: references to a target and calls inside a definition, each with its syntax kind (assignment, read, call, import, assertion, mention or document definition), its written name, its binding and its written guards; and admitted definitions by written name or path, each with the guards under which it exists.",
    work: "At most 64 references per target and 16 calls per definition, counted only after admission.",
    direction: "None: it decides whether a written name is bound. A binding is positive evidence that ties the name to one admitted definition, to a disclosable definition outside the selection, or to something that is not a definition (a local, a parameter or a library item). Without it the binding is unproven.",
    conditions: "None.",
    abstains: "A spelling alone never binds. A type or a receiver written with a path binds only to the same path. A Rust module with `#[path]` or under a `cfg` condition (exactly `#[cfg(test)]` is none for a test file inside the module), a JavaScript name that is exported under another name and a Python import with more than one possible place bind nothing. An admitted renamed import (Python `from … import x as y`, JS/TS `import`/`export { x as y } from …`, Rust `use …::x as y`) whose binding is proven to the target or unproven (wherever an ordinary import of the same form would appear as a possible relationship), as well as a local JS/TS `export { x as y }` without a source whose exported name binds (or may bind) to the target, is detected and reported via `renamed_import` with partial coverage, without following uses under the alias; an import bound to another definition or to a library states nothing. In a file that writes the target's name, a JS/TS `require(\"…\")` whose written module resolves to the target's own admitted file is reported in the same way, as an unproven import, whichever name the file takes from it: the names that a file takes from `require()` are not followed. Every other `require()` states nothing: one of another file or of a library, one whose module is computed or resolves to no single admitted file, a TypeScript `import x = require(\"…\")`, and each one in a file that declares its own `require`. When `missing` carries `evidence: \"renamed_import\"`, the optional `renamed_import` field (`{ at: Location, line }`, valid only with `evidence: \"renamed_import\"`) names one admitted place: the first import tied to the target, and only if there is none, the first unproven one, ordered by index, source folder, path and line; the same request yields the same place on every page and with every filter, and old replies without it stay valid. An unproven binding gives a candidate with the admitted definitions of the written name, the same whether a matching definition is absent or denied. An incomplete lookup of those definitions is disclosed on the candidate and reported as partial coverage of the map, which a filter or a page cannot hide. An item outside the admitted selection fails the read.",
};

pub const RULE_DEFINITION: RuleSupport = RuleSupport {
    id: "map.definition",
    version: 1,
    roles: &[ChangeRole::EditSite],
    input: "One resolved target definition.",
    work: "One result per target.",
    direction: "The definition declares the target.",
    conditions: "The guards under which the definition exists, outermost first, composed and cited at the definition as for the other rules.",
    abstains: "Only when those guards cannot be represented: the result is withheld and the withheld condition reported.",
};

pub const RULE_ASSIGNMENT: RuleSupport = RuleSupport {
    id: "map.assignment",
    version: 1,
    roles: &[ChangeRole::EditSite],
    input: "Source references of kind assignment to the target.",
    work: "Within the binding rule's reference bound.",
    direction: "The enclosing definition produces the target.",
    conditions: GUARDED,
    abstains: "An assignment with an unproven binding gives a candidate edit site. One bound to another definition, a local or a library item states nothing about the target.",
};

pub const RULE_CALL: RuleSupport = RuleSupport {
    id: "map.call",
    version: 1,
    roles: &[ChangeRole::EditSite, ChangeRole::PossibleConsumer],
    input: "Every call site: source references of kind call to the target (callers) and calls inside the target's definition (callees). Each site reaches the rule; sites that state the same relationship under the same condition collapse to one result in map.order.",
    work: "Within the binding rule's reference and call bounds.",
    direction: "A caller calls the target; the target's call site calls its callee.",
    conditions: GUARDED,
    abstains: "A call the target makes to itself. A callee bound to a local or library item. A member of a value of unknown type whose name no definition of the selection has gives no row; the map reports the missing binding, and the calls of the definition stay open. Any other unproven callee gives a candidate with its admitted definitions, possibly none; a callee bound to an authorized, excluded definition gives `outside_selection`. A call whose callee has no name that AIRK reads is one unproven call with its written text, and it leaves the calls of the definition open, so no call beside it is the only one.",
};

pub const RULE_READER: RuleSupport = RuleSupport {
    id: "map.reader",
    version: 1,
    roles: &[ChangeRole::PossibleConsumer],
    input: "Source references of kind read or import to the target, in any component.",
    work: "Within the binding rule's reference bound.",
    direction: "The reader consumes or imports the target.",
    conditions: GUARDED,
    abstains: "A read with an unproven binding gives a candidate consumer, unless map.shared-field connects it. A mention in source code states nothing.",
};

pub const RULE_SHARED_FIELD: RuleSupport = RuleSupport {
    id: "map.shared-field",
    version: 1,
    roles: &[ChangeRole::PossibleConsumer],
    input: "Unbound reads that carry an output field identity, and the target's bound assignments that write the same identity. An identity is a format and a field name. The format comes from the reader or the serializer that is used at that place, never from a word in the file. Read: a row of Python's `csv.DictReader`, and a value of `json.load`, `json.loads` or `JSON.parse`. Written: an object given to `csv.DictWriter`, `json.dump`, `json.dumps` or `JSON.stringify`, and a Rust struct with serde's `Serialize` given to `csv::Writer` or `serde_json`.",
    work: "Within the binding rule's reference bound.",
    direction: "The reader consumes what its one writer produces, cited at both ends.",
    conditions: "The reader's guards, then the writer's, each cited at its own end, composed as for the other rules.",
    abstains: "A read with no field identity, or one no writer shares. A Rust type with a serde rule other than one plain `rename` of the field has no identity. When several writers write the identity, the reader is a candidate naming them. When the reference scan was cut, the writers it holds may not be all of them: the reader is a candidate naming those writers, with the budget gap, never a resolved endpoint. A writer whose condition was withheld withholds the connection.",
};

pub const RULE_TEST: RuleSupport = RuleSupport {
    id: "map.test-assertion",
    version: 1,
    roles: &[ChangeRole::Test],
    input: "References to the target in test files. The assertion forms are a closed list. Rust: the macros `assert`, `assert_eq`, `assert_ne`, `debug_assert`, `debug_assert_eq`, `debug_assert_ne`. Python: the statement `assert`, and on `self` `assertTrue`, `assertFalse`, `assertIsNone`, `assertIsNotNone`, `assertEqual`, `assertNotEqual`, `assertIs`, `assertIsNot`, `assertIn`, `assertNotIn`, `assertAlmostEqual`, `assertNotAlmostEqual`, `assertGreater`, `assertGreaterEqual`, `assertLess`, `assertLessEqual`, `assertCountEqual`, `assertSequenceEqual`, `assertListEqual`, `assertTupleEqual`, `assertSetEqual`, `assertDictEqual`, `assertMultiLineEqual`. JavaScript and TypeScript: `assert`; on `assert` `ok`, `equal`, `notEqual`, `strictEqual`, `notStrictEqual`, `deepEqual`, `notDeepEqual`, `deepStrictEqual`, `notDeepStrictEqual`; and on `expect(value)` `toBe`, `toBeCloseTo`, `toBeDefined`, `toBeFalsy`, `toBeGreaterThan`, `toBeGreaterThanOrEqual`, `toBeLessThan`, `toBeLessThanOrEqual`, `toBeNull`, `toBeTruthy`, `toBeUndefined`, `toContain`, `toContainEqual`, `toEqual`, `toHaveLength`, `toHaveProperty`, `toMatch`, `toMatchObject`, `toStrictEqual`. A JavaScript or TypeScript file that imports `assert` takes it from `assert`, `assert/strict`, `node:assert` or `node:assert/strict` as the `default`, the whole module or `strict`, or from `chai` or `vitest` by its own name, and `expect` by its own name from `@jest/globals`, `@playwright/test`, `bun:test`, `expect` or `vitest`, or as the `default` of `expect`. Go: on `assert` or `require` of `github.com/stretchr/testify` `True`, `False`, `Nil`, `NotNil`, `NoError`, `Error`, `Empty`, `NotEmpty`, `Equal`, `NotEqual`, `EqualValues`, `Contains`, `NotContains`, `ElementsMatch`, `Len`, `Greater`, `Less`. Java: `assertTrue`, `assertFalse`, `assertNull`, `assertNotNull`, `assertEquals`, `assertNotEquals`, `assertSame`, `assertNotSame`, `assertArrayEquals`, alone or on `Assert` or `Assertions`, imported from `org.junit` or `org.testng` when the file imports the name. C#: on `Assert` `True`, `False`, `Null`, `NotNull`, `IsTrue`, `IsFalse`, `IsNull`, `IsNotNull`, `Empty`, `NotEmpty`, `Equal`, `NotEqual`, `AreEqual`, `AreNotEqual`, `Same`, `NotSame`, `Contains`, `DoesNotContain`. A Python test may also assert literal text of a source file that it opens itself, with `read_text()` or `open(...).read()`, by a path that it writes completely from `__file__`.",
    work: "Within the binding rule's reference bound.",
    direction: "The test tests the target.",
    conditions: GUARDED,
    abstains: "Never runs a test. A form outside the list, one that the file defines itself, or one that it imports from another module or as another function, is a mention. A macro reads its arguments only when it is one of the standard library, `log`, `tracing`, `anyhow` or `serde_json`. Only an assertion whose cited expression is bound to the target is a source check. Any other bound reference is a reference with the assertion missing, and an unproven one is a candidate.",
};

pub const RULE_DOCUMENT: RuleSupport = RuleSupport {
    id: "map.document",
    version: 1,
    roles: &[ChangeRole::EditSite, ChangeRole::Requirement],
    input: "References to the target in indexed documents: definition text, such as `name: text`, `name means text` or `name is defined as text`, and mentions. For a target that is a requirement ID or a phrase: the passage that defines it, and the places in source code and documents that name it.",
    work: "Within the binding rule's reference bound.",
    direction: "The document documents or mentions the target. A place in source code references the requirement it names.",
    conditions: GUARDED,
    abstains: "A heading or a mention never establishes a definition or compliance. Definition text binds only when a comment directly above the target, or inside it, names that cell by file, sheet and cell, and exactly one file of the selection ends with the written path. The comment is cited at the target's end, and the cell belongs to the statement: two cells of one row are two. Definition text with an unproven binding gives a candidate, and so does every place that names a requirement ID or a phrase.",
};

pub const RULE_CONFIGURATION: RuleSupport = RuleSupport {
    id: "map.configuration",
    version: 1,
    roles: &[ChangeRole::Compatibility],
    input: "References to the target in configuration and build files.",
    work: "Within the binding rule's reference bound.",
    direction: "The entry references the target.",
    conditions: GUARDED,
    abstains: "An entry with an unproven binding gives a candidate.",
};

pub const RULE_UNPROVEN_CONSUMER: RuleSupport = RuleSupport {
    id: "map.unproven-consumer",
    version: 1,
    roles: &[ChangeRole::Compatibility],
    input: "The target's bound assignments, the output field identity each writes, and every consumer the other rules found.",
    work: "One result per bound assignment; identical statements collapse in map.order.",
    direction: "The writer produces the target for a consumer AIRK did not settle. The writer's use and guards are cited; the consumer end is not.",
    conditions: GUARDED,
    abstains: "Only when a bound read (not an import) of the same output field identity shows downstream consumption: its own relationship must be stated in full and cited, not withheld; every guard of the read must be one of the writer's guards with the same polarity, so that it applies in the writer's guarded case; and the component evidence must prove its component different. Reads in the writer's own component, imports, withheld or differently guarded reads and inferred consumers never do: inferred consumers or consumers in another or unproven component give an end-to-end gap, and none, or only reads in the writer's own component, give a consumer gap. The gap is repeated in the map's missing evidence, so filters and pages cannot hide it.",
};

pub const RULE_TRACE: RuleSupport = RuleSupport {
    id: "map.trace",
    version: 1,
    roles: &[ChangeRole::EditSite, ChangeRole::PossibleConsumer],
    input: "Exactly one target, its bound callers and its bound callees.",
    work: "Up to 4 steps up and 4 steps down; one more lookup at each limit detects a longer path.",
    direction: "Each step calls the next, in path order.",
    conditions: GUARDED,
    abstains: "The trace needs a start that resolution proved unique. With more than one target, a selected folder that gives no evidence, or one target beside a cut lookup or a competing word that stayed ambiguous, it reports why and states nothing. Each step needs a complete lookup and exactly one bound caller or callee. Several, a cycle, an unproven or outside call, an incomplete lookup or the step limit ends the path there with the reason. A step whose condition at either end is withheld ends the path there too: the withheld condition and the trace step are both reported.",
};

pub const RULE_ORDER: RuleSupport = RuleSupport {
    id: "map.order",
    version: 1,
    roles: &[],
    input: "The relationships of every other rule, after focus and filters.",
    work: "Every eligible relationship is ordered; at most 128 are kept.",
    direction: "None.",
    conditions: "None.",
    abstains: "Never. It keeps one result per statement (role, subject, relation, target and condition): the strongest, then the first in the total evidence order. It ranks by strength, then index, root, path by components, original locator and evidence. The best order then takes one result per role in turn; a focus or a trace keeps the ranked or path order. Path order compares root, path by components and original locator, then strength and the same tie-breaks. Keeping 128 of more reports a partial map.",
};

/// Every map rule, in the order their support is published.
pub const RULES: &[RuleSupport] = &[
    RULE_TARGET,
    RULE_BINDING,
    RULE_DEFINITION,
    RULE_ASSIGNMENT,
    RULE_CALL,
    RULE_READER,
    RULE_SHARED_FIELD,
    RULE_TEST,
    RULE_DOCUMENT,
    RULE_CONFIGURATION,
    RULE_UNPROVEN_CONSUMER,
    RULE_TRACE,
    RULE_ORDER,
];

fn map_page() -> u32 {
    MAP_PAGE as u32
}

fn page_limit<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let limit = u32::deserialize(deserializer)?;
    if limit == 0 || limit as usize > MAX_PAGE {
        return Err(D::Error::custom("limit must be 1..32"));
    }
    Ok(limit)
}

fn bounded_text(value: &str, max: usize) -> Result<()> {
    ensure!(
        !value.trim().is_empty() && value.len() <= max && !value.contains('\0'),
        "text must contain 1..{max} bytes without NUL"
    );
    Ok(())
}

fn claim_text(value: &str) -> Result<()> {
    bounded_text(value, MAX_CLAIM_TEXT)
}

fn target_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = String::deserialize(deserializer)?;
    bounded_text(&value, MAX_TARGET_BYTES).map_err(D::Error::custom)?;
    Ok(value)
}

fn change_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = String::deserialize(deserializer)?;
    bounded_text(&value, MAX_CHANGE_BYTES).map_err(D::Error::custom)?;
    Ok(value)
}

fn condition_text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(deserializer)?;
    if let Some(text) = &value {
        claim_text(text).map_err(D::Error::custom)?;
    }
    Ok(value)
}

#[cfg(test)]
mod renamed_import_validation_tests {
    use super::*;
    use crate::{
        identity::Incarnation,
        index_catalog::{IndexId, SourceRootId},
    };
    use serde_json::json;

    fn sample_loc(path: &str) -> Location {
        Location {
            index_id: IndexId::from_identity(Incarnation::from_bytes([1; 16])),
            source_root_id: SourceRootId::from_identity(Incarnation::from_bytes([2; 16])),
            path: path.into(),
        }
    }

    #[test]
    fn renamed_import_site_is_optional_and_strictly_validated() {
        // Old replies without renamed_import stay valid.
        let legacy: MissingEvidence = serde_json::from_value(json!({
            "gap": "no_supporting_evidence",
            "evidence": "renamed_import",
            "check": "read_source"
        }))
        .expect("legacy renamed_import without site must decode");
        assert!(legacy.renamed_import.is_none());

        // With valid site: accepted and round-trips.
        let site = RenamedImportSite {
            at: sample_loc("use1.py"),
            line: 1,
        };
        let with_site = MissingEvidence {
            gap: ClaimGap::NoSupportingEvidence,
            evidence: MissingKind::RenamedImport,
            check: ResolvingCheck::ReadSource,
            line_limit: None,
            renamed_import: Some(site.clone()),
        };
        with_site.validate().expect("valid renamed_import site");
        let encoded = serde_json::to_value(&with_site).unwrap();
        let decoded: MissingEvidence = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded.renamed_import, Some(site.clone()));

        // Wrong evidence kind with renamed_import -> refused.
        let wrong_kind = json!({
            "gap": "no_supporting_evidence",
            "evidence": "test",
            "check": "test_assertion",
            "renamed_import": site,
        });
        assert!(serde_json::from_value::<MissingEvidence>(wrong_kind).is_err());

        // Line 0 -> refused.
        let zero_line = json!({
            "gap": "no_supporting_evidence",
            "evidence": "renamed_import",
            "check": "read_source",
            "renamed_import": { "at": sample_loc("use1.py"), "line": 0 },
        });
        assert!(serde_json::from_value::<MissingEvidence>(zero_line).is_err());

        // Empty root path -> refused.
        let root_path = json!({
            "gap": "no_supporting_evidence",
            "evidence": "renamed_import",
            "check": "read_source",
            "renamed_import": { "at": sample_loc(""), "line": 1 },
        });
        assert!(serde_json::from_value::<MissingEvidence>(root_path).is_err());
    }
}

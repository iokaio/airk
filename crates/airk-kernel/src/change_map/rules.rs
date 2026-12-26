// SPDX-License-Identifier: Apache-2.0
//! Map change relationship rules (`airk.agent.related/2`,
//! `airk-core/src/change_map.rs`).
//!
//! A relationship is reported only from positive, cited, admitted evidence
//! inside the selection. Anything less is an explicit gap, an ambiguity or a
//! lower bound, never an exact claim.
//!
//! The rules read one canonical resolved selection through
//! [`SelectionEvidence`]. The seam admits full member, root and path
//! identities and pinned revisions before it collects, counts or caps
//! anything. The rules check every item it returns and fail the read when one
//! lies outside the selection. Syntax kind, binding, written guards, output
//! field identity and component evidence all come from the seam: the rules
//! never read line text and never bind a name by its spelling.
//!
//! The rules keep four kinds of statement apart:
//! - a use whose binding is proven (`observed`);
//! - definition text in a document that is bound to the target
//!   (`documented`);
//! - a name whose binding is unproven or ambiguous (`candidate`), and a
//!   consumer that shares a writer's output field (`inferred`);
//! - a consumer that no evidence settles (`unknown`), with the missing
//!   evidence and a check that could settle it.
//!
//! No rule runs a test or a command. Every lookup is bounded, a cut is
//! reported, collections are ordered, and the same evidence always gives the
//! same answer.
use airk_core::{
    DocumentLocation,
    agent_assist::FileRole,
    change_map::{
        ChangeMapReply, ChangeMapRequest, ChangeRole, ChangeSubject, FilterEffect, LineLimit,
        MAX_CANDIDATES, MAX_END_CITATIONS, MAX_MAP_TARGETS, MAX_MISSING, MAX_RELATIONSHIPS,
        MissingEvidence, MissingKind, RELATED_SCHEMA, RULE_ASSIGNMENT, RULE_BINDING, RULE_CALL,
        RULE_CONFIGURATION, RULE_DEFINITION, RULE_DOCUMENT, RULE_ORDER, RULE_READER,
        RULE_SHARED_FIELD, RULE_TARGET, RULE_TEST, RULE_TRACE, RULE_UNPROVEN_CONSUMER,
        Relationship, RenamedImportSite, ResolvingCheck, RuleSupport, Support,
        member::{
            Binding, CALLS_PER_DEFINITION, DEFINITIONS_LOOKED_UP, DefinitionSite, Definitions,
            Found, Guard, LineSite, MemberRenamedImport, PathMatch, PlacesOutside,
            REFERENCES_PER_TARGET, Reference, UseKind,
        },
        names_symbol,
    },
    evidence_reference::reference_to,
    evidence_report::EvidenceCitation,
    index_catalog::{IndexId, SourceRootId},
    location_selection::Location,
    project_profile::{
        ClaimBasis, ClaimGap, MAX_CLAIM_TEXT, Relation, RelationTarget, RelationshipFocus, RuleRef,
        Subject,
    },
    result_page::{ResultCategory, ResultFilters, ResultOrder, ResultTotal},
};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Distinct words of a written change that are looked up.
pub(crate) const CHANGE_WORDS: usize = 24;
/// Steps a trace follows up through callers and down through callees.
pub(crate) const TRACE_STEPS: usize = 4;

const _: () = assert!(MAX_CANDIDATES == MAX_MAP_TARGETS);

/// Whether two places belong to one component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ownership {
    Same,
    Apart,
    /// No manifest of the selection settles one of them.
    Unproven,
    /// A lookup ended before it knew.
    Cut,
}

/// Admitted references to a target, together with which folders observed a
/// renamed import (or local export alias) whose alias uses were not followed.
#[derive(Clone, Debug)]
pub(super) struct FoundReferences {
    pub found: Found<Reference>,
    pub renamed_import_indexes: BTreeSet<IndexId>,
    pub renamed_import_in_test: bool,
    pub renamed_import_site: Option<MemberRenamedImport>,
}

impl From<Found<Reference>> for FoundReferences {
    fn from(found: Found<Reference>) -> Self {
        Self {
            found,
            renamed_import_indexes: BTreeSet::new(),
            renamed_import_in_test: false,
            renamed_import_site: None,
        }
    }
}

/// The read side of one canonical resolved selection. The native executor
/// implements it over the member publications it pinned; tests implement it
/// over hand-written evidence.
pub(super) trait SelectionEvidence {
    /// Whether a citation lies in an admitted member, root and path at the
    /// pinned revision.
    fn admits(&self, citation: &EvidenceCitation) -> bool;
    /// Whether a file location lies in an admitted member, root and path.
    fn admits_location(&self, at: &Location) -> bool;
    /// Admitted definitions whose qualified name ends with `written`, segment
    /// by segment, at most `max`. For a phrase or a requirement ID, the
    /// passages that define it.
    fn definitions(&mut self, written: &str, max: usize) -> Result<Definitions>;
    /// What an indexed path, or `path:line`, names.
    fn path(&mut self, path: &str, line: Option<usize>, max: usize) -> Result<PathMatch>;
    /// Admitted references whose written name could name `target`, outside
    /// its own definition, and an assignment for a value that the declaration
    /// itself writes, in index, root, path and line order, at most `max`
    /// after admission. Every distinct site is returned.
    fn references_to(&mut self, target: &DefinitionSite, max: usize) -> Result<FoundReferences>;
    /// Every call site written inside one definition, in file order.
    fn calls_in(&mut self, definition: &DefinitionSite, max: usize) -> Result<Found<Reference>>;
    /// Whether two places belong to one component, from pinned component and
    /// repository evidence. One root may hold several components.
    fn same_component(&mut self, left: &Location, right: &Location) -> Result<Ownership>;
    /// Whether a selected folder gave no evidence at all. Nothing is then
    /// unique or complete, and what the others hold still counts.
    fn unread(&self) -> bool {
        false
    }
}

/// The whole bounded, ordered answer. The executor cuts pages from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapAnswer {
    pub targets: Vec<Subject>,
    pub relationships: Vec<Relationship>,
    pub total: ResultTotal,
    pub missing: Vec<MissingEvidence>,
    pub filtered: FilterEffect,
    pub rules: Vec<RuleRef>,
    /// False when a lookup was cut before ranking, so later evidence could
    /// rank ahead of what is held. The executor then offers no continuation.
    pub stable: bool,
    /// True when anything other than a renamed import made the map partial
    /// (such as a cut lookup, unread folder, withheld condition, or relationship
    /// bound).
    pub limited: bool,
    /// Folders where an admitted file imports (or may import) a target under
    /// another name whose uses were not followed, or exports it locally under
    /// another name.
    pub renamed_import_indexes: Vec<IndexId>,
}

impl MapAnswer {
    /// One page, starting after `position` earlier results.
    pub fn page(&self, position: usize, limit: usize) -> Result<ChangeMapReply> {
        let start = position.min(self.relationships.len());
        let end = start.saturating_add(limit).min(self.relationships.len());
        let reply = ChangeMapReply {
            schema: RELATED_SCHEMA.into(),
            targets: self.targets.clone(),
            relationships: self.relationships[start..end].to_vec(),
            total: self.total,
            missing: self.missing.clone(),
            filtered: self.filtered.clone(),
            rules: self.rules.clone(),
            verification: Vec::new(),
        };
        reply.validate()?;
        Ok(reply)
    }

    /// Whether a page that ends after `position + limit` results may offer a
    /// continuation.
    pub fn continues(&self, position: usize, limit: usize) -> bool {
        self.stable && position.saturating_add(limit) < self.relationships.len()
    }

    /// The sorted version names that a page token's state digest binds. The
    /// executor adds the version names of its own evidence.
    pub fn version_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .rules
            .iter()
            .map(|rule| format!("airk.{}/{}", rule.id, rule.version))
            .collect();
        names.sort();
        names
    }
}

/// Every rule a map that starts from at least one target runs.
const MAP_RULES: [&RuleSupport; 12] = [
    &RULE_TARGET,
    &RULE_BINDING,
    &RULE_DEFINITION,
    &RULE_ASSIGNMENT,
    &RULE_CALL,
    &RULE_READER,
    &RULE_SHARED_FIELD,
    &RULE_TEST,
    &RULE_DOCUMENT,
    &RULE_CONFIGURATION,
    &RULE_UNPROVEN_CONSUMER,
    &RULE_ORDER,
];
/// Every rule a trace from one target runs.
const TRACE_RULES: [&RuleSupport; 5] = [
    &RULE_TARGET,
    &RULE_BINDING,
    &RULE_DEFINITION,
    &RULE_TRACE,
    &RULE_ORDER,
];
/// The rules of a map that abstained.
const ABSTAINED_RULES: [&RuleSupport; 2] = [&RULE_TARGET, &RULE_ORDER];

/// Map one change within the selection that `evidence` reads.
pub(crate) fn map_change(
    request: &ChangeMapRequest,
    evidence: &mut dyn SelectionEvidence,
) -> Result<MapAnswer> {
    let mut work = Work::new(evidence);
    if work.unread {
        work.partial = true;
        work.stable = false;
        work.note(
            ClaimGap::NoSupportingEvidence,
            MissingKind::Coverage,
            ResolvingCheck::FolderStatus,
        );
    }
    let targets = work.resolve(&request.subject)?;
    // Resolution proved a unique start only when no lookup was cut and no
    // competing seed stayed ambiguous.
    let start_proven = work.stable
        && !work
            .missing
            .iter()
            .any(|entry| entry.gap == ClaimGap::Ambiguous);
    let trace = request.focus == Some(RelationshipFocus::Trace);
    let mut rows = Vec::new();
    let abstained = if trace {
        let unique = targets.len() == 1 && start_proven;
        if unique {
            rows = work.trace(&targets[0])?;
        } else if !targets.is_empty() {
            work.note(
                if targets.len() > 1 || work.stable {
                    ClaimGap::Ambiguous
                } else {
                    ClaimGap::Budget
                },
                MissingKind::UniqueDefinition,
                ResolvingCheck::QualifyTarget,
            );
        }
        !unique
    } else {
        for target in &targets {
            work.target_rows(target, &mut rows)?;
        }
        rows.retain(|row| in_focus(request.focus, row));
        if !targets.is_empty() {
            for missing in map_gaps(
                request.focus,
                &rows,
                !work.renamed_import_indexes.is_empty(),
                work.renamed_import_in_test,
            ) {
                work.missing.insert(missing);
            }
        }
        targets.is_empty()
    };
    let rules: BTreeSet<RuleRef> = match (abstained, trace) {
        (true, _) => ABSTAINED_RULES.iter().map(|rule| rule.rule()).collect(),
        (false, true) => TRACE_RULES.iter().map(|rule| rule.rule()).collect(),
        (false, false) => MAP_RULES.iter().map(|rule| rule.rule()).collect(),
    };

    // Filters, then deduplication and ranking, then order.
    let mut filtered = FilterEffect::default();
    let mut hidden_roles = BTreeSet::new();
    rows.retain(|row| {
        let keep = passes(&request.filters, row);
        if !keep {
            filtered.hidden += 1;
            hidden_roles.insert(row.relationship.role);
        }
        keep
    });
    filtered.roles = hidden_roles.into_iter().collect();
    let ordered = order(deduplicate(rows), request.focus, request.order);
    if ordered.len() > MAX_RELATIONSHIPS {
        // The whole eligible sequence was ordered first, so the kept prefix
        // is stable.
        work.partial = true;
        work.note(
            ClaimGap::Budget,
            MissingKind::Coverage,
            ResolvingCheck::NarrowRequest,
        );
    }
    let relationships: Vec<Relationship> = ordered
        .into_iter()
        .take(MAX_RELATIONSHIPS)
        .map(|row| row.relationship)
        .collect();
    for relationship in &relationships {
        relationship.validate()?;
    }

    let has_renamed_import = !work.renamed_import_indexes.is_empty();
    if has_renamed_import {
        work.missing.insert(MissingEvidence {
            gap: ClaimGap::NoSupportingEvidence,
            evidence: MissingKind::RenamedImport,
            check: ResolvingCheck::ReadSource,
            line_limit: None,
            renamed_import: work.renamed_import_site.map(|site| RenamedImportSite {
                at: site.at,
                line: site.line,
            }),
        });
    }
    let mut missing: Vec<MissingEvidence> = std::mem::take(&mut work.missing).into_iter().collect();
    if missing.len() > MAX_MISSING {
        let coverage = gap(
            ClaimGap::Budget,
            MissingKind::Coverage,
            ResolvingCheck::NarrowRequest,
        );
        missing.retain(|entry| *entry != coverage);
        missing.truncate(MAX_MISSING - 1);
        missing.push(coverage);
        missing.sort();
        work.partial = true;
    }
    let count = relationships.len() as u64;
    let total = if abstained {
        ResultTotal::Unknown {}
    } else if work.partial || has_renamed_import {
        ResultTotal::AtLeast { count }
    } else {
        ResultTotal::Exact { count }
    };
    let mut subjects: Vec<Subject> = Vec::new();
    for target in targets {
        // Two definitions of one name on one line are one subject.
        if !subjects.contains(&target.subject) {
            subjects.push(target.subject);
        }
    }
    Ok(MapAnswer {
        targets: subjects,
        relationships,
        total,
        missing,
        filtered,
        rules: rules.into_iter().collect(),
        stable: work.stable,
        limited: work.partial,
        renamed_import_indexes: work.renamed_import_indexes.into_iter().collect(),
    })
}

/// One relationship with what ordering and filters need.
#[derive(Clone, Debug)]
struct Row {
    relationship: Relationship,
    file_role: FileRole,
    language: String,
}

/// Something conditional, or the gap that withholds it because its condition
/// cannot be represented completely.
type Guarded<T> = std::result::Result<T, ClaimGap>;

/// The citations at one end, the cited span first, and each guard's
/// expression and polarity, outermost first.
type Cited = (Vec<EvidenceCitation>, Vec<(String, bool)>);

fn guarded(span: &EvidenceCitation, guards: &[Guard], complete: bool) -> Guarded<Cited> {
    if !complete
        || guards
            .iter()
            .any(|guard| guard.expression.trim().is_empty())
    {
        return Err(ClaimGap::UnsupportedFormat);
    }
    let mut citations = vec![span.clone()];
    for guard in guards {
        if !citations.contains(&guard.citation) {
            citations.push(guard.citation.clone());
        }
    }
    if citations.len() > MAX_END_CITATIONS {
        return Err(ClaimGap::Budget);
    }
    let conjuncts = guards
        .iter()
        .map(|guard| (guard.expression.trim().to_owned(), guard.negated))
        .collect();
    Ok((citations, conjuncts))
}

/// One end of a relationship inside the selection: its subject, the cited
/// use or definition and its guards, and the guards' meaning.
#[derive(Clone, Debug)]
struct Side {
    subject: Subject,
    file_role: FileRole,
    language: String,
    citations: Vec<EvidenceCitation>,
    /// Each guard expression and whether it is negated, outermost first.
    conjuncts: Vec<(String, bool)>,
}

impl Side {
    /// A use, cited with its own guards.
    fn of_reference(reference: &Reference) -> Guarded<Self> {
        let (citations, conjuncts) = guarded(
            &reference.site.citation,
            &reference.guards,
            reference.guards_complete,
        )?;
        Ok(Self {
            subject: reference.site.subject.clone(),
            file_role: reference.site.file_role,
            language: reference.site.language.clone(),
            citations,
            conjuncts,
        })
    }

    /// A definition, cited with the guards under which it exists.
    fn of_definition(definition: &DefinitionSite) -> Guarded<Self> {
        let (citations, conjuncts) = guarded(
            &definition.citation,
            &definition.guards,
            definition.guards_complete,
        )?;
        Ok(Self {
            subject: definition.subject.clone(),
            file_role: definition.file_role,
            language: definition.language.clone(),
            citations,
            conjuncts,
        })
    }
}

/// The far end of a relationship.
enum Far {
    /// A definition or a use inside the selection, cited with its guards,
    /// which follow the near end's guards in the condition.
    Resolved(Side),
    Unresolved(String, Vec<Subject>),
    Outside,
    /// A consumer no evidence names.
    Unknown(String),
}

/// What one relationship is: its role, support, rule and relation.
type Kind<'a> = (ChangeRole, Support, &'a RuleSupport, Relation);

const DECLARES: Kind<'static> = (
    ChangeRole::EditSite,
    Support::Definition,
    &RULE_DEFINITION,
    Relation::Declares,
);

const DEFINES: Kind<'static> = (
    ChangeRole::Requirement,
    Support::DocumentedDefinition,
    &RULE_DOCUMENT,
    Relation::Documents,
);

/// One relationship. The condition composes the near end's guards, then the
/// far end's; it is withheld when it is too long to state.
fn build_row(
    (role, support, rule, relation): Kind<'_>,
    near: &Side,
    far: Far,
    mut missing: Vec<MissingEvidence>,
) -> Guarded<Row> {
    let (target, target_citations, far_conjuncts) = match far {
        Far::Resolved(side) => (
            RelationTarget::Resolved {
                subject: side.subject,
            },
            side.citations,
            side.conjuncts,
        ),
        Far::Unresolved(written, candidates) => (
            RelationTarget::Unresolved {
                written,
                candidates,
            },
            Vec::new(),
            Vec::new(),
        ),
        Far::Outside => {
            missing.push(gap(
                ClaimGap::OutsideSelection,
                MissingKind::TargetEnd,
                ResolvingCheck::WidenSelection,
            ));
            (RelationTarget::OutsideSelection {}, Vec::new(), Vec::new())
        }
        Far::Unknown(written) => (
            RelationTarget::Unresolved {
                written,
                candidates: Vec::new(),
            },
            Vec::new(),
            Vec::new(),
        ),
    };
    let conjuncts: Vec<(String, bool)> = near
        .conjuncts
        .iter()
        .cloned()
        .chain(far_conjuncts)
        .collect();
    let condition = condition(&conjuncts);
    if condition
        .as_ref()
        .is_some_and(|text| text.len() > MAX_CLAIM_TEXT)
    {
        return Err(ClaimGap::Budget);
    }
    missing.sort();
    missing.dedup();
    Ok(Row {
        file_role: near.file_role,
        language: near.language.clone(),
        relationship: Relationship {
            role,
            support,
            basis: support.basis(),
            subject: near.subject.clone(),
            relation,
            target,
            condition,
            rule: rule.rule(),
            reference: near.citations.first().and_then(reference_to),
            citations: near.citations.clone(),
            target_reference: target_citations.first().and_then(reference_to),
            target_citations,
            missing,
        },
    })
}

/// One trace step: each cited call to or from `far`, with both ends' guards.
fn step(kind: Kind<'_>, sites: &[&Reference], far: &DefinitionSite) -> Guarded<Vec<Row>> {
    let far = Side::of_definition(far)?;
    sites
        .iter()
        .map(|site| {
            build_row(
                kind,
                &Side::of_reference(site)?,
                Far::Resolved(far.clone()),
                Vec::new(),
            )
        })
        .collect()
}

/// A bound assignment to a target.
struct Writer {
    /// Its position in the target's references: each writer's rows are built
    /// from its own reference, even when several share one cited line.
    index: usize,
    /// `None` when its condition was withheld.
    side: Option<Side>,
    at: Location,
    field: Option<String>,
}

struct Work<'a> {
    evidence: &'a mut dyn SelectionEvidence,
    lookups: BTreeMap<String, Definitions>,
    missing: BTreeSet<MissingEvidence>,
    /// Something was cut or withheld: the total is a lower bound.
    partial: bool,
    /// No lookup was cut before ranking.
    stable: bool,
    /// A selected folder gave no evidence.
    unread: bool,
    /// Folders that saw a renamed import (or local export alias) of a target.
    renamed_import_indexes: BTreeSet<IndexId>,
    /// At least one such renamed import lies in an admitted test file.
    renamed_import_in_test: bool,
    /// Best admitted renamed-import site across all targets (bound preferred
    /// over unproven, then ordered by index, source folder, path and line).
    renamed_import_site: Option<MemberRenamedImport>,
}

/// The enclosing definition of a use, with its own range and guards.
fn enclosing(site: &LineSite) -> Option<DefinitionSite> {
    site.definition.as_deref().cloned()
}

impl<'a> Work<'a> {
    fn new(evidence: &'a mut dyn SelectionEvidence) -> Self {
        Self {
            unread: evidence.unread(),
            evidence,
            lookups: BTreeMap::new(),
            missing: BTreeSet::new(),
            partial: false,
            stable: true,
            renamed_import_indexes: BTreeSet::new(),
            renamed_import_in_test: false,
            renamed_import_site: None,
        }
    }

    fn note(&mut self, gap_kind: ClaimGap, evidence: MissingKind, check: ResolvingCheck) {
        self.missing.insert(gap(gap_kind, evidence, check));
    }

    /// No admitted definition was found. While a selected folder gave no
    /// evidence, only its own gap is known: the definition may be there.
    fn absent(&mut self, outside: bool) {
        if self.unread {
            return;
        }
        let (gap_kind, check) = if outside {
            (ClaimGap::OutsideSelection, ResolvingCheck::WidenSelection)
        } else {
            (
                ClaimGap::NoSupportingEvidence,
                ResolvingCheck::QualifyTarget,
            )
        };
        self.note(gap_kind, MissingKind::Definition, check);
    }

    /// A start was found. A selected folder without an answer may hold another
    /// one, so it is not said to be the only one.
    fn found_start(&mut self) {
        if self.unread {
            self.note(
                ClaimGap::NoSupportingEvidence,
                MissingKind::UniqueDefinition,
                ResolvingCheck::FolderStatus,
            );
        }
    }

    /// What a cut lookup of one name still proves. It proves neither a missing
    /// definition, nor one only outside the selection, nor a unique one, but
    /// each definition that a folder did name stays.
    fn partial_start(&mut self, found: Definitions) -> Vec<DefinitionSite> {
        self.note(
            ClaimGap::Budget,
            MissingKind::UniqueDefinition,
            ResolvingCheck::QualifyTarget,
        );
        if !found.proven || found.inside.len() > MAX_MAP_TARGETS {
            return Vec::new();
        }
        if found.inside.len() > 1 {
            self.ambiguous_start();
        }
        found.inside
    }

    /// Several definitions could be meant, or one whose module nothing proves.
    fn ambiguous_start(&mut self) {
        self.note(
            ClaimGap::Ambiguous,
            MissingKind::UniqueDefinition,
            ResolvingCheck::QualifyTarget,
        );
    }

    /// Whether two places belong to one component, when something settles it. A
    /// lookup that was cut is a cut of the map.
    fn same_component(&mut self, left: &Location, right: &Location) -> Result<Option<bool>> {
        Ok(match self.evidence.same_component(left, right)? {
            Ownership::Same => Some(true),
            Ownership::Apart => Some(false),
            Ownership::Unproven => None,
            Ownership::Cut => {
                self.cut();
                None
            }
        })
    }

    /// A lookup was cut before ranking. The coverage gap is the map's, so
    /// filters, focus and pages cannot hide it.
    fn cut(&mut self) {
        self.partial = true;
        self.stable = false;
        self.note(
            ClaimGap::Budget,
            MissingKind::Coverage,
            ResolvingCheck::NarrowRequest,
        );
    }

    /// A conditional relationship could not be represented completely.
    fn withhold(&mut self, gap_kind: ClaimGap) {
        self.partial = true;
        self.note(gap_kind, MissingKind::Condition, ResolvingCheck::ReadSource);
    }

    fn admit(&self, citation: &EvidenceCitation) -> Result<()> {
        ensure!(
            self.evidence.admits(citation),
            "the evidence seam returned an item outside the selection"
        );
        Ok(())
    }

    fn admit_guards(&self, guards: &[Guard], at: &Location) -> Result<()> {
        for guard in guards {
            self.admit(&guard.citation)?;
            ensure!(
                guard.citation.at == *at,
                "a guard lies in another file than what it guards"
            );
        }
        Ok(())
    }

    fn admit_definition(&self, definition: &DefinitionSite) -> Result<()> {
        self.admit(&definition.citation)?;
        ensure!(
            definition.subject.at == definition.citation.at,
            "a definition is cited in another file"
        );
        self.admit_guards(&definition.guards, &definition.citation.at)
    }

    fn admit_reference(&self, reference: &Reference) -> Result<()> {
        let site = &reference.site;
        self.admit(&site.citation)?;
        ensure!(
            site.subject.at == site.citation.at,
            "a reference is cited in another file than its subject"
        );
        if let Some(definition) = &site.definition {
            self.admit_definition(definition)?;
            ensure!(
                definition.citation.at == site.citation.at && definition.subject == site.subject,
                "an enclosing definition lies in another file or names another subject"
            );
        }
        self.admit_guards(&reference.guards, &site.citation.at)?;
        if let Some(link) = &reference.link {
            self.admit(link)?;
        }
        if let Binding::Bound(definition) = &reference.binding {
            self.admit_definition(definition)?;
        }
        Ok(())
    }

    /// Admitted definitions of one written name, looked up once per map. An
    /// incomplete lookup is a cut where it is read.
    fn definitions(&mut self, written: &str) -> Result<Definitions> {
        if let Some(found) = self.lookups.get(written) {
            return Ok(found.clone());
        }
        let found = self.evidence.definitions(written, DEFINITIONS_LOOKED_UP)?;
        for definition in &found.inside {
            self.admit_definition(definition)?;
        }
        if !found.complete {
            self.cut();
        }
        self.lookups.insert(written.to_owned(), found.clone());
        Ok(found)
    }

    fn references(&mut self, target: &DefinitionSite) -> Result<Found<Reference>> {
        let matched = self.evidence.references_to(target, REFERENCES_PER_TARGET)?;
        for reference in &matched.found.items {
            self.admit_reference(reference)?;
        }
        if !matched.found.complete {
            self.cut();
        }
        if let Some(site) = matched.renamed_import_site {
            ensure!(
                self.evidence.admits_location(&site.at),
                "the evidence seam returned a renamed import outside the selection"
            );
            MemberRenamedImport::keep_earlier(&mut self.renamed_import_site, site);
        }
        if !matched.renamed_import_indexes.is_empty() {
            self.renamed_import_indexes
                .extend(matched.renamed_import_indexes);
            self.renamed_import_in_test |= matched.renamed_import_in_test;
        }
        Ok(matched.found)
    }

    fn calls(&mut self, definition: &DefinitionSite) -> Result<Found<Reference>> {
        let found = self.evidence.calls_in(definition, CALLS_PER_DEFINITION)?;
        for call in &found.items {
            self.admit_reference(call)?;
        }
        if !found.complete {
            self.cut();
        }
        Ok(found)
    }

    /// The admitted definitions an unbound name could mean, and what the row
    /// lacks. `cut` says that something else that could bind the name was
    /// cut.
    fn candidates(
        &mut self,
        written: &str,
        cut: bool,
    ) -> Result<(Vec<Subject>, Vec<MissingEvidence>)> {
        let found = self.definitions(written)?;
        let mut subjects: Vec<Subject> = Vec::new();
        for definition in &found.inside {
            if !subjects.contains(&definition.subject) {
                subjects.push(definition.subject.clone());
            }
        }
        Ok(candidate_list(
            subjects,
            cut || !found.complete || self.unread,
        ))
    }

    /// The near end of a reference, or `None` when its condition cannot be
    /// represented. A withheld relationship is reported.
    fn side(&mut self, reference: &Reference) -> Option<Side> {
        match Side::of_reference(reference) {
            Ok(side) => Some(side),
            Err(gap_kind) => {
                self.withhold(gap_kind);
                None
            }
        }
    }

    /// A definition as an end, or `None` when the guards under which it
    /// exists cannot be represented. A withheld relationship is reported.
    fn definition_side(&mut self, definition: &DefinitionSite) -> Option<Side> {
        match Side::of_definition(definition) {
            Ok(side) => Some(side),
            Err(gap_kind) => {
                self.withhold(gap_kind);
                None
            }
        }
    }

    /// A bound definition as the far end, with its guards and citations, and
    /// the place in its file that makes the link.
    fn resolved(
        &mut self,
        definition: &DefinitionSite,
        link: Option<&EvidenceCitation>,
    ) -> Option<Far> {
        let mut side = self.definition_side(definition)?;
        if let Some(link) = link.filter(|link| !side.citations.contains(link)) {
            if side.citations.len() == MAX_END_CITATIONS {
                self.withhold(ClaimGap::Budget);
                return None;
            }
            side.citations.push(link.clone());
        }
        Some(Far::Resolved(side))
    }

    /// One relationship, or `None` when its condition is withheld. A
    /// withheld relationship is reported.
    fn row(
        &mut self,
        kind: Kind<'_>,
        near: &Side,
        far: Far,
        missing: Vec<MissingEvidence>,
    ) -> Option<Row> {
        match build_row(kind, near, far, missing) {
            Ok(row) => Some(row),
            Err(gap_kind) => {
                self.withhold(gap_kind);
                None
            }
        }
    }

    /// `map.definition`: the definition declares itself, under its own
    /// guards. A passage that defines a requirement ID or a phrase documents
    /// it (`map.document`).
    fn declares(&mut self, definition: &DefinitionSite) -> Option<Row> {
        let own = self.definition_side(definition)?;
        let far = Far::Resolved(Side {
            conjuncts: Vec::new(),
            ..own.clone()
        });
        let kind = if definition.file_role == FileRole::Document {
            DEFINES
        } else {
            DECLARES
        };
        self.row(kind, &own, far, Vec::new())
    }

    /// `map.target`: the definitions the map starts from.
    fn resolve(&mut self, subject: &ChangeSubject) -> Result<Vec<DefinitionSite>> {
        match subject {
            ChangeSubject::Target { target } => self.resolve_target(target.trim()),
            ChangeSubject::Change { change } => self.resolve_change(change),
        }
    }

    fn resolve_target(&mut self, target: &str) -> Result<Vec<DefinitionSite>> {
        let Some((path, line)) = split_line(target) else {
            // A line that is zero or too large names nothing; it is never
            // read as the whole file.
            self.note(
                ClaimGap::NoSupportingEvidence,
                MissingKind::Definition,
                ResolvingCheck::QualifyTarget,
            );
            return Ok(Vec::new());
        };
        let explicit_path = explicit_path(path, line);
        if !explicit_path {
            // Asked beside the path, so that one round of questions holds both.
            // A folder that stalls in it then takes from no other folder what
            // that one says about the name.
            self.evidence.definitions(target, DEFINITIONS_LOOKED_UP)?;
        }
        // A bare word is a file only when the selection indexes one.
        match self.evidence.path(path, line, DEFINITIONS_LOOKED_UP)? {
            PathMatch::Found(found) => {
                for definition in &found.items {
                    self.admit_definition(definition)?;
                }
                if !found.complete {
                    self.cut();
                }
                if !found.complete || found.items.len() > MAX_MAP_TARGETS {
                    self.note(
                        ClaimGap::Budget,
                        MissingKind::UniqueDefinition,
                        ResolvingCheck::QualifyTarget,
                    );
                    return Ok(Vec::new());
                }
                if found.items.is_empty() {
                    self.absent(false);
                } else {
                    self.found_start();
                }
                return Ok(found.items);
            }
            PathMatch::LineOutOfRange { path, total_lines } => {
                if !self.unread {
                    self.missing.insert(MissingEvidence {
                        gap: ClaimGap::NoSupportingEvidence,
                        evidence: MissingKind::LineOutOfRange,
                        check: ResolvingCheck::ChooseValidLine,
                        line_limit: Some(LineLimit { path, total_lines }),
                        renamed_import: None,
                    });
                }
                return Ok(Vec::new());
            }
            PathMatch::Copies => {
                self.ambiguous_start();
                return Ok(Vec::new());
            }
            PathMatch::Cut => {
                self.cut();
                let found = if explicit_path {
                    Definitions::cut()
                } else {
                    self.definitions(target)?
                };
                return Ok(self.partial_start(found));
            }
            PathMatch::Outside => {
                self.absent(true);
                return Ok(Vec::new());
            }
            // The merged answer has no second place outside.
            PathMatch::Absent | PathMatch::OutsideTwice => {}
        }
        if explicit_path {
            self.absent(false);
            return Ok(Vec::new());
        }
        let found = self.definitions(target)?;
        if !found.complete {
            // The cut is recorded.
            return Ok(self.partial_start(found));
        }
        if found.inside.is_empty() {
            self.absent(found.outside == PlacesOutside::One);
            return Ok(Vec::new());
        }
        if !found.proven {
            self.ambiguous_start();
            return Ok(Vec::new());
        }
        if found.inside.len() > 1 {
            self.ambiguous_start();
        }
        if found.inside.len() > MAX_MAP_TARGETS {
            return Ok(Vec::new());
        }
        self.found_start();
        Ok(found.inside)
    }

    fn resolve_change(&mut self, change: &str) -> Result<Vec<DefinitionSite>> {
        let mut words: Vec<&str> = Vec::new();
        for word in change
            .split(|c: char| {
                c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')' | '`' | '"' | '\'')
            })
            .map(|word| word.trim_end_matches(['.', ':', '!', '?']))
        {
            if usable_name(word) && !words.contains(&word) {
                words.push(word);
            }
        }
        // Distinct words are counted before any is dropped.
        if words.len() > CHANGE_WORDS {
            self.cut();
            words.truncate(CHANGE_WORDS);
        }
        let mut targets: Vec<DefinitionSite> = Vec::new();
        for word in words {
            let found = self.definitions(word)?;
            if !found.complete {
                // The cut is recorded; the word may name a definition the
                // lookup did not return, so it neither seeds the map nor
                // reports a missing or outside definition.
                continue;
            }
            match found.inside.as_slice() {
                [] if found.outside == PlacesOutside::One => self.absent(true),
                [] => {}
                // An ordinary word is not the name of some variable.
                sites if sites.iter().all(|site| site.declared) && !written_as_code(word) => {}
                [only] if found.proven => {
                    self.found_start();
                    if !targets.iter().any(|target| target.subject == only.subject) {
                        targets.push(only.clone());
                    }
                }
                _ => self.ambiguous_start(),
            }
        }
        // Distinct targets are counted before any is dropped.
        if targets.len() > MAX_MAP_TARGETS {
            self.cut();
            targets.truncate(MAX_MAP_TARGETS);
        }
        if targets.is_empty() && self.missing.is_empty() {
            self.absent(false);
        }
        Ok(targets)
    }

    /// Every rule except the trace, for one target.
    fn target_rows(&mut self, target: &DefinitionSite, rows: &mut Vec<Row>) -> Result<()> {
        let start = rows.len();
        rows.extend(self.declares(target));

        let found = self.references(target)?;
        // A cut scan cannot show that the writers it holds are all of them.
        let complete = found.complete && !self.unread;
        let references = found.items;
        let bound = |reference: &Reference| matches!(&reference.binding, Binding::Bound(definition) if definition.subject == target.subject);

        // The writers first: map.shared-field and map.unproven-consumer read
        // them.
        let mut writers: Vec<Writer> = Vec::new();
        for (index, reference) in references.iter().enumerate() {
            if reference.site.file_role == FileRole::Source
                && reference.kind == UseKind::Assignment
                && bound(reference)
            {
                writers.push(Writer {
                    index,
                    side: self.side(reference),
                    at: reference.site.citation.at.clone(),
                    field: reference.field.clone(),
                });
            }
        }

        for (index, reference) in references.iter().enumerate() {
            let mine = match &reference.binding {
                Binding::Bound(definition) => {
                    if definition.subject != target.subject {
                        continue;
                    }
                    true
                }
                Binding::Unproven | Binding::CitedCells { .. } | Binding::Member => false,
                Binding::Outside | Binding::Elsewhere => continue,
            };
            let kind = if target.file_role == FileRole::Document {
                Some(passage_kind(reference))
            } else {
                reference_kind(reference, mine)
            };
            let Some(kind) = kind else {
                continue;
            };
            if mine {
                let side = if kind.0 == ChangeRole::EditSite {
                    // A writer: its own side, already built.
                    writers
                        .iter()
                        .find(|writer| writer.index == index)
                        .and_then(|writer| writer.side.clone())
                } else {
                    self.side(reference)
                };
                let Some(side) = side else {
                    continue;
                };
                let Some(far) = self.resolved(target, reference.link.as_ref()) else {
                    continue;
                };
                let missing = if kind.0 == ChangeRole::Test && kind.1 == Support::Reference {
                    vec![gap(
                        ClaimGap::NoSupportingEvidence,
                        MissingKind::Assertion,
                        ResolvingCheck::ReadTest,
                    )]
                } else {
                    Vec::new()
                };
                rows.extend(self.row(kind, &side, far, missing));
                continue;
            }
            let Some(side) = self.side(reference) else {
                continue;
            };
            // map.shared-field: an unbound read of the output field that a
            // bound writer writes.
            let field_reader = reference.kind == UseKind::Read
                && reference.site.file_role == FileRole::Source
                && reference.field.is_some();
            let sharing: Vec<&Writer> = if field_reader {
                writers
                    .iter()
                    .filter(|writer| writer.field == reference.field)
                    .collect()
            } else {
                Vec::new()
            };
            if sharing.iter().any(|writer| writer.side.is_none()) {
                // A writer of this field had its condition withheld, so the
                // connection cannot be stated completely. The withheld
                // condition is already reported.
                continue;
            }
            let writer_sides: Vec<&Side> = sharing
                .iter()
                .filter_map(|writer| writer.side.as_ref())
                .collect();
            let mut writer_subjects: Vec<Subject> = Vec::new();
            for writer in &writer_sides {
                if !writer_subjects.contains(&writer.subject) {
                    writer_subjects.push(writer.subject.clone());
                }
            }
            match (writer_subjects.len(), complete) {
                (0, _) => {
                    let (candidates, missing) =
                        self.candidates(&reference.written, field_reader && !complete)?;
                    rows.extend(self.row(
                        kind,
                        &side,
                        Far::Unresolved(reference.written.clone(), candidates),
                        missing,
                    ));
                }
                (1, true) => {
                    // One writing definition in a complete scan: one result
                    // per writing site, each with the writer's own guards.
                    for writer in writer_sides {
                        rows.extend(self.row(
                            (
                                ChangeRole::PossibleConsumer,
                                Support::SharedField,
                                &RULE_SHARED_FIELD,
                                Relation::Consumes,
                            ),
                            &side,
                            Far::Resolved(writer.clone()),
                            Vec::new(),
                        ));
                    }
                }
                _ => {
                    // Several definitions write the field, or a cut scan
                    // may hold only some of them: the reader is a candidate
                    // naming the writers it has, with any cut disclosed.
                    let (candidates, missing) = candidate_list(writer_subjects, !complete);
                    rows.extend(self.row(
                        (
                            ChangeRole::PossibleConsumer,
                            Support::Candidate,
                            &RULE_SHARED_FIELD,
                            Relation::Consumes,
                        ),
                        &side,
                        Far::Unresolved(reference.written.clone(), candidates),
                        missing,
                    ));
                }
            }
        }

        // map.call: every call site inside the target.
        for call in self.calls(target)?.items {
            if call.kind != UseKind::Call {
                continue;
            }
            match &call.binding {
                Binding::Bound(definition) if definition.subject == target.subject => {}
                Binding::Elsewhere => {}
                // Nothing in the selection has its name, and what the value is
                // stays open.
                Binding::Member => self.note(
                    ClaimGap::NoSupportingEvidence,
                    MissingKind::Binding,
                    ResolvingCheck::ReadSource,
                ),
                Binding::Bound(definition) => {
                    let Some(side) = self.side(&call) else {
                        continue;
                    };
                    let Some(far) = self.resolved(definition, call.link.as_ref()) else {
                        continue;
                    };
                    rows.extend(self.row(
                        (
                            ChangeRole::EditSite,
                            Support::Call,
                            &RULE_CALL,
                            Relation::Calls,
                        ),
                        &side,
                        far,
                        Vec::new(),
                    ));
                }
                Binding::Outside => {
                    let Some(side) = self.side(&call) else {
                        continue;
                    };
                    rows.extend(self.row(
                        (
                            ChangeRole::EditSite,
                            Support::Candidate,
                            &RULE_CALL,
                            Relation::Calls,
                        ),
                        &side,
                        Far::Outside,
                        Vec::new(),
                    ));
                }
                Binding::Unproven | Binding::CitedCells { .. } => {
                    // A callee without a name has no candidates to look for.
                    let (candidates, missing) = if names_symbol(&call.written) {
                        self.candidates(&call.written, false)?
                    } else {
                        candidate_list(Vec::new(), false)
                    };
                    let Some(side) = self.side(&call) else {
                        continue;
                    };
                    rows.extend(self.row(
                        (
                            ChangeRole::EditSite,
                            Support::Candidate,
                            &RULE_CALL,
                            Relation::Calls,
                        ),
                        &side,
                        Far::Unresolved(call.written.clone(), candidates),
                        missing,
                    ));
                }
            }
        }

        // map.unproven-consumer: each bound write whose downstream
        // consumption is unproven.
        let target_side = Side::of_definition(target).ok();
        for writer in &writers {
            let mut downstream = false;
            for reference in &references {
                if reference.site.file_role != FileRole::Source
                    || reference.kind != UseKind::Read
                    || !bound(reference)
                    || reference.field.is_none()
                    || reference.field != writer.field
                {
                    continue;
                }
                // Only a citable read, whose own relationship is stated in
                // full, settles the consumer.
                let (Ok(reader), Some(target_side), Some(kind)) = (
                    Side::of_reference(reference),
                    &target_side,
                    reference_kind(reference, true),
                ) else {
                    continue;
                };
                if build_row(
                    kind,
                    &reader,
                    Far::Resolved(target_side.clone()),
                    Vec::new(),
                )
                .is_err()
                {
                    continue;
                }
                // It must apply in the writer's guarded case: every guard of
                // the read is one of the writer's, with the same polarity.
                let applies = reader.conjuncts.iter().all(|conjunct| {
                    writer
                        .side
                        .as_ref()
                        .is_some_and(|side| side.conjuncts.contains(conjunct))
                });
                if applies
                    && self.same_component(&reference.site.citation.at, &writer.at)? == Some(false)
                {
                    downstream = true;
                    break;
                }
            }
            if downstream {
                continue;
            }
            let mut beyond = false;
            for row in &rows[start..] {
                let relationship = &row.relationship;
                if relationship.role != ChangeRole::PossibleConsumer {
                    continue;
                }
                if relationship.basis != ClaimBasis::Observed
                    || self.same_component(&relationship.subject.at, &writer.at)? != Some(true)
                {
                    beyond = true;
                    break;
                }
            }
            let lacking = if beyond {
                gap(
                    ClaimGap::NoSupportingEvidence,
                    MissingKind::EndToEndTest,
                    ResolvingCheck::EndToEndTest,
                )
            } else {
                gap(
                    ClaimGap::NoSupportingEvidence,
                    MissingKind::Consumer,
                    ResolvingCheck::ConsumerCheck,
                )
            };
            // Repeated for the map, so filters and pages cannot hide it.
            self.missing.insert(lacking.clone());
            if let Some(side) = &writer.side {
                rows.extend(self.row(
                    (
                        ChangeRole::Compatibility,
                        Support::Missing,
                        &RULE_UNPROVEN_CONSUMER,
                        Relation::Produces,
                    ),
                    side,
                    Far::Unknown(target.subject.name.clone()),
                    vec![lacking],
                ));
            }
        }
        Ok(())
    }

    /// The trace stopped before the end of its path.
    fn stop(&mut self, gap_kind: ClaimGap, check: ResolvingCheck) {
        if gap_kind == ClaimGap::Budget {
            self.partial = true;
        }
        self.note(gap_kind, MissingKind::TraceStep, check);
    }

    /// Rows for one trace step, or `None` when a condition at either end was
    /// withheld. Both the withheld condition and the ended path are
    /// reported.
    fn step_rows(
        &mut self,
        kind: Kind<'_>,
        sites: &[&Reference],
        far: &DefinitionSite,
    ) -> Option<Vec<Row>> {
        match step(kind, sites, far) {
            Ok(rows) => Some(rows),
            Err(gap_kind) => {
                self.withhold(gap_kind);
                self.stop(gap_kind, ResolvingCheck::ReadSource);
                None
            }
        }
    }

    /// `map.trace`: bound callers up, the target, bound callees down, in
    /// path order. Each step needs a complete lookup and exactly one bound
    /// caller or callee.
    fn trace(&mut self, start: &DefinitionSite) -> Result<Vec<Row>> {
        let caller_kind = (
            ChangeRole::PossibleConsumer,
            Support::Call,
            &RULE_TRACE,
            Relation::Calls,
        );
        let callee_kind = (
            ChangeRole::EditSite,
            Support::Call,
            &RULE_TRACE,
            Relation::Calls,
        );
        let mut visited: Vec<Subject> = vec![start.subject.clone()];
        let mut up: Vec<Vec<Row>> = Vec::new();
        let mut current = start.clone();
        for step in 0..=TRACE_STEPS {
            let found = self.references(&current)?;
            if !found.complete {
                self.stop(ClaimGap::Budget, ResolvingCheck::NarrowRequest);
                break;
            }
            let calls: Vec<&Reference> = found
                .items
                .iter()
                .filter(|reference| {
                    reference.site.file_role == FileRole::Source && reference.kind == UseKind::Call
                })
                .collect();
            let open = calls.iter().any(|reference| unproven(&reference.binding));
            let bound: Vec<&Reference> = calls
                .iter()
                .copied()
                .filter(|reference| {
                    matches!(&reference.binding, Binding::Bound(definition) if definition.subject == current.subject)
                })
                .collect();
            if bound.is_empty() && !open {
                break;
            }
            if step == TRACE_STEPS {
                self.stop(ClaimGap::Budget, ResolvingCheck::NarrowRequest);
                break;
            }
            if open {
                self.stop(ClaimGap::NoSupportingEvidence, ResolvingCheck::ReadSource);
                break;
            }
            let caller = &bound[0].site.subject;
            if bound
                .iter()
                .any(|reference| &reference.site.subject != caller)
            {
                self.stop(ClaimGap::Ambiguous, ResolvingCheck::ReadSource);
                break;
            }
            if visited.contains(caller) {
                self.stop(ClaimGap::Ambiguous, ResolvingCheck::ReadSource);
                break;
            }
            let Some(rows) = self.step_rows(caller_kind, &bound, &current) else {
                break;
            };
            up.push(rows);
            // A call outside any definition ends the path at its file.
            let Some(definition) = enclosing(&bound[0].site) else {
                break;
            };
            visited.push(definition.subject.clone());
            current = definition;
        }
        let mut rows: Vec<Row> = up.into_iter().rev().flatten().collect();
        rows.extend(self.declares(start));

        let mut current = start.clone();
        for step in 0..=TRACE_STEPS {
            let found = self.calls(&current)?;
            if !found.complete {
                self.stop(ClaimGap::Budget, ResolvingCheck::NarrowRequest);
                break;
            }
            let calls: Vec<&Reference> = found
                .items
                .iter()
                .filter(|call| {
                    call.kind == UseKind::Call && !matches!(call.binding, Binding::Elsewhere)
                })
                .collect();
            if calls.is_empty() {
                break;
            }
            if step == TRACE_STEPS {
                self.stop(ClaimGap::Budget, ResolvingCheck::NarrowRequest);
                break;
            }
            if calls.iter().any(|call| unproven(&call.binding)) {
                self.stop(ClaimGap::NoSupportingEvidence, ResolvingCheck::ReadSource);
                break;
            }
            if calls
                .iter()
                .any(|call| matches!(call.binding, Binding::Outside))
            {
                self.stop(ClaimGap::OutsideSelection, ResolvingCheck::WidenSelection);
                break;
            }
            let mut callees: Vec<&DefinitionSite> = Vec::new();
            for call in &calls {
                if let Binding::Bound(definition) = &call.binding
                    && !callees
                        .iter()
                        .any(|callee| callee.subject == definition.subject)
                {
                    callees.push(definition.as_ref());
                }
            }
            let [callee] = callees.as_slice() else {
                self.stop(ClaimGap::Ambiguous, ResolvingCheck::ReadSource);
                break;
            };
            let callee = (*callee).clone();
            if visited.contains(&callee.subject) {
                self.stop(ClaimGap::Ambiguous, ResolvingCheck::ReadSource);
                break;
            }
            let Some(step_rows) = self.step_rows(callee_kind, &calls, &callee) else {
                break;
            };
            rows.extend(step_rows);
            visited.push(callee.subject.clone());
            current = callee;
        }
        Ok(rows)
    }
}

/// Nothing ties the name to one definition. The reader of the selection has
/// settled the two kinds that need the other folders before a rule sees them.
fn unproven(binding: &Binding) -> bool {
    matches!(
        binding,
        Binding::Unproven | Binding::CitedCells { .. } | Binding::Member
    )
}

/// The role, support, rule and relation of a reference to the target, or
/// `None` when it states no relationship.
fn reference_kind(reference: &Reference, bound: bool) -> Option<Kind<'static>> {
    use ChangeRole::{Compatibility, EditSite, PossibleConsumer, Requirement, Test};
    let settled = |support: Support| if bound { support } else { Support::Candidate };
    let kind = match (reference.site.file_role, reference.kind) {
        (FileRole::Document, UseKind::DocumentDefinition) => (
            Requirement,
            settled(Support::DocumentedDefinition),
            &RULE_DOCUMENT,
            Relation::Documents,
        ),
        (FileRole::Document, _) => (
            Requirement,
            settled(Support::Reference),
            &RULE_DOCUMENT,
            Relation::Mentions,
        ),
        (FileRole::Configuration | FileRole::Build, _) => (
            Compatibility,
            settled(Support::Reference),
            &RULE_CONFIGURATION,
            Relation::References,
        ),
        (FileRole::Test, UseKind::Assertion) => (
            Test,
            settled(Support::SourceCheck),
            &RULE_TEST,
            Relation::Tests,
        ),
        (FileRole::Test, UseKind::Mention | UseKind::DocumentDefinition) => (
            Test,
            settled(Support::Reference),
            &RULE_TEST,
            Relation::Mentions,
        ),
        (FileRole::Test, _) => (
            Test,
            settled(Support::Reference),
            &RULE_TEST,
            Relation::References,
        ),
        (FileRole::Source, UseKind::Assignment) => (
            EditSite,
            settled(Support::Assignment),
            &RULE_ASSIGNMENT,
            Relation::Produces,
        ),
        (FileRole::Source, UseKind::Read | UseKind::Assertion) => (
            PossibleConsumer,
            settled(Support::Read),
            &RULE_READER,
            Relation::Consumes,
        ),
        (FileRole::Source, UseKind::Import) => (
            PossibleConsumer,
            settled(Support::Import),
            &RULE_READER,
            Relation::Imports,
        ),
        (FileRole::Source, UseKind::Call) => (
            PossibleConsumer,
            settled(Support::Call),
            &RULE_CALL,
            Relation::Calls,
        ),
        (FileRole::Source, UseKind::Mention | UseKind::DocumentDefinition) => return None,
    };
    Some(kind)
}

/// A place that names a requirement ID or a phrase which one passage defines.
/// The name alone never shows that the place carries the requirement out.
fn passage_kind(reference: &Reference) -> Kind<'static> {
    let (role, rule, relation) = match reference.site.file_role {
        FileRole::Source => (ChangeRole::EditSite, &RULE_DOCUMENT, Relation::References),
        FileRole::Test => (ChangeRole::Test, &RULE_TEST, Relation::References),
        FileRole::Document => (ChangeRole::Requirement, &RULE_DOCUMENT, Relation::Mentions),
        FileRole::Configuration | FileRole::Build => (
            ChangeRole::Compatibility,
            &RULE_CONFIGURATION,
            Relation::References,
        ),
    };
    (role, Support::Candidate, rule, relation)
}

/// A candidate list cut to its bound, and what an unbound row lacks.
fn candidate_list(
    mut subjects: Vec<Subject>,
    truncated: bool,
) -> (Vec<Subject>, Vec<MissingEvidence>) {
    let truncated = truncated || subjects.len() > MAX_CANDIDATES;
    subjects.truncate(MAX_CANDIDATES);
    let mut missing = vec![gap(
        if subjects.len() > 1 || truncated {
            ClaimGap::Ambiguous
        } else {
            ClaimGap::NoSupportingEvidence
        },
        MissingKind::Binding,
        ResolvingCheck::ReadSource,
    )];
    if truncated {
        missing.push(gap(
            ClaimGap::Budget,
            MissingKind::UniqueDefinition,
            ResolvingCheck::QualifyTarget,
        ));
    }
    (subjects, missing)
}

/// One unnegated guard is kept as written. Otherwise each guard is
/// parenthesized, negated with `!` where needed and joined with ` && `.
fn condition(conjuncts: &[(String, bool)]) -> Option<String> {
    match conjuncts {
        [] => None,
        [(expression, false)] => Some(expression.clone()),
        _ => Some(
            conjuncts
                .iter()
                .map(|(expression, negated)| {
                    if *negated {
                        format!("!({expression})")
                    } else {
                        format!("({expression})")
                    }
                })
                .collect::<Vec<_>>()
                .join(" && "),
        ),
    }
}

fn gap(gap: ClaimGap, evidence: MissingKind, check: ResolvingCheck) -> MissingEvidence {
    MissingEvidence {
        gap,
        evidence,
        check,
        line_limit: None,
        renamed_import: None,
    }
}

/// A target can name an indexed file even when it has no slash or line suffix.
/// In particular, a bare name may be a root file in any selected member.
pub fn names_path(subject: &ChangeSubject) -> bool {
    matches!(subject, ChangeSubject::Target { .. })
}

fn explicit_path(path: &str, line: Option<usize>) -> bool {
    line.is_some() || path.contains(['/', '\\'])
}

/// Split a one-based line number only at a final all-digit suffix.
fn split_line(target: &str) -> Option<(&str, Option<usize>)> {
    match target.rsplit_once(':') {
        Some((path, line))
            if !path.is_empty() && !line.is_empty() && line.bytes().all(|b| b.is_ascii_digit()) =>
        {
            match line.parse::<usize>() {
                Ok(line) if line > 0 => Some((path, Some(line))),
                _ => None,
            }
        }
        _ => Some((target, None)),
    }
}

/// A name of several parts, which no ordinary text has: `due_date`, `dueDate`
/// or `Row.due`.
fn written_as_code(word: &str) -> bool {
    word.contains(['_', '.', ':', '$'])
        || word
            .chars()
            .zip(word.chars().skip(1))
            .any(|(one, two)| one.is_lowercase() && two.is_uppercase())
}

/// A word of a written change that may name a definition.
fn usable_name(word: &str) -> bool {
    word.len() >= 3
        && word
            .chars()
            .next()
            .is_some_and(|c| c.is_alphabetic() || c == '_')
        && names_symbol(word)
}

fn same_statement(left: &Row, right: &Row) -> bool {
    let (left, right) = (&left.relationship, &right.relationship);
    left.role == right.role
        && left.subject == right.subject
        && left.relation == right.relation
        && left.target == right.target
        && left.condition == right.condition
}

/// One result per statement. Distinct relations, endpoints and conditions on
/// one span stay distinct. A duplicate keeps the strongest proof, then the
/// first in the total evidence order.
fn deduplicate(rows: Vec<Row>) -> Vec<Row> {
    let mut kept: Vec<Row> = Vec::new();
    for row in rows {
        match kept.iter().position(|other| same_statement(other, &row)) {
            Some(index) => {
                if (strength(&row), evidence_key(&row))
                    < (strength(&kept[index]), evidence_key(&kept[index]))
                {
                    kept[index] = row;
                }
            }
            None => kept.push(row),
        }
    }
    kept
}

/// Stronger first: basis, then role, then kind of evidence.
fn strength(row: &Row) -> (u8, ChangeRole, Support) {
    let relationship = &row.relationship;
    let basis = match relationship.basis {
        ClaimBasis::Observed => 0,
        ClaimBasis::Documented => 1,
        ClaimBasis::Inferred => 2,
        ClaimBasis::Unknown => 3,
    };
    (basis, relationship.role, relationship.support)
}

type LocatorKey = (u8, usize, usize, String);

/// The cited locator, or the subject's own.
fn locator(row: &Row) -> LocatorKey {
    let relationship = &row.relationship;
    locator_key(
        relationship
            .citations
            .first()
            .map(|citation| &citation.location)
            .or(relationship.subject.location.as_ref()),
    )
}

/// A row with no locator sorts before one with a locator in the same file.
fn locator_key(location: Option<&DocumentLocation>) -> LocatorKey {
    match location {
        None => (0, 0, 0, String::new()),
        Some(DocumentLocation::Lines { start, end }) => (1, *start, *end, String::new()),
        Some(other) => (2, 0, 0, serde_json::to_string(other).unwrap_or_default()),
    }
}

fn components(path: &str) -> Vec<String> {
    path.split('/').map(str::to_owned).collect()
}

/// The total tie-break: index, root, path by components, original locator,
/// then the whole statement and its evidence.
type EvidenceKey = (IndexId, SourceRootId, Vec<String>, LocatorKey, String);

fn evidence_key(row: &Row) -> EvidenceKey {
    let at = &row.relationship.subject.at;
    (
        at.index_id,
        at.source_root_id,
        components(&at.path),
        locator(row),
        serde_json::to_string(&row.relationship).unwrap_or_default(),
    )
}

fn in_focus(focus: Option<RelationshipFocus>, row: &Row) -> bool {
    let relationship = &row.relationship;
    match focus {
        None | Some(RelationshipFocus::Trace) => true,
        Some(RelationshipFocus::Callers) => {
            relationship.role == ChangeRole::PossibleConsumer
                && relationship.relation == Relation::Calls
        }
        Some(RelationshipFocus::Callees) => {
            relationship.role == ChangeRole::EditSite && relationship.relation == Relation::Calls
        }
        Some(RelationshipFocus::Tests) => relationship.role == ChangeRole::Test,
        Some(RelationshipFocus::Contracts) => matches!(
            relationship.role,
            ChangeRole::Requirement | ChangeRole::Compatibility
        ),
        Some(RelationshipFocus::Consumers) => relationship.role == ChangeRole::PossibleConsumer,
    }
}

/// Evidence the whole map lacks, from the focused rows before filters. An
/// empty role is reported, never read as safe. When a test file has a renamed
/// import, `MissingKind::Test` is suppressed; when any file has a renamed
/// import, `MissingKind::Consumer` is suppressed because AIRK cannot prove no
/// consumer or caller exists without following the alias.
fn map_gaps(
    focus: Option<RelationshipFocus>,
    rows: &[Row],
    has_renamed_import: bool,
    renamed_import_in_test: bool,
) -> Vec<MissingEvidence> {
    let has = |role: ChangeRole| rows.iter().any(|row| row.relationship.role == role);
    let mut missing = Vec::new();
    if matches!(focus, None | Some(RelationshipFocus::Tests)) {
        if !has(ChangeRole::Test) && !renamed_import_in_test {
            missing.push(gap(
                ClaimGap::NoSupportingEvidence,
                MissingKind::Test,
                ResolvingCheck::TestAssertion,
            ));
        } else if has(ChangeRole::Test)
            && !rows
                .iter()
                .any(|row| row.relationship.support == Support::SourceCheck)
        {
            missing.push(gap(
                ClaimGap::NoSupportingEvidence,
                MissingKind::Assertion,
                ResolvingCheck::ReadTest,
            ));
        }
    }
    if matches!(focus, None | Some(RelationshipFocus::Contracts)) && !has(ChangeRole::Requirement) {
        missing.push(gap(
            ClaimGap::NoSupportingEvidence,
            MissingKind::Requirement,
            ResolvingCheck::RequirementReview,
        ));
    }
    if matches!(
        focus,
        Some(RelationshipFocus::Consumers | RelationshipFocus::Callers)
    ) && !has(ChangeRole::PossibleConsumer)
        && !has_renamed_import
    {
        missing.push(gap(
            ClaimGap::NoSupportingEvidence,
            MissingKind::Consumer,
            ResolvingCheck::ConsumerCheck,
        ));
    }
    missing
}

fn category(role: FileRole) -> ResultCategory {
    match role {
        FileRole::Source => ResultCategory::Code,
        FileRole::Test => ResultCategory::Tests,
        FileRole::Configuration | FileRole::Build => ResultCategory::Configuration,
        FileRole::Document => ResultCategory::Documents,
    }
}

/// Lists combine with AND, values in a list with OR, and an exclusion wins.
/// Test code is in `Code` as well as `Tests`.
fn passes(filters: &ResultFilters, row: &Row) -> bool {
    let category = category(row.file_role);
    let path = row.relationship.subject.at.path.to_lowercase();
    let suffix = |extension: &String| path.ends_with(extension.as_str());
    (filters.categories.is_empty()
        || filters.categories.contains(&category)
        || (category == ResultCategory::Tests
            && filters.categories.contains(&ResultCategory::Code)))
        && !filters.exclude_categories.contains(&category)
        && (filters.languages.is_empty() || filters.languages.contains(&row.language))
        && (filters.extensions.is_empty() || filters.extensions.iter().any(suffix))
        && !filters.exclude_extensions.iter().any(suffix)
}

/// The deterministic order of the whole eligible sequence. A trace keeps its
/// path order; everything else is ranked by strength and the total evidence
/// order. `Best` without a focus then takes one result per role in turn.
/// Other orders sort that sequence stably; `Path` is total by itself.
fn order(rows: Vec<Row>, focus: Option<RelationshipFocus>, requested: ResultOrder) -> Vec<Row> {
    let mut sequence = if focus == Some(RelationshipFocus::Trace) {
        rows
    } else {
        let mut rows = rows;
        rows.sort_by_cached_key(|row| (strength(row), evidence_key(row)));
        if focus.is_none() && requested == ResultOrder::Best {
            diverse(rows)
        } else {
            rows
        }
    };
    let code = |row: &Row| {
        !matches!(
            category(row.file_role),
            ResultCategory::Code | ResultCategory::Tests
        )
    };
    match requested {
        ResultOrder::Best => {}
        ResultOrder::CodeFirst => sequence.sort_by_key(code),
        ResultOrder::DocumentsFirst => {
            sequence.sort_by_key(|row| category(row.file_role) != ResultCategory::Documents)
        }
        ResultOrder::Category => sequence.sort_by_key(|row| category(row.file_role)),
        ResultOrder::Path => sequence.sort_by_cached_key(|row| {
            let at = &row.relationship.subject.at;
            (
                at.source_root_id,
                components(&at.path),
                locator(row),
                strength(row),
                evidence_key(row),
            )
        }),
    }
    sequence
}

/// Round-robin over the roles in their declared order, each role strongest
/// first, so one role cannot fill the first page. Supported results come
/// before those whose evidence is missing.
fn diverse(rows: Vec<Row>) -> Vec<Row> {
    let (supported, unknown): (Vec<Row>, Vec<Row>) = rows
        .into_iter()
        .partition(|row| row.relationship.basis != ClaimBasis::Unknown);
    let mut sequence = round_robin(supported);
    sequence.extend(round_robin(unknown));
    sequence
}

fn round_robin(rows: Vec<Row>) -> Vec<Row> {
    let mut by_role: BTreeMap<ChangeRole, VecDeque<Row>> = BTreeMap::new();
    for row in rows {
        by_role
            .entry(row.relationship.role)
            .or_default()
            .push_back(row);
    }
    let mut sequence = Vec::new();
    while by_role.values().any(|queue| !queue.is_empty()) {
        for queue in by_role.values_mut() {
            if let Some(row) = queue.pop_front() {
                sequence.push(row);
            }
        }
    }
    sequence
}

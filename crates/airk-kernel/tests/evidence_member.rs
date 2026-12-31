// SPDX-License-Identifier: Apache-2.0
//! One member of an evidence read through a scoped session over a real index,
//! with hand-written expectations. Each test indexes its own folder, grants a
//! part of it as the service would, and reads through
//! `Kernel::scoped_evidence_member`, the worker's only evidence entry.
use airk_core::{
    DocumentLocation,
    agent_assist::tools::AgentToolErrorCode,
    evidence_read::{
        CodeRead, DEFAULT_REPLY_BYTES, EvidenceMember, EvidenceMemberPage, EvidenceMemberReply,
        EvidenceRefused, LineSpan, MIN_REPLY_BYTES, MemberOperation, MemberOutput, MemberSearch,
        ReadOutput, SearchInput,
    },
    evidence_report::CoverageGap,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, QueryProjectId, SourceRootId},
    index_freshness::{FreshnessCoverage, IndexFreshness},
    location_selection::Location,
    location_tree::TreeRoot,
    project_profile::{
        MemberOverview, MemberProfile, ProfileFocus, ProfileWork, Property, Relation,
        RelationTarget, Statement, SubjectKind,
    },
    read_scope::ReadAudience,
    result_page::{HitKind, MatchMode, ResultCategory, ResultFilters, ResultOrder, ResultTotal},
    scoped_reads::{
        MemberSelection, ReadArm, ScopeReadRefused, SelectionOwnerKind, SelectionScopeRef,
        SourceDescriptor,
    },
    service::{ProjectBinding, ProjectRegistration},
    size_exclusions::{SizeExclusion, SizeLimit},
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
    verification::SourceCheckState,
};
use airk_kernel::{Kernel, scoped_reads::SelectionReadAuthority};
use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

mod map_member;
mod office_package;
use office_package::package;

const PAYMENTS: &[u8] =
    include_bytes!("../../../fixtures/workbench-v2/workspace/payments/Payments.xlsx");

const LIMIT: Duration = Duration::from_secs(120);

fn index_id() -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([2; 16]))
}

fn primary() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([3; 16]))
}

fn extra() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([4; 16]))
}

fn at(source: SourceRootId, path: &str) -> Location {
    Location {
        index_id: index_id(),
        source_root_id: source,
        path: path.into(),
    }
}

/// An indexed folder and the directories that must outlive it.
struct Folder {
    root: tempfile::TempDir,
    _data: tempfile::TempDir,
    _extra: Option<tempfile::TempDir>,
    owner: Kernel,
    /// The permanent source policy that `owner` is bound to.
    policy: Option<SourcePolicy>,
}

fn write(root: &Path, files: &[(String, String)]) -> Result<()> {
    for (path, text) in files {
        let file = root.join(path);
        fs::create_dir_all(file.parent().context("parent")?)?;
        fs::write(file, text)?;
    }
    Ok(())
}

fn owned(files: &[(&str, &str)]) -> Vec<(String, String)> {
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}

/// A folder of `files`, and of `extra` under the alias `notes` when given.
fn folder(files: &[(String, String)], extra: Option<&[(String, String)]>) -> Result<Folder> {
    let root = tempfile::tempdir()?;
    write(root.path(), files)?;
    prepared(root, extra)
}

/// [`folder`] over a directory that already holds its files.
fn prepared(root: tempfile::TempDir, extra: Option<&[(String, String)]>) -> Result<Folder> {
    let data = tempfile::tempdir()?;
    let owner = Kernel::open(root.path(), Some(data.path().into()))?;
    owner.configure_vectors(false)?;
    owner.observe_catalog_sources(vec![SourceDescriptor {
        source_root_id: primary(),
        original_root: owner.root().to_string_lossy().into_owned(),
    }])?;
    let extra = match extra {
        Some(files) => {
            let directory = tempfile::tempdir()?;
            write(directory.path(), files)?;
            owner.add_root("notes", directory.path())?;
            Some(directory)
        }
        None => None,
    };
    owner.index()?;
    Ok(Folder {
        root,
        _data: data,
        _extra: extra,
        owner,
        policy: None,
    })
}

/// What one grant admits: its sources and the member's arms and exclusions.
struct Grant {
    /// Who reads, as the service says it.
    audience: ReadAudience,
    /// Whether the worker's lease is an agent's, as an owner's read also has.
    agent: bool,
    sources: Vec<SourceDescriptor>,
    selection: MemberSelection,
    roots: Vec<TreeRoot>,
    /// The locations that the request itself names.
    included: Vec<Location>,
}

impl Folder {
    fn primary_root(&self) -> String {
        self.owner.root().to_string_lossy().into_owned()
    }

    fn extra_root(&self) -> Result<String> {
        let extra = self._extra.as_ref().context("extra root")?;
        Ok(extra.path().canonicalize()?.to_string_lossy().into_owned())
    }

    /// The enabled roots of the folder, primary first.
    fn roots(&self) -> Vec<TreeRoot> {
        let mut roots = vec![TreeRoot {
            source_root_id: primary(),
            aliases: Vec::new(),
        }];
        if self._extra.is_some() {
            roots.push(TreeRoot {
                source_root_id: extra(),
                aliases: vec!["notes".into()],
            });
        }
        roots
    }

    /// The primary root below `arm`, without `exclude`.
    fn grant(&self, arm: &str, exclude: &[&str]) -> Grant {
        let mut exclude: Vec<Location> = exclude.iter().map(|path| at(primary(), path)).collect();
        exclude.sort();
        Grant {
            audience: ReadAudience::Owner,
            agent: false,
            sources: vec![SourceDescriptor {
                source_root_id: primary(),
                original_root: self.primary_root(),
            }],
            selection: MemberSelection {
                index_id: index_id(),
                arms: vec![ReadArm::below(at(primary(), arm))],
                exclude,
                withheld: Vec::new(),
            },
            roots: self.roots(),
            included: Vec::new(),
        }
    }

    /// The whole primary root for an agent, without what availability denies.
    fn agent(&self, denied: &[&str]) -> Grant {
        let mut grant = self.grant("", &[]);
        grant.audience = ReadAudience::Agent;
        grant.agent = true;
        grant.selection.withheld = denied.iter().map(|path| at(primary(), path)).collect();
        grant
    }

    /// The same agent when its request names `path`.
    fn agent_in(&self, denied: &[&str], path: &str) -> Grant {
        let mut grant = self.agent(denied);
        grant.selection.arms = vec![ReadArm::below(at(primary(), path))];
        grant.included = vec![at(primary(), path)];
        grant
    }

    /// An owner's read of the primary root as the service runs it: under an
    /// agent-owned lease that the owner's grant backs.
    fn leased(&self, arm: &str) -> Grant {
        let mut grant = self.grant(arm, &[]);
        grant.agent = true;
        grant
    }

    /// This folder under a permanent policy that denies the directory
    /// `denied`, which is applied and then scanned again.
    fn restricted(self, denied: &str) -> Result<Self> {
        self.with_denied(&[(denied, None)])
    }

    /// The same with several directories, each with the size for which AIRK left
    /// it out or without one.
    fn with_denied(self, denied: &[(&str, Option<SizeExclusion>)]) -> Result<Self> {
        let folder = self.with_denied_unscanned(denied)?;
        folder.owner.index()?;
        Ok(folder)
    }

    /// The same exclusions, applied and removed from the index, before a scan
    /// ran with them.
    fn with_denied_unscanned(mut self, denied: &[(&str, Option<SizeExclusion>)]) -> Result<Self> {
        let policy = SourcePolicy {
            schema: POLICY_SCHEMA.into(),
            index_id: index_id(),
            owner_binding: self.binding()?,
            namespace: "collections-1.4".into(),
            collection: self.owner.collection().into(),
            epoch: CatalogRevision::INITIAL,
            roots: vec![SourceRoot {
                id: primary(),
                canonical_path: self.primary_root(),
                aliases: Vec::new(),
                owner: true,
            }],
            positive_includes: None,
            denies: (0..)
                .zip(denied)
                .map(|(number, (path, size))| DenyRule {
                    source_root_id: primary(),
                    kind: PathScope::Subtree,
                    path: (*path).into(),
                    rule_id: DenyId::from_identity(Incarnation::from_bytes([20 + number; 16])),
                    reason: size.map_or(DenyReason::Trim, |_| DenyReason::Size),
                    created_epoch: CatalogRevision::INITIAL,
                    size: *size,
                })
                .collect(),
            generated_files: None,
        };
        self.owner = self
            .owner
            .with_expected_source_policy(Some(policy.clone()))?;
        self.owner
            .apply_source_policy(&policy, Incarnation::from_bytes([15; 16]))?;
        self.policy = Some(policy);
        Ok(self)
    }

    fn binding(&self) -> Result<ProjectBinding> {
        Ok(ProjectRegistration::new(
            self.primary_root(),
            self.owner.data_dir().to_string_lossy().into_owned(),
            self.owner.collection().to_owned(),
        )?
        .binding)
    }

    /// The scoped session the service would hand the worker for `grant`.
    /// Only an agent's authority carries denials, with the fence they were
    /// observed at.
    fn session(&self, grant: &Grant) -> Result<Kernel> {
        let project = QueryProjectId::from_identity(Incarnation::from_bytes([1; 16]));
        let agent = grant.agent;
        self.owner.with_selection_reads(SelectionReadAuthority {
            schema: SelectionReadAuthority::SCHEMA,
            backing: self.binding()?,
            index_id: index_id(),
            project_ids: vec![project],
            selection: SelectionScopeRef {
                owner: if agent {
                    SelectionOwnerKind::Agent
                } else {
                    SelectionOwnerKind::Window
                },
                grant_nonce: Incarnation::from_bytes([10; 16]),
                service_instance: Incarnation::from_bytes([11; 16]),
                scope_identity: Sha256Digest::from_bytes([12; 32]),
                catalog_revision: CatalogRevision::try_from(5_u64)?,
            },
            arms: grant
                .selection
                .arms
                .iter()
                .map(|arm| (project, arm.clone()))
                .collect(),
            exclude: grant.selection.exclude.clone(),
            withheld: grant.selection.withheld.clone(),
            availability_revision: agent.then_some(41),
            scope: Sha256Digest::from_bytes([13; 32]),
            sources: grant.sources.clone(),
            membership_revisions: vec![(project, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: self.policy.as_ref().map_or(0, |policy| policy.epoch.get()),
            policy_digest: self
                .policy
                .as_ref()
                .map(SourcePolicy::identity)
                .transpose()?,
        })
    }

    fn reply(
        &self,
        grant: &Grant,
        operation: MemberOperation,
        deadline: Instant,
    ) -> Result<EvidenceMemberReply> {
        self.reply_below(grant, grant, operation, deadline)
    }

    /// A read of `selected` by a caller who may read all of `base`: an agent
    /// may read no more than it selects, an owner narrows its own request.
    fn reply_below(
        &self,
        base: &Grant,
        selected: &Grant,
        operation: MemberOperation,
        deadline: Instant,
    ) -> Result<EvidenceMemberReply> {
        let member = EvidenceMember {
            audience: selected.audience,
            index_id: index_id(),
            roots: selected.roots.clone(),
            selection: selected.selection.clone(),
            included: selected.included.clone(),
            excluded: Vec::new(),
            repositories: Vec::new(),
            refresh: None,
            operation,
        };
        // The request and the reply cross the worker's pipe as JSON.
        let sent = serde_json::to_vec(&member)?;
        assert!(
            sent.len() < airk_core::service::MAX_FRAME_BYTES,
            "the worker refuses a request of {} bytes",
            sent.len()
        );
        let member =
            serde_json::from_slice(&sent).context("the worker cannot decode the request")?;
        let reply =
            self.session(base)?
                .scoped_evidence_member(self.binding()?, &member, deadline)?;
        let sent = serde_json::to_value(reply)?;
        serde_json::from_value(sent.clone())
            .with_context(|| format!("the service cannot decode the reply {sent}"))
    }

    fn page(
        &self,
        grant: &Grant,
        operation: MemberOperation,
        deadline: Instant,
    ) -> Result<EvidenceMemberPage> {
        match self.reply(grant, operation, deadline)? {
            EvidenceMemberReply::Page(page) => Ok(*page),
            other => bail!("expected a page, got {other:?}"),
        }
    }

    fn search(&self, grant: &Grant, input: SearchInput, depth: u32) -> Result<Found> {
        self.search_until(grant, input, depth, Instant::now() + LIMIT)
    }

    fn search_until(
        &self,
        grant: &Grant,
        input: SearchInput,
        depth: u32,
        deadline: Instant,
    ) -> Result<Found> {
        let page = self.page(grant, MemberOperation::Search { input, depth }, deadline)?;
        let MemberOutput::Search(search) = page.output else {
            bail!("a search returns search output");
        };
        Ok(Found {
            search,
            gaps: page.gaps,
        })
    }
}

struct Found {
    search: MemberSearch,
    gaps: Vec<CoverageGap>,
}

/// One row as a caller sees it, without the publication-bound fields.
type Row = (String, HitKind, Option<String>, Option<DocumentLocation>);

impl Found {
    fn rows(&self) -> Vec<Row> {
        self.search
            .hits
            .iter()
            .map(|hit| {
                (
                    hit.result.path.clone(),
                    hit.result.hit,
                    hit.result.text.clone(),
                    hit.result.citation.as_ref().map(|c| c.location.clone()),
                )
            })
            .collect()
    }

    fn paths(&self) -> Vec<&str> {
        self.search
            .hits
            .iter()
            .map(|hit| hit.result.path.as_str())
            .collect()
    }
}

fn input(query: &str) -> SearchInput {
    SearchInput {
        query: query.into(),
        match_mode: MatchMode::Terms,
        kind: None,
        filters: ResultFilters::default(),
        order: ResultOrder::Best,
        limit: 10,
        detail: false,
    }
}

fn of_kind(query: &str, kind: HitKind) -> SearchInput {
    SearchInput {
        kind: Some(kind),
        ..input(query)
    }
}

fn lines(start: usize, end: usize) -> Option<DocumentLocation> {
    Some(DocumentLocation::Lines { start, end })
}

fn row(path: &str, hit: HitKind, text: Option<&str>, location: Option<DocumentLocation>) -> Row {
    (path.into(), hit, text.map(str::to_owned), location)
}

/// The visible part of the Payouts code, identical in both folders below.
fn visible() -> Vec<(String, String)> {
    owned(&[
        ("api/alpha.rs", "pub fn alpha() {\n    needle();\n}\n"),
        (
            "api/beta.rs",
            "// the needle threads here\npub fn beta() {}\n",
        ),
    ])
}

#[test]
fn varying_only_denied_evidence_changes_no_visible_row_total_or_order() -> Result<()> {
    let quiet = folder(
        &[
            visible(),
            owned(&[("private/plain.rs", "pub fn plain() {}\n")]),
        ]
        .concat(),
        None,
    )?;
    // The denied part defines the name, holds many more uses and names a
    // file after it, any of which would lead or reorder an unfiltered read.
    let mut loud = visible();
    loud.push(("private/needle.rs".into(), "pub fn needle() {}\n".into()));
    for number in 0..40 {
        loud.push((
            format!("private/use_{number:02}.rs"),
            "pub fn caller() {\n    needle(); needle();\n}\n".repeat(1 + number % 3),
        ));
    }
    let loud = folder(&loud, None)?;
    // A reference and a text match on the same line are one row: the first
    // leg's. Nothing outside `api` is defined, so no definition row exists.
    let expected = vec![
        row(
            "api/alpha.rs",
            HitKind::Reference,
            Some("needle();"),
            lines(2, 2),
        ),
        row(
            "api/beta.rs",
            HitKind::Reference,
            Some("// the needle threads here"),
            lines(1, 1),
        ),
    ];
    let mut ranked = Vec::new();
    for folder in [&quiet, &loud] {
        let found = folder.search(&folder.grant("api", &[]), input("needle"), 32)?;
        assert_eq!(found.rows(), expected);
        assert_eq!(found.search.total, ResultTotal::Exact { count: 2 });
        assert!(found.search.stable);
        assert_eq!(found.search.filtered, None);
        assert_eq!(found.gaps, Vec::new());
        // Text alone ranks the visible passages by statistics of the
        // visible evidence only, so the denied passages change no rank.
        let text = folder.search(
            &folder.grant("api", &[]),
            of_kind("needle", HitKind::Text),
            32,
        )?;
        let mut paths = text.paths();
        paths.sort_unstable();
        assert_eq!(paths, vec!["api/alpha.rs", "api/beta.rs"]);
        assert_eq!(text.search.total, ResultTotal::Exact { count: 2 });
        ranked.push(text.rows());
    }
    assert_eq!(ranked[0], ranked[1]);
    Ok(())
}

#[test]
fn filtered_out_leading_matches_leave_the_admitted_definition_and_an_exact_total() -> Result<()> {
    // Seventy tests define the name ahead of the code in path order, more
    // than the 64 definition files one read collects.
    let mut files: Vec<(String, String)> = (0..70)
        .map(|number| {
            (
                format!("tests/case_{number:02}.rs"),
                "pub fn needle() {}\n".to_owned(),
            )
        })
        .collect();
    files.push(("zz/needle.rs".into(), "pub fn needle() {}\n".into()));
    let folder = folder(&files, None)?;
    let mut search = of_kind("needle", HitKind::Definition);
    search.filters.exclude_categories = vec![ResultCategory::Tests];
    let found = folder.search(&folder.grant("", &[]), search, 32)?;
    assert_eq!(found.paths(), vec!["zz/needle.rs"]);
    assert_eq!(found.search.total, ResultTotal::Exact { count: 1 });
    assert!(found.search.stable);
    let notice = found.search.filtered.context("the filter hid tests")?;
    assert_eq!(notice.hidden, vec![ResultCategory::Tests]);
    assert!(!notice.hid_every_match);
    assert_eq!(found.gaps, Vec::new());
    Ok(())
}

#[test]
fn one_past_each_bound_is_a_cut_and_denied_evidence_fills_none() -> Result<()> {
    // 4,100 files below `bulk` hold the name in their file name, their text
    // and a use: one past the old 4,096-path roster and past the file, text
    // and use bounds. 65 files below `defs` define it, one past 64.
    let mut files: Vec<(String, String)> = (0..4_100)
        .map(|number| {
            (
                format!("bulk/needle_{number:04}.rs"),
                "pub fn bulk() {\n    needle();\n}\n".to_owned(),
            )
        })
        .collect();
    files.extend((0..65).map(|number| {
        (
            format!("defs/def_{number:02}.rs"),
            "pub fn needle() {}\n".to_owned(),
        )
    }));
    files.push((
        "z/needle_late.rs".into(),
        "pub fn late() {\n    needle();\n}\n".into(),
    ));
    let folder = folder(&files, None)?;

    // Denied: every bound counts admitted evidence only, so the late file is
    // found by each leg and the totals are exact.
    let late = folder.grant("", &["bulk", "defs"]);
    for (kind, expected) in [
        (
            HitKind::File,
            row("z/needle_late.rs", HitKind::File, None, None),
        ),
        (
            HitKind::Reference,
            row(
                "z/needle_late.rs",
                HitKind::Reference,
                Some("needle();"),
                lines(2, 2),
            ),
        ),
        (
            HitKind::Text,
            row(
                "z/needle_late.rs",
                HitKind::Text,
                Some("needle();"),
                lines(2, 2),
            ),
        ),
    ] {
        let found = folder.search(&late, of_kind("needle", kind), 32)?;
        assert_eq!(found.rows(), vec![expected], "{kind:?}");
        assert_eq!(
            found.search.total,
            ResultTotal::Exact { count: 1 },
            "{kind:?}"
        );
        assert!(found.search.stable, "{kind:?}");
        assert_eq!(found.gaps, Vec::new(), "{kind:?}");
    }
    let none = folder.search(&late, of_kind("needle", HitKind::Definition), 32)?;
    assert_eq!(none.search.total, ResultTotal::Exact { count: 0 });

    // Admitted: each leg reads one past its bound, so none claims an exact
    // total or a stable prefix, and the cut is disclosed as a size gap.
    let whole = folder.grant("", &[]);
    for kind in [
        HitKind::Definition,
        HitKind::File,
        HitKind::Reference,
        HitKind::Text,
    ] {
        let found = folder.search(&whole, of_kind("needle", kind), 32)?;
        assert!(
            matches!(found.search.total, ResultTotal::AtLeast { count } if count >= 32),
            "{kind:?}: {:?}",
            found.search.total
        );
        assert!(!found.search.stable, "{kind:?}");
        assert_eq!(found.gaps, vec![CoverageGap::SizeBudget {}], "{kind:?}");
        assert_eq!(found.search.hits.len(), 32, "{kind:?}");
    }
    Ok(())
}

#[test]
fn more_than_a_first_page_of_text_hits_is_exact_and_stable() -> Result<()> {
    let files: Vec<(String, String)> = (1..=12)
        .map(|number| {
            (
                format!("notes/n{number:02}.rs"),
                format!("// item {number}: the payment window closes\n"),
            )
        })
        .collect();
    let folder = folder(&files, None)?;
    let whole = folder.grant("", &[]);
    let mut phrase = of_kind("payment window", HitKind::Text);
    phrase.match_mode = MatchMode::Phrase;
    // A first page of nine of the twelve: the prefix is stable and the total
    // exact, so the service can continue it with a token.
    let first = folder.search(&whole, phrase.clone(), 9)?;
    assert_eq!(first.search.hits.len(), 9);
    assert_eq!(first.search.total, ResultTotal::Exact { count: 12 });
    assert!(first.search.stable);
    let all = folder.search(&whole, phrase, 32)?;
    assert_eq!(all.search.hits.len(), 12);
    // The deeper read begins with the first page, in the same order.
    assert_eq!(all.paths()[..9], first.paths()[..]);
    Ok(())
}

#[test]
fn a_late_result_wins_path_and_documents_first_order() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("src/needle.rs", "pub fn needle() {}\n"),
            ("a/guide.md", "# Guide\n\nThread the needle carefully.\n"),
        ]),
        None,
    )?;
    let whole = folder.grant("", &[]);
    // By relevance the definition leads and the document text comes last.
    let best = folder.search(&whole, input("needle"), 32)?;
    assert_eq!(best.search.hits[0].result.path, "src/needle.rs");
    assert_eq!(best.search.hits[0].result.hit, HitKind::Definition);
    for order in [ResultOrder::Path, ResultOrder::DocumentsFirst] {
        let mut ordered = input("needle");
        ordered.order = order;
        let first = folder.search(&whole, ordered, 1)?;
        assert_eq!(first.paths(), vec!["a/guide.md"], "{order:?}");
        assert_eq!(
            first.search.hits[0].result.category,
            ResultCategory::Documents
        );
        assert_eq!(first.search.total, best.search.total, "{order:?}");
        assert!(first.search.stable, "{order:?}");
    }
    Ok(())
}

#[test]
fn a_spent_budget_between_pages_is_a_time_gap_never_an_exact_total() -> Result<()> {
    let folder = folder(
        &owned(&[("src/a.rs", "pub fn a() {\n    needle();\n}\n")]),
        None,
    )?;
    let whole = folder.grant("", &[]);
    let first = folder.search(&whole, input("needle"), 32)?;
    assert_eq!(first.search.total, ResultTotal::Exact { count: 1 });
    // The next page starts with its budget already spent.
    let spent = folder.search_until(&whole, input("needle"), 32, Instant::now())?;
    assert!(!spent.search.stable);
    assert!(matches!(spent.search.total, ResultTotal::AtLeast { .. }));
    assert_eq!(spent.gaps, vec![CoverageGap::TimeBudget {}]);
    for source in &spent.search.verification {
        assert_eq!(source.check, SourceCheckState::BudgetExhausted);
    }
    Ok(())
}

#[test]
fn a_text_match_below_a_passage_first_line_cites_its_own_line() -> Result<()> {
    let folder = folder(
        &owned(&[(
            "docs/notes.rs",
            "// one\n// two\n// three\n// four\n// five\n// the payment window closes\n// seven\n",
        )]),
        None,
    )?;
    let mut phrase = of_kind("payment window", HitKind::Text);
    phrase.match_mode = MatchMode::Phrase;
    let found = folder.search(&folder.grant("", &[]), phrase, 32)?;
    assert_eq!(
        found.rows(),
        vec![row(
            "docs/notes.rs",
            HitKind::Text,
            Some("// the payment window closes"),
            lines(6, 6),
        )]
    );
    Ok(())
}

#[test]
fn one_root_of_a_multi_root_folder_is_read_alone() -> Result<()> {
    let folder = folder(
        &owned(&[("main.rs", "pub fn main() {\n    needle();\n}\n")]),
        Some(&owned(&[(
            "other.rs",
            "pub fn other() {\n    needle();\n}\n",
        )])),
    )?;
    // The session admits only the extra root; the member still names both.
    let grant = Grant {
        audience: ReadAudience::Owner,
        agent: false,
        sources: vec![SourceDescriptor {
            source_root_id: extra(),
            original_root: folder.extra_root()?,
        }],
        selection: MemberSelection {
            index_id: index_id(),
            arms: vec![ReadArm::below(at(extra(), ""))],
            exclude: Vec::new(),
            withheld: Vec::new(),
        },
        roots: folder.roots(),
        included: Vec::new(),
    };
    let found = folder.search(&grant, of_kind("needle", HitKind::Reference), 32)?;
    assert_eq!(found.paths(), vec!["@notes/other.rs"]);
    assert_eq!(found.search.hits[0].result.at, at(extra(), "other.rs"));
    assert_eq!(found.search.total, ResultTotal::Exact { count: 1 });
    Ok(())
}

fn code(path: &str, span: Option<LineSpan>) -> Result<MemberOperation> {
    Ok(MemberOperation::Read {
        cited: None,
        request: serde_json::from_value(serde_json::json!({ "path": path }))?,
        lines: span,
        binding: Sha256Digest::from_bytes([9; 32]),
        payload_bytes: DEFAULT_REPLY_BYTES,
    })
}

#[test]
fn a_code_range_is_read_from_the_publication_and_checked_live() -> Result<()> {
    let folder = folder(
        &owned(&[("src/lib.rs", "// one\n// two\n// three\n// four\n// five\n")]),
        None,
    )?;
    let whole = folder.grant("", &[]);
    let read = |span| -> Result<_> {
        let page = folder.page(&whole, code("src/lib.rs", span)?, Instant::now() + LIMIT)?;
        let MemberOutput::Read(output) = page.output else {
            bail!("a read returns read output");
        };
        let ReadOutput::Code(code) = *output else {
            bail!("a Rust file is read as code");
        };
        Ok((*code, page.freshness.state))
    };
    let (range, _) = read(Some(LineSpan { start: 2, end: 3 }))?;
    assert_eq!(range.lines, LineSpan { start: 2, end: 3 });
    assert_eq!(range.text, "// two\n// three");
    assert_eq!(range.total_lines, 5);
    assert!(!range.truncated);
    assert_eq!(range.verification, SourceCheckState::Matched);
    assert_eq!(range.at, at(primary(), "src/lib.rs"));
    assert_eq!(range.citation.location, lines(2, 3).context("span")?);

    // A span past the end ends at the file's last line.
    let (tail, _) = read(Some(LineSpan { start: 4, end: 40 }))?;
    assert_eq!(tail.lines, LineSpan { start: 4, end: 5 });
    assert_eq!(tail.text, "// four\n// five");

    // The publication still answers after the source changes, and the live
    // check says it changed, so the folder is not current in this reply.
    fs::write(folder.root.path().join("src/lib.rs"), "// changed\n")?;
    let (changed, state) = read(Some(LineSpan { start: 1, end: 1 }))?;
    assert_eq!(changed.text, "// one");
    assert_eq!(changed.verification, SourceCheckState::Mismatch);
    assert_ne!(state, IndexFreshness::Current);

    // A start past the end, and document selectors on a code file, refuse.
    // Only the first refusal carries the line count of the indexed file,
    // which still has its five lines.
    for (operation, counted) in [
        (
            code("src/lib.rs", Some(LineSpan { start: 9, end: 9 }))?,
            Some(5),
        ),
        (
            code("src/lib.rs", Some(LineSpan { start: 6, end: 6 }))?,
            Some(5),
        ),
        (
            MemberOperation::Read {
                cited: None,
                request: serde_json::from_value(
                    serde_json::json!({ "path": "src/lib.rs", "section": "Intro" }),
                )?,
                lines: None,
                binding: Sha256Digest::from_bytes([9; 32]),
                payload_bytes: DEFAULT_REPLY_BYTES,
            },
            None,
        ),
    ] {
        let reply = folder.reply(&whole, operation, Instant::now() + LIMIT)?;
        assert!(
            matches!(
                reply,
                EvidenceMemberReply::Refused {
                    code: airk_core::evidence_read::EvidenceRefused::InvalidArguments,
                    total_lines,
                    ..
                } if total_lines == counted
            ),
            "{reply:?}"
        );
    }
    Ok(())
}

/// What a caller sees of one page, without its times and publication.
fn seen(page: &EvidenceMemberPage) -> (FreshnessCoverage, IndexFreshness, Vec<CoverageGap>) {
    (
        page.freshness.describes,
        page.freshness.state,
        page.gaps.clone(),
    )
}

/// B1: an agent's denial covers every spelling that may name its directory,
/// and leaves no trace in a row, total, order, gap or freshness. An owner's
/// exclusion of the same name compares exactly.
#[test]
fn a_denied_folder_in_any_spelling_leaves_no_trace() -> Result<()> {
    let quiet = folder(&visible(), None)?;
    let mut files = visible();
    files.push(("private/needle.rs".into(), "pub fn needle() {}\n".into()));
    files.push((
        "private/calls.rs".into(),
        "pub fn calls() {\n    needle(); needle();\n}\n".into(),
    ));
    let loud = folder(&files, None)?;
    let mut asked = vec![input("needle")];
    asked.extend(
        [
            HitKind::Definition,
            HitKind::File,
            HitKind::Reference,
            HitKind::Text,
        ]
        .map(|kind| of_kind("needle", kind)),
    );
    for denied in ["private", "PRIVATE", "Private"] {
        for ask in &asked {
            let mut answers = Vec::new();
            for folder in [&quiet, &loud] {
                let operation = MemberOperation::Search {
                    input: ask.clone(),
                    depth: 32,
                };
                let grant = folder.agent(&[denied]);
                let page = folder.page(&grant, operation, Instant::now() + LIMIT)?;
                let around = seen(&page);
                let MemberOutput::Search(search) = page.output else {
                    bail!("a search returns search output");
                };
                assert_eq!(search.filtered, None);
                let total = search.total;
                let found = Found {
                    search,
                    gaps: Vec::new(),
                };
                answers.push((found.rows(), total, around));
            }
            assert_eq!(answers[0], answers[1], "{denied}: {:?}", ask.kind);
        }
        // A denied path and a missing one refuse alike.
        for path in ["private/needle.rs", "private/absent.rs"] {
            for folder in [&quiet, &loud] {
                let reply = folder.reply(
                    &folder.agent(&[denied]),
                    code(path, None)?,
                    Instant::now() + LIMIT,
                )?;
                assert!(
                    matches!(
                        reply,
                        EvidenceMemberReply::Refused {
                            code: EvidenceRefused::LocationNotFound,
                            ..
                        }
                    ),
                    "{path}: {reply:?}"
                );
            }
        }
    }
    // The owner excluded another spelling, which names nothing here.
    let owner = loud.grant("", &["PRIVATE"]);
    let found = loud.search(&owner, of_kind("needle", HitKind::Definition), 32)?;
    assert_eq!(found.paths(), vec!["private/needle.rs"]);
    Ok(())
}

/// B2: the proof of a location answers for the selection only, in the order
/// asked, and tells a file from a directory.
#[test]
fn a_location_is_proved_inside_the_selection_only() -> Result<()> {
    let mut files = visible();
    files.push(("private/needle.rs".into(), "pub fn needle() {}\n".into()));
    let folder = folder(&files, None)?;
    let located = |grant: &Grant, files: bool, paths: &[&str]| -> Result<Vec<bool>> {
        let operation = MemberOperation::Locate {
            at: paths.iter().map(|path| at(primary(), path)).collect(),
            files,
        };
        match folder
            .page(grant, operation, Instant::now() + LIMIT)?
            .output
        {
            MemberOutput::Located(rows) => Ok(rows),
            other => bail!("a proof returns its answers, got {other:?}"),
        }
    };
    let paths = [
        "api",
        "api/alpha.rs",
        "api/absent.rs",
        "private",
        "private/needle.rs",
        "ap",
    ];
    let whole = folder.grant("", &[]);
    let either = [true, true, false, true, true, false];
    let only_files = [false, true, false, false, true, false];
    assert_eq!(located(&whole, false, &paths)?, either);
    assert_eq!(located(&whole, true, &paths)?, only_files);
    for grant in [
        folder.grant("", &["private"]),
        folder.agent(&["Private"]),
        folder.grant("api", &[]),
    ] {
        let either = [true, true, false, false, false, false];
        let only_files = [false, true, false, false, false, false];
        assert_eq!(located(&grant, false, &paths)?, either);
        assert_eq!(located(&grant, true, &paths)?, only_files);
    }
    Ok(())
}

/// The one unsupported-format gap of a search for something that exists.
fn left_out(folder: &Folder, grant: &Grant) -> Result<Option<Option<u64>>> {
    let gaps = folder.search(grant, input("alpha"), 32)?.gaps;
    Ok(match gaps.as_slice() {
        [] => None,
        [
            CoverageGap::UnsupportedFormat {
                index_id: id,
                files,
            },
        ] => {
            assert_eq!(*id, index_id());
            Some(*files)
        }
        other => bail!("unexpected gaps {other:?}"),
    })
}

/// A4: a count is given only when the roster proves it for this selection,
/// and an agent never learns whether a denied folder holds such a file.
#[test]
fn unsupported_files_are_counted_only_where_the_roster_proves_it() -> Result<()> {
    let pdf = "%PDF-1.7\n";
    let base = [
        ("a/alpha.rs", "pub fn alpha() {}\n"),
        ("a/one.pdf", pdf),
        ("c/alpha.rs", "pub fn alpha() {}\n"),
    ];
    let mut files = base.to_vec();
    files.extend([("b/two.pdf", pdf), ("b/three.pdf", pdf)]);
    let full = folder(&owned(&files), None)?;
    assert_eq!(left_out(&full, &full.grant("", &[]))?, Some(Some(3)));
    assert_eq!(left_out(&full, &full.grant("a", &[]))?, Some(Some(1)));
    assert_eq!(left_out(&full, &full.grant("", &["b"]))?, Some(Some(1)));
    // Proved absent, so nothing is missing.
    assert_eq!(left_out(&full, &full.grant("c", &[]))?, None);

    let without = folder(&owned(&base), None)?;
    let clean = folder(&owned(&[("a/alpha.rs", "pub fn alpha() {}\n")]), None)?;
    for folder in [&full, &without, &clean] {
        // Not known, and the same whatever the denied folder holds.
        assert_eq!(left_out(folder, &folder.agent(&["b"]))?, Some(None));
    }
    // An agent that nothing is withheld from gets the count.
    assert_eq!(left_out(&full, &full.agent(&[]))?, Some(Some(3)));
    assert_eq!(left_out(&clean, &clean.agent(&[]))?, None);

    // The roster names 64 files of a format. Past that a part of the folder
    // cannot be counted, and the whole folder still can.
    let mut many = owned(&base);
    many.extend((0..64).map(|number| (format!("b/file_{number:02}.pdf"), pdf.to_owned())));
    let many = folder(&many, None)?;
    assert_eq!(left_out(&many, &many.grant("", &[]))?, Some(Some(65)));
    assert_eq!(left_out(&many, &many.grant("c", &[]))?, Some(None));
    Ok(())
}

/// A4: reading one file says nothing about the rest of its folder.
#[test]
fn a_direct_read_reports_the_freshness_of_its_own_selection() -> Result<()> {
    let folder = folder(&visible(), None)?;
    let whole = folder.grant("", &[]);
    let page = folder.page(&whole, code("api/alpha.rs", None)?, Instant::now() + LIMIT)?;
    assert_eq!(page.freshness.describes, FreshnessCoverage::Selection);
    assert!(page.freshness.states_only_its_coverage());
    assert_eq!(page.gaps, Vec::new());
    // A narrowed search is the same, and a search of the whole folder is not.
    for (grant, describes) in [
        (folder.grant("api", &[]), FreshnessCoverage::Selection),
        (folder.agent(&["private"]), FreshnessCoverage::Selection),
        (whole, FreshnessCoverage::Folder),
    ] {
        let operation = MemberOperation::Search {
            input: input("needle"),
            depth: 32,
        };
        let page = folder.page(&grant, operation, Instant::now() + LIMIT)?;
        assert_eq!(page.freshness.describes, describes);
        assert!(page.freshness.states_only_its_coverage());
    }
    Ok(())
}

fn code_page(folder: &Folder, path: &str, span: LineSpan, bytes: u64) -> Result<CodeRead> {
    let operation = MemberOperation::Read {
        cited: None,
        request: serde_json::from_value(serde_json::json!({ "path": path }))?,
        lines: Some(span),
        binding: Sha256Digest::from_bytes([9; 32]),
        payload_bytes: bytes,
    };
    let page = folder.page(&folder.grant("", &[]), operation, Instant::now() + LIMIT)?;
    // The payload is the output and its gaps.
    let size = serde_json::to_vec(&page.output)?.len() + serde_json::to_vec(&page.gaps)?.len();
    assert!(size as u64 <= bytes, "{size} bytes in {bytes}");
    let MemberOutput::Read(output) = page.output else {
        bail!("a read returns read output");
    };
    match *output {
        ReadOutput::Code(code) => Ok(*code),
        other => bail!("a Rust file is read as code, got {other:?}"),
    }
}

/// B8: a line that the index cut into several passages is delivered whole.
#[test]
fn a_line_longer_than_one_passage_is_read_whole() -> Result<()> {
    // 9,000 bytes; a passage holds at most 8,192.
    let long = format!("// {}", "x".repeat(8_997));
    let folder = folder(
        &[("long.rs".to_owned(), format!("// first\n{long}\n// last\n"))],
        None,
    )?;
    let read = code_page(
        &folder,
        "long.rs",
        LineSpan { start: 2, end: 3 },
        DEFAULT_REPLY_BYTES,
    )?;
    assert_eq!(read.text, format!("{long}\n// last"));
    assert_eq!(read.lines, LineSpan { start: 2, end: 3 });
    assert_eq!((read.total_lines, read.truncated), (3, false));
    Ok(())
}

/// B8: only complete lines are delivered, as many as fit once written as
/// JSON, and the next read joins them from `lines.end + 1`.
#[test]
fn a_clipped_read_ends_at_a_complete_line_and_joins() -> Result<()> {
    // Each quote, backslash and tab takes two bytes on the wire, so a line of
    // 5,003 bytes takes 10,003.
    let line = |mark: char| format!("//{mark}{}", "\"\\\t\"\\".repeat(1_000));
    let whole: Vec<String> = ['a', 'b', 'c'].map(line).to_vec();
    let folder = folder(
        &[("quoted.rs".to_owned(), format!("{}\n", whole.join("\n")))],
        None,
    )?;
    let mut delivered = Vec::new();
    let mut start = 1;
    while start <= 3 {
        let read = code_page(
            &folder,
            "quoted.rs",
            LineSpan { start, end: 3 },
            MIN_REPLY_BYTES,
        )?;
        // One line fits the smallest reply and two do not.
        assert_eq!(read.lines, LineSpan { start, end: start });
        assert_eq!(read.truncated, start < 3);
        assert_eq!(
            Some(read.citation.location),
            lines(start, start),
            "the citation covers what was delivered"
        );
        delivered.push(read.text);
        start = read.lines.end + 1;
    }
    assert_eq!(delivered, whole);
    let two = code_page(
        &folder,
        "quoted.rs",
        LineSpan { start: 1, end: 3 },
        24 * 1024,
    )?;
    assert_eq!(two.lines, LineSpan { start: 1, end: 2 });
    assert_eq!(two.text, whole[..2].join("\n"));
    assert!(two.truncated);

    // A line that no part of the reply can hold is refused, never clipped.
    let refused = folder.reply(
        &folder.grant("", &[]),
        MemberOperation::Read {
            cited: None,
            request: serde_json::from_value(serde_json::json!({ "path": "quoted.rs" }))?,
            lines: None,
            binding: Sha256Digest::from_bytes([9; 32]),
            payload_bytes: 8 * 1024,
        },
        Instant::now() + LIMIT,
    )?;
    assert!(
        matches!(
            refused,
            EvidenceMemberReply::Refused {
                code: EvidenceRefused::InvalidArguments,
                ..
            }
        ),
        "{refused:?}"
    );
    Ok(())
}

/// Forty paragraphs of about 1,000 characters.
fn long_document() -> Vec<u8> {
    let body: String = (1..=40)
        .map(|number| {
            format!(
                "<w:p><w:r><w:t>Rule {number:02} {}</w:t></w:r></w:p>",
                "holds until the bank confirms it. ".repeat(30).trim_end()
            )
        })
        .collect();
    package(&[(
        "word/document.xml",
        &format!(r#"<w:document xmlns:w="word"><w:body>{body}</w:body></w:document>"#),
    )])
}

/// B8: a detailed document pages inside the bytes this member was given. Its
/// token continues the same request after a reconnect, and nothing else.
#[test]
fn a_document_pages_within_its_payload_and_its_token_binds_the_request() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("rules.docx"), long_document())?;
    let folder = prepared(root, None)?;
    let whole = folder.grant("", &[]);
    let read = |token: Option<&str>, binding: u8, bytes: u64| {
        let mut request = serde_json::json!({ "path": "rules.docx", "detail": true });
        if let Some(token) = token {
            request["continuation"] = token.into();
        }
        // Each call opens its own session, as each connection does.
        folder.reply(
            &whole,
            MemberOperation::Read {
                cited: None,
                request: serde_json::from_value(request)?,
                lines: None,
                binding: Sha256Digest::from_bytes([binding; 32]),
                payload_bytes: bytes,
            },
            Instant::now() + LIMIT,
        )
    };
    let mut token: Option<String> = None;
    let mut first = None;
    let mut text = String::new();
    let mut pages = 0;
    loop {
        let reply = read(token.as_deref(), 9, MIN_REPLY_BYTES)?;
        let EvidenceMemberReply::Page(page) = reply else {
            bail!("a page of the document, got {reply:?}");
        };
        let size = serde_json::to_vec(&page.output)?.len();
        assert!(size as u64 <= MIN_REPLY_BYTES, "{size} bytes");
        let MemberOutput::Read(output) = page.output else {
            bail!("a read returns read output");
        };
        let ReadOutput::Document(document) = *output else {
            bail!("a Word file is read as a document");
        };
        for excerpt in &document.locations {
            text.push_str(&excerpt.text);
        }
        pages += 1;
        let Some(next) = document.continuation else {
            break;
        };
        assert_ne!(Some(&next), token.as_ref(), "each page advances");
        first.get_or_insert_with(|| next.clone());
        token = Some(next);
    }
    assert!(pages > 1);
    for number in 1..=40 {
        assert_eq!(text.matches(&format!("Rule {number:02} ")).count(), 1);
    }

    let first = first.context("a continuation")?;
    let stale = |reply: EvidenceMemberReply| {
        assert!(
            matches!(
                reply,
                EvidenceMemberReply::DocumentRefused {
                    code: AgentToolErrorCode::Stale,
                    known: true,
                    ..
                }
            ),
            "{reply:?}"
        );
    };
    // Another request or scope, which the service binds in its digest.
    stale(read(Some(&first), 8, MIN_REPLY_BYTES)?);
    // A reply with no room for one character does not repeat its own token.
    let none = read(None, 9, 600)?;
    assert!(
        matches!(
            none,
            EvidenceMemberReply::Refused {
                code: EvidenceRefused::InvalidArguments,
                ..
            }
        ),
        "{none:?}"
    );
    // Another publication of the same document.
    fs::write(folder.root.path().join("other.md"), "Another file.\n")?;
    folder.owner.index()?;
    stale(read(Some(&first), 9, MIN_REPLY_BYTES)?);
    Ok(())
}

/// Row 16: what a search cites in a document that is stored by lines can be
/// opened by those lines, for the owner and for an agent.
#[test]
fn a_cited_line_of_a_text_document_opens() -> Result<()> {
    let guide = "# Refunds\n\nAn introduction.\n\n## Approval\n\nA manager approves.\nKeep the receipt.\nThen file it.\n";
    let folder = folder(
        &owned(&[
            ("docs/guide.md", guide),
            ("docs/fees.csv", "name,amount\nalpha,1\nbeta,2\ngamma,3\n"),
            ("docs/fees.tsv", "name\tamount\nalpha\t1\nbeta\t2\n"),
            (
                "docs/page.html",
                "<html>\n<p>One</p>\n<p>Two</p>\n</html>\n",
            ),
            ("docs/data.xml", "<a>\n<b>one</b>\n<b>two</b>\n</a>\n"),
            ("private/guide.md", guide),
        ]),
        None,
    )?;
    let open = |grant: &Grant, path: &str, start, end| {
        folder.reply(
            grant,
            code(path, Some(LineSpan { start, end }))?,
            Instant::now() + LIMIT,
        )
    };
    let read = |reply: EvidenceMemberReply| -> Result<CodeRead> {
        let EvidenceMemberReply::Page(page) = reply else {
            bail!("expected a page, got {reply:?}");
        };
        match page.output {
            MemberOutput::Read(output) => match *output {
                ReadOutput::Code(code) => Ok(*code),
                other => bail!("lines were asked for, got {other:?}"),
            },
            other => bail!("a read returns read output, got {other:?}"),
        }
    };
    let owner = folder.grant("", &["private"]);
    let agent = folder.agent(&["private"]);
    for grant in [&owner, &agent] {
        let found = folder.search(grant, of_kind("receipt", HitKind::Text), 32)?;
        assert_eq!(found.paths(), ["docs/guide.md"]);
        let cited = found.search.hits[0].result.citation.clone();
        let cited = cited.context("an exact citation")?;
        assert_eq!(Some(&cited.location), lines(8, 8).as_ref());
        let opened = read(open(grant, "docs/guide.md", 8, 8)?)?;
        assert_eq!(opened.text, "Keep the receipt.");
        assert_eq!(opened.lines, LineSpan { start: 8, end: 8 });
        assert_eq!((opened.total_lines, opened.truncated), (9, false));
        assert_eq!(opened.language, "markdown");
        assert_eq!(opened.verification, SourceCheckState::Matched);
        assert_eq!(opened.citation, cited);

        for (path, text) in [
            ("docs/fees.csv", "alpha,1\nbeta,2"),
            ("docs/fees.tsv", "alpha\t1\nbeta\t2"),
            ("docs/page.html", "<p>One</p>\n<p>Two</p>"),
            ("docs/data.xml", "<b>one</b>\n<b>two</b>"),
        ] {
            let opened = read(open(grant, path, 2, 3)?)?;
            assert_eq!(opened.text, text, "{path}");
            assert_eq!(Some(opened.citation.location), lines(2, 3), "{path}");
        }
        // The same lines of a file outside the selection are absent.
        assert!(matches!(
            open(grant, "private/guide.md", 8, 8)?,
            EvidenceMemberReply::Refused {
                code: EvidenceRefused::LocationNotFound,
                ..
            }
        ));
        // Without lines it is still the document.
        let page = folder.page(grant, code("docs/guide.md", None)?, Instant::now() + LIMIT)?;
        let MemberOutput::Read(output) = page.output else {
            bail!("a read returns read output");
        };
        assert!(matches!(*output, ReadOutput::Document(_)));
    }
    Ok(())
}

/// Lines never go together with a place inside the document, and a document
/// that has no lines takes none.
#[test]
fn lines_are_refused_beside_a_selector_and_for_packaged_documents() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("Payments.xlsx"), PAYMENTS)?;
    fs::write(root.path().join("rules.docx"), long_document())?;
    fs::write(root.path().join("guide.md"), "# One\n\nText.\n")?;
    let folder = prepared(root, None)?;
    let whole = folder.grant("", &[]);
    for request in [
        serde_json::json!({ "path": "guide.md", "section": "One" }),
        serde_json::json!({ "path": "guide.md", "phrase": "Text" }),
        serde_json::json!({ "path": "guide.md", "continuation": "airk-doc2.x" }),
        serde_json::json!({ "path": "Payments.xlsx" }),
        serde_json::json!({ "path": "rules.docx" }),
    ] {
        let reply = folder.reply(
            &whole,
            MemberOperation::Read {
                cited: None,
                request: serde_json::from_value(request.clone())?,
                lines: Some(LineSpan { start: 1, end: 1 }),
                binding: Sha256Digest::from_bytes([9; 32]),
                payload_bytes: DEFAULT_REPLY_BYTES,
            },
            Instant::now() + LIMIT,
        )?;
        assert!(
            matches!(
                reply,
                EvidenceMemberReply::Refused {
                    code: EvidenceRefused::InvalidArguments,
                    ..
                }
            ),
            "{request}: {reply:?}"
        );
    }
    Ok(())
}

/// B4: a worksheet row is one result, at its own row and cells, although it is
/// both a use of the name and a passage with the word.
#[test]
fn a_worksheet_row_is_one_result_at_its_own_row() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(root.path().join("Payments.xlsx"), PAYMENTS)?;
    let folder = prepared(root, None)?;
    let found = folder.search(&folder.grant("", &[]), input("Settlement"), 32)?;
    assert_eq!(found.search.total, ResultTotal::Exact { count: 1 });
    let [hit] = found.search.hits.as_slice() else {
        bail!("one row, got {:?}", found.rows());
    };
    assert_eq!(hit.result.hit, HitKind::Reference);
    let citation = hit.result.citation.as_ref().context("an exact citation")?;
    assert_eq!(
        citation.location,
        DocumentLocation::WorksheetRow {
            sheet: "Payouts".into(),
            row: 18
        }
    );
    assert_eq!(citation.cells.as_deref(), Some("D18"));
    Ok(())
}

fn read_of(path: &str, payload_bytes: u64) -> Result<MemberOperation> {
    Ok(MemberOperation::Read {
        cited: None,
        request: serde_json::from_value(serde_json::json!({ "path": path }))?,
        lines: None,
        binding: Sha256Digest::from_bytes([9; 32]),
        payload_bytes,
    })
}

/// Row 16: a proof answers for the root it names. The files of the primary
/// root are not those of an extra one, also for the root itself, and neither
/// is a spelling that belongs to the other root's alias.
#[test]
fn a_location_is_proved_in_its_own_root() -> Result<()> {
    let note = owned(&[("lib/a.md", "A note.\n")]);
    let empty = folder(&[], Some(&note))?;
    let full = folder(&owned(&[("src/a.rs", "// a\n")]), Some(&note))?;
    for (folder, primary_files) in [(&empty, false), (&full, true)] {
        let mut grant = folder.grant("", &[]);
        grant.sources.push(SourceDescriptor {
            source_root_id: extra(),
            original_root: folder.extra_root()?,
        });
        grant.selection.arms.push(ReadArm::below(at(extra(), "")));
        let operation = MemberOperation::Locate {
            at: vec![
                at(primary(), ""),
                at(extra(), ""),
                at(extra(), "lib"),
                at(primary(), "@notes"),
                at(primary(), "@notes/lib/a.md"),
            ],
            files: false,
        };
        let page = folder.page(&grant, operation, Instant::now() + LIMIT)?;
        let MemberOutput::Located(located) = page.output else {
            bail!("a proof returns its answers");
        };
        assert_eq!(located, [primary_files, true, true, false, false]);
        // The same proof of a typed location, before the read itself.
        let member = EvidenceMember {
            audience: grant.audience,
            index_id: index_id(),
            roots: grant.roots.clone(),
            selection: grant.selection.clone(),
            included: vec![at(primary(), "")],
            excluded: Vec::new(),
            repositories: Vec::new(),
            refresh: None,
            operation: MemberOperation::Search {
                input: input("note"),
                depth: 32,
            },
        };
        let reply = folder.session(&grant)?.scoped_evidence_member(
            folder.binding()?,
            &member,
            Instant::now() + LIMIT,
        )?;
        let refused = matches!(
            reply,
            EvidenceMemberReply::Refused {
                code: EvidenceRefused::LocationNotFound,
                ..
            }
        );
        assert_eq!(refused, !primary_files, "{reply:?}");
    }
    Ok(())
}

/// An ordinary directory `@notes` in the primary root is spelled like the root
/// with that alias. Indexing refuses such a folder, so the publication and its
/// roster never hold both, and every answer keeps coming from the named root.
#[test]
fn an_ordinary_directory_never_answers_for_the_alias_it_is_spelled_like() -> Result<()> {
    let pdf = "%PDF-1.7\n";
    let folder = folder(
        &owned(&[("src/a.rs", "pub fn alpha() {}\n")]),
        Some(&owned(&[("lib/a.md", "alpha\n"), ("one.pdf", pdf)])),
    )?;
    let mut grant = folder.grant("", &[]);
    grant.sources.push(SourceDescriptor {
        source_root_id: extra(),
        original_root: folder.extra_root()?,
    });
    // The scan records what it left out of each root that it knows.
    folder
        .owner
        .observe_catalog_sources(grant.sources.clone())?;
    folder.owner.index()?;

    let ordinary = [("@notes/lib/b.md", "alpha\n"), ("@notes/two.pdf", pdf)];
    write(folder.root.path(), &owned(&ordinary))?;
    for refused in [
        folder.owner.index().err(),
        folder
            .owner
            .index_paths(&["@notes/lib/b.md".to_owned()])
            .err(),
    ] {
        let refused = format!("{:#}", refused.context("a refused index")?);
        assert!(refused.contains("reserved @notes namespace"), "{refused}");
    }

    grant.selection.arms.push(ReadArm::below(at(extra(), "")));
    let places = MemberOperation::Locate {
        at: vec![
            at(extra(), "lib/a.md"),
            at(extra(), "lib/b.md"),
            at(primary(), "@notes/lib/a.md"),
            at(primary(), "@notes/lib/b.md"),
        ],
        files: true,
    };
    let page = folder.page(&grant, places, Instant::now() + LIMIT)?;
    let MemberOutput::Located(located) = page.output else {
        bail!("a proof returns its answers");
    };
    assert_eq!(located, [true, false, false, false]);
    // Only the registered root's file is counted and known.
    assert_eq!(left_out(&folder, &grant)?, Some(Some(1)));
    for (path, listed) in [("@notes/one.pdf", true), ("@notes/two.pdf", false)] {
        let ask = read_of(path, DEFAULT_REPLY_BYTES)?;
        let reply = folder.reply(&grant, ask, Instant::now() + LIMIT)?;
        assert!(
            matches!(reply, EvidenceMemberReply::DocumentRefused { known, .. } if known == listed),
            "{path}: {reply:?}"
        );
    }
    Ok(())
}

/// Row 16: the name of a missing file says its format is unsupported whether
/// or not such a file exists, so the reply tells a listed file from a name.
#[test]
fn a_format_refusal_says_whether_the_file_is_known() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("a/alpha.rs", "pub fn alpha() {}\n"),
            ("a/left.pdf", "%PDF-1.7\n"),
            ("private/held.pdf", "%PDF-1.7\n"),
            // Indexed, and without any text to read.
            ("a/empty.md", ""),
        ]),
        None,
    )?;
    assert!(
        folder
            .owner
            .list_files("a", 10, 4096)?
            .paths
            .contains(&"a/empty.md".to_owned())
    );
    let ask = |grant: &Grant, path: &str| {
        folder.reply(
            grant,
            read_of(path, DEFAULT_REPLY_BYTES)?,
            Instant::now() + LIMIT,
        )
    };
    // An agent learns of a listed file only with the whole folder to read.
    let mut narrow = folder.agent(&[]);
    narrow.selection.arms = vec![ReadArm::below(at(primary(), "a"))];
    let mut excluded = folder.agent(&[]);
    excluded.selection.exclude = vec![at(primary(), "private")];
    for (grant, told) in [
        (&folder.agent(&["private"]), false),
        (&narrow, false),
        (&excluded, false),
        (&folder.grant("", &["private"]), true),
        (&folder.grant("a", &[]), true),
    ] {
        for (path, listed) in [
            ("a/left.pdf", told),
            ("a/absent.pdf", false),
            ("a/empty.md", false),
        ] {
            let reply = ask(grant, path)?;
            let EvidenceMemberReply::DocumentRefused { code, known, .. } = reply else {
                bail!("{path}: {reply:?}");
            };
            assert_eq!(code, AgentToolErrorCode::UnsupportedFormat);
            assert_eq!(known, listed, "{path}");
        }
        // Outside the selection a listed file and a name are both absent.
        for path in ["private/held.pdf", "private/absent.pdf", "a/absent.docx"] {
            let reply = ask(grant, path)?;
            assert!(
                matches!(
                    reply,
                    EvidenceMemberReply::Refused {
                        code: EvidenceRefused::LocationNotFound,
                        ..
                    }
                ),
                "{path}: {reply:?}"
            );
        }
    }
    // With nothing withheld an agent is told of both, and of no other name.
    for (path, listed) in [
        ("a/left.pdf", true),
        ("private/held.pdf", true),
        ("a/absent.pdf", false),
        ("a/empty.md", false),
    ] {
        let reply = ask(&folder.agent(&[]), path)?;
        assert_eq!(told_of(&reply)?, listed, "{path}");
    }
    Ok(())
}

/// `known` of a refusal for an unsupported format.
fn told_of(reply: &EvidenceMemberReply) -> Result<bool> {
    let EvidenceMemberReply::DocumentRefused {
        code: AgentToolErrorCode::UnsupportedFormat,
        known,
        ..
    } = reply
    else {
        bail!("expected a format refusal, got {reply:?}");
    };
    Ok(*known)
}

/// Row 16: the roster is a sample of each root, which withheld files share. Two
/// publications that differ only in files the agent may not read give it the
/// same refusal for a file that it may.
#[test]
fn a_format_refusal_says_nothing_about_withheld_files() -> Result<()> {
    let pdf = "%PDF-1.7\n";
    let folder = folder(
        &owned(&[
            ("early/a.rs", "pub fn alpha() {}\n"),
            ("later/one.pdf", pdf),
        ]),
        Some(&owned(&[("two.pdf", pdf)])),
    )?;
    let sources = vec![
        SourceDescriptor {
            source_root_id: primary(),
            original_root: folder.primary_root(),
        },
        SourceDescriptor {
            source_root_id: extra(),
            original_root: folder.extra_root()?,
        },
    ];
    folder.owner.observe_catalog_sources(sources.clone())?;
    folder.owner.index()?;
    // Both roots whole.
    let both = |mut grant: Grant| {
        grant.sources = sources.clone();
        grant.selection.arms.push(ReadArm::below(at(extra(), "")));
        grant
    };
    // The refusal without the publication that it was decided against.
    let ask = |grant: &Grant, path: &str| -> Result<(serde_json::Value, bool)> {
        let reply = folder.reply(
            grant,
            read_of(path, DEFAULT_REPLY_BYTES)?,
            Instant::now() + LIMIT,
        )?;
        let told = told_of(&reply)?;
        let mut sent = serde_json::to_value(&reply)?;
        let evaluated = sent
            .as_object_mut()
            .and_then(|sent| sent.remove("evaluated"));
        assert!(evaluated.is_some(), "{sent}");
        Ok((sent, told))
    };
    let denied = both(folder.agent(&["early"]));
    let whole = both(folder.agent(&[]));
    let owner = both(folder.grant("", &[]));
    let mut before = Vec::new();
    for path in ["later/one.pdf", "@notes/two.pdf"] {
        let (sent, told) = ask(&denied, path)?;
        assert!(!told, "{path}");
        before.push(sent);
        assert!(ask(&whole, path)?.1, "{path}");
        assert!(ask(&owner, path)?.1, "{path}");
    }

    // More such files below the denied directory than a sample holds.
    let hidden: Vec<_> = (0..80)
        .map(|n| (format!("early/file_{n:02}.pdf"), pdf.to_owned()))
        .collect();
    write(folder.root.path(), &hidden)?;
    folder.owner.index()?;
    let after = ["later/one.pdf", "@notes/two.pdf"]
        .map(|path| ask(&denied, path).map(|(sent, _)| sent))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    assert_eq!(before, after);
    // They did push the first file out of the sample of its root.
    assert!(!ask(&owner, "later/one.pdf")?.1);
    assert!(ask(&owner, "@notes/two.pdf")?.1);
    assert!(ask(&whole, "@notes/two.pdf")?.1);
    Ok(())
}

/// A permanent policy withholds from an agent as a denial does.
#[test]
fn a_format_refusal_under_a_source_policy_tells_an_agent_nothing() -> Result<()> {
    let files = owned(&[
        ("a/left.pdf", "%PDF-1.7\n"),
        ("b/beta.rs", "pub fn beta() {}\n"),
    ]);
    let folder = folder(&files, None)?.restricted("b")?;
    for (grant, told) in [
        (folder.agent(&[]), false),
        (folder.grant("", &[]), true),
        (folder.leased(""), true),
    ] {
        let reply = folder.reply(
            &grant,
            read_of("a/left.pdf", DEFAULT_REPLY_BYTES)?,
            Instant::now() + LIMIT,
        )?;
        assert_eq!(told_of(&reply)?, told);
    }
    Ok(())
}

/// A named repository gap becomes anonymous under the worker's source policy.
#[test]
fn owner_tree_withholds_an_unexamined_repository_under_a_permanent_trim() -> Result<()> {
    use airk_core::{
        index_freshness::ReconciledScan,
        location_tree::{LocationTreeMember, LocationTreeMemberReply},
        read_scope::EffectiveArm,
    };
    use airk_store::{
        FileStore,
        current::{
            plain_writer::{PlainPublication, PlainResource},
            source_examination::boundaries_key,
        },
    };

    let hidden = "private/unexamined-root";
    let root = tempfile::tempdir()?;
    write(
        root.path(),
        &[
            (
                format!("{hidden}/.git"),
                "invalid repository marker\n".into(),
            ),
            ("open/report.md".into(), "A public report.\n".into()),
        ],
    )?;
    let folder = prepared(root, None)?;
    let store = FileStore::new(
        folder
            .owner
            .data_dir()
            .join("collections-1.2")
            .join(folder.owner.collection()),
    );
    let key = boundaries_key(primary());
    let observed = store
        .plain_read()?
        .resource(&key)?
        .context("the scan published the repository roster")?;
    let read_tree = |folder: &Folder| {
        let grant = folder.leased("");
        let reply = folder.session(&grant)?.scoped_location_tree(
            folder.binding()?,
            &LocationTreeMember {
                index_id: index_id(),
                roots: grant.roots,
                include: vec![EffectiveArm {
                    at: at(primary(), ""),
                    repository: None,
                }],
                exclude: vec![],
                required: vec![],
                repositories: vec![],
                parent: None,
                depth: 3,
                repositories_only: false,
                position: 0,
                limit: 20,
                max_bytes: 16 * 1024,
                directories: 32,
                gaps: 10,
            },
            Instant::now() + LIMIT,
        )?;
        let LocationTreeMemberReply::Page(page) = reply else {
            bail!("the worker did not return a tree page: {reply:?}");
        };
        Ok(page)
    };
    assert_eq!(
        read_tree(&folder)?.gaps,
        [CoverageGap::RepositoryUncertain {
            at: at(primary(), hidden),
        }],
    );

    let restricted = folder.restricted("private")?;
    // Hold the roster constant across the policy change. A new scan under the
    // deny does not enter private, so republish the observed input for this read.
    let lock = store.lock()?;
    let read = store.plain_read()?;
    let current = read
        .reconciliation()?
        .context("the restricted folder completed its scan")?;
    drop(read);
    store.plain_writer(&lock)?.publish_final(
        PlainPublication {
            changes: vec![],
            resources: vec![PlainResource {
                key,
                body: Some(observed),
            }],
            configuration: None,
            recount: false,
        },
        Some(ReconciledScan {
            sources: current.sources,
            roots: current.roots,
            watch: current.watch,
            refresh: current.refresh,
            started_unix_ms: current.started_unix_ms,
            completed_unix_ms: current.completed_unix_ms,
            in_use_files: 0,
        }),
        &Default::default(),
    )?;
    drop(lock);

    let after = read_tree(&restricted)?;
    assert_eq!(after.gaps, [CoverageGap::Restricted {}]);
    assert!(after.rows.iter().any(|row| row.path == "open"));
    assert!(!serde_json::to_string(&after)?.contains("private"));
    Ok(())
}

#[test]
fn visual_studio_solution_with_bom_and_empty_line_is_searchable() -> Result<()> {
    let source = concat!(
        "\u{feff}\r\nMicrosoft Visual Studio Solution File, Format Version 12.00\r\n",
        "Project(\"{TYPE}\") = \"Beacon\", \"src\\Beacon.csproj\", \"{ID}\"\r\n",
        "EndProject\r\n",
    );
    let folder = folder(&owned(&[("example.sln", source)]), None)?;
    let grant = folder.grant("", &[]);
    let found = folder.search(&grant, input("Beacon"), 16)?;
    assert!(found.paths().contains(&"example.sln"));
    assert_eq!(
        folder.owner.read_file("example.sln", 1, 4, 4096)?.hits[0].text,
        source
    );
    Ok(())
}

#[test]
fn malformed_msbuild_stays_lexically_readable_and_citable() -> Result<()> {
    let source = concat!(
        "<!DOCTYPE Project SYSTEM 'urn:fixture'>\r\n",
        "<Project><!-- Beacon --></Project>\r\n",
    );
    let folder = folder(
        &owned(&[("broken.csproj", source), ("notes.txt", "other text")]),
        None,
    )?;
    let grant = folder.grant("", &[]);
    let found = folder.search(&grant, input("Beacon"), 16)?;
    let hit = found
        .search
        .hits
        .iter()
        .find(|hit| hit.result.path == "broken.csproj")
        .context("MSBuild source remains searchable")?;
    let citation = hit.result.citation.as_ref().context("source citation")?;
    assert_eq!(
        citation.location,
        DocumentLocation::Lines { start: 2, end: 2 }
    );
    let info = folder.owner.file_info("broken.csproj")?;
    assert_eq!(citation.content_hash.to_string(), info.content_hash);
    assert_eq!(info.facts, 0);
    assert!(info.parse_status.starts_with("partial-text-only:"));
    assert_eq!(
        folder.owner.read_file("broken.csproj", 1, 2, 4096)?.hits[0].text,
        source
    );
    assert!(found.gaps.is_empty());
    let coverage = folder.owner.coverage(true)?;
    assert!(coverage.scan_complete);
    assert_eq!(
        (
            coverage.current,
            coverage.extraction_failed,
            coverage.percent
        ),
        (2, 0, Some(100))
    );
    Ok(())
}

#[test]
fn overview_does_not_reparse_a_lexical_only_project() -> Result<()> {
    let source = concat!(
        "<Project xmlns:v=\"urn:fixture\">\r\n",
        "<PropertyGroup><AssemblyName>HiddenStructure</AssemblyName></PropertyGroup>\r\n",
        "<v:Unsupported />\r\n",
        "</Project>\r\n",
    );
    let folder = folder(&owned(&[("prefix.csproj", source)]), None)?;
    assert!(
        folder
            .owner
            .file_info("prefix.csproj")?
            .parse_status
            .starts_with("partial-text-only:")
    );
    let grant = folder.grant("", &[]);
    let (part, _) = folder.profile(&grant, None)?;
    assert_eq!(count(&part, ProfileFocus::Components), Some((0, false)));
    assert!(!serde_json::to_string(&part)?.contains("HiddenStructure"));
    Ok(())
}

/// Row 16: the roster samples names over the whole root, so files that an
/// agent may not read move what it holds of the ones it may. The agent's reply
/// is the same bytes either way. An owner's count is the owner's to see.
#[test]
fn an_omission_gap_says_nothing_about_withheld_files() -> Result<()> {
    let pdf = "%PDF-1.7\n";
    let base = [
        ("a/alpha.rs", "pub fn alpha() {}\n"),
        ("b/beta.rs", "pub fn beta() {}\n"),
        ("c/one.pdf", pdf),
    ];
    let plain = folder(&owned(&base), None)?;
    let mut files = owned(&base);
    files.extend((0..80).map(|n| (format!("b/file_{n:02}.pdf"), pdf.to_owned())));
    let crowded = folder(&files, None)?;
    let none = folder(&owned(&base[..2]), None)?;
    let mut sent = Vec::new();
    for folder in [&plain, &crowded, &none] {
        let found = folder.search(&folder.agent(&["b"]), input("alpha"), 32)?;
        assert_eq!(
            found.gaps,
            [CoverageGap::UnsupportedFormat {
                index_id: index_id(),
                files: None,
            }]
        );
        sent.push(serde_json::to_vec(&(
            &found.gaps,
            &found.search.total,
            found.search.stable,
            &found.search.filtered,
            found.rows(),
        ))?);
    }
    assert_eq!(sent[0], sent[1]);
    assert_eq!(sent[0], sent[2]);
    // The arm of this agent is in the root and away from what is withheld.
    let mut narrow = crowded.agent(&["b"]);
    narrow.selection.arms = vec![ReadArm::below(at(primary(), "a"))];
    assert_eq!(left_out(&crowded, &narrow)?, Some(None));
    // The owner learns the count of what the selection leaves out.
    assert_eq!(left_out(&plain, &plain.grant("a", &[]))?, None);
    let owner = plain.search(&plain.grant("", &["b"]), input("alpha"), 32)?;
    assert_eq!(
        owner.gaps,
        [CoverageGap::UnsupportedFormat {
            index_id: index_id(),
            files: Some(1),
        }]
    );
    Ok(())
}

/// A permanent source policy withholds files from an agent as a denial does.
/// With no denial at all, the gap still has no count and is there whatever the
/// policy's directory holds.
#[test]
fn an_omission_gap_says_nothing_about_files_a_source_policy_withholds() -> Result<()> {
    let pdf = "%PDF-1.7\n";
    let base = [
        ("a/alpha.rs", "pub fn alpha() {}\n"),
        ("b/beta.rs", "pub fn beta() {}\n"),
        ("c/one.pdf", pdf),
    ];
    let mut files = owned(&base);
    files.extend((0..80).map(|n| (format!("b/file_{n:02}.pdf"), pdf.to_owned())));
    let plain = folder(&owned(&base), None)?;
    // Without the policy nothing is withheld, and the agent gets the count.
    assert_eq!(left_out(&plain, &plain.agent(&[]))?, Some(Some(1)));

    let plain = plain.restricted("b")?;
    let crowded = folder(&files, None)?.restricted("b")?;
    let none = folder(&owned(&base[..2]), None)?.restricted("b")?;
    let mut sent = Vec::new();
    for folder in [&plain, &crowded, &none] {
        let agent = folder.agent(&[]);
        let found = folder.search(&agent, input("alpha"), 32)?;
        assert_eq!(
            found.gaps,
            [CoverageGap::UnsupportedFormat {
                index_id: index_id(),
                files: None,
            }]
        );
        // Its definition and its name.
        assert_eq!(found.paths(), ["a/alpha.rs", "a/alpha.rs"]);
        let hidden = folder.search(&agent, input("beta"), 32)?;
        assert_eq!(hidden.paths(), Vec::<&str>::new());
        // An arm away from the denied directory is in the same root.
        assert_eq!(
            left_out(folder, &{
                let mut narrow = folder.agent(&[]);
                narrow.selection.arms = vec![ReadArm::below(at(primary(), "a"))];
                narrow
            })?,
            Some(None)
        );
        sent.push(serde_json::to_vec(&(
            &found.gaps,
            &found.search.total,
            found.search.stable,
            &found.search.filtered,
            found.rows(),
        ))?);
    }
    assert_eq!(sent[0], sent[1]);
    assert_eq!(sent[0], sent[2]);
    // The owner still gets the count of what the policy leaves, also under the
    // agent-owned lease that the service gives an owner's read.
    for (folder, count) in [
        (&plain, Some(Some(1))),
        (&crowded, Some(Some(1))),
        (&none, None),
    ] {
        assert_eq!(left_out(folder, &folder.grant("", &[]))?, count);
        assert_eq!(left_out(folder, &folder.leased(""))?, count);
    }
    // A read with denials is never an owner's.
    let mut claimed = plain.agent(&["c"]);
    claimed.audience = ReadAudience::Owner;
    let refused = plain.search(&claimed, input("alpha"), 32).err();
    assert!(refused.context("a refusal")?.is::<ScopeReadRefused>());
    Ok(())
}

/// Row 16: the text alone refuses too many terms, before any location is
/// proved, so the refusal says nothing about the folder.
#[test]
fn too_many_terms_are_refused_before_a_location_is_proved() -> Result<()> {
    let folder = folder(&visible(), None)?;
    let grant = folder.grant("", &[]);
    let joined = |parts: usize| -> String {
        ('A'..='Z')
            .flat_map(|upper| ('a'..='z').map(move |lower| format!("{upper}{lower}")))
            .take(parts)
            .collect()
    };
    for (parts, code) in [
        (255, EvidenceRefused::LocationNotFound),
        (256, EvidenceRefused::InvalidArguments),
    ] {
        let member = EvidenceMember {
            audience: grant.audience,
            index_id: index_id(),
            roots: grant.roots.clone(),
            selection: grant.selection.clone(),
            included: vec![at(primary(), "absent")],
            excluded: Vec::new(),
            repositories: Vec::new(),
            refresh: None,
            operation: MemberOperation::Search {
                input: input(&joined(parts)),
                depth: 32,
            },
        };
        let reply = folder.session(&grant)?.scoped_evidence_member(
            folder.binding()?,
            &member,
            Instant::now() + LIMIT,
        )?;
        let EvidenceMemberReply::Refused { code: refused, .. } = reply else {
            bail!("{parts} parts: {reply:?}");
        };
        assert_eq!(refused, code, "{parts} parts");
    }
    Ok(())
}

/// Row 17: every form of a read fits the bytes it was given or is refused,
/// also a file and a document with nothing to clip.
#[test]
fn no_read_is_longer_than_its_payload() -> Result<()> {
    let root = tempfile::tempdir()?;
    write(
        root.path(),
        &owned(&[("empty.rs", ""), ("one.rs", "// one\n"), ("blank.md", "\n")]),
    )?;
    fs::write(root.path().join("rules.docx"), long_document())?;
    let folder = prepared(root, None)?;
    let grant = folder.grant("", &[]);
    for path in ["empty.rs", "one.rs", "rules.docx"] {
        let (mut refused, mut read) = (0, 0);
        for bytes in (300..2_500).step_by(20) {
            let reply = folder.reply(&grant, read_of(path, bytes)?, Instant::now() + LIMIT)?;
            match reply {
                EvidenceMemberReply::Page(page) => {
                    let size = serde_json::to_vec(&page.output)?.len()
                        + serde_json::to_vec(&page.gaps)?.len();
                    assert!(size as u64 <= bytes, "{path}: {size} bytes in {bytes}");
                    read += 1;
                }
                EvidenceMemberReply::Refused {
                    code: EvidenceRefused::InvalidArguments,
                    ..
                } => {
                    // Once one form fits, more room never refuses it.
                    assert_eq!(read, 0, "{path}: refused at {bytes}");
                    refused += 1;
                }
                other => bail!("{path} at {bytes}: {other:?}"),
            }
        }
        assert!(refused > 0 && read > 0, "{path}: {refused} and {read}");
    }
    Ok(())
}

/// Row 16: Windows may give a directory a short name and link another path to
/// it. Neither is a published spelling, so neither leads to what a denial
/// withholds, and both refuse as an absent path does.
#[cfg(windows)]
#[test]
fn a_windows_alias_of_a_withheld_directory_leads_nowhere() -> Result<()> {
    let root = tempfile::tempdir()?;
    let mut files = visible();
    files.push((
        "private-notes/needle.rs".into(),
        "pub fn needle() {}\n".into(),
    ));
    write(root.path(), &files)?;
    let status = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(root.path().join("linked"))
        .arg(root.path().join("private-notes"))
        .stdout(std::process::Stdio::null())
        .status()?;
    anyhow::ensure!(status.success(), "junction creation failed");
    let folder = prepared(root, None)?;
    let agent = folder.agent(&["private-notes"]);
    let found = folder.search(&agent, input("needle"), 32)?;
    assert_eq!(found.paths(), ["api/alpha.rs", "api/beta.rs"]);
    let refused = |path: &str| -> Result<String> {
        match folder.reply(&agent, code(path, None)?, Instant::now() + LIMIT)? {
            EvidenceMemberReply::Refused { code, .. } => Ok(format!("{code:?}")),
            other => bail!("{path}: {other:?}"),
        }
    };
    let absent = refused("absent/needle.rs")?;
    for path in [
        "private-notes/needle.rs",
        "PRIVAT~1/needle.rs",
        "linked/needle.rs",
    ] {
        assert_eq!(refused(path)?, absent, "{path}");
    }
    let operation = MemberOperation::Locate {
        at: ["PRIVAT~1", "linked", "private-notes", "api"]
            .map(|path| at(primary(), path))
            .into(),
        files: false,
    };
    let page = folder.page(&agent, operation, Instant::now() + LIMIT)?;
    let MemberOutput::Located(located) = page.output else {
        bail!("a proof returns its answers");
    };
    assert_eq!(located, [false, false, false, true]);
    Ok(())
}

/// One member's whole part of an unfocused overview, as the service asks it.
fn overview(active: Option<&str>) -> Result<MemberOperation> {
    overview_at(active.map(|path| at(primary(), path)))
}

fn overview_at(active: Option<Location>) -> Result<MemberOperation> {
    let mut input = serde_json::json!({ "limit": 32 });
    if let Some(at) = &active {
        let written = match (at.source_root_id == primary(), at.path.as_str()) {
            (true, "") => ".".to_owned(),
            (true, path) => path.to_owned(),
            (false, "") => "@notes".to_owned(),
            (false, path) => format!("@notes/{path}"),
        };
        input["active_path"] = serde_json::json!({ "path": written });
    }
    Ok(MemberOperation::Overview(Box::new(MemberOverview {
        input: serde_json::from_value(input)?,
        folder: "Payouts".into(),
        active,
        skip: 0,
        depth: 32,
        work: ProfileWork::SELECTION,
    })))
}

impl Folder {
    fn profile(
        &self,
        grant: &Grant,
        active: Option<&str>,
    ) -> Result<(MemberProfile, Vec<CoverageGap>)> {
        let page = self.page(grant, overview(active)?, Instant::now() + LIMIT)?;
        let MemberOutput::Overview(part) = page.output else {
            bail!("an overview returns profile output");
        };
        Ok((*part, page.gaps))
    }
}

fn count(part: &MemberProfile, section: ProfileFocus) -> Option<(u64, bool)> {
    part.sections
        .iter()
        .find(|found| found.section == section)
        .map(|found| (found.count, found.complete))
}

#[test]
fn an_overview_of_a_part_names_and_cites_nothing_outside_it() -> Result<()> {
    let folder = folder(
        &owned(&[
            (
                "api/Cargo.toml",
                "[package]\nname = \"payout-api\"\n\n[dependencies]\nhidden-ledger = { path = \"../ledger\", version = \"7.7\" }\nhidden-key = { path = \"private\" }\n",
            ),
            ("api/src/main.rs", "fn main() {}\n"),
            (
                "api/private/Cargo.toml",
                "[package]\nname = \"hidden-key\"\n",
            ),
            ("ledger/Cargo.toml", "[package]\nname = \"hidden-ledger\"\n"),
            ("ledger/src/lib.rs", "pub fn post() {}\n"),
        ]),
        None,
    )?;
    let (part, gaps) = folder.profile(&folder.grant("api", &["api/private"]), None)?;
    assert!(gaps.is_empty(), "{gaps:?}");
    // The component, its entry point and language, and two dependencies that
    // say only that their target lies outside the selection.
    assert_eq!(count(&part, ProfileFocus::Components), Some((2, true)));
    assert_eq!(count(&part, ProfileFocus::Stack), Some((1, true)));
    assert_eq!(count(&part, ProfileFocus::Dependencies), Some((2, true)));
    let targets: Vec<&Statement> = part
        .claims
        .iter()
        .filter(|ranked| ranked.claim.section == ProfileFocus::Dependencies)
        .map(|ranked| &ranked.claim.statement)
        .collect();
    let outside = Statement::Relation {
        relation: Relation::DependsOn,
        target: RelationTarget::OutsideSelection {},
        condition: None,
    };
    assert_eq!(targets, [&outside, &outside]);
    let encoded = serde_json::to_string(&part)?;
    for denied in ["hidden", "ledger", "private", "7.7"] {
        assert!(!encoded.contains(denied), "{denied} is named: {encoded}");
    }
    // Each cited file was compared with its source.
    let checks: Vec<(&str, SourceCheckState)> = part
        .verification
        .iter()
        .map(|source| (source.at.path.as_str(), source.check))
        .collect();
    assert_eq!(
        checks,
        [
            ("api/Cargo.toml", SourceCheckState::Matched),
            ("api/src/main.rs", SourceCheckState::Matched),
        ]
    );
    // An edited source is a mismatch beside the unchanged claims.
    fs::write(
        folder.root.path().join("api/src/main.rs"),
        "fn main() { edited(); }\n",
    )?;
    let (edited, _) = folder.profile(&folder.grant("api", &["api/private"]), None)?;
    assert_eq!(edited.claims, part.claims);
    assert_eq!(edited.verification[1].check, SourceCheckState::Mismatch);
    Ok(())
}

#[test]
fn an_overview_places_every_root_and_a_folder_named_like_an_alias() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("@payouts/ui/package.json", "{\n  \"name\": \"ui\"\n}\n"),
            ("@payouts/ui/index.ts", "export const ui = 1;\n"),
        ]),
        Some(&owned(&[("rules.md", "# Rules\n\n## REQ-9 Cutoff\n")])),
    )?;
    let mut both = folder.grant("", &[]);
    both.sources.push(SourceDescriptor {
        source_root_id: extra(),
        original_root: folder.extra_root()?,
    });
    both.selection.arms.push(ReadArm::below(at(extra(), "")));
    let (part, _) = folder.profile(&both, None)?;
    let place = |section| -> Vec<&Location> {
        part.claims
            .iter()
            .filter(|ranked| ranked.claim.section == section)
            .map(|ranked| &ranked.claim.subject.at)
            .collect()
    };
    // `@payouts` is a folder of the primary root; only `notes` is an alias.
    let ui = at(primary(), "@payouts/ui");
    assert_eq!(place(ProfileFocus::Components), [&ui, &ui]);
    assert_eq!(
        place(ProfileFocus::Requirements),
        [&at(extra(), "rules.md")]
    );
    assert!(
        part.verification
            .iter()
            .all(|source| source.check == SourceCheckState::Matched),
        "{:?}",
        part.verification
    );
    // The primary root alone says nothing about the other one.
    let (alone, _) = folder.profile(&folder.grant("", &[]), None)?;
    assert_eq!(count(&alone, ProfileFocus::Requirements), Some((0, true)));
    assert!(!serde_json::to_string(&alone)?.contains("rules.md"));
    Ok(())
}

#[test]
fn an_active_path_is_refused_unless_it_is_published_and_selected() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("api/Cargo.toml", "[package]\nname = \"payout-api\"\n"),
            ("api/src/lib.rs", "pub fn pay() {}\n"),
            ("web/package.json", "{\n  \"name\": \"web\"\n}\n"),
            ("web/index.ts", "export const web = 1;\n"),
        ]),
        None,
    )?;
    let whole = folder.grant("", &[]);
    let (part, _) = folder.profile(&whole, Some("api/src/lib.rs"))?;
    let subject = part.subject.as_ref().context("the component")?;
    assert_eq!(
        (subject.kind, subject.name.as_str(), &subject.at),
        (SubjectKind::Component, "payout-api", &at(primary(), "api"))
    );
    assert!(!serde_json::to_string(&part)?.contains("web"));
    let refused = |grant: &Grant, path: &str| -> Result<EvidenceRefused> {
        match folder.reply(grant, overview(Some(path))?, Instant::now() + LIMIT)? {
            EvidenceMemberReply::Refused { code, .. } => Ok(code),
            other => bail!("expected a refusal, got {other:?}"),
        }
    };
    // Absent and unselected are the same answer.
    assert_eq!(
        refused(&whole, "api/src/absent.rs")?,
        EvidenceRefused::LocationNotFound
    );
    assert_eq!(
        refused(&folder.grant("web", &[]), "api/src/lib.rs")?,
        EvidenceRefused::LocationNotFound
    );
    Ok(())
}

/// Both callers of one selection: the owner of the whole folder who asks for
/// less, and an agent who was given no more. Their parts are the same.
fn both(folder: &Folder, base: &Grant, selected: &Grant) -> Result<MemberProfile> {
    let mut parts = Vec::new();
    for base in [base, selected] {
        let reply = folder.reply_below(base, selected, overview(None)?, Instant::now() + LIMIT)?;
        let EvidenceMemberReply::Page(page) = reply else {
            bail!("expected a page, got {reply:?}");
        };
        assert_eq!(page.gaps, []);
        let MemberOutput::Overview(part) = page.output else {
            bail!("an overview returns profile output");
        };
        parts.push(*part);
    }
    assert_eq!(parts[0], parts[1]);
    Ok(parts.remove(0))
}

/// The dependency edges of a part, in order.
fn edges(part: &MemberProfile) -> Vec<&RelationTarget> {
    part.claims
        .iter()
        .filter_map(|ranked| match &ranked.claim.statement {
            Statement::Relation {
                relation: Relation::DependsOn,
                target,
                ..
            } => Some(target),
            _ => None,
        })
        .collect()
}

#[test]
fn a_working_location_is_proved_only_by_files_of_the_selection() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("api/Cargo.toml", "[package]\nname = \"payout-api\"\n"),
            ("api/guide/open.md", "# Open\n"),
            ("api/notes/private/more.md", "# More\n"),
            ("api/notes/private/plan.md", "# Plan\n"),
        ]),
        None,
    )?;
    let whole = folder.grant("", &[]);
    let narrowed = folder.grant("api", &["api/notes/private"]);
    let ask = |base: &Grant, selected: &Grant, path: &str| {
        folder.reply_below(
            base,
            selected,
            overview(Some(path))?,
            Instant::now() + LIMIT,
        )
    };
    for base in [&whole, &narrowed] {
        // `api/notes` lies in the selection and all its files are excluded.
        // The answer is the one a directory that is not there gets.
        for path in ["api/notes", "api/notes/private", "api/none"] {
            let reply = ask(base, &narrowed, path)?;
            assert!(
                matches!(
                    reply,
                    EvidenceMemberReply::Refused {
                        code: EvidenceRefused::LocationNotFound,
                        ..
                    }
                ),
                "{path}: {reply:?}"
            );
        }
        // A directory with one readable file is a working location.
        let reply = ask(base, &narrowed, "api/guide")?;
        assert!(matches!(reply, EvidenceMemberReply::Page(_)), "{reply:?}");
    }
    // Without the exclusion the same directory is one too.
    let open = ask(&whole, &folder.grant("api", &[]), "api/notes")?;
    assert!(matches!(open, EvidenceMemberReply::Page(_)), "{open:?}");
    Ok(())
}

/// A place that no component owns is named for what it is: a root, another
/// directory or a file. Each of the first four is its own topmost admitted
/// place, so only the publication tells which one it is.
#[test]
fn a_working_location_is_called_a_file_only_when_it_is_one() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("libs/api/Cargo.toml", "[package]\nname = \"payout-api\"\n"),
            ("libs/api/src/lib.rs", "pub fn pay() {}\n"),
            // Its component is not admitted with it, and `vendor` is not listed.
            ("vendor/rates.md", "# Rates\n"),
        ]),
        Some(&owned(&[
            ("ui/package.json", "{\n  \"name\": \"ui\"\n}\n"),
            ("ui/index.ts", "export const ui = 1;\n"),
        ])),
    )?;
    let mut both = folder.grant("", &[]);
    both.sources.push(SourceDescriptor {
        source_root_id: extra(),
        original_root: folder.extra_root()?,
    });
    both.selection.arms.push(ReadArm::below(at(extra(), "")));
    let libs = folder.grant("libs", &[]);
    let (listed, unlisted) = (
        folder.grant("libs/api/src/lib.rs", &[]),
        folder.grant("vendor/rates.md", &[]),
    );
    let (first, second) = (at(primary(), ""), at(extra(), ""));
    let within = |path: &str| at(primary(), path);
    for (grant, active, kind, name, place) in [
        (&both, first.clone(), SubjectKind::Folder, "Payouts", &first),
        (
            &both,
            second.clone(),
            SubjectKind::Folder,
            "Payouts",
            &second,
        ),
        (
            &libs,
            within("libs"),
            SubjectKind::Directory,
            "libs",
            &within("libs"),
        ),
        (
            &listed,
            within("libs/api/src/lib.rs"),
            SubjectKind::File,
            "lib.rs",
            &within("libs/api/src/lib.rs"),
        ),
        (
            &unlisted,
            within("vendor/rates.md"),
            SubjectKind::File,
            "rates.md",
            &within("vendor/rates.md"),
        ),
        // Below an admitted root, the root answers for both.
        (
            &both,
            within("vendor/rates.md"),
            SubjectKind::Folder,
            "Payouts",
            &first,
        ),
        (
            &both,
            within("libs"),
            SubjectKind::Folder,
            "Payouts",
            &first,
        ),
    ] {
        let page = folder.page(
            grant,
            overview_at(Some(active.clone()))?,
            Instant::now() + LIMIT,
        )?;
        let MemberOutput::Overview(part) = page.output else {
            bail!("an overview returns profile output");
        };
        let subject = part.subject.as_ref().context("a subject")?;
        assert_eq!(
            (subject.kind, subject.name.as_str(), &subject.at),
            (kind, name, place),
            "{active:?}"
        );
    }
    Ok(())
}

#[test]
fn a_written_path_never_becomes_the_registered_root_it_is_spelled_like() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("@scope/ui/package.json", "{\n  \"name\": \"ui\"\n}\n"),
            (
                "api/Cargo.toml",
                "[package]\nname = \"payout-api\"\n\n[dependencies]\ntool = { path = \"../@notes/tool\", version = \"7.7\" }\n",
            ),
            (
                "web/package.json",
                "{\n  \"name\": \"web\",\n  \"dependencies\": { \"ui\": \"file:../@scope/ui\" }\n}\n",
            ),
        ]),
        Some(&owned(&[(
            "tool/Cargo.toml",
            "[package]\nname = \"tool\"\n",
        )])),
    )?;
    let mut roots = folder.grant("", &[]);
    roots.sources.push(SourceDescriptor {
        source_root_id: extra(),
        original_root: folder.extra_root()?,
    });
    roots.selection.arms.push(ReadArm::below(at(extra(), "")));
    let part = both(&folder, &roots, &roots)?;
    // `../@notes/tool` is a place in the primary root, where nothing can be:
    // the root registered as `notes` is elsewhere. `@scope` is only a folder.
    let targets = edges(&part);
    assert_eq!(targets.len(), 2);
    assert_eq!(targets[0], &RelationTarget::OutsideSelection {});
    let RelationTarget::Resolved { subject } = targets[1] else {
        bail!("the scoped folder resolves: {:?}", targets[1]);
    };
    assert_eq!(
        (subject.name.as_str(), &subject.at),
        ("ui", &at(primary(), "@scope/ui"))
    );
    // No version is told for the edge that leads nowhere.
    assert_eq!(count(&part, ProfileFocus::Dependencies), Some((2, true)));
    assert!(!serde_json::to_string(&part)?.contains("7.7"));

    let ask = |at| folder.reply(&roots, overview_at(Some(at))?, Instant::now() + LIMIT);
    let spelled_alike = ask(at(primary(), "@notes/tool"))?;
    assert!(
        matches!(
            spelled_alike,
            EvidenceMemberReply::Refused {
                code: EvidenceRefused::LocationNotFound,
                ..
            }
        ),
        "{spelled_alike:?}"
    );
    for held in [
        at(extra(), "tool"),
        at(extra(), ""),
        at(primary(), "@scope"),
    ] {
        let reply = ask(held.clone())?;
        assert!(
            matches!(reply, EvidenceMemberReply::Page(_)),
            "{held:?}: {reply:?}"
        );
    }
    Ok(())
}

#[test]
fn an_edge_is_shown_only_when_its_written_directory_is_selected() -> Result<()> {
    let folder = folder(
        &owned(&[
            (
                "api/Cargo.toml",
                "[package]\nname = \"api\"\n\n[dependencies]\nlib = { path = \"../lib\", version = \"7.7\" }\n",
            ),
            ("lib/Cargo.toml", "[package]\nname = \"lib\"\n"),
        ]),
        None,
    )?;
    let whole = folder.grant("", &[]);
    let select = |paths: &[&str]| {
        let mut grant = folder.grant("", &[]);
        grant.selection.arms = paths
            .iter()
            .map(|path| ReadArm::below(at(primary(), path)))
            .collect();
        grant
    };
    // Two files and no directory: each is a component of its own, and what
    // joins them is not told, nor the version written beside it.
    let files = both(
        &folder,
        &whole,
        &select(&["api/Cargo.toml", "lib/Cargo.toml"]),
    )?;
    assert_eq!(edges(&files), [&RelationTarget::OutsideSelection {}]);
    assert_eq!(count(&files, ProfileFocus::Components), Some((2, true)));
    assert_eq!(count(&files, ProfileFocus::Dependencies), Some((1, true)));
    assert!(files.candidates.is_empty());
    assert!(!serde_json::to_string(&files)?.contains("7.7"));
    // The directory is selected: the edge and its version are shown.
    let directory = both(&folder, &whole, &select(&["api/Cargo.toml", "lib"]))?;
    let targets = edges(&directory);
    let [RelationTarget::Resolved { subject }] = targets.as_slice() else {
        bail!("one resolved edge: {targets:?}");
    };
    assert_eq!(subject.at, at(primary(), "lib"));
    assert_eq!(
        count(&directory, ProfileFocus::Dependencies),
        Some((2, true))
    );
    Ok(())
}

#[test]
fn an_office_document_is_named_by_path_and_a_pdf_only_leaves_a_bound() -> Result<()> {
    let folder = folder(
        &owned(&[
            ("api/scan.pdf", "%PDF-1.7\n"),
            ("api/spec.md", "# Spec\n\n## REQ-1 Pay\n"),
        ]),
        None,
    )?;
    fs::write(
        folder.root.path().join("api/plan.docx"),
        include_bytes!("../../../fixtures/split/agent_document/export.docx"),
    )?;
    folder.owner.index()?;
    let (part, _) = folder.profile(&folder.grant("api", &[]), None)?;
    let found: Vec<(&str, Property, &str)> = part
        .claims
        .iter()
        .filter(|ranked| ranked.claim.section == ProfileFocus::Requirements)
        .map(|ranked| {
            let Statement::Property { property, value } = &ranked.claim.statement else {
                panic!("a requirement is a property");
            };
            (
                ranked.claim.subject.at.path.as_str(),
                *property,
                value.as_str(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (
                "api/plan.docx",
                Property::RequirementLocation,
                "uninspected"
            ),
            ("api/spec.md", Property::RequirementId, "REQ-1"),
        ]
    );
    assert_eq!(count(&part, ProfileFocus::Requirements), Some((2, false)));
    assert!(!serde_json::to_string(&part)?.contains("scan.pdf"));
    Ok(())
}

/// What an agent is told of a folder in which something is withheld, by its
/// availability or by the permanent policy: the same bytes whatever the
/// withheld files are, also where indexing left nothing out at all. The gap is
/// always there, has no count and bounds the requirements.
#[test]
fn files_of_a_withheld_folder_change_nothing_an_agent_is_told() -> Result<()> {
    let base = [
        ("api/Cargo.toml", "[package]\nname = \"payout-api\"\n"),
        ("api/private/open.md", "# Open\n"),
    ];
    let mut more = owned(&base);
    more.extend(owned(&[
        ("api/private/Cargo.toml", "[package]\nname = \"hidden\"\n"),
        ("api/private/spec.md", "# Spec\n\n## REQ-9 Hidden\n"),
    ]));
    // More than the 64 names of a format that the roster holds.
    more.extend((0..80).map(|n| (format!("api/private/s{n:02}.pdf"), "%PDF-1.7\n".to_owned())));
    for by_policy in [false, true] {
        let mut told = Vec::new();
        for files in [owned(&base), more.clone()] {
            let mut folder = folder(&files, None)?;
            let mut agent = if by_policy {
                folder = folder.restricted("api/private")?;
                folder.agent(&[])
            } else {
                folder.agent(&["api/private"])
            };
            agent.selection.arms = vec![ReadArm::below(at(primary(), "api"))];
            let page = folder.page(&agent, overview(None)?, Instant::now() + LIMIT)?;
            assert_eq!(page.gaps, [left_out_files(None)]);
            let MemberOutput::Overview(part) = &page.output else {
                bail!("an overview returns profile output");
            };
            assert_eq!(count(part, ProfileFocus::Requirements), Some((0, false)));
            assert_eq!(count(part, ProfileFocus::Components), Some((1, true)));
            assert_eq!(page.freshness.describes, FreshnessCoverage::Selection);
            // The whole reply. Each folder has a publication of its own and was
            // read at a time of its own, and nothing else differs.
            let revision = serde_json::to_value(page.revision)?;
            let revision = revision.as_str().context("a revision")?;
            let mut whole = serde_json::to_value(&page)?;
            for time in ["checked_unix_ms", "last_reconciled_unix_ms"] {
                if let Some(at) = whole["freshness"].get_mut(time) {
                    assert!(at.is_u64(), "{time}: {at}");
                    *at = time.into();
                }
            }
            told.push(whole.to_string().replace(revision, "REVISION"));
        }
        assert!(told[0].contains("payout-api") && told[0].contains("REVISION"));
        assert_eq!(told[0], told[1], "{by_policy}");
    }
    Ok(())
}

fn left_out_files(files: Option<u64>) -> CoverageGap {
    CoverageGap::UnsupportedFormat {
        index_id: index_id(),
        files,
    }
}

/// An owner may see everything in the folder. An overview gives the count that
/// the roster proves for its selection, says that some may exist where it
/// proves none, and is complete only where it proves that nothing is missing.
#[test]
fn an_owners_overview_counts_the_files_that_were_left_out() -> Result<()> {
    let pdf = "%PDF-1.7\n";
    let base = owned(&[
        ("a/spec.md", "# Spec\n\n## REQ-1 Pay\n"),
        ("a/one.pdf", pdf),
        ("c/spec.md", "# Spec\n\n## REQ-2 Book\n"),
    ]);
    let few = folder(&base, None)?;
    let mut files = base;
    files.extend((0..64).map(|n| (format!("b/s{n:02}.pdf"), pdf.to_owned())));
    let many = folder(&files, None)?;
    for (folder, grant, gap, requirements) in [
        (&few, few.grant("a", &[]), Some(Some(1)), 1),
        (&few, few.grant("", &[]), Some(Some(1)), 2),
        // Proved absent, so nothing is missing.
        (&few, few.grant("c", &[]), None, 1),
        (&many, many.grant("", &[]), Some(Some(65)), 2),
        // The roster names 64 files, so it cannot say how many are here.
        (&many, many.grant("a", &[]), Some(None), 1),
        (&many, many.grant("c", &[]), Some(None), 1),
        // Under the agent-owned lease that the service gives an owner's read.
        (&few, few.leased("a"), Some(Some(1)), 1),
    ] {
        let (part, gaps) = folder.profile(&grant, None)?;
        assert_eq!(gaps, Vec::from_iter(gap.map(left_out_files)));
        assert_eq!(
            count(&part, ProfileFocus::Requirements),
            Some((requirements, gap.is_none()))
        );
        assert_eq!(count(&part, ProfileFocus::Components), Some((0, true)));
    }
    Ok(())
}

/// The largest part a member sends is cut below the payload of its reply, at a
/// whole claim, and says so.
#[test]
fn a_large_overview_is_cut_below_the_workers_payload() -> Result<()> {
    // Every claim repeats a path of 433 bytes, and names and versions of 250
    // bytes: 300 dependencies give 600 claims of about 2 KiB.
    let directory = "\u{5e33}".repeat(70);
    let name = |n: usize| format!("dep-{n:03}-{}", "x".repeat(242));
    let version = format!("1.0.0-{}", "x".repeat(244));
    let dependencies: serde_json::Map<String, serde_json::Value> = (0..300)
        .map(|n| (name(n), version.as_str().into()))
        .collect();
    let manifest = serde_json::json!({"name": "a".repeat(250), "dependencies": dependencies});
    let path = format!("{directory}/{directory}/package.json");
    let folder = folder(&[(path, format!("{manifest:#}"))], None)?;
    let MemberOperation::Overview(mut ask) = overview(None)? else {
        bail!("an overview");
    };
    ask.input.focus = Some(ProfileFocus::Dependencies);
    ask.depth = 512;
    let page = folder.page(
        &folder.grant("", &[]),
        MemberOperation::Overview(ask),
        Instant::now() + LIMIT,
    )?;
    let sent = serde_json::to_vec(&page.output)?.len() + serde_json::to_vec(&page.gaps)?.len();
    let payload = airk_core::evidence_read::MAX_MEMBER_PAYLOAD_BYTES as usize;
    assert!(sent <= payload && sent > payload - 8 * 1024, "{sent}");
    assert_eq!(page.gaps, [CoverageGap::SizeBudget {}]);
    let MemberOutput::Overview(part) = &page.output else {
        bail!("an overview returns profile output");
    };
    assert_eq!(count(part, ProfileFocus::Dependencies), Some((600, false)));
    // Two claims for each dependency, in the order of the file.
    let named: Vec<String> = part
        .claims
        .iter()
        .filter(|ranked| matches!(ranked.claim.statement, Statement::Property { .. }))
        .map(|ranked| ranked.claim.subject.name.clone())
        .collect();
    assert_eq!(named, (0..named.len()).map(name).collect::<Vec<_>>());
    let sent = part.claims.len();
    assert!(sent.div_ceil(2) >= named.len() && sent < 512, "{sent}");
    Ok(())
}

/// 5 KB in 2 files of an index of 9 KB, where 8 KB are allowed.
fn for_size(source_bytes: u64) -> Option<SizeExclusion> {
    Some(SizeExclusion {
        limit: SizeLimit::SourceBytes,
        allowed: 8_000,
        measured: 9_000,
        source_bytes,
        files: 2,
        extracted_bytes: None,
    })
}

fn left_out_gap(folders: Option<u64>, paths: &[&str]) -> CoverageGap {
    CoverageGap::LeftOutForSize {
        index_id: index_id(),
        folders,
        paths: paths.iter().map(|path| (*path).to_owned()).collect(),
    }
}

fn sized() -> Vec<(String, String)> {
    owned(&[
        ("src/alpha.rs", "pub fn alpha() {}\n"),
        ("other/gamma.rs", "pub fn alpha() {}\n"),
        ("testdata/runs/beta.rs", "pub fn alpha() {}\n"),
        ("testdata/small/delta.rs", "pub fn alpha() {}\n"),
        ("logs/epsilon.rs", "pub fn alpha() {}\n"),
    ])
}

/// Decision 194: an index without the folders that AIRK left out for its size
/// is never called complete, and an exclusion of the user still allows it.
#[test]
fn a_folder_left_out_for_its_size_is_a_gap_where_the_selection_meets_it() -> Result<()> {
    let sizes = [
        ("testdata/runs", for_size(5_000)),
        ("logs", for_size(1_000)),
    ];
    let folder = folder(&sized(), None)?.with_denied(&sizes)?;
    let both = left_out_gap(Some(2), &["testdata/runs", "logs"]);
    for grant in [folder.grant("", &[]), folder.leased(""), folder.agent(&[])] {
        let found = folder.search(&grant, input("alpha"), 32)?;
        assert_eq!(found.gaps, std::slice::from_ref(&both));
        assert!(!found.paths().iter().any(|path| path.contains("runs")));
        assert_eq!(folder.profile(&grant, None)?.1, std::slice::from_ref(&both));
    }
    let gaps = |grant: &Grant| -> Result<Vec<CoverageGap>> {
        Ok(folder.search(grant, input("alpha"), 32)?.gaps)
    };
    assert_eq!(gaps(&folder.grant("src", &[]))?, []);
    assert_eq!(
        gaps(&folder.grant("testdata", &[]))?,
        [left_out_gap(Some(1), &["testdata/runs"])]
    );
    // An agent with the same narrow request learns the same. The names outside
    // of its request are not among them.
    assert_eq!(
        gaps(&folder.agent_in(&[], "testdata"))?,
        [left_out_gap(Some(1), &["testdata/runs"])]
    );
    assert_eq!(gaps(&folder.agent_in(&[], "src"))?, []);
    assert_eq!(gaps(&folder.grant("", &["testdata/runs", "logs"]))?, []);
    // What is withheld from an agent hides the names and the number. Its
    // unsupported files are not known either, as before.
    let unsupported = CoverageGap::UnsupportedFormat {
        index_id: index_id(),
        files: None,
    };
    assert_eq!(
        gaps(&folder.agent(&["other"]))?,
        [unsupported.clone(), left_out_gap(None, &[])]
    );
    assert_eq!(gaps(&folder.agent(&["logs", "testdata"]))?, [unsupported]);

    let user = [("testdata/runs", None), ("logs", None)];
    let excluded = self::folder(&sized(), None)?.with_denied(&user)?;
    let found = excluded.search(&excluded.grant("", &[]), input("alpha"), 32)?;
    assert_eq!(found.gaps, []);
    Ok(())
}

/// A link to a directory outside of the folder.
fn link_directory(link: &Path, target: &Path) -> Result<()> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd")
            .args(["/D", "/C", "mklink", "/J"])
            .args([link, target])
            .output()?;
        anyhow::ensure!(made.status.success(), "junction creation failed");
    }
    Ok(())
}

/// `false` where Windows does not let this account make such a link.
fn link_file(link: &Path, target: &Path) -> Result<bool> {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link)?;
    #[cfg(windows)]
    if let Err(error) = std::os::windows::fs::symlink_file(target, link) {
        const PRIVILEGE_NOT_HELD: i32 = 1314;
        if error.raw_os_error() != Some(PRIVILEGE_NOT_HELD) {
            return Err(error.into());
        }
        return Ok(false);
    }
    Ok(true)
}

/// One reply names each kind of content that is missing. A folder left out for
/// the size hides no number of the others. An agent from which something is
/// withheld gets the same kinds without numbers and paths, and none for a file
/// that it may not see.
#[test]
fn folders_left_out_files_in_use_and_skipped_links_are_named_together() -> Result<()> {
    let outside = tempfile::tempdir()?;
    let root = tempfile::tempdir()?;
    write(root.path(), &sized())?;
    link_directory(&root.path().join("linked"), outside.path())?;
    let folder = prepared(root, None)?;
    let _held = airk_ingest::inject_in_use(&folder.root.path().join("src/alpha.rs"));
    let folder = folder.with_denied(&[
        ("testdata/runs", for_size(5_000)),
        ("logs", for_size(1_000)),
    ])?;
    let in_use = |files: Option<u64>| CoverageGap::FilesInUse {
        index_id: index_id(),
        files,
        stale_files: files,
    };
    let links = |links: Option<u64>| CoverageGap::SkippedLinks {
        index_id: index_id(),
        links,
        // Only Windows says in a link that it leads to a directory.
        directories: links.filter(|_| cfg!(windows)),
    };
    let all = [
        left_out_gap(Some(2), &["testdata/runs", "logs"]),
        in_use(Some(1)),
        links(Some(1)),
    ];
    for grant in [folder.grant("", &[]), folder.leased(""), folder.agent(&[])] {
        assert_eq!(folder.search(&grant, input("alpha"), 32)?.gaps, all);
        assert_eq!(folder.profile(&grant, None)?.1, all);
    }
    let gaps = |withheld: &[&str]| -> Result<Vec<CoverageGap>> {
        Ok(folder
            .search(&folder.agent(withheld), input("alpha"), 32)?
            .gaps)
    };
    let unsupported = CoverageGap::UnsupportedFormat {
        index_id: index_id(),
        files: None,
    };
    let hidden = left_out_gap(None, &[]);
    assert_eq!(
        gaps(&["other"])?,
        [
            unsupported.clone(),
            hidden.clone(),
            in_use(None),
            links(None)
        ]
    );
    assert_eq!(gaps(&["src"])?, [unsupported, hidden, links(None)]);
    Ok(())
}

/// The user excluded a folder, and AIRK left out others for the size. An agent
/// learns of the exclusion only that numbers are missing, and the owner of the
/// request sees them. The folders left out for the size keep their own rule.
#[test]
fn an_exclusion_of_the_user_beside_folders_left_out_hides_the_numbers_from_an_agent() -> Result<()>
{
    let outside = tempfile::tempdir()?;
    let root = tempfile::tempdir()?;
    write(root.path(), &sized())?;
    link_directory(&root.path().join("linked"), outside.path())?;
    let folder = prepared(root, None)?;
    let _held = airk_ingest::inject_in_use(&folder.root.path().join("src/alpha.rs"));
    let folder = folder.with_denied(&[
        ("testdata/runs", for_size(5_000)),
        ("logs", for_size(1_000)),
        ("testdata/small", None),
    ])?;
    let missing = |oversized: CoverageGap, number: Option<u64>| {
        [
            oversized,
            CoverageGap::FilesInUse {
                index_id: index_id(),
                files: number,
                stale_files: number,
            },
            CoverageGap::SkippedLinks {
                index_id: index_id(),
                links: number,
                directories: number.filter(|_| cfg!(windows)),
            },
        ]
    };
    let gaps = |grant: &Grant| -> Result<Vec<CoverageGap>> {
        let found = folder.search(grant, input("alpha"), 32)?;
        assert!(!format!("{:?}", found.gaps).contains("small"));
        Ok(found.gaps)
    };
    let named = left_out_gap(Some(2), &["testdata/runs", "logs"]);
    assert_eq!(
        gaps(&folder.grant("", &[]))?,
        missing(named.clone(), Some(1))
    );
    let unsupported = CoverageGap::UnsupportedFormat {
        index_id: index_id(),
        files: None,
    };
    let with_unsupported = |rest: [CoverageGap; 3]| {
        let mut all = vec![unsupported.clone()];
        all.extend(rest);
        all
    };
    assert_eq!(
        gaps(&folder.agent(&[]))?,
        with_unsupported(missing(named, None))
    );
    assert_eq!(
        gaps(&folder.agent(&["other"]))?,
        with_unsupported(missing(left_out_gap(None, &[]), None))
    );
    Ok(())
}

/// Between a change of the exclusions and the next scan, the lists of the last
/// scan are older than the index. A file in use and a link that still count are
/// named without a number. A held file below a folder that is now left out is
/// not, and a link whose target is gone from the index becomes a gap.
#[test]
fn lists_older_than_the_exclusions_give_their_gaps_without_a_number() -> Result<()> {
    let root = tempfile::tempdir()?;
    write(root.path(), &sized())?;
    link_directory(&root.path().join("linked"), &root.path().join("logs"))?;
    let folder = prepared(root, None)?;
    let hold = |path: &str| airk_ingest::inject_in_use(&folder.root.path().join(path));
    let _below = hold("logs/epsilon.rs");
    let above = hold("src/alpha.rs");
    folder.owner.index()?;
    let in_use = |files: Option<u64>| CoverageGap::FilesInUse {
        index_id: index_id(),
        files,
        stale_files: files,
    };
    let links = |links: Option<u64>| CoverageGap::SkippedLinks {
        index_id: index_id(),
        links,
        directories: links.filter(|_| cfg!(windows)),
    };
    let gaps = |folder: &Folder| -> Result<Vec<CoverageGap>> {
        let owner = folder.search(&folder.grant("", &[]), input("alpha"), 32)?;
        let agent = folder.search(&folder.agent(&[]), input("alpha"), 32)?;
        assert_eq!(owner.gaps, agent.gaps);
        let held = |hit: &&airk_core::evidence_read::MemberHit| hit.result.path == "src/alpha.rs";
        let hit = owner.search.hits.iter().find(held).context("no hit")?;
        assert!(hit.result.staleness.is_some());
        Ok(owner.gaps)
    };
    assert_eq!(gaps(&folder)?, [in_use(Some(2))]);
    let left_out = left_out_gap(Some(1), &["logs"]);
    let folder = folder.with_denied_unscanned(&[("logs", for_size(1_000))])?;
    assert_eq!(
        gaps(&folder)?,
        [left_out.clone(), in_use(None), links(None)]
    );
    folder.owner.index()?;
    assert_eq!(
        gaps(&folder)?,
        [left_out.clone(), in_use(Some(1)), links(Some(1))]
    );
    drop(above);
    Ok(())
}

/// Whether a folder still has indexed files below the present exclusions is not
/// known before the next complete scan. A link to it then stays in the gap;
/// otherwise its missing gap would tell an agent that the folder has files. A
/// link that is known to point to a file which is still there stays covered.
/// Only Windows knows that without following the link.
#[test]
fn a_link_to_a_folder_says_nothing_about_a_new_exclusion_below_it() -> Result<()> {
    let source = ("src/alpha.rs", "pub fn alpha() {}\n");
    let secret = ("docs/secret/plan.txt", "alpha\n");
    let prepared_with = |files: &[(&str, &str)]| -> Result<tempfile::TempDir> {
        let root = tempfile::tempdir()?;
        write(root.path(), &owned(files))?;
        fs::create_dir_all(root.path().join("docs"))?;
        Ok(root)
    };
    let gaps = |folder: &Folder| -> Result<[Vec<CoverageGap>; 3]> {
        let of = |grant: Grant| -> Result<Vec<CoverageGap>> {
            Ok(folder.search(&grant, input("alpha"), 32)?.gaps)
        };
        Ok([
            of(folder.grant("", &[]))?,
            of(folder.agent(&[]))?,
            of(folder.agent(&["other"]))?,
        ])
    };
    let index_id = index_id();
    let unknown = CoverageGap::UnsupportedFormat {
        index_id,
        files: None,
    };
    let links = CoverageGap::SkippedLinks {
        index_id,
        links: None,
        directories: None,
    };
    let named = || left_out_gap(Some(1), &["docs/secret"]);
    let hidden = || left_out_gap(None, &[]);
    for (size, without_links) in [
        (None, [vec![], vec![unknown.clone()], vec![unknown.clone()]]),
        (
            for_size(1_000),
            [
                vec![named()],
                vec![named()],
                vec![unknown.clone(), hidden()],
            ],
        ),
    ] {
        let with_links = without_links.clone().map(|mut gaps| {
            gaps.push(links.clone());
            gaps
        });
        for files in [&[source, secret][..], &[source]] {
            let root = prepared_with(files)?;
            link_directory(&root.path().join("linked"), &root.path().join("docs"))?;
            let folder = prepared(root, None)?;
            folder.owner.index()?;
            // Only this difference existed before the exclusion.
            assert_eq!(gaps(&folder)?[1].is_empty(), files.len() == 2);
            let folder = folder.with_denied_unscanned(&[("docs/secret", size)])?;
            assert_eq!(
                gaps(&folder)?,
                with_links,
                "{size:?}, {} files",
                files.len()
            );
        }

        let root = prepared_with(&[source, secret])?;
        if !link_file(&root.path().join("named.rs"), &root.path().join(source.0))? {
            continue;
        }
        let folder = prepared(root, None)?;
        folder.owner.index()?;
        let folder = folder.with_denied_unscanned(&[("docs/secret", size)])?;
        let expected = if cfg!(windows) {
            without_links
        } else {
            with_links
        };
        assert_eq!(gaps(&folder)?, expected, "{size:?}, link to a file");
    }
    Ok(())
}

/// A read of something that is in the index is complete. One inside a folder
/// that was left out says so to a reader of the whole folder. Everyone else
/// gets the refusal of a path that is not there.
#[test]
fn a_read_inside_a_folder_left_out_for_its_size_says_so() -> Result<()> {
    let folder = folder(&sized(), None)?
        .with_denied(&[("testdata/runs", for_size(5_000)), ("logs", None)])?;
    let refused = |grant: &Grant, operation: MemberOperation| -> Result<EvidenceRefused> {
        match folder.reply(grant, operation, Instant::now() + LIMIT)? {
            EvidenceMemberReply::Refused { code, .. } => Ok(code),
            other => bail!("expected a refusal, got {other:?}"),
        }
    };
    let read = |path: &str| read_of(path, DEFAULT_REPLY_BYTES);
    let outline = |path: &str| MemberOperation::Outline {
        path: path.into(),
        start: 0,
        count: 8,
        payload_bytes: DEFAULT_REPLY_BYTES,
    };
    use EvidenceRefused::{LeftOutForSize, LocationNotFound};
    let inside = "testdata/runs/beta.rs";
    for whole in [folder.grant("", &[]), folder.leased(""), folder.agent(&[])] {
        assert_eq!(refused(&whole, read(inside)?)?, LeftOutForSize);
        assert_eq!(refused(&whole, outline(inside))?, LeftOutForSize);
        // Also a file that never was, and never one that the user excluded.
        assert_eq!(
            refused(&whole, read("testdata/runs/no.rs")?)?,
            LeftOutForSize
        );
        assert_eq!(refused(&whole, read("logs/epsilon.rs")?)?, LocationNotFound);
        let page = folder.page(&whole, read("src/alpha.rs")?, Instant::now() + LIMIT)?;
        assert_eq!(page.gaps, []);
    }
    // An agent that searches or reads one path learns it for that path, and
    // nothing about a place outside of its request.
    let search = || MemberOperation::Search {
        input: input("alpha"),
        depth: 32,
    };
    for path in ["testdata/runs", inside, "testdata/runs/no.rs"] {
        let agent = folder.agent_in(&[], path);
        assert_eq!(refused(&agent, search())?, LeftOutForSize, "{path}");
    }
    let agent = folder.agent_in(&[], "testdata");
    assert_eq!(refused(&agent, read(inside)?)?, LeftOutForSize);
    let elsewhere = folder.agent_in(&[], "src");
    assert_eq!(refused(&elsewhere, read(inside)?)?, LocationNotFound);
    assert_eq!(refused(&elsewhere, outline(inside))?, LocationNotFound);
    assert_eq!(
        refused(&folder.agent_in(&[], "logs"), search())?,
        LocationNotFound
    );
    assert_eq!(
        refused(&folder.agent_in(&[], "gone"), search())?,
        LocationNotFound
    );

    // An agent from which something is withheld gets one answer for a place
    // that is withheld, one that was left out and one that is not there.
    let withheld = ["other"];
    let whole = |grant: &Grant, operation: MemberOperation| -> Result<serde_json::Value> {
        let reply = folder.reply(grant, operation, Instant::now() + LIMIT)?;
        Ok(serde_json::to_value(reply)?)
    };
    let agent = folder.agent(&withheld);
    let hidden = whole(&agent, read("other/gamma.rs")?)?;
    assert_eq!(hidden["code"], "location_not_found", "{hidden}");
    for path in [inside, "testdata/runs/no.rs", "gone/no.rs"] {
        assert_eq!(whole(&agent, read(path)?)?, hidden, "{path}");
    }
    for path in [
        "other/gamma.rs",
        inside,
        "testdata/runs/no.rs",
        "gone/no.rs",
    ] {
        assert_eq!(whole(&agent, outline(path))?, hidden, "{path}");
    }
    for path in ["other", "testdata/runs", inside, "gone"] {
        let agent = folder.agent_in(&withheld, path);
        assert_eq!(whole(&agent, search())?, hidden, "{path}");
    }
    Ok(())
}

/// The index status names what was left out. A session that may read less than
/// the whole index gets no such status.
#[test]
fn the_index_status_lists_what_was_left_out_for_the_size() -> Result<()> {
    let folder = folder(&sized(), None)?.with_denied(&[
        ("logs", for_size(1_000)),
        ("other", None),
        ("testdata/runs", for_size(5_000)),
    ])?;
    let row = |path: &str, bytes: u64| {
        serde_json::json!({
            "path": path, "limit": "source_bytes", "allowed": 8_000,
            "measured": 9_000, "source_bytes": bytes, "files": 2,
        })
    };
    let expected = serde_json::json!({
        "total": 2, "truncated": false,
        "folders": [row("testdata/runs", 5_000), row("logs", 1_000)],
    });
    assert_eq!(
        folder.owner.status_summary()?["left_out_for_size"],
        expected
    );
    let status = serde_json::to_value(folder.owner.status()?)?;
    assert_eq!(status["left_out_for_size"], expected);
    let narrowed = folder.session(&folder.grant("src", &[]))?;
    assert!(narrowed.status_summary().is_err() && narrowed.status().is_err());
    let user = self::folder(&sized(), None)?.restricted("logs")?;
    assert!(
        user.owner
            .status_summary()?
            .get("left_out_for_size")
            .is_none()
    );
    Ok(())
}

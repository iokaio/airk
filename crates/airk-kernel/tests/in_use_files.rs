// SPDX-License-Identifier: Apache-2.0
//! Integration tests for #19 (files held in use by another program):
//! real Windows locks + cross-platform fault injection, staleness marks across
//! Search/Overview/Map/Code/Document/Outline, Citation `Unchecked`, restricted
//! agents with 65 held files (Review Test 7), truncated lists > 1,024 held
//! files (Review Test 8), rebuild refusal vs never-indexed allow (Review Test 6),
//! exclusions/rebound alias/deletion/path-scoped scans, held build inputs,
//! left-out files never opened, and `verify_source_inventory` refusal.
use airk_core::{
    agent_assist::document::DocumentRequest,
    change_map::member::MemberMapAsk,
    evidence_read::{
        CitedFileState, DEFAULT_REPLY_BYTES, EvidenceMember, EvidenceMemberPage,
        EvidenceMemberReply, LineSpan, MemberOperation, MemberOutput, ReadOutput, SearchInput,
    },
    evidence_report::{ContentStaleness, CoverageGap},
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, DenyId, IndexId, PathScope, QueryProjectId, SourceRootId},
    index_freshness::{FreshnessReason, IndexFreshness, SourceObservation, WatchEvidence},
    location_selection::Location,
    location_tree::TreeRoot,
    project_profile::{MemberOverview, ProfileRequest, ProfileWork},
    read_scope::ReadAudience,
    result_page::{MatchMode, ResultFilters, ResultOrder},
    scoped_reads::{
        MemberSelection, ReadArm, SelectionOwnerKind, SelectionScopeRef, SourceDescriptor,
    },
    service::{ProjectBinding, ProjectRegistration, WorkerIdentity},
    size_exclusions::{SizeExclusion, SizeLimit},
    source_policy::{DenyReason, DenyRule, POLICY_SCHEMA, SourcePolicy, SourceRoot},
    verification::SourceCheckState,
};
use airk_kernel::{Kernel, RefreshRequest, SourceFileInUse, scoped_reads::SelectionReadAuthority};
use anyhow::{Context, Result, bail};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(120);

fn index_id() -> IndexId {
    IndexId::from_identity(Incarnation::from_bytes([0x22; 16]))
}

fn primary() -> SourceRootId {
    SourceRootId::from_identity(Incarnation::from_bytes([0x33; 16]))
}

fn at(path: &str) -> Location {
    Location {
        index_id: index_id(),
        source_root_id: primary(),
        path: path.into(),
    }
}

struct Workspace {
    root: tempfile::TempDir,
    _data: tempfile::TempDir,
    identity: WorkerIdentity,
    owner: Kernel,
    policy: Option<SourcePolicy>,
}

impl Workspace {
    fn new(files: &[(&str, &str)]) -> Result<Self> {
        let root = tempfile::tempdir()?;
        for (path, body) in files {
            let full = root.path().join(path);
            fs::create_dir_all(full.parent().context("parent")?)?;
            fs::write(full, body)?;
        }
        let data = tempfile::tempdir()?;
        let binding = ProjectRegistration::new(
            root.path().canonicalize()?.to_string_lossy().into_owned(),
            data.path().canonicalize()?.to_string_lossy().into_owned(),
            "local".into(),
        )?
        .binding;
        let identity = WorkerIdentity {
            project: binding,
            service: Incarnation::from_bytes([0x44; 16]),
            worker: Incarnation::from_bytes([0x45; 16]),
            fencing_generation: 1,
        };
        let owner =
            Kernel::open_service_collection(root.path(), Some(data.path().into()), "local")?
                .with_service_freshness(identity, std::sync::Arc::new(|| None))?;
        owner.observe_service_freshness(
            identity,
            Some(SourceObservation {
                observed_unix_ms: 1_700_000_000_000,
                watch: WatchEvidence::Off,
                configuration_epoch: 0,
                reading: None,
                pending: false,
                paused: false,
                active: None,
                attempt: None,
            }),
        )?;
        owner.configure_vectors(false)?;
        owner.observe_catalog_sources(vec![SourceDescriptor {
            source_root_id: primary(),
            original_root: owner.root().to_string_lossy().into_owned(),
        }])?;
        Ok(Self {
            root,
            _data: data,
            identity,
            owner,
            policy: None,
        })
    }

    fn refresh_freshness_sample(&self) -> Result<()> {
        self.owner.observe_service_freshness(
            self.identity,
            Some(SourceObservation {
                observed_unix_ms: 1_700_000_000_000,
                watch: WatchEvidence::Off,
                configuration_epoch: 0,
                reading: None,
                pending: false,
                paused: false,
                active: None,
                attempt: None,
            }),
        )?;
        Ok(())
    }

    fn primary_root(&self) -> String {
        self.owner.root().to_string_lossy().into_owned()
    }

    fn binding(&self) -> Result<ProjectBinding> {
        Ok(ProjectRegistration::new(
            self.primary_root(),
            self.owner.data_dir().to_string_lossy().into_owned(),
            self.owner.collection().to_owned(),
        )?
        .binding)
    }

    fn index(&self) -> Result<()> {
        self.owner.index_service_sources()?;
        self.refresh_freshness_sample()?;
        Ok(())
    }

    fn member_read(
        &self,
        audience: ReadAudience,
        withheld: &[&str],
        operation: MemberOperation,
    ) -> Result<EvidenceMemberPage> {
        let project = QueryProjectId::from_identity(Incarnation::from_bytes([0x11; 16]));
        let agent = audience == ReadAudience::Agent;
        let selection = MemberSelection {
            index_id: index_id(),
            arms: vec![ReadArm::below(at(""))],
            exclude: Vec::new(),
            withheld: withheld.iter().map(|p| at(p)).collect(),
        };
        let sources = vec![SourceDescriptor {
            source_root_id: primary(),
            original_root: self.primary_root(),
        }];
        let session = self.owner.with_selection_reads(SelectionReadAuthority {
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
                grant_nonce: Incarnation::from_bytes([0x10; 16]),
                service_instance: Incarnation::from_bytes([0x12; 16]),
                scope_identity: Sha256Digest::from_bytes([0x13; 32]),
                catalog_revision: CatalogRevision::try_from(5_u64)?,
            },
            arms: selection
                .arms
                .iter()
                .map(|arm| (project, arm.clone()))
                .collect(),
            exclude: selection.exclude.clone(),
            withheld: selection.withheld.clone(),
            availability_revision: agent.then_some(41),
            scope: Sha256Digest::from_bytes([0x14; 32]),
            sources,
            membership_revisions: vec![(project, CatalogRevision::INITIAL)],
            source_revision: CatalogRevision::INITIAL,
            policy_epoch: self.policy.as_ref().map_or(0, |p| p.epoch.get()),
            policy_digest: self
                .policy
                .as_ref()
                .map(SourcePolicy::identity)
                .transpose()?,
        })?;
        let member = EvidenceMember {
            audience,
            index_id: index_id(),
            roots: vec![TreeRoot {
                source_root_id: primary(),
                aliases: Vec::new(),
            }],
            selection,
            included: Vec::new(),
            excluded: Vec::new(),
            repositories: Vec::new(),
            refresh: None,
            operation,
        };
        match session.scoped_evidence_member(self.binding()?, &member, Instant::now() + LIMIT)? {
            EvidenceMemberReply::Page(page) => Ok(*page),
            other => bail!("unexpected evidence member reply: {other:?}"),
        }
    }

    fn search_op(query: &str) -> MemberOperation {
        MemberOperation::Search {
            input: SearchInput {
                query: query.into(),
                match_mode: MatchMode::Terms,
                kind: None,
                filters: ResultFilters::default(),
                order: ResultOrder::Best,
                limit: 20,
                detail: false,
            },
            depth: 20,
        }
    }

    fn doc_req(path: &str) -> DocumentRequest {
        DocumentRequest {
            path: path.into(),
            index: None,
            section: None,
            slide: None,
            block: None,
            table: None,
            row: None,
            sheet: None,
            range: None,
            header: None,
            phrase: None,
            detail: false,
            continuation: None,
        }
    }

    fn apply_deny(&mut self, denied: &str) -> Result<()> {
        self.apply_rule(denied, None)
    }

    /// Exclude one folder: for the user, or for its `size` as AIRK does.
    fn apply_rule(&mut self, denied: &str, size: Option<SizeExclusion>) -> Result<()> {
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
            denies: vec![DenyRule {
                source_root_id: primary(),
                kind: PathScope::Subtree,
                path: denied.into(),
                rule_id: DenyId::from_identity(Incarnation::from_bytes([0x44; 16])),
                reason: size.map_or(DenyReason::Trim, |_| DenyReason::Size),
                created_epoch: CatalogRevision::INITIAL,
                size,
            }],
            generated_files: None,
        };
        self.owner = self
            .owner
            .with_expected_source_policy(Some(policy.clone()))?;
        self.owner
            .apply_source_policy(&policy, Incarnation::from_bytes([0x45; 16]))?;
        self.policy = Some(policy);
        Ok(())
    }
}

/// Hold a file, edit a second file, refresh, and verify EVERY surface:
/// Search, CodeRead, DocumentRead, OutlineRead, Overview, Map change, CitedFile,
/// status omissions, freshness reason, and unchanged publication on repeat pass.
#[test]
fn held_indexed_file_keeps_content_marks_staleness_across_all_surfaces_and_indexes_changes()
-> Result<()> {
    let ws = Workspace::new(&[
        (
            "notes.md",
            "# Settlement Notes\n\nOriginal kept settlement guidance alpha_keep.\n",
        ),
        ("lib.rs", "pub fn payout_total() -> u64 {\n    42\n}\n"),
        ("other.txt", "initial other text\n"),
    ])?;
    ws.index()?;

    // Hold both notes.md (Markdown document) and lib.rs (code) while editing other.txt.
    // On Windows use real share_mode(0) for notes.md and open writer with FILE_SHARE_READ for lib.rs.
    #[cfg(windows)]
    let _holds = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let h1 = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(ws.root.path().join("notes.md"))?;
        let h2 = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(FILE_SHARE_READ)
            .open(ws.root.path().join("lib.rs"))?;
        (h1, h2)
    };
    #[cfg(not(windows))]
    let _holds = (
        airk_ingest::inject_in_use(&ws.root.path().join("notes.md")),
        airk_ingest::inject_in_use(&ws.root.path().join("lib.rs")),
    );

    fs::write(ws.root.path().join("other.txt"), "updated beta_new_value\n")?;
    ws.index()?;

    // 1. Status reports omissions.in_use_files with both held stale files and freshness FilesInUse.
    let status = ws.owner.status_summary()?;
    assert_eq!(status["omissions"]["in_use_files"]["total"], 2);
    assert_eq!(status["omissions"]["in_use_files"]["stale"], 2);
    assert!(status["omissions"]["in_use_files"]["missing"].is_null());
    assert_eq!(
        status["omissions"]["in_use_files"]["files"],
        serde_json::json!([
            {"path": "lib.rs", "stale": true},
            {"path": "notes.md", "stale": true}
        ])
    );
    assert_eq!(status["freshness"]["reason"], "files_in_use");
    assert_eq!(status["health"], "needs_attention");
    assert_ne!(status["freshness"]["state"], "current");

    // 2. Repeated pass with the exact same held files produces NO new publication (Expectations 26-27).
    let rev_before = status["publication"]["token"].clone();
    ws.index()?;
    let status_after = ws.owner.status_summary()?;
    assert_eq!(
        status_after["publication"]["token"], rev_before,
        "repeated pass with identical held files must not mint a new publication"
    );

    // 3. Search finds the newly edited other.txt AND the kept held notes.md marked FileInUse.
    let updated_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("beta_new_value"),
    )?;
    assert!(
        updated_page.gaps.contains(&CoverageGap::FilesInUse {
            index_id: index_id(),
            files: Some(2),
            stale_files: Some(2),
        }),
        "gaps={:?}",
        updated_page.gaps
    );
    let MemberOutput::Search(found_new) = updated_page.output else {
        bail!("expected search");
    };
    assert_eq!(found_new.hits.len(), 1);
    assert_eq!(found_new.hits[0].result.path, "other.txt");
    assert_eq!(found_new.hits[0].result.staleness, None);

    let held_page = ws.member_read(ReadAudience::Owner, &[], Workspace::search_op("alpha_keep"))?;
    assert_eq!(
        held_page.freshness.reason,
        Some(FreshnessReason::FilesInUse)
    );
    assert_ne!(held_page.freshness.state, IndexFreshness::Current);
    let MemberOutput::Search(found_held) = held_page.output else {
        bail!("expected search");
    };
    assert_eq!(found_held.hits.len(), 1);
    assert_eq!(found_held.hits[0].result.path, "notes.md");
    assert_eq!(
        found_held.hits[0].result.staleness,
        Some(ContentStaleness::FileInUse)
    );
    assert!(
        found_held
            .verification
            .iter()
            .any(|v| v.at == at("notes.md") && v.check == SourceCheckState::FileInUse)
    );

    // 4. Document read of held notes.md returns kept content with staleness: FileInUse & FilesInUse gap.
    let doc_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Read {
            request: Workspace::doc_req("notes.md"),
            lines: None,
            binding: Sha256Digest::from_bytes([1; 32]),
            payload_bytes: DEFAULT_REPLY_BYTES,
            cited: None,
        },
    )?;
    assert!(
        doc_page
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::FilesInUse { .. })),
        "document read must carry FilesInUse gap: {:?}",
        doc_page.gaps
    );
    let MemberOutput::Read(read_out) = doc_page.output else {
        bail!("expected read");
    };
    let ReadOutput::Document(doc) = *read_out else {
        bail!("expected document");
    };
    assert_eq!(doc.staleness, Some(ContentStaleness::FileInUse));
    assert!(
        doc.locations
            .iter()
            .any(|ex| ex.text.contains("alpha_keep"))
    );

    // 5. Code read of held lib.rs returns kept lines with staleness: FileInUse & FilesInUse gap.
    let code_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Read {
            request: Workspace::doc_req("lib.rs"),
            lines: Some(LineSpan { start: 1, end: 10 }),
            binding: Sha256Digest::from_bytes([2; 32]),
            payload_bytes: DEFAULT_REPLY_BYTES,
            cited: None,
        },
    )?;
    assert!(
        code_page
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::FilesInUse { .. }))
    );
    let MemberOutput::Read(code_out) = code_page.output else {
        bail!("expected read");
    };
    let ReadOutput::Code(code) = *code_out else {
        bail!("expected code");
    };
    assert_eq!(code.staleness, Some(ContentStaleness::FileInUse));
    assert!(code.text.contains("payout_total"));

    // 6. Outline read of held lib.rs carries staleness: FileInUse & FilesInUse gap.
    let outline_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Outline {
            path: "lib.rs".into(),
            start: 0,
            count: 20,
            payload_bytes: DEFAULT_REPLY_BYTES,
        },
    )?;
    assert!(
        outline_page
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::FilesInUse { .. }))
    );
    let MemberOutput::Read(outline_out) = outline_page.output else {
        bail!("expected read");
    };
    let ReadOutput::Outline(outline) = *outline_out else {
        bail!("expected outline");
    };
    assert_eq!(outline.staleness, Some(ContentStaleness::FileInUse));

    // 7. Overview & Map change carry FilesInUse gap and mark checked held files as FileInUse.
    let overview_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Overview(Box::new(MemberOverview {
            folder: "Workspace".into(),
            input: ProfileRequest {
                component: None,
                active_path: None,
                focus: None,
                brief: false,
                limit: 8,
            },
            active: None,
            skip: 0,
            depth: 10,
            work: ProfileWork::default(),
        })),
    )?;
    assert!(
        overview_page
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::FilesInUse { .. }))
    );

    let map_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Map(Box::new(MemberMapAsk {
            lookups: Vec::new(),
            checks: vec![at("lib.rs")],
        })),
    )?;
    assert!(
        map_page
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::FilesInUse { .. }))
    );
    let MemberOutput::Map(map) = map_page.output else {
        bail!("expected map");
    };
    assert!(
        map.verification
            .iter()
            .any(|v| v.at == at("lib.rs") && v.check == SourceCheckState::FileInUse)
    );

    // 8. CitedFile verification on held file returns Unchecked (NOT Changed/Gone/Matched).
    let cited_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::CitedFile {
            at: at("lib.rs"),
            content_hash: code.citation.content_hash,
        },
    )?;
    assert!(matches!(
        cited_page.output,
        MemberOutput::CitedFile(CitedFileState::Unchecked)
    ));

    // 9. F7-B2-6: release holds WITHOUT re-indexing yet -> live check sees `Matched`
    // and clears staleness on Search, Document, Code, Outline, and Map!
    drop(_holds);
    let released_search =
        ws.member_read(ReadAudience::Owner, &[], Workspace::search_op("alpha_keep"))?;
    let MemberOutput::Search(rs) = released_search.output else {
        bail!("expected search");
    };
    assert_eq!(rs.hits[0].result.staleness, None);
    assert!(
        rs.verification
            .iter()
            .any(|v| v.at == at("notes.md") && v.check == SourceCheckState::Matched)
    );
    let released_code = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Read {
            request: Workspace::doc_req("lib.rs"),
            lines: Some(LineSpan { start: 1, end: 10 }),
            binding: Sha256Digest::from_bytes([2; 32]),
            payload_bytes: DEFAULT_REPLY_BYTES,
            cited: None,
        },
    )?;
    let MemberOutput::Read(rc_out) = released_code.output else {
        bail!("expected code read");
    };
    let ReadOutput::Code(rc) = *rc_out else {
        bail!("expected code");
    };
    assert_eq!(rc.verification, SourceCheckState::Matched);
    assert_eq!(rc.staleness, None);
    let released_outline = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Outline {
            path: "lib.rs".into(),
            start: 0,
            count: 20,
            payload_bytes: DEFAULT_REPLY_BYTES,
        },
    )?;
    let MemberOutput::Read(ro_out) = released_outline.output else {
        bail!("expected outline");
    };
    let ReadOutput::Outline(ro) = *ro_out else {
        bail!("expected outline");
    };
    assert_eq!(ro.verification, SourceCheckState::Matched);
    assert_eq!(ro.staleness, None);
    let released_map = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Map(Box::new(MemberMapAsk {
            lookups: Vec::new(),
            checks: vec![at("lib.rs")],
        })),
    )?;
    let MemberOutput::Map(rm) = released_map.output else {
        bail!("expected map");
    };
    assert!(
        rm.verification
            .iter()
            .any(|v| v.at == at("lib.rs") && v.check == SourceCheckState::Matched)
    );

    // 10. Next pass after release clears in_use_files and staleness completely!
    ws.index()?;
    let clean_status = ws.owner.status_summary()?;
    assert!(clean_status["omissions"]["in_use_files"].is_null());
    let clean_page =
        ws.member_read(ReadAudience::Owner, &[], Workspace::search_op("alpha_keep"))?;
    assert!(
        !clean_page
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::FilesInUse { .. }))
    );
    Ok(())
}

/// First index of a new folder with one held file completes, indexes all other
/// files, and names the held file as missing (not indexed yet).
#[test]
fn never_indexed_held_file_completes_first_index_and_names_missing_file() -> Result<()> {
    let ws = Workspace::new(&[
        ("good.txt", "searchable good content\n"),
        ("locked_new.txt", "never indexed yet\n"),
    ])?;
    let _hold = airk_ingest::inject_in_use(&ws.root.path().join("locked_new.txt"));
    ws.index()?;

    let status = ws.owner.status_summary()?;
    assert_eq!(status["files"], 1);
    assert_eq!(status["omissions"]["in_use_files"]["total"], 1);
    assert!(status["omissions"]["in_use_files"]["stale"].is_null());
    assert_eq!(status["omissions"]["in_use_files"]["missing"], 1);
    assert_eq!(
        status["omissions"]["in_use_files"]["files"],
        serde_json::json!([{"path": "locked_new.txt", "stale": false}])
    );
    let page = ws.member_read(ReadAudience::Owner, &[], Workspace::search_op("searchable"))?;
    assert!(page.gaps.contains(&CoverageGap::FilesInUse {
        index_id: index_id(),
        files: Some(1),
        stale_files: Some(0),
    }));
    Ok(())
}

/// Decision Point 6 & Expectation 3: a file left out by name/format (.pdf) is
/// never opened and never reported as in use; a held `.airkignore` still fails.
#[test]
fn left_out_files_never_reported_in_use_and_held_ignore_file_still_fails() -> Result<()> {
    let ws = Workspace::new(&[
        ("ok.txt", "hello world\n"),
        ("manual.pdf", "%PDF-1.4 binary"),
    ])?;
    let _hold_pdf = airk_ingest::inject_in_use(&ws.root.path().join("manual.pdf"));
    ws.index()?;
    let status = ws.owner.status_summary()?;
    assert!(
        status["omissions"]["in_use_files"].is_null(),
        "PDF left out by name must never be opened or reported as in use: {status}"
    );
    assert_eq!(status["omissions"]["files"], 1);
    drop(_hold_pdf);

    // Held .airkignore stays a failure (both with a real Windows lock in an
    // unrestricted folder and via policy_ignore under a source policy)!
    fs::write(ws.root.path().join(".airkignore"), "*.tmp\n")?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let _real_lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(ws.root.path().join(".airkignore"))?;
        let err = ws.owner.index_service_sources().unwrap_err();
        assert!(
            !err.to_string().is_empty(),
            "held .airkignore (real Windows lock) must fail the scan"
        );
    }
    let mut ws_policy = Workspace::new(&[("ok.txt", "hello\n"), ("secret/f.txt", "deny\n")])?;
    ws_policy.apply_deny("secret")?;
    fs::write(ws_policy.root.path().join(".airkignore"), "*.tmp\n")?;
    let _hold_ignore = airk_ingest::inject_in_use(&ws_policy.root.path().join(".airkignore"));
    let err = ws_policy.owner.index_service_sources().unwrap_err();
    assert!(
        !err.to_string().is_empty(),
        "held .airkignore under policy walker must fail the scan"
    );
    Ok(())
}

/// Expectations 6, 7, 16: excluding a held file removes its text and name;
/// deleting after release removes it; a path-scoped pass leaves stored
/// `in-use-files/` unchanged.
#[test]
fn exclude_delete_and_path_scoped_preserve_in_use_semantics() -> Result<()> {
    let mut ws = Workspace::new(&[
        ("secret/held.txt", "secret_held_token\n"),
        ("keep.txt", "keep_token\n"),
    ])?;
    ws.index()?;
    let hold = airk_ingest::inject_in_use(&ws.root.path().join("secret/held.txt"));
    ws.index()?;
    assert_eq!(
        ws.owner.status_summary()?["omissions"]["in_use_files"]["total"],
        1
    );

    // Path-scoped pass on keep.txt must NOT wipe stored in-use-files/!
    fs::write(ws.root.path().join("keep.txt"), "keep_token_v2\n")?;
    ws.owner.index_paths(&["keep.txt".into()])?;
    assert_eq!(
        ws.owner.status_summary()?["omissions"]["in_use_files"]["total"],
        1,
        "path-scoped scan must preserve stored in-use-files/"
    );

    // Permanently exclude secret/ while secret/held.txt is STILL held!
    ws.apply_deny("secret")?;
    ws.index()?;
    let after_deny = ws.owner.status_summary()?;
    assert!(
        after_deny["omissions"]["in_use_files"].is_null(),
        "excluded held file must vanish from in_use_files: {after_deny}"
    );
    let found = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("secret_held_token"),
    )?;
    let MemberOutput::Search(s) = found.output else {
        bail!("expected search");
    };
    assert!(s.hits.is_empty(), "excluded held file text must be gone");
    drop(hold);

    // Hold keep.txt, then release and delete it -> disappears cleanly on next pass.
    let hold2 = airk_ingest::inject_in_use(&ws.root.path().join("keep.txt"));
    ws.index()?;
    assert_eq!(
        ws.owner.status_summary()?["omissions"]["in_use_files"]["total"],
        1
    );
    drop(hold2);
    fs::remove_file(ws.root.path().join("keep.txt"))?;
    ws.index()?;
    assert!(ws.owner.status_summary()?["omissions"]["in_use_files"].is_null());
    Ok(())
}

/// Review Test 6: rebuild refuses when an already-indexed file is held (keeping
/// the current index intact and naming no path in the error), and succeeds when
/// only a never-indexed file is held.
#[test]
fn rebuild_refuses_indexed_held_file_and_allows_never_indexed_held_file() -> Result<()> {
    let ws = Workspace::new(&[
        ("indexed.txt", "indexed original content\n"),
        ("other.txt", "other content\n"),
    ])?;
    ws.index()?;
    let before = ws.owner.status_summary()?["publication"]["token"].clone();

    // 1. Hold already-indexed file -> rebuild MUST refuse and keep current index!
    let hold_indexed = airk_ingest::inject_in_use(&ws.root.path().join("indexed.txt"));
    let err = ws
        .owner
        .rebuild_service_for(
            Sha256Digest::from_bytes([0x55; 32]),
            RefreshRequest {
                explicit: true,
                ..RefreshRequest::default()
            },
        )
        .unwrap_err();
    assert!(
        err.chain().any(|c| c.is::<SourceFileInUse>()),
        "rebuild error must carry SourceFileInUse: {err:#}"
    );
    assert!(
        !format!("{err:#}").contains("indexed.txt"),
        "rebuild error must not leak filename into service logs: {err:#}"
    );
    assert_eq!(
        ws.owner.status_summary()?["publication"]["token"],
        before,
        "current index must remain selected after refused rebuild"
    );
    drop(hold_indexed);

    // 2. Add a new never-indexed file and hold it -> rebuild MUST succeed!
    fs::write(ws.root.path().join("brand_new.txt"), "new held content\n")?;
    let _hold_new = airk_ingest::inject_in_use(&ws.root.path().join("brand_new.txt"));
    ws.owner.rebuild_service_for(
        Sha256Digest::from_bytes([0x56; 32]),
        RefreshRequest {
            explicit: true,
            ..RefreshRequest::default()
        },
    )?;
    let rebuilt = ws.owner.refresh_service_snapshot()?.status_summary()?;
    assert_eq!(rebuilt["omissions"]["in_use_files"]["total"], 1);
    assert!(rebuilt["omissions"]["in_use_files"]["stale"].is_null());
    assert_eq!(rebuilt["omissions"]["in_use_files"]["missing"], 1);
    assert_eq!(
        rebuilt["omissions"]["in_use_files"]["files"],
        serde_json::json!([{"path": "brand_new.txt", "stale": false}])
    );
    drop(_hold_new);

    // 3. A2: 1,005 unrelated PDFs saturate the 1,000-entry `report.skipped` cap.
    // A brand-new held file sorting after them must STILL allow rebuild; an
    // indexed file held after them must STILL refuse rebuild!
    ws.owner
        .refresh_service_snapshot()?
        .index_service_sources()?;
    for i in 0..1005 {
        fs::write(
            ws.root.path().join(format!("a_{i:04}.pdf")),
            b"%PDF-1.4 binary",
        )?;
    }
    fs::write(
        ws.root.path().join("z_indexed.txt"),
        "indexed behind pdfs\n",
    )?;
    ws.owner
        .refresh_service_snapshot()?
        .index_service_sources()?;
    fs::write(
        ws.root.path().join("z_never_indexed.txt"),
        "brand new held\n",
    )?;
    let _hold_tail_new = airk_ingest::inject_in_use(&ws.root.path().join("z_never_indexed.txt"));
    ws.owner
        .refresh_service_snapshot()?
        .rebuild_service_for(
            Sha256Digest::from_bytes([0x57; 32]),
            RefreshRequest {
                explicit: true,
                ..RefreshRequest::default()
            },
        )
        .context("A2: 1,005 PDFs + brand-new held file must NOT refuse safe rebuild")?;
    drop(_hold_tail_new);

    let _hold_tail_indexed = airk_ingest::inject_in_use(&ws.root.path().join("z_indexed.txt"));
    let err_tail = ws
        .owner
        .refresh_service_snapshot()?
        .rebuild_service_for(
            Sha256Digest::from_bytes([0x58; 32]),
            RefreshRequest {
                explicit: true,
                ..RefreshRequest::default()
            },
        )
        .unwrap_err();
    assert!(
        err_tail.chain().any(|c| c.is::<SourceFileInUse>()),
        "A2: indexed held file behind 1,005 PDFs must still refuse rebuild: {err_tail:#}"
    );
    Ok(())
}

/// Review Test 7 & Decision Point 3: hold 65 files that an agent may not see.
/// The agent's complete reply equals its reply without held files (no gap, no
/// count, no leak). When an ADMITTED file is also held, the agent gets
/// `FilesInUse` with NO count (`files: None, stale_files: None`).
#[test]
fn restricted_agent_with_65_denied_held_files_sees_no_signal() -> Result<()> {
    let mut files: Vec<(String, String)> = vec![(
        "open/readme.txt".into(),
        "public_marker visible text\n".into(),
    )];
    for i in 0..65 {
        files.push((format!("private/f{i:03}.txt"), format!("secret_{i}\n")));
    }
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let ws = Workspace::new(&refs)?;
    ws.index()?;

    let baseline = ws.member_read(
        ReadAudience::Agent,
        &["private"],
        Workspace::search_op("public_marker"),
    )?;
    assert!(
        !baseline
            .gaps
            .iter()
            .any(|g| matches!(g, CoverageGap::FilesInUse { .. }))
    );

    // Hold all 65 private files!
    let _private_holds: Vec<_> = (0..65)
        .map(|i| airk_ingest::inject_in_use(&ws.root.path().join(format!("private/f{i:03}.txt"))))
        .collect();
    ws.index()?;

    let with_private_held = ws.member_read(
        ReadAudience::Agent,
        &["private"],
        Workspace::search_op("public_marker"),
    )?;
    assert_eq!(
        with_private_held.gaps, baseline.gaps,
        "agent must see zero FilesInUse gap when only denied files are held"
    );
    // F7-B2-12: compare freshness (everything except timestamps) too.
    assert_eq!(
        with_private_held.freshness.index_id,
        baseline.freshness.index_id
    );
    assert_eq!(
        with_private_held.freshness.describes,
        baseline.freshness.describes
    );
    assert_eq!(with_private_held.freshness.state, baseline.freshness.state);
    assert_eq!(
        with_private_held.freshness.reason,
        baseline.freshness.reason
    );
    assert_eq!(
        with_private_held.freshness.changes,
        baseline.freshness.changes
    );
    assert_eq!(with_private_held.freshness.job, baseline.freshness.job);
    assert_eq!(
        with_private_held.freshness.failure,
        baseline.freshness.failure
    );
    let (MemberOutput::Search(before_s), MemberOutput::Search(after_s)) =
        (&baseline.output, &with_private_held.output)
    else {
        bail!("expected search outputs");
    };
    assert_eq!(after_s.total, before_s.total);
    assert_eq!(after_s.stable, before_s.stable);
    assert_eq!(after_s.verification, before_s.verification);
    assert_eq!(after_s.hits.len(), before_s.hits.len());
    for (a, b) in after_s.hits.iter().zip(before_s.hits.iter()) {
        assert_eq!(a.result.path, b.result.path);
        assert_eq!(a.result.text, b.result.text);
        assert_eq!(a.result.staleness, b.result.staleness);
    }

    // Now ALSO hold the admitted open/readme.txt: agent gets FilesInUse WITHOUT counts!
    let _admitted_hold = airk_ingest::inject_in_use(&ws.root.path().join("open/readme.txt"));
    ws.index()?;
    let with_admitted_held = ws.member_read(
        ReadAudience::Agent,
        &["private"],
        Workspace::search_op("public_marker"),
    )?;
    assert!(
        with_admitted_held.gaps.contains(&CoverageGap::FilesInUse {
            index_id: index_id(),
            files: None,
            stale_files: None,
        }),
        "agent must see anonymous FilesInUse gap (no counts) when an admitted file is held: {:?}",
        with_admitted_held.gaps
    );
    Ok(())
}

/// Review Test 8 & Decision Point 4: hold 1,030 indexed files (> 1,024 cap so
/// the stored list is truncated). A search hit from the 1,030th file (which is
/// NOT in the stored 1,024 names!) still carries `staleness: FileInUse` via
/// `!has_file_stat`.
#[test]
fn truncated_held_list_past_1024_still_marks_staleness_on_unlisted_file() -> Result<()> {
    let mut files: Vec<(String, String)> = Vec::with_capacity(1030);
    for i in 0..1030 {
        let marker = if i == 1029 {
            "unique_tail_marker_1029"
        } else {
            "ordinary_body"
        };
        files.push((format!("f{i:04}.txt"), format!("{marker} {i}\n")));
    }
    files.push(("runs/a.txt".into(), "one of many runs\n".into()));
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut ws = Workspace::new(&refs)?;
    ws.index()?;

    let _holds: Vec<_> = (0..1030)
        .map(|i| airk_ingest::inject_in_use(&ws.root.path().join(format!("f{i:04}.txt"))))
        .collect();
    ws.index()?;

    let status = ws.owner.status_summary()?;
    assert_eq!(status["omissions"]["in_use_files"]["total"], 1030);
    assert_eq!(status["omissions"]["in_use_files"]["truncated"], true);

    let page = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("unique_tail_marker_1029"),
    )?;
    let MemberOutput::Search(found) = page.output else {
        bail!("expected search");
    };
    assert_eq!(found.hits.len(), 1);
    assert_eq!(found.hits[0].result.path, "f1029.txt");
    assert_eq!(
        found.hits[0].result.staleness,
        Some(ContentStaleness::FileInUse),
        "unlisted held file beyond 1,024 cap must still carry staleness"
    );

    // A folder that AIRK left out for the size is missing for everyone. It
    // hides nothing from an agent, so the file stays marked for one too.
    let size = SizeExclusion {
        limit: SizeLimit::SourceBytes,
        allowed: 8_000,
        measured: 9_000,
        source_bytes: 1_000,
        files: 1,
        extracted_bytes: None,
    };
    ws.apply_rule("runs", Some(size))?;
    ws.index()?;
    let page = ws.member_read(
        ReadAudience::Agent,
        &[],
        Workspace::search_op("unique_tail_marker_1029"),
    )?;
    let MemberOutput::Search(found) = page.output else {
        bail!("expected search");
    };
    assert_eq!(
        found.hits[0].result.staleness,
        Some(ContentStaleness::FileInUse)
    );
    Ok(())
}

fn scip_fixture(root: &Path) -> Result<Vec<u8>> {
    use protobuf::{Message, MessageField};
    use scip::types::{
        Document, Index, Metadata, Occurrence, PositionEncoding, SymbolInformation, TextEncoding,
        ToolInfo,
    };
    let mut index = Index::new();
    index.metadata = MessageField::some(Metadata {
        project_root: url::Url::from_directory_path(root)
            .map_err(|()| anyhow::anyhow!("root URI"))?
            .into(),
        text_document_encoding: TextEncoding::UTF8.into(),
        tool_info: MessageField::some(ToolInfo {
            name: "fixture-indexer".into(),
            version: "1".into(),
            ..Default::default()
        }),
        ..Default::default()
    });
    index.documents.push(Document {
        relative_path: "a.ts".into(),
        language: "TypeScript".into(),
        position_encoding: PositionEncoding::UTF16CodeUnitOffsetFromLineStart.into(),
        occurrences: vec![
            Occurrence {
                symbol: "scip npm fixture 1 run().".into(),
                symbol_roles: 1,
                range: vec![0, 9, 12],
                ..Default::default()
            },
            Occurrence {
                symbol: "scip npm fixture 1 run().".into(),
                range: vec![1, 0, 3],
                ..Default::default()
            },
        ],
        symbols: vec![SymbolInformation {
            symbol: "scip npm fixture 1 run().".into(),
            display_name: "run".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    Ok(index.write_to_bytes()?)
}

/// Expectations 12 & 22: a held build input keeps imported analysis intact and
/// is not double-counted when it is also a source file; `verify_source_inventory`
/// refuses when any file is held.
#[test]
fn held_build_input_keeps_imported_facts_and_prepare_analysis_refuses_when_held() -> Result<()> {
    let ws = Workspace::new(&[
        ("a.ts", "function run() {}\nrun();\n"),
        (
            "Cargo.toml",
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
        ),
    ])?;
    ws.owner
        .configure_index_detail(airk_core::extraction::IndexDetail::Detailed)?;
    ws.index()?;

    // Prepare analysis fails when a source file is held (verify_source_inventory refuses!).
    let hold_src = airk_ingest::inject_in_use(&ws.root.path().join("a.ts"));
    let err = ws
        .owner
        .prepare_analysis("fixture-indexer", "1", &["Cargo.toml".into()])
        .unwrap_err();
    assert!(
        err.to_string().contains("in use by another program"),
        "verify_source_inventory must refuse held file: {err:#}"
    );
    drop(hold_src);

    // Import an analysis bound to Cargo.toml.
    let mut binding = ws
        .owner
        .prepare_analysis("fixture-indexer", "1", &["Cargo.toml".into()])?;
    let bytes = scip_fixture(ws.root.path())?;
    let import_dir = tempfile::tempdir()?;
    let index_path = import_dir.path().join("index.scip");
    let manifest_path = import_dir.path().join("binding.json");
    binding.index_sha256 = Some(airk_ingest::semantic::digest(&bytes));
    fs::write(&index_path, &bytes)?;
    fs::write(&manifest_path, serde_json::to_vec(&binding)?)?;
    assert_eq!(
        ws.owner
            .import_scip(&index_path, &manifest_path)?
            .imported_facts,
        2
    );

    // Now hold Cargo.toml (which is BOTH a source file and a build input!) and refresh.
    let _hold_build = airk_ingest::inject_in_use(&ws.root.path().join("Cargo.toml"));
    ws.index()?;
    assert_eq!(
        ws.owner.status()?.imported_facts,
        2,
        "held build input must keep imported facts instead of deleting them"
    );
    let status = ws.owner.status_summary()?;
    assert_eq!(
        status["omissions"]["in_use_files"]["total"], 1,
        "Cargo.toml must not be counted twice as both source file and build input"
    );
    assert_eq!(
        status["omissions"]["in_use_files"]["files"],
        serde_json::json!([{"path": "Cargo.toml", "stale": true}])
    );
    Ok(())
}

/// A1 & F7-B2-12: with 1,030 denied private indexed files held (past the 1,024
/// truncation cutoff) and a visible public file deliberately missing its stored
/// `file_stat` (as when written within 3s of the scan), a restricted agent sees
/// zero `FilesInUse` gap, zero `staleness`, and identical hits/verification/freshness
/// compared to a clean control.
#[test]
fn restricted_agent_with_1030_denied_held_files_and_unstamped_public_file_sees_no_signal()
-> Result<()> {
    let mut files: Vec<(String, String)> = vec![(
        "open/readme.txt".into(),
        "public_unstamped_marker visible body\n".into(),
    )];
    for i in 0..1030 {
        files.push((format!("private/f{i:04}.txt"), format!("hidden_{i}\n")));
    }
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let ws = Workspace::new(&refs)?;
    ws.index()?;

    let clean = ws.member_read(
        ReadAudience::Agent,
        &["private"],
        Workspace::search_op("public_unstamped_marker"),
    )?;
    assert!(
        !clean
            .gaps
            .iter()
            .any(|gap| matches!(gap, CoverageGap::FilesInUse { .. })),
        "clean control must not carry FilesInUse: {:?}",
        clean.gaps
    );

    // Hold all 1,030 private files (forcing truncation past 1,024) and re-write
    // `open/readme.txt` right before the scan (leaving it unstamped by the 3s
    // settle window!).
    let _private_holds: Vec<_> = (0..1030)
        .map(|i| airk_ingest::inject_in_use(&ws.root.path().join(format!("private/f{i:04}.txt"))))
        .collect();
    fs::write(
        ws.root.path().join("open/readme.txt"),
        "public_unstamped_marker visible body\n",
    )?;
    ws.index()?;

    // Verify the held list really truncated past 1,024 AND `open/readme.txt`
    // truly has no stored file stat (the exact A1 counterexample).
    let status = ws.owner.status_summary()?;
    assert_eq!(status["omissions"]["in_use_files"]["total"], 1030);
    assert_eq!(status["omissions"]["in_use_files"]["truncated"], true);
    fn find_sqlite(dir: &Path) -> Option<std::path::PathBuf> {
        for entry in fs::read_dir(dir).ok()?.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Some(found) = find_sqlite(&p) {
                    return Some(found);
                }
            } else if p.file_name().is_some_and(|n| n == "index.sqlite3") {
                return Some(p);
            }
        }
        None
    }
    let db_path = find_sqlite(ws._data.path()).with_context(|| {
        format!(
            "index.sqlite3 not found under {}",
            ws._data.path().display()
        )
    })?;
    let conn = rusqlite::Connection::open(&db_path)?;
    conn.execute(
        "UPDATE files SET stat_size=NULL, stat_modified_ns=NULL, stat_changed_ns=NULL, stat_file_id=NULL, stat_rules=NULL WHERE path='open/readme.txt'",
        [],
    )?;
    let stat_size: Option<i64> = conn.query_row(
        "SELECT stat_size FROM files WHERE path='open/readme.txt'",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(
        stat_size, None,
        "public file must be unstamped for A1 check"
    );
    drop(conn);

    let restricted = ws.member_read(
        ReadAudience::Agent,
        &["private"],
        Workspace::search_op("public_unstamped_marker"),
    )?;
    assert_eq!(
        restricted.gaps, clean.gaps,
        "A1: truncated denied holds must NOT recreate FilesInUse gap for restricted agent"
    );
    assert_eq!(restricted.freshness.state, clean.freshness.state);
    assert_eq!(restricted.freshness.reason, clean.freshness.reason);
    let (MemberOutput::Search(before_s), MemberOutput::Search(after_s)) =
        (&clean.output, &restricted.output)
    else {
        bail!("expected search outputs");
    };
    assert_eq!(after_s.total, before_s.total);
    assert_eq!(after_s.verification, before_s.verification);
    assert_eq!(after_s.hits.len(), 1);
    assert_eq!(after_s.hits[0].result.staleness, None);
    Ok(())
}

/// Decision (`SourceCheckState::FileInUse`): an answer near `max_bytes` with a
/// held hit keeps within the byte limit, preserves row order, and names
/// `SourceCheckState::FileInUse` without adding reservation overhead for clean hits.
#[test]
fn search_near_max_bytes_with_held_hit_keeps_limit_order_and_names_file_in_use() -> Result<()> {
    let ws = Workspace::new(&[
        ("a.rs", "pub fn alpha_budget_token() {}\n"),
        ("b.rs", "pub fn alpha_budget_token() {}\n"),
        ("c.rs", "pub fn alpha_budget_token() {}\n"),
    ])?;
    ws.index()?;

    // 1. Live hold only (file was NOT held at last scan): check reports `FileInUse`,
    // `SearchResult.staleness` stays `None` (no extra bytes), order stays `a, b, c`.
    let hold_b = airk_ingest::inject_in_use(&ws.root.path().join("b.rs"));
    let live_only = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("alpha_budget_token"),
    )?;
    let MemberOutput::Search(live_search) = live_only.output else {
        bail!("expected search");
    };
    let live_paths: Vec<&str> = live_search
        .hits
        .iter()
        .map(|h| h.result.path.as_str())
        .collect();
    assert_eq!(live_paths, ["a.rs", "b.rs", "c.rs"]);
    assert_eq!(live_search.hits[1].result.staleness, None);
    assert!(
        live_search
            .verification
            .iter()
            .any(|v| v.at == at("b.rs") && v.check == SourceCheckState::FileInUse)
    );

    // 2. Held at last scan AND still held live: carries BOTH `SearchResult.staleness`
    // and `SourceCheckState::FileInUse`, stays in order, and respects serialized payload.
    ws.index()?;
    let both_held = ws.member_read(
        ReadAudience::Owner,
        &[],
        Workspace::search_op("alpha_budget_token"),
    )?;
    let MemberOutput::Search(both_search) = both_held.output else {
        bail!("expected search");
    };
    let both_paths: Vec<&str> = both_search
        .hits
        .iter()
        .map(|h| h.result.path.as_str())
        .collect();
    assert_eq!(both_paths, ["a.rs", "b.rs", "c.rs"]);
    assert_eq!(both_search.hits[0].result.staleness, None);
    assert_eq!(
        both_search.hits[1].result.staleness,
        Some(ContentStaleness::FileInUse)
    );
    assert_eq!(both_search.hits[2].result.staleness, None);
    assert!(
        both_search
            .verification
            .iter()
            .any(|v| v.at == at("b.rs") && v.check == SourceCheckState::FileInUse)
    );
    assert!(
        serde_json::to_vec(&both_search)?.len() <= DEFAULT_REPLY_BYTES as usize,
        "serialized held search must stay within payload limit"
    );
    drop(hold_b);
    Ok(())
}

/// Review Answer 3: Overview and Map keep the folder-level `CoverageGap::FilesInUse`
/// even when live verification budget is exhausted before reaching the file that was
/// held at the last scan.
#[test]
fn map_and_overview_keep_folder_in_use_gap_when_live_check_budget_exhausted() -> Result<()> {
    // 3.9 MiB padding file: 17 live checks consume 66.3 MiB of the 64 MiB
    // (67,108,864 B) MAX_CHECKED_BYTES budget, leaving ~808 KiB — less than
    // `src/z_held.rs` (~900 KiB), so its live check returns `BudgetExhausted`!
    let pad = format!("pub fn pad_fn() {{}}\n// {}\n", "p".repeat(3_900_000));
    let held_body = format!("pub fn z_held_fn() {{}}\n// {}\n", "h".repeat(900_000));
    let ws = Workspace::new(&[("src/pad.rs", &pad), ("src/z_held.rs", &held_body)])?;
    ws.index()?;

    // Hold `src/z_held.rs` during scan 2 so the stored scan state records it in use,
    // then release it so the live check reaches the byte-budget guard (`BudgetExhausted`).
    let hold = airk_ingest::inject_in_use(&ws.root.path().join("src/z_held.rs"));
    ws.index()?;
    drop(hold);

    // 1. Map read: exhaust the 64 MiB live-check budget on `src/pad.rs` before
    // checking `src/z_held.rs`. `z_held.rs` gets `BudgetExhausted`, AND the
    // folder-level `CoverageGap::FilesInUse` MUST still be present!
    let mut checks = vec![at("src/pad.rs"); 17];
    checks.push(at("src/z_held.rs"));
    let map_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Map(Box::new(MemberMapAsk {
            lookups: Vec::new(),
            checks,
        })),
    )?;
    assert!(
        map_page.gaps.iter().any(|gap| matches!(
            gap,
            CoverageGap::FilesInUse {
                index_id: id,
                files: Some(1),
                stale_files: Some(1),
            } if *id == index_id()
        )),
        "Map must keep folder-level FilesInUse gap even when live check budget is exhausted: {:?}",
        map_page.gaps
    );
    let MemberOutput::Map(map_out) = map_page.output else {
        bail!("expected map output");
    };
    let z_check = map_out
        .verification
        .iter()
        .find(|c| c.at == at("src/z_held.rs"))
        .context("z_held verification entry")?;
    assert_eq!(
        z_check.check,
        SourceCheckState::BudgetExhausted,
        "live check for z_held.rs must have hit BudgetExhausted"
    );

    // 2. Overview read: even without any live check reaching `src/z_held.rs`,
    // the folder-level `CoverageGap::FilesInUse` is present!
    let overview_page = ws.member_read(
        ReadAudience::Owner,
        &[],
        MemberOperation::Overview(Box::new(MemberOverview {
            folder: "Workspace".into(),
            input: ProfileRequest {
                component: None,
                active_path: None,
                focus: None,
                brief: false,
                limit: 8,
            },
            active: None,
            skip: 0,
            depth: 10,
            work: ProfileWork::default(),
        })),
    )?;
    assert!(
        overview_page.gaps.iter().any(|gap| matches!(
            gap,
            CoverageGap::FilesInUse {
                index_id: id,
                files: Some(1),
                stale_files: Some(1),
            } if *id == index_id()
        )),
        "Overview must keep folder-level FilesInUse gap: {:?}",
        overview_page.gaps
    );
    Ok(())
}

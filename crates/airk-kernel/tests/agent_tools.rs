// SPDX-License-Identifier: Apache-2.0
//! `find_code` and `related_code` on a small fixture repository, with literal expectations
//! (`airk-core/src/agent_assist/CONTRACT.md` decisions A9 to A11).
use airk_core::agent_assist::{
    FileRole,
    tools::{
        AgentToolError, AgentToolErrorCode, EdgeBasis, FindKind, FindRequest, LimitReached,
        LineRange, Live, Order, Outcome, Purpose, RelatedRequest, RelatedRole,
    },
};
use airk_core::{
    agent_assist::locate::{IndexRoot, locate},
    combined_reads::{
        MemberAvailability, ResolvedMember, ResolvedSelection, SharedBudgets,
        agent_evidence::{AgentCodeMemberRead, AgentCodeOperation},
        origins::materialize_ranked_origin,
        shared_values::materialize_combined_member_result,
    },
    evidence::RevisionEnvelope,
    identity::{Incarnation, Sha256Digest},
    index_catalog::{CatalogRevision, IndexId, PathScope, ScopeAtom, SourceRootId},
    scoped_reads::{
        MemberSourceProjection, ScopeSelectionObservation, ScopedSourceProjection,
        SelectionOwnerKind,
    },
};
use airk_kernel::Kernel;
use airk_kernel::combined_reads::{
    AgentMemberInput, CompositionRequest, MemberInput, MemberOutcome, MemberSource, compose,
    compose_agent,
};
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn unlinked_tempdir() -> Result<tempfile::TempDir> {
    Ok(tempfile::Builder::new().tempdir_in(std::env::temp_dir().canonicalize()?)?)
}

fn write(root: &Path, path: &str, text: &str) -> Result<()> {
    let target = root.join(path);
    fs::create_dir_all(target.parent().unwrap())?;
    fs::write(target, text)?;
    Ok(())
}

const LIB: &str = "pub mod price;\npub fn checkout(items: &[i64]) -> i64 {\n    let total = price::sum_items(items);\n    price::apply_tax(total)\n}\n";
const PRICE: &str = "pub fn sum_items(items: &[i64]) -> i64 {\n    items.iter().sum()\n}\n\npub fn apply_tax(total: i64) -> i64 {\n    total + total / 10\n}\n";

fn shop(extra: &[(&str, &str)]) -> Result<(tempfile::TempDir, tempfile::TempDir, Kernel)> {
    let root = unlinked_tempdir()?;
    let data = unlinked_tempdir()?;
    let mut files = vec![
        (
            "crates/shop/Cargo.toml",
            "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
        ),
        ("crates/shop/src/lib.rs", LIB),
        ("crates/shop/src/price.rs", PRICE),
        (
            "crates/shop/tests/pricing.rs",
            "#[test]\nfn taxes_ten_percent() { assert_eq!(shop::price::apply_tax(100), 110); }\n",
        ),
        (
            "docs/pricing.md",
            "# Pricing\n\nThe apply_tax rule adds ten percent.\n",
        ),
        ("config/settings.toml", "tax = \"apply_tax\"\n"),
    ];
    files.extend_from_slice(extra);
    for (path, text) in files {
        write(root.path(), path, text)?;
    }
    let kernel = Kernel::open(root.path(), Some(data.path().into()))?;
    kernel.configure_vectors(false)?;
    kernel.index()?;
    Ok((root, data, kernel))
}

fn find(query: &str) -> FindRequest {
    FindRequest {
        query: query.into(),
        kind: None,
        path: None,
        limit: None,
        detail: false,
    }
}

fn related(target: &str) -> RelatedRequest {
    RelatedRequest {
        target: Some(target.into()),
        change: None,
        purpose: None,
        deadline_ms: None,
        detail: false,
    }
}

fn code(error: &anyhow::Error) -> AgentToolErrorCode {
    error.downcast_ref::<AgentToolError>().unwrap().code
}

#[test]
fn find_code_gives_the_definition_first_with_its_range_uses_and_tests_then_its_uses() -> Result<()>
{
    let (_root, _data, kernel) = shop(&[])?;
    let reply = kernel.find_code(&find("apply_tax"))?;
    assert_eq!(reply.schema, "airk.agent.find/1");
    assert!(reply.revision.starts_with("airk-r1:"), "{}", reply.revision);
    assert_eq!(reply.outcome, Outcome::Found);
    let definition = &reply.results[0];
    assert_eq!(definition.kind, FindKind::Definition);
    assert_eq!(definition.path, "crates/shop/src/price.rs");
    assert_eq!(definition.line, 5);
    assert_eq!(definition.range, Some(LineRange { start: 5, end: 7 }));
    assert_eq!(definition.name.as_deref(), Some("apply_tax"));
    assert_eq!(definition.role, FileRole::Source);
    assert_eq!(definition.live, Live::Current);
    assert_eq!(definition.tests, ["crates/shop/tests/pricing.rs"]);
    // lib.rs, the test, the document and the configuration each name it once.
    assert_eq!(definition.uses, Some(4), "{:?}", definition.first_uses);
    assert!(
        definition
            .first_uses
            .contains(&"crates/shop/src/lib.rs:4".to_owned()),
        "{:?}",
        definition.first_uses
    );
    let call = reply
        .results
        .iter()
        .find(|r| r.kind == FindKind::Uses && r.path == "crates/shop/src/lib.rs")
        .expect("the call in checkout");
    assert_eq!(call.line, 4);
    assert_eq!(call.name.as_deref(), Some("checkout"));
    assert_eq!(call.range, Some(LineRange { start: 2, end: 5 }));
    let test_use = reply
        .results
        .iter()
        .find(|r| r.path == "crates/shop/tests/pricing.rs")
        .expect("the use in the test");
    assert_eq!(test_use.role, FileRole::Test);
    assert!(reply.changed.is_empty() && reply.dropped == 0);
    assert_eq!(reply.limit_reached, None);
    Ok(())
}

#[test]
fn find_code_limits_kinds_phrases_paths_and_bad_input() -> Result<()> {
    let (_root, _data, kernel) = shop(&[])?;
    let only = kernel.find_code(&FindRequest {
        kind: Some(FindKind::Definition),
        limit: Some(1),
        ..find("sum_items")
    })?;
    assert_eq!(only.results.len(), 1);
    assert_eq!(only.results[0].path, "crates/shop/src/price.rs");
    assert_eq!(only.results[0].range, Some(LineRange { start: 1, end: 3 }));
    assert_eq!(only.total, 1);

    let phrase = kernel.find_code(&find("adds ten percent"))?;
    assert!(
        phrase.results.iter().all(|r| r.kind == FindKind::Text),
        "{phrase:?}"
    );
    let doc = phrase
        .results
        .iter()
        .find(|r| r.path == "docs/pricing.md")
        .expect("the document");
    assert_eq!(doc.role, FileRole::Document);

    let missing = kernel.find_code(&FindRequest {
        path: Some("nowhere/".into()),
        ..find("apply_tax")
    })?;
    assert_eq!(missing.outcome, Outcome::NotIndexed);
    let nothing = kernel.find_code(&find("NoSuchNameAnywhere"))?;
    assert_eq!(nothing.outcome, Outcome::NothingFound);
    assert!(nothing.results.is_empty());

    for bad in [
        FindRequest {
            limit: Some(0),
            ..find("x")
        },
        FindRequest {
            limit: Some(33),
            ..find("x")
        },
        find(""),
        FindRequest {
            path: Some("C:/abs".into()),
            ..find("x")
        },
        FindRequest {
            path: Some("../up".into()),
            ..find("x")
        },
    ] {
        let error = kernel.find_code(&bad).unwrap_err();
        assert_eq!(code(&error), AgentToolErrorCode::InvalidInput, "{bad:?}");
    }
    Ok(())
}

#[test]
fn related_code_for_a_change_gives_roles_from_edges_then_tests_and_the_command() -> Result<()> {
    let (_root, _data, kernel) = shop(&[])?;
    let reply = kernel.related_code(&related("apply_tax"))?;
    assert_eq!(reply.schema, "airk.agent.related/1");
    assert_eq!(reply.purpose, Purpose::Change);
    assert_eq!(reply.order, Order::Rule);
    let target = reply.target.as_ref().unwrap();
    assert_eq!(target.path, "crates/shop/src/price.rs");
    assert_eq!(target.range, LineRange { start: 5, end: 7 });
    let roles: Vec<_> = reply
        .locations
        .iter()
        .map(|l| (l.role, l.path.as_str(), l.basis))
        .collect();
    assert_eq!(
        roles,
        [
            (
                RelatedRole::Definition,
                "crates/shop/src/price.rs",
                EdgeBasis::Fact
            ),
            (
                RelatedRole::Caller,
                "crates/shop/src/lib.rs",
                EdgeBasis::Fact
            ),
            (
                RelatedRole::Configuration,
                "config/settings.toml",
                EdgeBasis::Fact
            ),
            (RelatedRole::Document, "docs/pricing.md", EdgeBasis::Fact),
        ],
        "{reply:#?}"
    );
    let caller = &reply.locations[1];
    assert_eq!(caller.range, LineRange { start: 2, end: 5 });
    assert_eq!(caller.why, "checkout calls apply_tax");
    assert_eq!(reply.locations[2].file_role, FileRole::Configuration);
    assert_eq!(reply.tests.len(), 1);
    assert_eq!(reply.tests[0].path, "crates/shop/tests/pricing.rs");
    assert_eq!(reply.tests[0].tests, ["taxes_ten_percent"]);
    assert_eq!(reply.commands.len(), 1);
    assert_eq!(
        reply.commands[0].command,
        "cargo test -p shop --test pricing"
    );

    // A path:line inside checkout resolves to checkout, and both callees have one definition.
    let from_line = kernel.related_code(&related("crates/shop/src/lib.rs:3"))?;
    assert_eq!(
        from_line.target.as_ref().unwrap().name.as_deref(),
        Some("checkout")
    );
    let callees: Vec<_> = from_line
        .locations
        .iter()
        .filter(|l| l.role == RelatedRole::Callee)
        .map(|l| (l.name.as_deref().unwrap(), l.basis, l.why.as_str()))
        .collect();
    assert_eq!(
        callees,
        // By rule: same role and basis, then path and line.
        [
            ("sum_items", EdgeBasis::Fact, "checkout calls sum_items"),
            ("apply_tax", EdgeBasis::Fact, "checkout calls apply_tax"),
        ]
    );

    // A described change finds the definitions it names.
    let change = kernel.related_code(&RelatedRequest {
        target: None,
        change: Some("Round the result of apply_tax to whole cents".into()),
        ..related("x")
    })?;
    assert_eq!(
        change.target.as_ref().unwrap().path,
        "crates/shop/src/price.rs"
    );
    Ok(())
}

#[test]
fn a_called_name_with_two_definitions_is_a_candidate_and_trace_follows_facts() -> Result<()> {
    let (_root, _data, kernel) = shop(&[(
        "crates/shop/src/legacy.rs",
        "pub fn sum_items(items: &[i64]) -> i64 {\n    0\n}\n",
    )])?;
    let reply = kernel.related_code(&related("checkout"))?;
    let sums: Vec<_> = reply
        .locations
        .iter()
        .filter(|l| l.name.as_deref() == Some("sum_items"))
        .map(|l| (l.path.as_str(), l.basis, l.why.as_str()))
        .collect();
    assert_eq!(
        sums,
        [
            (
                "crates/shop/src/legacy.rs",
                EdgeBasis::Candidate,
                "checkout calls sum_items; one of 2 definitions"
            ),
            (
                "crates/shop/src/price.rs",
                EdgeBasis::Candidate,
                "checkout calls sum_items; one of 2 definitions"
            ),
        ]
    );
    // The trace takes only callees with one definition: apply_tax, not sum_items.
    let trace = kernel.related_code(&RelatedRequest {
        purpose: Some(Purpose::Trace),
        ..related("checkout")
    })?;
    let steps: Vec<_> = trace
        .locations
        .iter()
        .map(|l| (l.role, l.name.as_deref().unwrap(), l.why.as_str()))
        .collect();
    assert_eq!(
        steps,
        [
            (
                RelatedRole::Step,
                "checkout",
                "step 1: checkout calls apply_tax"
            ),
            (RelatedRole::Step, "apply_tax", "step 2: apply_tax"),
        ]
    );
    Ok(())
}

#[test]
fn an_edited_file_is_relocated_and_a_removed_one_is_dropped() -> Result<()> {
    let (root, _data, kernel) = shop(&[])?;
    // Two lines added above the definition in the working folder, not yet indexed.
    write(
        root.path(),
        "crates/shop/src/price.rs",
        &format!("// a\n// b\n{PRICE}"),
    )?;
    let moved = kernel.find_code(&FindRequest {
        kind: Some(FindKind::Definition),
        ..find("apply_tax")
    })?;
    assert_eq!(moved.results[0].live, Live::Moved);
    assert_eq!(moved.results[0].line, 7);
    assert_eq!(moved.results[0].range, Some(LineRange { start: 7, end: 9 }));
    assert_eq!(moved.changed, ["crates/shop/src/price.rs"]);

    fs::remove_file(root.path().join("docs/pricing.md"))?;
    let reply = kernel.related_code(&related("apply_tax"))?;
    assert!(
        reply.locations.iter().all(|l| l.path != "docs/pricing.md"),
        "{reply:#?}"
    );
    assert_eq!(reply.dropped, 1);
    assert!(reply.changed.contains(&"docs/pricing.md".to_owned()));
    assert_eq!(reply.locations[0].live, Live::Moved);
    assert_eq!(reply.locations[0].range, LineRange { start: 7, end: 9 });
    Ok(())
}

#[test]
fn related_code_refuses_bad_input_and_answers_unknown_targets() -> Result<()> {
    let (_root, _data, kernel) = shop(&[])?;
    let both = RelatedRequest {
        change: Some("x".into()),
        ..related("apply_tax")
    };
    let neither = RelatedRequest {
        target: None,
        ..related("x")
    };
    let late = RelatedRequest {
        deadline_ms: Some(30_001),
        ..related("apply_tax")
    };
    for bad in [both, neither, late] {
        let error = kernel.related_code(&bad).unwrap_err();
        assert_eq!(code(&error), AgentToolErrorCode::InvalidInput, "{bad:?}");
    }
    let missing = kernel.related_code(&related("crates/shop/src/gone.rs"))?;
    assert_eq!(missing.outcome, Outcome::NotIndexed);
    let nothing = kernel.related_code(&related("NoSuchNameAnywhere"))?;
    assert_eq!(nothing.outcome, Outcome::NothingFound);
    assert!(nothing.locations.is_empty() && nothing.note.is_some());
    // `since` is retired (decision A15): a request that carries it is an unknown field.
    assert!(
        serde_json::from_value::<RelatedRequest>(
            serde_json::json!({"target": "apply_tax", "since": "airk-r1:x"})
        )
        .is_err()
    );
    // Nothing was edited: no cited file differs from the index.
    let again = kernel.related_code(&related("apply_tax"))?;
    assert!(again.changed.is_empty(), "{again:?}");
    Ok(())
}

#[test]
fn the_time_limits_hold_at_a_spent_deadline_and_under_concurrent_load() -> Result<()> {
    let (_root, _data, kernel) = shop(&[])?;
    let spent = Instant::now();
    let find_late = kernel.find_code_until(&find("apply_tax"), spent)?;
    assert_eq!(find_late.limit_reached, Some(LimitReached::Time));
    assert!(find_late.results.is_empty());
    let related_late = kernel.related_code_until(&related("apply_tax"), spent)?;
    assert_eq!(related_late.limit_reached, Some(LimitReached::Time));
    assert!(related_late.locations.is_empty());

    // Eight callers at once: every reply arrives inside its own limit.
    std::thread::scope(|scope| -> Result<()> {
        let handles: Vec<_> = (0..8)
            .map(|i| {
                let kernel = &kernel;
                scope.spawn(move || -> Result<Duration> {
                    let start = Instant::now();
                    if i % 2 == 0 {
                        kernel.find_code(&find("apply_tax"))?;
                        let elapsed = start.elapsed();
                        anyhow::ensure!(elapsed <= Duration::from_secs(5), "find_code {elapsed:?}");
                        Ok(elapsed)
                    } else {
                        kernel.related_code(&related("checkout"))?;
                        let elapsed = start.elapsed();
                        anyhow::ensure!(
                            elapsed <= Duration::from_secs(15),
                            "related_code {elapsed:?}"
                        );
                        Ok(elapsed)
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("worker panicked")?;
        }
        Ok(())
    })?;
    Ok(())
}

#[test]
fn multi_index_agent_reads_report_a_selected_index_without_a_publication() -> Result<()> {
    let fixture = MultiIndexFixture::new()?;
    let unpublished = Kernel::open(
        &fixture.roots[2],
        Some(fixture.state.path().join("missing")),
    )?;
    let request = fixture.request(3);
    for (rows, read) in MULTI_INDEX_READS {
        let body = read(&unpublished).expect_err("the selected index has no publication");
        assert_eq!(code(&body), AgentToolErrorCode::IndexUnavailable);
        let unavailable = body.downcast_ref::<AgentToolError>().unwrap().body();
        let successful = fixture.read_members(rows, read)?;
        let inputs = vec![
            successful[0].clone(),
            successful[1].clone(),
            fixture.member(2, unavailable.clone(), true),
        ];
        let report = compose(&request, inputs.clone())?;
        assert_eq!(
            report.selection.index_ids,
            [index_id(0), index_id(1), index_id(2)]
        );
        assert!(report.partial);
        assert!(report.error.is_none());
        assert_eq!(report.members[2].outcome, MemberOutcome::Failed);
        assert_eq!(report.members[2].result, unavailable);
        assert_eq!(
            report.members[2].result["error"]["code"],
            "index_unavailable"
        );
        assert!(report.publication_vector.members[2].publication.is_none());
        let report = serde_json::to_value(report)?;
        for (offset, input) in successful.iter().enumerate() {
            let materialized = materialize_combined_member_result(&report, index_id(offset))?;
            assert_eq!(materialized, input.result);
        }

        let mut required = request.clone();
        required.selection.member_availability = MemberAvailability::Require;
        let failure = compose(&required, inputs)?
            .error
            .context("required member failed")?;
        assert_eq!(failure.code, "member_unavailable");
        assert_eq!(failure.failed_members, [index_id(2)]);
        assert!(!failure.retryable);
    }
    Ok(())
}

#[test]
fn multi_index_agent_reads_choose_the_innermost_containing_index() -> Result<()> {
    let fixture = MultiIndexFixture::new()?;
    let [outer, inner] = [&fixture.roots[0], &fixture.roots[1]].map(|root| root.to_string_lossy());
    let roots = [
        IndexRoot {
            index: "outer".into(),
            root: outer.into_owned(),
        },
        IndexRoot {
            index: "inner".into(),
            root: inner.into_owned(),
        },
    ];
    let file = fixture.roots[1].join(PROBE_PATH);
    // A6 chooses a containing root by depth regardless of enumeration order.
    for order in [roots.clone(), [roots[1].clone(), roots[0].clone()]] {
        let folder = file.parent().context("fixture file has no parent")?;
        let located = locate(
            &order,
            &folder.to_string_lossy(),
            cfg!(any(windows, target_os = "macos")),
        )
        .context("neither indexed root contains the working folder")?;
        assert_eq!(located.index, "inner");
        assert_eq!(located.root, roots[1].root);
        assert_eq!(located.relative, "src");
        for (rows, read) in MULTI_INDEX_READS {
            let inner = read(&fixture.kernels[1])?;
            assert_eq!(inner[rows][0]["path"], PROBE_PATH);
            assert_eq!(inner["revision"], fixture.revisions[1].token.to_string());
        }
    }
    Ok(())
}

// Contract acceptance for both native combined agent-code projections.
#[test]
fn multi_index_agent_reads_qualify_find_code_origins() -> Result<()> {
    assert_qualified_agent_origins("results", read_find)
}

#[test]
fn multi_index_agent_reads_qualify_related_code_origins() -> Result<()> {
    assert_qualified_agent_origins("locations", read_related)
}

fn assert_qualified_agent_origins(rows: &str, read: AgentRead) -> Result<()> {
    let fixture = MultiIndexFixture::new()?;
    let operation = if rows == "results" {
        AgentCodeOperation::FindCode
    } else {
        AgentCodeOperation::RelatedCode
    };
    let inputs = fixture
        .read_members(rows, read)?
        .into_iter()
        .enumerate()
        .map(|(offset, input)| {
            let indexed_ranges = input.result[rows]
                .as_array()
                .context("missing native rows")?
                .iter()
                .map(|row| serde_json::from_value(row["range"].clone()))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            let projection = ScopedSourceProjection {
                publication: fixture.revisions[offset].clone(),
                scope_fingerprint: Sha256Digest::from_bytes([2; 32]),
                sources: input
                    .sources
                    .into_iter()
                    .map(|source| MemberSourceProjection {
                        source_root_id: source.source_root_id,
                        original_root: source.original_root,
                        primary: source.primary,
                        aliases: source.aliases,
                    })
                    .collect(),
            };
            Ok(AgentMemberInput {
                index_id: input.index_id,
                elapsed_ms: input.elapsed_ms,
                read: AgentCodeMemberRead {
                    result: input.result,
                    indexed_ranges,
                    projection: Some(projection),
                    source_check_limited: false,
                },
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let result = compose_agent(&fixture.request(2), operation, inputs)?;
    assert!(!result.partial && !result.truncated);
    let result = serde_json::to_value(result)?;
    let ranking = result["ranking"].as_array().context("missing ranking")?;
    // Both roots own their own definition of the same name at the same path.
    let expected = [0, 1].map(|offset| {
        (
            index_id(offset),
            root_id(offset),
            PROBE_PATH.to_owned(),
            fixture.revisions[offset].token,
        )
    });
    let mut definitions = Vec::new();
    for rank in ranking {
        let pointer = rank["result_pointer"]
            .as_str()
            .context("missing evidence pointer")?;
        let evidence = result
            .pointer(pointer)
            .context("dangling evidence pointer")?;
        if evidence["kind"] == "definition" || evidence["role"] == "definition" {
            let origin = materialize_ranked_origin(&result, rank)?;
            definitions.push((
                origin.index_id,
                origin.source_root_id,
                origin.source_relative_path,
                origin.publication.token,
            ));
        }
    }
    definitions.sort_by_key(|definition| definition.0);
    assert_eq!(
        definitions, expected,
        "ranking and member revisions: {}",
        result["publication_vector"]
    );
    for (offset, revision) in fixture.revisions.iter().enumerate() {
        assert_eq!(
            result["publication_vector"]["members"][offset]["publication"],
            serde_json::to_value(revision)?
        );
    }
    Ok(())
}

const PROBE_PATH: &str = "src/probe.rs";
const PROBE_NAME: &str = "probe_marker";
type AgentRead = fn(&Kernel) -> Result<Value>;
const MULTI_INDEX_READS: [(&str, AgentRead); 2] =
    [("results", read_find), ("locations", read_related)];

fn read_find(kernel: &Kernel) -> Result<Value> {
    Ok(serde_json::to_value(kernel.find_code(&FindRequest {
        path: Some(PROBE_PATH.into()),
        kind: Some(FindKind::Definition),
        ..find(PROBE_NAME)
    })?)?)
}

fn read_related(kernel: &Kernel) -> Result<Value> {
    Ok(serde_json::to_value(
        kernel.related_code(&related(PROBE_NAME))?,
    )?)
}

fn index_id(offset: usize) -> IndexId {
    [1, 2, 3].map(|byte| IndexId::from_identity(Incarnation::from_bytes([byte; 16])))[offset]
}

fn root_id(offset: usize) -> SourceRootId {
    [11, 12, 13].map(|byte| SourceRootId::from_identity(Incarnation::from_bytes([byte; 16])))
        [offset]
}

struct MultiIndexFixture {
    kernels: [Kernel; 2],
    revisions: [RevisionEnvelope; 2],
    roots: [PathBuf; 3],
    state: tempfile::TempDir,
    _sources: tempfile::TempDir,
}

impl MultiIndexFixture {
    fn new() -> Result<Self> {
        let sources = unlinked_tempdir()?;
        let state = unlinked_tempdir()?;
        let roots = ["outer", "outer/inner", "missing"].map(|path| sources.path().join(path));
        let open = |offset: usize, name: &str| -> Result<Kernel> {
            let kernel = Kernel::open(&roots[offset], Some(state.path().join(name)))?;
            kernel.configure_vectors(false)?;
            kernel.index()?;
            Ok(kernel)
        };
        write(
            &roots[0],
            PROBE_PATH,
            "pub fn probe_marker() -> i32 { 10 }\n",
        )?;
        let outer = open(0, "outer")?;
        // Create the nested source after publishing the outer root. The two
        // indexes now own different definitions at the same relative path.
        write(
            &roots[1],
            PROBE_PATH,
            "// inner definition\npub fn probe_marker() -> i32 { 20 }\n",
        )?;
        let kernels = [outer, open(1, "inner")?];
        fs::create_dir(&roots[2])?;
        let publication = |kernel: &Kernel| -> Result<RevisionEnvelope> {
            kernel
                .status()?
                .publication
                .context("fixture index has no publication")
        };
        let revisions = [publication(&kernels[0])?, publication(&kernels[1])?];
        assert_ne!(revisions[0].token, revisions[1].token);
        Ok(Self {
            kernels,
            revisions,
            roots,
            state,
            _sources: sources,
        })
    }

    fn request(&self, members: usize) -> CompositionRequest {
        CompositionRequest {
            selection: ResolvedSelection {
                project_ids: vec![],
                members: (0..members)
                    .map(|offset| ResolvedMember {
                        index_id: index_id(offset),
                        memberships: vec![],
                        scope: vec![ScopeAtom {
                            source_root_id: root_id(offset),
                            kind: PathScope::Subtree,
                            path: String::new(),
                        }],
                    })
                    .collect(),
                selection: ScopeSelectionObservation {
                    owner: SelectionOwnerKind::Agent,
                    scope_identity: Sha256Digest::from_bytes([2; 32]),
                    catalog_revision: CatalogRevision::INITIAL,
                },
                member_availability: MemberAvailability::Report,
            },
            budgets: SharedBudgets {
                limit: 12,
                max_bytes: 8192,
                deadline_ms: 2000,
                verification_max_sources: 8,
                verification_max_bytes: 16384,
                verification_deadline_ms: 2000,
                limit_per_index: None,
            },
            authority: Sha256Digest::from_bytes([3; 32]),
            observed_from_unix_ms: 10,
            observed_to_unix_ms: 20,
            index_names: Default::default(),
        }
    }

    fn member(&self, offset: usize, result: Value, is_error: bool) -> MemberInput {
        MemberInput {
            index_id: index_id(offset),
            is_error,
            exhausted: false,
            result,
            sources: vec![MemberSource {
                source_root_id: root_id(offset),
                original_root: self.roots[offset].to_string_lossy().into_owned(),
                primary: true,
                aliases: vec![],
            }],
            elapsed_ms: None,
        }
    }

    fn read_members(&self, rows: &str, read: AgentRead) -> Result<Vec<MemberInput>> {
        let mut members = Vec::new();
        for (offset, line) in [1, 2].into_iter().enumerate() {
            let reply = read(&self.kernels[offset])?;
            assert_eq!(reply["outcome"], "found");
            assert_eq!(reply["revision"], self.revisions[offset].token.to_string());
            assert_eq!(reply[rows][0]["path"], PROBE_PATH);
            assert_eq!(reply[rows][0]["range"], json!({"start": line, "end": line}));
            assert_eq!(reply[rows][0]["name"], PROBE_NAME);
            assert_eq!(reply[rows][0]["live"], "current");
            assert_eq!(
                reply[rows]
                    .as_array()
                    .context("missing evidence rows")?
                    .len(),
                1
            );
            if rows == "locations" {
                assert_eq!(reply["target"]["path"], PROBE_PATH);
                assert_eq!(
                    reply["target"]["range"],
                    json!({"start": line, "end": line})
                );
            }
            members.push(self.member(offset, reply, false));
        }
        Ok(members)
    }
}

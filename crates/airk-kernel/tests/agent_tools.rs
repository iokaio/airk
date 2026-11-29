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
use airk_kernel::Kernel;
use anyhow::Result;
use std::{
    fs,
    path::Path,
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
        since: None,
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
    let since = RelatedRequest {
        since: Some("yesterday".into()),
        ..related("apply_tax")
    };
    for bad in [both, neither, late, since] {
        let error = kernel.related_code(&bad).unwrap_err();
        assert_eq!(code(&error), AgentToolErrorCode::InvalidInput, "{bad:?}");
    }
    let missing = kernel.related_code(&related("crates/shop/src/gone.rs"))?;
    assert_eq!(missing.outcome, Outcome::NotIndexed);
    let nothing = kernel.related_code(&related("NoSuchNameAnywhere"))?;
    assert_eq!(nothing.outcome, Outcome::NothingFound);
    assert!(nothing.locations.is_empty() && nothing.note.is_some());
    // A revision from an earlier reply is accepted; nothing was republished since.
    let first = kernel.related_code(&related("apply_tax"))?;
    let again = kernel.related_code(&RelatedRequest {
        since: Some(first.revision.clone()),
        ..related("apply_tax")
    })?;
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

// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::service_runtime::agent_hooks::budget::StopToken;
use airk_core::agent_assist::{
    hook::line_sha256,
    tools::{FIND_SCHEMA, FindKind, FindResult, LimitReached, Live, Outcome},
};
use std::sync::atomic::AtomicBool;

const STYLE: Style = Style {
    wiki: false,
    prefix: true,
    max_bytes: 2_400,
};
const PLAN: &str = "docs/qa/login-plan.md";
const FLEET: &str = "server/tests/fleet.rs";
const STORE: &str = "server/tests/store.rs";

/// A test plan with one dimension table: three stated configurations.
const PLAN_TEXT: &str = concat!(
    "# Login upgrade plan\n",
    "\n",
    "The cutover is tested in these configurations.\n",
    "\n",
    "| Case | Platform | Database | Notes |\n",
    "| --- | --- | --- | --- |\n",
    "| A | linux | postgres | fleet of three |\n",
    "| B | windows | memory | single node |\n",
    "| C | linux | memory | restart |\n",
    "\n",
    "Rollback is covered separately.\n",
);

/// Rust tests: two name both values of a stated pair, one names a single value, and the
/// commented, string and ignored forms are not tests.
const FLEET_TEXT: &str = concat!(
    "#[cfg(test)]\n",
    "mod tests {\n",
    "    #[test]\n",
    "    fn cutover_on_linux_with_postgres_refuses_unknown_peers() {}\n",
    "\n",
    "    #[tokio::test]\n",
    "    async fn linux_memory_restart_keeps_sessions() {}\n",
    "\n",
    "    #[test]\n",
    "    fn windows_only_smoke() {}\n",
    "\n",
    "    // #[test]\n",
    "    // fn windows_memory_commented_out() {}\n",
    "    const NOTE: &str = \"#[test] fn windows_memory_in_a_string() {}\";\n",
    "    fn windows_memory_helper_is_not_a_test() {}\n",
    "}\n",
);

const STORE_TEXT: &str = concat!("#[test]\n", "fn postgres_store_round_trips() {}\n",);

/// The LOGIN1 shape: requirement and test-plan prose with no declared dimension table.
const PROSE_TEXT: &str = concat!(
    "**REQ1. Upgrades.** Keep legacy login active through the rolling upgrade.\n",
    "\n",
    "**REQ1-T1.** Exercise cutover with an old replica, an unknown peer and a capable fleet.\n",
    "\n",
    "**REQ1-T2.** Sign in on one replica, act on another, revoke, and test a rolling restart.\n",
);

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn worktree(files: &[(&str, &str)]) -> tempfile::TempDir {
    let root = airk_host::test_support::tempdir().unwrap();
    for (path, text) in files {
        put(root.path(), path, text);
    }
    root
}

fn lines(path: &str, text: &str, first: u32, last: u32) -> Observation {
    Observation {
        path: path.into(),
        first_line: Some(first),
        last_line: Some(last),
        line_sha256: text
            .split('\n')
            .skip(first as usize - 1)
            .take((last - first + 1) as usize)
            .map(line_sha256)
            .collect(),
    }
}

fn count(text: &str) -> u32 {
    text.split('\n').count() as u32 - u32::from(text.ends_with('\n'))
}

fn budget(cancel: &AtomicBool) -> ScanBudget<'_> {
    ScanBudget::new(StopToken::new(cancel, None), SCAN_LIMITS)
}

/// The table of a read of `observed`, or `None`.
fn read(root: &Path, doc: &str, observed: &[Observation], cancel: &AtomicBool) -> Option<Table> {
    read_table(root, doc, observed, &budget(cancel))
}

/// The delivered text for the whole document and the given test files, or `None`.
fn run(
    root: &Path,
    doc: &str,
    observed: &[Observation],
    paths: &[&str],
    style: Style,
    cancel: &AtomicBool,
) -> Option<String> {
    let table = read(root, doc, observed, cancel)?;
    let replies = replies_for(&table, paths);
    prepare(
        root,
        doc,
        observed,
        &table,
        &replies,
        SEARCH_LIMIT,
        style,
        &budget(cancel),
    )?
    .map(|fact| fact.text().to_owned())
}

fn delivered(files: &[(&str, &str)], doc: &str, paths: &[&str]) -> Option<String> {
    let tree = worktree(files);
    let text = files.iter().find(|(p, _)| *p == doc).unwrap().1;
    run(
        tree.path(),
        doc,
        &[lines(doc, text, 1, count(text))],
        paths,
        STYLE,
        &AtomicBool::new(false),
    )
}

fn result(path: &str, role: FileRole) -> FindResult {
    FindResult {
        path: path.into(),
        line: 1,
        kind: FindKind::Text,
        role,
        name: None,
        range: None,
        live: Live::Current,
        uses: None,
        first_uses: Vec::new(),
        tests: Vec::new(),
        syntax_kind: None,
        signature: None,
    }
}

fn reply(results: Vec<FindResult>) -> FindReply {
    FindReply {
        schema: FIND_SCHEMA.into(),
        query: "linux".into(),
        kind: Some(FindKind::Text),
        revision: "r1".into(),
        outcome: if results.is_empty() {
            Outcome::NothingFound
        } else {
            Outcome::Found
        },
        total: results.len(),
        results,
        dropped: 0,
        changed: Vec::new(),
        limit_reached: None,
        settings: None,
    }
}

fn replies_for(table: &Table, paths: &[&str]) -> Vec<FindReply> {
    table
        .values
        .iter()
        .map(|query| FindReply {
            query: query.clone(),
            ..reply(
                paths
                    .iter()
                    .map(|path| result(path, FileRole::Test))
                    .collect(),
            )
        })
        .collect()
}

fn test_files_at_cap(replies: &[serde_json::Value], cap: usize) -> Option<Vec<String>> {
    let replies: Vec<FindReply> = replies
        .iter()
        .map(|value| decode_reply(value.clone()))
        .collect::<Option<_>>()?;
    test_files(&complete_searches(&replies, cap)?)
}

fn test_files_full(replies: &[serde_json::Value]) -> Option<Vec<String>> {
    test_files_at_cap(replies, SEARCH_LIMIT)
}

fn json(reply: &FindReply) -> serde_json::Value {
    serde_json::to_value(reply).unwrap()
}

#[test]
fn a_stated_table_lists_each_stated_pair_with_the_tests_named_for_both() {
    let text = delivered(
        &[(PLAN, PLAN_TEXT), (FLEET, FLEET_TEXT), (STORE, STORE_TEXT)],
        PLAN,
        &[FLEET, STORE],
    )
    .unwrap();
    assert_eq!(
        text,
        concat!(
            "QA matrix evidence for the table at `docs/qa/login-plan.md:5-9` (AIRK, read from the working folder): ",
            "3 stated combinations, from 2 Rust test files found by 4 complete index searches.\n",
            "- platform `linux` \u{d7} database `postgres` (`docs/qa/login-plan.md:7`): tests named for both at `server/tests/fleet.rs:4`\n",
            "- platform `windows` \u{d7} database `memory` (`docs/qa/login-plan.md:8`): no inspected test is named for both\n",
            "- platform `linux` \u{d7} database `memory` (`docs/qa/login-plan.md:9`): tests named for both at `server/tests/fleet.rs:7`\n",
            "Test names show intent, not what a test exercises; no oracle is inferred.",
        )
    );
}

#[test]
fn only_stated_rows_are_combinations_never_their_cross_product() {
    let text = delivered(&[(PLAN, PLAN_TEXT), (FLEET, FLEET_TEXT)], PLAN, &[FLEET]).unwrap();
    // windows and postgres never share a row, so that pair is not a configuration.
    assert!(
        !text.contains("`windows` \u{d7} database `postgres`"),
        "{text}"
    );
    assert_eq!(text.matches("\n- ").count(), 3, "{text}");
}

#[test]
fn comments_strings_helpers_and_single_value_names_are_not_tests_for_a_pair() {
    let cancel = AtomicBool::new(false);
    let tests = rust_tests(FLEET, FLEET_TEXT, &budget(&cancel)).unwrap();
    let names: Vec<&str> = tests.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "cutover_on_linux_with_postgres_refuses_unknown_peers",
            "linux_memory_restart_keeps_sessions",
            "windows_only_smoke",
        ]
    );
    assert_eq!(tests[0].line, 4);
}

#[test]
fn cfg_or_ignore_on_a_test_and_platform_cfg_in_a_file_refuse_the_file() {
    let cancel = AtomicBool::new(false);
    let gated = "#[test]\n#[cfg(windows)]\nfn windows_memory_case() {}\n";
    assert_eq!(rust_tests(FLEET, gated, &budget(&cancel)), None);
    let ignored = "#[test]\n#[ignore = \"slow\"]\nfn windows_memory_case() {}\n";
    assert_eq!(rust_tests(FLEET, ignored, &budget(&cancel)), None);
    let platform = "#![cfg(target_os = \"linux\")]\n#[test]\nfn linux_memory_case() {}\n";
    assert_eq!(rust_tests(FLEET, platform, &budget(&cancel)), None);
    let tree = worktree(&[(PLAN, PLAN_TEXT), (FLEET, gated)]);
    assert!(
        run(
            tree.path(),
            PLAN,
            &[lines(PLAN, PLAN_TEXT, 1, count(PLAN_TEXT))],
            &[FLEET],
            STYLE,
            &cancel
        )
        .is_none()
    );
}

#[test]
fn the_public_prose_requirement_without_a_table_delivers_nothing() {
    let tree = worktree(&[("docs/design/analysis.md", PROSE_TEXT)]);
    let cancel = AtomicBool::new(false);
    let observed = [lines(
        "docs/design/analysis.md",
        PROSE_TEXT,
        1,
        count(PROSE_TEXT),
    )];
    assert_eq!(
        read(tree.path(), "docs/design/analysis.md", &observed, &cancel),
        None
    );
    // A list of values is not a declared table, and a table with one dimension is not a matrix.
    let list = "## Platforms\n\n- linux\n- windows\n";
    let single = "| Platform | Notes |\n| --- | --- |\n| linux | x |\n";
    for doc in [list, single] {
        let tree = worktree(&[(PLAN, doc)]);
        assert_eq!(
            read(
                tree.path(),
                PLAN,
                &[lines(PLAN, doc, 1, count(doc))],
                &cancel
            ),
            None
        );
    }
}

#[test]
fn the_switch_and_the_request_gate_admission() {
    let observed = [lines(PLAN, PLAN_TEXT, 1, count(PLAN_TEXT))];
    let off = AssistSettings::default();
    assert!(!off.fact_test_matrix);
    assert!(!admitted(&off, true, &observed));
    let on = AssistSettings {
        fact_test_matrix: true,
        ..AssistSettings::default()
    };
    assert!(admitted(&on, true, &observed));
    assert!(!admitted(&on, false, &observed));
    let code = [lines(FLEET, FLEET_TEXT, 1, 3)];
    assert!(!admitted(&on, true, &code));
}

#[test]
fn unusable_evidence_falls_through_to_the_ordinary_path() {
    let tree = worktree(&[(PLAN, PLAN_TEXT), (FLEET, FLEET_TEXT)]);
    let cancel = AtomicBool::new(false);
    let whole = lines(PLAN, PLAN_TEXT, 1, count(PLAN_TEXT));
    let stale = Observation {
        line_sha256: vec![line_sha256("other"); count(PLAN_TEXT) as usize],
        ..whole.clone()
    };
    assert_eq!(read(tree.path(), PLAN, &[stale], &cancel), None);
    let halted = AtomicBool::new(true);
    assert_eq!(
        read(tree.path(), PLAN, std::slice::from_ref(&whole), &halted),
        None
    );
    // A test file that is missing or outside the root refuses the whole fact.
    assert!(
        run(
            tree.path(),
            PLAN,
            std::slice::from_ref(&whole),
            &["server/tests/gone.rs"],
            STYLE,
            &cancel
        )
        .is_none()
    );
    assert!(
        run(
            tree.path(),
            PLAN,
            std::slice::from_ref(&whole),
            &["../outside.rs"],
            STYLE,
            &cancel
        )
        .is_none()
    );
    // A plan changed between the first read and delivery refuses too.
    let table = read(tree.path(), PLAN, std::slice::from_ref(&whole), &cancel).unwrap();
    put(tree.path(), PLAN, &PLAN_TEXT.replace("postgres", "mysql"));
    let replies = replies_for(&table, &[FLEET]);
    assert!(
        prepare(
            tree.path(),
            PLAN,
            &[whole],
            &table,
            &replies,
            SEARCH_LIMIT,
            STYLE,
            &budget(&cancel)
        )
        .is_none()
    );
}

#[test]
fn capped_partial_or_unindexed_searches_refuse_the_inventory() {
    let found = reply(vec![
        result(FLEET, FileRole::Test),
        result("server/src/lib.rs", FileRole::Source),
    ]);
    assert_eq!(
        test_files_full(&[json(&found)]),
        Some(vec![FLEET.to_owned()])
    );
    let mut transport_reply = json(&found);
    transport_reply["request_id"] = serde_json::json!("a1");
    transport_reply["read_scope"] =
        serde_json::json!({"index_ids": ["synthetic"], "source": "named"});
    transport_reply["scope_observation"] = serde_json::json!({"qualifier": "selected_subset"});
    assert_eq!(
        test_files_full(&[transport_reply.clone()]),
        Some(vec![FLEET.to_owned()])
    );
    transport_reply["unexpected"] = serde_json::json!(true);
    assert_eq!(test_files_full(&[transport_reply]), None);

    let wrong_schema = FindReply {
        schema: "foreign.find/1".into(),
        ..found.clone()
    };
    assert_eq!(test_files_full(&[json(&wrong_schema)]), None);
    let capped = FindReply {
        limit_reached: Some(LimitReached::Size),
        ..found.clone()
    };
    assert_eq!(test_files_full(&[json(&found), json(&capped)]), None);
    let dropped = FindReply {
        dropped: 2,
        ..found.clone()
    };
    assert_eq!(test_files_full(&[json(&dropped)]), None);
    let more = FindReply {
        total: 40,
        ..found.clone()
    };
    assert_eq!(test_files_full(&[json(&more)]), None);
    let full = reply(
        (0..SEARCH_LIMIT)
            .map(|n| result(&format!("t/t{n}.rs"), FileRole::Test))
            .collect(),
    );
    assert_eq!(test_files_full(&[json(&full)]), None);
    let unindexed = FindReply {
        outcome: Outcome::NotIndexed,
        ..reply(Vec::new())
    };
    assert_eq!(test_files_full(&[json(&unindexed)]), None);
    let many: Vec<serde_json::Value> = (0..=MAX_FILES)
        .map(|n| json(&reply(vec![result(&format!("t/f{n}.rs"), FileRole::Test)])))
        .collect();
    assert_eq!(test_files_full(&many), None);
}

#[test]
fn over_bound_tables_and_spans_deliver_nothing() {
    let cancel = AtomicBool::new(false);
    let rows: String = (0..=MAX_ROWS)
        .map(|n| format!("| linux | v{} |\n", n % 3))
        .collect();
    let long = format!("| OS | Version |\n| --- | --- |\n{rows}");
    let tree = worktree(&[(PLAN, &long)]);
    assert_eq!(
        read(
            tree.path(),
            PLAN,
            &[lines(PLAN, &long, 1, count(&long))],
            &cancel
        ),
        None
    );
    let wide: String = (0..=MAX_VALUES)
        .map(|n| format!("| linux | v{n} |\n"))
        .collect();
    let wide = format!("| OS | Version |\n| --- | --- |\n{wide}");
    let tree = worktree(&[(PLAN, &wide)]);
    assert_eq!(
        read(
            tree.path(),
            PLAN,
            &[lines(PLAN, &wide, 1, count(&wide))],
            &cancel
        ),
        None
    );
    let span: String = (0..=MAX_SPAN_LINES)
        .map(|n| format!("line {n}\n"))
        .collect();
    let span = format!("{span}| OS | Mode |\n| --- | --- |\n| linux | fast |\n");
    let tree = worktree(&[(PLAN, &span)]);
    assert_eq!(
        read(
            tree.path(),
            PLAN,
            &[lines(PLAN, &span, 1, count(&span))],
            &cancel
        ),
        None
    );
    // A fact over the byte bound is refused whole.
    let tree = worktree(&[(PLAN, PLAN_TEXT), (FLEET, FLEET_TEXT)]);
    let small = Style {
        max_bytes: 200,
        ..STYLE
    };
    assert!(
        run(
            tree.path(),
            PLAN,
            &[lines(PLAN, PLAN_TEXT, 1, count(PLAN_TEXT))],
            &[FLEET],
            small,
            &cancel
        )
        .is_none()
    );
}

#[test]
fn two_tables_and_fenced_tables_are_not_evidence() {
    let cancel = AtomicBool::new(false);
    let two = format!("{PLAN_TEXT}\n| OS | Mode |\n| --- | --- |\n| linux | fast |\n");
    let tree = worktree(&[(PLAN, &two)]);
    assert_eq!(
        read(
            tree.path(),
            PLAN,
            &[lines(PLAN, &two, 1, count(&two))],
            &cancel
        ),
        None
    );
    // The inner, shorter fence neither opens nor closes; the table sits inside the outer one.
    let fenced = "````markdown\n```\n| OS | Mode |\n| --- | --- |\n| linux | fast |\n```\n````\n";
    let tree = worktree(&[(PLAN, fenced)]);
    assert_eq!(
        read(
            tree.path(),
            PLAN,
            &[lines(PLAN, fenced, 1, count(fenced))],
            &cancel
        ),
        None
    );
    // Only the returned lines are evidence: a table outside the read range is not seen.
    let tree = worktree(&[(PLAN, PLAN_TEXT)]);
    assert_eq!(
        read(tree.path(), PLAN, &[lines(PLAN, PLAN_TEXT, 1, 4)], &cancel),
        None
    );
}

#[test]
fn a_secret_shaped_value_or_path_never_appears_in_any_output() {
    let canary = "sk-live-Q7mZ2xR9vT4pW8kL1nB6cY3d";
    let cancel = AtomicBool::new(false);
    let doc = format!("| OS | Profile |\n| --- | --- |\n| linux | {canary} |\n");
    let tree = worktree(&[(PLAN, &doc)]);
    assert_eq!(
        read(
            tree.path(),
            PLAN,
            &[lines(PLAN, &doc, 1, count(&doc))],
            &cancel
        ),
        None
    );
    let secret_path = format!("server/tests/{canary}.rs");
    let tree = worktree(&[(PLAN, PLAN_TEXT), (&secret_path, FLEET_TEXT)]);
    let out = run(
        tree.path(),
        PLAN,
        &[lines(PLAN, PLAN_TEXT, 1, count(PLAN_TEXT))],
        &[&secret_path],
        STYLE,
        &cancel,
    );
    assert!(
        out.as_deref().is_none_or(|text| !text.contains(canary)),
        "{out:?}"
    );
}

fn table_of(doc: &str) -> Option<Table> {
    let tree = worktree(&[(PLAN, doc)]);
    read(
        tree.path(),
        PLAN,
        &[lines(PLAN, doc, 1, count(doc))],
        &AtomicBool::new(false),
    )
}

#[test]
fn commented_and_indented_tables_are_not_stated_configurations() {
    let commented = "# Plan\n\n<!--\n| OS | Runtime |\n| --- | --- |\n| linux | native |\n-->\n";
    assert_eq!(table_of(commented), None);
    let inline = "<!-- | OS | Runtime | -->\n| --- | --- |\n| linux | native |\n";
    assert_eq!(table_of(inline), None);
    let indented = "Example:\n\n    | OS | Runtime |\n    | --- | --- |\n    | linux | native |\n";
    assert_eq!(table_of(indented), None);
}

#[test]
fn empty_cells_and_malformed_separators_keep_columns_or_refuse() {
    // An empty OS cell must not shift `linux` into the runtime column.
    let shifted = "| OS | Runtime | Notes |\n| --- | --- | --- |\n||linux|stable|\n";
    assert_eq!(table_of(shifted), None);
    let narrow = "| OS | Runtime |\n| --- |\n| linux | native |\n";
    assert_eq!(table_of(narrow), None);
    let ragged = "| OS | Runtime |\n| --- | --- |\n| linux |\n";
    assert_eq!(table_of(ragged), None);
}

#[test]
fn a_repeated_dimension_is_not_a_pair_of_dimensions() {
    assert_eq!(
        table_of("| OS | OS |\n| --- | --- |\n| linux | windows |\n"),
        None
    );
}

#[test]
fn wide_tables_and_many_values_refuse_before_building_pairs() {
    let heads: String = (0..512).map(|_| "| OS ").collect::<String>() + "|\n";
    let rule: String = (0..512).map(|_| "| - ").collect::<String>() + "|\n";
    let row: String = (0..512).map(|n| format!("| v{n} ")).collect::<String>() + "|\n";
    assert_eq!(table_of(&format!("{heads}{rule}{row}")), None);
    let many =
        "| OS | Runtime |\n| --- | --- |\n| a1 | b1 |\n| a2 | b2 |\n| a3 | b3 |\n| a4 | b4 |\n";
    assert_eq!(table_of(many), None);
}

#[test]
fn macro_templates_raw_byte_strings_and_unclosed_attributes_are_not_tests() {
    let cancel = AtomicBool::new(false);
    let template = "macro_rules! cases {\n    () => {\n        #[test]\n        fn linux_native() {}\n    };\n}\n";
    assert_eq!(rust_tests(FLEET, template, &budget(&cancel)), None);
    let raw = "const SAMPLE: &[u8] = br#\"\"\n#[test]\nfn linux_native() {}\n\"#;\n#[test]\nfn real_check() {}\n";
    let tests = rust_tests(FLEET, raw, &budget(&cancel)).unwrap();
    assert_eq!(
        tests.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["real_check"]
    );
    assert_eq!(
        rust_tests(FLEET, "#[test]\nfn a() {}\n#[", &budget(&cancel)),
        None
    );
}

#[test]
fn a_reply_at_the_kernel_text_cap_is_a_full_page() {
    let capped = reply(
        (0..16)
            .map(|n| result(&format!("t/t{n}.rs"), FileRole::Test))
            .collect(),
    );
    assert_eq!(test_files_at_cap(&[json(&capped)], 16), None);
    let under = reply(
        (0..15)
            .map(|n| result(&format!("t/t{n}.rs"), FileRole::Test))
            .collect(),
    );
    assert_eq!(
        test_files_at_cap(&[json(&under)], 16),
        None,
        "more than MAX_FILES test files"
    );
    let few = reply(vec![result(FLEET, FileRole::Test)]);
    assert_eq!(
        test_files_at_cap(&[json(&few)], 16),
        Some(vec![FLEET.to_owned()])
    );
}

#[test]
fn raw_identifier_test_names_match_the_stated_combination() {
    let plan = "# Login plan\n\n| OS | Store |\n|---|---|\n| linux | postgres |\n| windows | memory |\n\nLogin must work for every supported deployment.\n";
    let source = "#[test]\nfn r#linux_postgres() {}\n";
    let text = delivered(
        &[("docs/plan.md", plan), ("tests/login_tests.rs", source)],
        "docs/plan.md",
        &["tests/login_tests.rs"],
    )
    .unwrap();
    let row = text.lines().find(|line| line.contains("linux")).unwrap();
    assert!(
        row.contains("tests named for both at `tests/login_tests.rs:2`"),
        "{text}"
    );
}

#[test]
fn unknown_and_shadowed_test_attributes_refuse_the_inventory() {
    for source in [
        "#[my_noop::test]\nfn linux_postgres() {}\n",
        "use my_noop::test;\n#[test]\nfn linux_postgres() {}\n",
        "use my_noop as tokio;\n#[tokio::test]\nasync fn linux_postgres() {}\n",
        "use my_noop::*;\n#[test]\nfn linux_postgres() {}\n",
    ] {
        assert!(
            delivered(&[(PLAN, PLAN_TEXT), (FLEET, source)], PLAN, &[FLEET]).is_none(),
            "{source}"
        );
    }
}

#[test]
fn path_qualified_cfg_declines_the_inventory() {
    let plan = "# Login plan\n\n| OS | Store |\n|---|---|\n| linux | postgres |\n| windows | memory |\n\nLogin must work for every supported deployment.\n";
    let live = "#[test]\nfn linux_postgres() {}\n";
    let inventory = |source: &str| {
        delivered(
            &[("docs/plan.md", plan), ("tests/login_tests.rs", source)],
            "docs/plan.md",
            &["tests/login_tests.rs"],
        )
    };
    assert!(inventory(live).unwrap().contains("tests named for both"));
    for attr in [
        "#[core::prelude::v1::cfg(any())]",
        "#![core::prelude::v1::cfg(any())]",
        "#[core::prelude::v1::cfg_attr(unix, cfg(any()))]",
    ] {
        assert!(inventory(&format!("{attr}\n{live}")).is_none(), "{attr}");
    }
}

#[test]
fn path_qualified_ignore_and_cfg_attr_refuse_the_inventory() {
    let test = "#[core::prelude::v1::ignore]\n#[test]\nfn linux_postgres() {}\n";
    assert!(delivered(&[(PLAN, PLAN_TEXT), (FLEET, test)], PLAN, &[FLEET]).is_none());
    let generated = "#[core::prelude::v1::cfg_attr(all(), test)]\nfn linux_postgres() {}\n";
    assert!(delivered(&[(PLAN, PLAN_TEXT), (FLEET, generated)], PLAN, &[FLEET]).is_none());
}

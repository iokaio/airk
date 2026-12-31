// SPDX-License-Identifier: Apache-2.0
use super::*;

fn uses(language: &str, text: &str, name: &str) -> Vec<WrittenUse> {
    facts(language, text, |facts| {
        let mut found = Vec::new();
        facts.uses(name, &mut |used| {
            found.push(used);
            ControlFlow::Continue(())
        });
        found
    })
}

fn facts<R>(language: &str, text: &str, with: impl FnOnce(&SourceFacts<'_>) -> R) -> R {
    read(language, text, &|| false, with)
        .facts()
        .expect("the text parses")
}

fn calls(language: &str, text: &str, start: usize, end: usize) -> Vec<WrittenUse> {
    facts(language, text, |facts| {
        let mut found = Vec::new();
        facts.calls(start, end, &mut |used| {
            found.push(used);
            ControlFlow::Continue(())
        });
        found
    })
}

fn called(language: &str, text: &str, start: usize, end: usize) -> Vec<(String, Tie)> {
    calls(language, text, start, end)
        .into_iter()
        .map(|used| (used.written, used.tie))
        .collect()
}

fn brief(found: &[WrittenUse]) -> Vec<(usize, UseKind, Tie)> {
    found
        .iter()
        .map(|used| (used.line, used.kind, used.tie.clone()))
        .collect()
}

fn module(origin: Origin, name: &str) -> Tie {
    Tie::Module {
        origin,
        name: name.into(),
    }
}

#[test]
fn a_rust_variable_is_tied_by_scope_and_a_shadowed_name_is_not() {
    let text = "\
fn one(p: P) -> D {
    let day = p.at.date();
    println!(\"{}\", day);
    let next = day + 1;
    next
}
fn two(day: D) -> D {
    day
}
";
    assert_eq!(
        brief(&uses("rust", text, "day")),
        [
            (2, UseKind::Assignment, Tie::Here(2)),
            (3, UseKind::Read, Tie::Here(2)),
            (4, UseKind::Read, Tie::Here(2)),
            (8, UseKind::Read, Tie::Elsewhere),
        ]
    );
}

#[test]
fn a_later_let_reads_the_earlier_one_and_then_replaces_it() {
    let text = "fn f() {\n    let a = 1;\n    let a = a + 1;\n    g(a);\n}\n";
    assert_eq!(
        brief(&uses("rust", text, "a")),
        [
            (2, UseKind::Assignment, Tie::Here(2)),
            (3, UseKind::Assignment, Tie::Here(3)),
            (3, UseKind::Read, Tie::Here(2)),
            (4, UseKind::Read, Tie::Here(3)),
        ]
    );
}

#[test]
fn a_member_of_a_value_without_a_written_type_stays_open() {
    let text = "\
struct Row { total: u32 }
fn known(row: &Row) -> u32 { row.total }
fn open(value: impl Any) -> u32 { value.inner().total }
";
    assert_eq!(
        brief(&uses("rust", text, "total")),
        [
            (2, UseKind::Read, Tie::Here(1)),
            (3, UseKind::Read, Tie::Member),
        ]
    );
}

#[test]
fn an_import_names_its_module_and_its_first_name() {
    let text = "use crate::money::{rates::apply as convert, total};\nfn f() { convert(total); }\n";
    let rates = Origin::Rust(vec!["crate".into(), "money".into(), "rates".into()]);
    let money = Origin::Rust(vec!["crate".into(), "money".into()]);
    assert_eq!(
        brief(&uses("rust", text, "convert")),
        [
            (1, UseKind::Import, module(rates.clone(), "apply")),
            (2, UseKind::Call, module(rates, "apply")),
        ]
    );
    assert_eq!(
        brief(&uses("rust", text, "total")),
        [
            (1, UseKind::Import, module(money.clone(), "total")),
            (2, UseKind::Read, module(money, "total")),
        ]
    );
}

#[test]
fn python_and_script_imports_keep_the_written_module() {
    let found = uses("python", "from .money import total as t\nprint(t)\n", "t");
    let from = Origin::Python {
        level: 1,
        module: vec!["money".into()],
    };
    assert_eq!(
        brief(&found),
        [
            (1, UseKind::Import, module(from.clone(), "total")),
            (2, UseKind::Read, module(from, "total")),
        ]
    );
    let found = uses(
        "typescript",
        "import { total } from './money';\ntotal();\n",
        "total",
    );
    let from = Origin::Script("./money".into());
    assert_eq!(
        brief(&found),
        [
            (1, UseKind::Import, module(from.clone(), "total")),
            (2, UseKind::Call, module(from, "total")),
        ]
    );
}

#[test]
fn a_script_names_the_modules_that_it_loads_with_require() {
    let text = "\
const { formatPrice } = require('./formatPrice');
const money = require(\"../money\");
const late = require(`./late`);
const built = require('./' + name);
const chosen = require(`./${name}`);
const two = require('./a', './b');
const other = loader.require('./other');
// require('./comment')
const text = \"require('./text')\";
function f() { return require('./inner').total; }
";
    assert_eq!(
        facts("javascript", text, |facts| facts.requires()),
        [
            (1, "./formatPrice".to_owned()),
            (2, "../money".to_owned()),
            (3, "./late".to_owned()),
            (10, "./inner".to_owned()),
        ]
    );
    assert_eq!(
        facts(
            "typescript",
            "const { total } = require('./money');\n",
            |facts| facts.requires()
        ),
        [(1, "./money".to_owned())]
    );
    // A `require` that the file declares is not known to load a module.
    for own in [
        "function require(name) { return name; }\nrequire('./money');\n",
        "import { createRequire } from 'module';\nconst require = createRequire(import.meta.url);\nrequire('./money');\n",
        "function f(require) { return require('./money'); }\n",
    ] {
        assert_eq!(
            facts("javascript", own, |facts| facts.requires()),
            [],
            "{own}"
        );
    }
    // Another language has no such call.
    assert_eq!(
        facts("python", "total = require('./money')\n", |facts| facts
            .requires()),
        []
    );
}

#[test]
fn a_path_through_std_is_elsewhere_and_an_unknown_path_is_open() {
    let text = "fn f() { std::mem::swap(a, b); other::swap(a, b); }\n";
    assert_eq!(
        brief(&uses("rust", text, "swap")),
        [
            (1, UseKind::Call, Tie::Elsewhere),
            (1, UseKind::Call, Tie::Open),
        ]
    );
}

fn guards(language: &str, text: &str, name: &str) -> (Vec<(String, bool)>, bool) {
    let found = uses(language, text, name);
    let used = found.last().expect("one use");
    (
        used.guards
            .guards
            .iter()
            .map(|guard| (guard.expression.clone(), guard.negated))
            .collect(),
        used.guards.complete,
    )
}

fn when(expression: &str, negated: bool) -> (String, bool) {
    (expression.into(), negated)
}

#[test]
fn every_enclosing_condition_is_written_outermost_first() {
    let text = "\
#[cfg(feature = \"export\")]
fn f() {
    if a {
        while b { }
    } else if c {
        go();
    }
}
";
    assert_eq!(
        guards("rust", text, "go"),
        (
            vec![
                when("feature = \"export\"", false),
                when("a", true),
                when("c", false),
            ],
            true
        )
    );
    let text = "if a:\n    x()\nelif b:\n    y()\nelse:\n    go()\n";
    assert_eq!(
        guards("python", text, "go"),
        (vec![when("a", true), when("b", true)], true)
    );
    assert_eq!(
        guards("python", "v = go() if a else 0\n", "go"),
        (vec![when("a", false)], true)
    );
    assert_eq!(
        guards("javascript", "if (a) { x(); } else { go(); }\n", "go"),
        (vec![when("a", true)], true)
    );
    assert_eq!(
        guards("javascript", "ready || go();\n", "go"),
        (vec![when("ready", true)], true)
    );
}

#[test]
fn the_condition_itself_has_no_guard_of_its_own() {
    assert_eq!(
        guards("rust", "fn f() { if go() { x(); } }\n", "go"),
        (vec![], true)
    );
    assert_eq!(
        guards("python", "if a:\n    pass\nelif go():\n    pass\n", "go"),
        (vec![when("a", true)], true)
    );
}

#[test]
fn a_match_arm_is_a_condition_and_the_last_one_negates_the_others() {
    let text = "fn f() { match kind { Kind::A => x(), Kind::B if late => y(), Kind::C => go(), _ => z() } }\n";
    assert_eq!(
        guards("rust", text, "go"),
        (
            vec![
                when(
                    "matches!(kind, Kind::A) || matches!(kind, Kind::B if late)",
                    true
                ),
                when("matches!(kind, Kind::C)", false),
            ],
            true
        )
    );
    assert_eq!(guards("rust", text, "x").0.len(), 1, "no arm comes before");
    assert_eq!(
        guards("rust", text, "z"),
        (
            vec![when(
                "matches!(kind, Kind::A | Kind::C) || matches!(kind, Kind::B if late)",
                true
            )],
            true
        )
    );
    // Two ranges may overlap, and only the first arm runs then.
    let text = "fn f() { match n { 0..=5 => x(), 3..=9 => go(), _ => z() } }\n";
    assert_eq!(
        guards("rust", text, "go").0,
        [
            when("matches!(n, 0..=5)", true),
            when("matches!(n, 3..=9)", false),
        ]
    );
    let text = "fn f() { match kind { Kind::A => x(), Kind::B => y(), _ => go() } }\n";
    assert_eq!(
        guards("rust", text, "go"),
        (vec![when("matches!(kind, Kind::A | Kind::B)", true)], true)
    );
}

/// A long subject or many arms end the condition before anything is copied, and
/// the arms after the end are not looked at.
#[test]
fn a_condition_of_match_arms_stops_at_its_limit() {
    let seen = std::cell::Cell::new(0);
    let arms = |count: usize| {
        seen.set(0);
        std::iter::repeat_n(("A", true), count).inspect(|_| seen.set(seen.get() + 1))
    };
    let two = "matches!(k, A) || matches!(k, A)";
    assert_eq!(matches_any("k", arms(2), two.len()).as_deref(), Some(two));
    assert_eq!(matches_any("k", arms(2), two.len() - 1), None);
    assert_eq!(matches_any("k", arms(10_000), two.len()), None);
    assert_eq!(seen.get(), 3);
    assert_eq!(
        matches_any(&"k".repeat(128 * 1024), arms(10_000), 1024),
        None
    );
    assert_eq!(seen.get(), 1);
    let mixed = [("A", false), ("B", true), ("C", false)];
    assert_eq!(
        matches_any("k", mixed.into_iter(), 100).as_deref(),
        Some("matches!(k, A | C) || matches!(k, B)")
    );
    assert_eq!(matches_any("k", mixed.into_iter(), 35), None);
    assert!(matches_any("k", mixed.into_iter(), 36).is_some());

    let subject = "k".repeat(2_000);
    let text = format!("fn f() {{ match {subject} {{ A if a => x(), B => go(), _ => z() }} }}\n");
    assert_eq!(guards("rust", &text, "go"), (vec![], false));
    assert_eq!(guards("rust", &text, "z"), (vec![], false));
    let arms = "A if a => x(),".repeat(2_000);
    let text = format!("fn f() {{ match k {{ {arms} B => go() }} }}\n");
    assert_eq!(
        guards("rust", &text, "go"),
        (vec![when("matches!(k, B)", false)], false)
    );
}

#[test]
fn a_switch_is_reported_as_an_incomplete_condition() {
    let text = "switch (kind) { case 1: go(); break; }\n";
    assert_eq!(guards("javascript", text, "go"), (vec![], false));
    let text = "package p\nfunc f() { switch kind { case 1: stop() } }\n";
    assert_eq!(guards("go", text, "stop"), (vec![], false));
}

#[test]
fn a_condition_that_is_not_read_completely_is_incomplete() {
    // The attribute adds the condition `export` only under `filter`.
    let text = "#[cfg_attr(feature = \"filter\", cfg(feature = \"export\"))]\nfn f() { go(); }\n";
    assert_eq!(guards("rust", text, "go"), (vec![], false));
    let text = "#[cfg_attr(test, derive(Debug))]\nfn f() { go(); }\n";
    assert_eq!(guards("rust", text, "go"), (vec![], true));
    let text = "// +build linux\n\npackage p\n\nfunc f() { stop() }\n";
    assert_eq!(guards("go", text, "stop"), (vec![], false));
    // One byte more than a row may state.
    let long = |bytes: usize| format!("fn f() {{ if {} {{ go(); }} }}\n", "a".repeat(bytes));
    assert_eq!(guards("rust", &long(1_024), "go").0.len(), 1);
    assert_eq!(guards("rust", &long(1_025), "go"), (vec![], false));
}

fn kinds(language: &str, text: &str, name: &str) -> Vec<UseKind> {
    uses(language, text, name)
        .iter()
        .map(|used| used.kind)
        .collect()
}

#[test]
fn an_assertion_is_told_from_an_ordinary_read() {
    use UseKind::{Assertion, Import, Mention, Read};
    for (language, text, expected) in [
        (
            "rust",
            "fn t() { assert_eq!(total, 3); x!(total); }\n",
            vec![Assertion, Mention],
        ),
        (
            "python",
            "assert total == 3\nself.assertEqual(total, 3)\nprint(total)\n",
            vec![Assertion, Assertion, Read],
        ),
        (
            "typescript",
            "expect(total).toBe(3);\nassert.equal(total, 3);\nlog(total);\n",
            vec![Assertion, Assertion, Read],
        ),
        (
            "go",
            "package p\nimport \"github.com/stretchr/testify/require\"\nfunc f() { require.Equal(t, total, 3) }\n",
            vec![Assertion],
        ),
        // A name that only looks like an assertion, and a message.
        (
            "rust",
            "fn t() { record_assertion!(total); assert!(ok, \"{}\", total); }\n",
            vec![Mention, Read],
        ),
        (
            "rust",
            "macro_rules! assert_eq { ($a:expr) => {}; }\nfn t() { assert_eq!(total); }\n",
            vec![Mention],
        ),
        (
            "javascript",
            "require(total);\nexpect(total);\nassert.log(total);\n",
            vec![Read, Read, Read],
        ),
        (
            "typescript",
            "import { expect } from './own';\nexpect(total).toBe(3);\n",
            vec![Read],
        ),
        (
            "python",
            "assert ok, total\nself.assertTotal(total)\n",
            vec![Read, Read],
        ),
        (
            "go",
            "package p\nimport \"own/require\"\nfunc f() { require.Equal(t, total, 3) }\n",
            vec![Read],
        ),
        (
            "javascript",
            "import total from './a';\nassert(total);\n",
            vec![Import, Assertion],
        ),
        // An imported name is an assertion only from a module of the table.
        (
            "javascript",
            "import assert from 'node:assert/strict';\nassert.ok(total);\nassert(total);\n",
            vec![Assertion, Assertion],
        ),
        (
            "typescript",
            "import { expect } from 'vitest';\nexpect(total).toBe(3);\n",
            vec![Assertion],
        ),
        // Of such a module, only what is the assertion there.
        (
            "typescript",
            "import { expect as assert } from 'vitest';\nassert(total);\nassert.equal(total, 3);\n",
            vec![Read, Read],
        ),
        (
            "typescript",
            "import { assert, expect } from 'vitest';\nassert(total);\nexpect(total).toBe(3);\n",
            vec![Assertion, Assertion],
        ),
        (
            "javascript",
            "import * as assert from 'node:assert';\nassert.equal(total, 3);\n",
            vec![Assertion],
        ),
        (
            "javascript",
            "import { strict as assert } from 'node:assert';\nassert.equal(total, 3);\n",
            vec![Assertion],
        ),
        (
            "javascript",
            "import { AssertionError as assert } from 'node:assert';\nassert(total);\n",
            vec![Read],
        ),
        (
            "typescript",
            "import { test as expect } from '@playwright/test';\nexpect(total).toBe(3);\n",
            vec![Read],
        ),
        (
            "rust",
            "use std::assert_ne as assert_eq;\nfn t() { assert_eq!(total, 3); }\n",
            vec![Read],
        ),
        (
            "javascript",
            "import assert from 'logging-helpers';\nassert.ok(total);\nassert(total);\n",
            vec![Read, Read],
        ),
        (
            "typescript",
            "import { log as expect } from 'logging-helpers';\nexpect(total).toBe(3);\n",
            vec![Read],
        ),
        (
            "rust",
            "use pretty::assert_eq;\nfn t() { assert_eq!(total, 3); }\n",
            vec![Mention],
        ),
        (
            "rust",
            "use std::assert_eq;\nfn t() { assert_eq!(total, 3); }\n",
            vec![Assertion],
        ),
        (
            "java",
            "import org.junit.Assert;\nclass T { void t(int total) { Assert.assertEquals(total, 3); } }\n",
            vec![Assertion],
        ),
        (
            "java",
            "import own.Assert;\nclass T { void t(int total) { Assert.assertEquals(total, 3); } }\n",
            vec![Read],
        ),
        (
            "java",
            "import static own.Log.assertEquals;\nclass T { void t(int total) { assertEquals(total, 3); } }\n",
            vec![Read],
        ),
        (
            "csharp",
            "using Assert = Own.Log;\nclass T { void F(int total) { Assert.Equal(total, 3); } }\n",
            vec![Read],
        ),
    ] {
        assert_eq!(kinds(language, text, "total"), expected, "{text}");
    }
}

/// The format comes from what reads or writes at that place, never from a name
/// elsewhere in the file.
#[test]
fn a_key_is_a_field_only_where_a_reader_or_a_writer_uses_it() {
    let field = |text: &str| {
        let found = uses("python", text, "day");
        let used = found.last().expect("one use");
        (used.kind, used.field.clone())
    };
    let csv = |kind| (kind, Some("csv:day".to_owned()));
    let json = |kind| (kind, Some("json:day".to_owned()));
    use UseKind::{Assignment, Read};
    for (text, expected) in [
        (
            "import csv\nfor row in csv.DictReader(f):\n    x = row[\"day\"]\n",
            csv(Read),
        ),
        (
            "import csv\nrows = csv.DictReader(f)\nrow = next(rows)\nx = row.get(\"day\")\n",
            csv(Read),
        ),
        (
            "import csv\nout = csv.DictWriter(f, names)\nout.writerow({\"day\": x})\n",
            csv(Assignment),
        ),
        ("import json\nx = json.loads(s)[\"day\"]\n", json(Read)),
        (
            "import json\njson.dump({\"day\": x}, f)\n",
            json(Assignment),
        ),
        // The file handles CSV, and this dictionary is not a row of it.
        (
            "import csv\nrows = csv.DictReader(f)\nx = settings.get(\"day\")\n",
            (Read, None),
        ),
        ("import csv\nout = {\"day\": x}\n", (Assignment, None)),
        (
            "import csv\nfor row in csv.DictReader(f):\n    row[\"day\"] = x\n",
            (Assignment, None),
        ),
        // Two assignments leave open which value it is.
        (
            "import json\na = json.loads(s)\na = {}\nx = a[\"day\"]\n",
            (Read, None),
        ),
        // The name of the module is not the library.
        (
            "from own import csv\nfor row in csv.DictReader(f):\n    x = row[\"day\"]\n",
            (Read, None),
        ),
    ] {
        assert_eq!(field(text), expected, "{text}");
    }
    let found = uses("javascript", "f(JSON.stringify({ day }));\n", "day");
    assert_eq!(found[0].field.as_deref(), Some("json:day"));
    let found = uses("javascript", "const x = JSON.parse(s)[\"day\"];\n", "day");
    assert_eq!(found[0].field.as_deref(), Some("json:day"));
}

#[test]
fn a_serde_field_carries_its_written_name() {
    let text = "\
use serde::Serialize;
#[derive(Serialize)]
struct Row {
    day: String,
    #[serde(rename = \"amt\")]
    amount: u32,
}
fn write(out: &mut csv::Writer<File>) { out.serialize(Row { day: now(), amount: 1 }); }
";
    let field = |text: &str, name| {
        let found = uses("rust", text, name);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].kind, UseKind::Assignment);
        (found[0].tie.clone(), found[0].field.clone())
    };
    let expected = |line, field: Option<&str>| (Tie::Here(line), field.map(str::to_owned));
    assert_eq!(field(text, "day"), expected(4, Some("csv:day")));
    // The attribute belongs to the declaration, whose first line is its own.
    assert_eq!(field(text, "amount"), expected(6, Some("csv:amt")));
    for (written, other) in [
        // Another name, only the other direction, and a derive of one's own.
        (
            "#[derive(Serialize)]\n",
            "#[derive(Serialize)] #[serde(rename_all = \"camelCase\")]\n",
        ),
        ("#[derive(Serialize)]\n", "#[derive(serde::Deserialize)]\n"),
        ("use serde::Serialize;", "use own::Serialize;"),
        // No serializer takes the value.
        ("out.serialize(", "out.push("),
        ("csv::Writer<File>", "own::Writer<File>"),
    ] {
        let text = text.replace(written, other);
        assert_eq!(field(&text, "day"), expected(4, None), "{other}");
    }
    for (body, format) in [
        (
            "fn w() { let r = Row { day: now(), amount: 1 }; serde_json::to_string(&r); }",
            Some("json:day"),
        ),
        (
            "fn w() { let mut o = csv::Writer::from_path(p)?; let r = Row { day: now(), amount: 1 }; o.serialize(&r); }",
            Some("csv:day"),
        ),
        ("fn w() -> Row { Row { day: now(), amount: 1 } }", None),
        // What is serialized may be another value by then.
        (
            "fn w() { let mut r = Row { day: now(), amount: 1 }; r = actual(); serde_json::to_string(&r); }",
            None,
        ),
        (
            "fn w() { let mut r = Row { day: now(), amount: 1 }; change(&mut r); serde_json::to_string(&r); }",
            None,
        ),
        (
            "fn w() { let r = Row { day: now(), amount: 1 }; let r = actual(); serde_json::to_string(&r); }",
            None,
        ),
    ] {
        let start = text.find("fn write").expect("the writer");
        let text = format!("{}{body}\n", &text[..start]);
        assert_eq!(field(&text, "day"), expected(4, format), "{body}");
    }
}

/// A type with a path is that type alone, a call is no construction, and a name
/// that is imported or declared twice means no type of the file.
#[test]
fn a_member_is_tied_only_through_the_type_that_is_written() {
    let rust = |signature: &str| {
        let text = format!("struct Row {{ total: u32 }}\n{signature}\n");
        uses("rust", &text, "total")
            .last()
            .expect("one use")
            .tie
            .clone()
    };
    assert_eq!(rust("fn f(r: &Row) { r.total; }"), Tie::Here(1));
    assert_eq!(
        rust("fn f() { let r = Row { ..d }; r.total; }"),
        Tie::Here(1)
    );
    for open in [
        "fn f(r: &foreign::Row) { r.total; }",
        "fn f() { let r = Row::make(); r.total; }",
        "mod m { use foreign::Row; fn f(r: &Row) { r.total; } }",
        "mod m { struct Row; }\nfn f(r: &Row) { r.total; }",
    ] {
        assert_eq!(rust(open), Tie::Member, "{open}");
    }
    let last = |language, text: &str| {
        let found = uses(language, text, "total");
        found.last().expect("one use").tie.clone()
    };
    let class = "class Row:\n    total = 0\n";
    assert_eq!(
        last("python", &format!("{class}r = Row()\nr.total\n")),
        Tie::Here(2)
    );
    assert_eq!(
        last("python", &format!("{class}r = Row.make()\nr.total\n")),
        Tie::Member
    );
    let class = "class Row {\n  int total;\n}\nclass T {\n  void f(";
    assert_eq!(
        last("java", &format!("{class}Row r) {{ g(r.total); }}\n}}\n")),
        Tie::Here(2)
    );
    assert_eq!(
        last(
            "java",
            &format!("{class}other.Row r) {{ g(r.total); }}\n}}\n")
        ),
        Tie::Member
    );
}

#[test]
fn a_module_or_an_export_under_another_name_is_not_the_written_one() {
    let module = |text: &str| facts("rust", text, |facts| facts.declares_module("rates", false));
    assert!(module("pub mod rates;\nfn f() {}\n"));
    // Exactly `cfg(test)` is no condition for a test in that module.
    let tested = |text: &str| facts("rust", text, |facts| facts.declares_module("rates", true));
    for common in [
        "mod rates;\n",
        "#[cfg(test)]\nmod rates;\n",
        "#[ cfg( test ) ]\nmod rates;\n",
    ] {
        assert!(tested(common), "{common}");
    }
    assert!(!module("#[cfg(test)]\nmod rates;\n"));
    for other in [
        "#[cfg(all(test, unix))]\nmod rates;\n",
        "#[cfg(not(test))]\nmod rates;\n",
        "#[cfg(test)]\n#[cfg(unix)]\nmod rates;\n",
        "#[cfg(test)]\n#[path = \"actual.rs\"]\nmod rates;\n",
        "#[cfg(test)]\nmod rates;\n#[cfg(not(test))]\nmod rates;\n",
        "#![cfg(unix)]\n#[cfg(test)]\nmod rates;\n",
    ] {
        assert!(!tested(other), "{other}");
    }
    for other in [
        "#[path = \"actual.rs\"]\nmod rates;\n",
        "mod rates { fn total() {} }\n",
        "#[cfg(a)]\nmod rates;\n#[cfg(not(a))]\nmod rates;\n",
        // The condition would be lost with what lies behind it.
        "#[cfg(feature = \"export\")]\nmod rates;\n",
        "#[cfg_attr(a, cfg(b))]\nmod rates;\n",
        "#![cfg(feature = \"export\")]\nmod rates;\n",
        "fn rates() {}\n",
    ] {
        assert!(!module(other), "{other}");
    }
    let exports = |text: &str| facts("typescript", text, |facts| facts.exports("total"));
    for own in [
        "export function total() {}\n",
        "export const total = 1;\n",
        "function total() {}\nexport { total };\n",
    ] {
        assert!(exports(own), "{own}");
    }
    for other in [
        "function total() {}\nfunction implementation() {}\nexport { implementation as total };\n",
        "function total() {}\n",
        "function total() {}\nexport { total as sum };\n",
        "export { total } from './b';\n",
        "export default function total() {}\n",
        "export function f() { const total = 1; }\n",
    ] {
        assert!(!exports(other), "{other}");
    }
}

#[test]
fn comments_and_other_text_are_only_mentions() {
    let text = "// total is due\nfn f() { let s = \"the total\"; }\n";
    assert_eq!(
        brief(&uses("rust", text, "total")),
        [
            (1, UseKind::Mention, Tie::Open),
            (2, UseKind::Mention, Tie::Open),
        ]
    );
    // A part of a longer name is not a use.
    assert!(uses("rust", "// subtotal\nfn total_of() {}\n", "total").is_empty());
}

#[test]
fn declarations_are_fields_constants_and_variables_but_not_parameters() {
    let lines = |language, text, name| -> Vec<(usize, usize)> {
        facts(language, text, |facts| facts.declarations(name))
            .into_iter()
            .map(|found| (found.start_line, found.end_line))
            .collect()
    };
    let text = "\
struct Row {
    total: u32,
}
fn f(total: u32) {
    let total = sum(
        total,
    );
}
";
    assert_eq!(lines("rust", text, "total"), [(2, 2), (5, 7)]);
    let text = "class Row:\n    total = 0\n    def set(self, total):\n        self.total = total\n";
    assert_eq!(lines("python", text, "total"), [(2, 2)]);
    assert_eq!(
        lines(
            "typescript",
            "class R { total = 0; }\nconst total = 1;\n",
            "total"
        ),
        [(1, 1), (2, 2)]
    );
}

#[test]
fn calls_of_a_line_range_are_in_file_order() {
    let text = "fn f() {\n    a(b());\n    c.d();\n}\nfn g() { e(); }\n";
    assert_eq!(
        called("rust", text, 1, 4),
        [
            ("a".into(), Tie::Open),
            ("b".into(), Tie::Open),
            ("d".into(), Tie::Member),
        ]
    );
}

/// One call that nothing names stands for all of them, and leaves the calls of
/// the function open.
#[test]
fn a_call_without_a_name_is_shown_once() {
    let open = |written: &str| (written.to_owned(), Tie::Open);
    for (language, text, expected) in [
        (
            "rust",
            "fn known() {}\nfn f() { known(); callbacks[0](); (g.h)(); hooks[1](); }\n",
            vec![("known".to_owned(), Tie::Here(1)), open("callbacks[0]")],
        ),
        (
            "rust",
            "\nfn f() { own!(a()); println!(\"{}\", b[0](1)); }\n",
            vec![open("own!")],
        ),
        (
            "rust",
            "\nfn f() { println!(\"{}\", b[0](1)); }\n",
            vec![open("[0]")],
        ),
        (
            "javascript",
            "\n(function () { go(); })(); handlers[name]();\n",
            vec![open("go"), open("handlers[name]")],
        ),
        ("python", "\nmake()()\n", vec![open("make()"), open("make")]),
    ] {
        assert_eq!(called(language, text, 2, 2), expected, "{text}");
    }
}

fn joined(found: Vec<(usize, &str)>) -> String {
    found
        .into_iter()
        .map(|(line, text)| format!("{line} {}\n", text.trim()))
        .collect()
}

#[test]
fn a_comment_above_belongs_to_the_line_only_without_a_gap() {
    let text = "\
// far

// first
// second
let a = 1; // on it
// below
";
    let text = format!("fn f() {{\n{text}}}\n");
    let about = facts("rust", &text, |facts| joined(facts.comments_about(6, 6)));
    assert_eq!(about, "4 // first\n5 // second\n6 // on it\n");
}

#[test]
fn a_doc_comment_belongs_to_the_field_below_it() {
    let text = "struct Row {\n    /// far\n\n    /// first\n    /// second\n    day: String,\n}\n";
    let about = facts("rust", text, |facts| joined(facts.comments_about(6, 6)));
    assert_eq!(about, "4 /// first\n5 /// second\n");
}

/// The path must be written from `__file__` to its end, and the text must be
/// read by a function that is known to read a file.
#[test]
fn a_test_that_looks_for_text_in_a_file_names_both() {
    let asserted = |source: &str| -> Vec<(usize, String, usize, String)> {
        let text = format!(
            "from pathlib import Path\nimport pathlib\nROOT = Path(__file__).resolve().parents[2]\nSOURCE = {source}\nclass T:\n    def test(self):\n        self.assertIn(\"at.date()\", SOURCE)\n        self.assertNotIn(\"gone\", SOURCE)\n"
        );
        facts("python", &text, |facts| facts.text_assertions())
            .into_iter()
            .map(|check| (check.line, check.literal, check.above, check.file))
            .collect()
    };
    for (source, above) in [
        (
            "(Path(__file__).parent / \"src\" / \"csv.rs\").read_text(encoding=\"utf-8\")",
            0,
        ),
        (
            "(pathlib.Path(__file__).resolve().parents[1] / \"src/csv.rs\").read_text()",
            1,
        ),
        ("(ROOT / \"src\" / \"csv.rs\").read_text()", 2),
        (
            "open(Path(__file__).parent.parent.joinpath(\"src\", \"csv.rs\")).read()",
            1,
        ),
    ] {
        assert_eq!(
            asserted(source),
            [(7, "at.date()".into(), above, "src/csv.rs".into())],
            "{source}"
        );
    }
    for open in [
        "fake_read_text(\"src/csv.rs\")",
        "Path(\"src/csv.rs\").read_text()",
        "(base / \"src\" / \"csv.rs\").read_text()",
        "(ROOT / name / \"csv.rs\").read_text()",
        "(ROOT / \"..\" / \"csv.rs\").read_text()",
        "(ROOT / \"src\" / \"csv.rs\").read_text() + extra",
    ] {
        assert!(asserted(open).is_empty(), "{open}");
    }
}

#[test]
fn work_that_was_stopped_is_told_from_a_language_without_a_grammar() {
    assert_eq!(read("rust", "fn f() {}\n", &|| true, |_| ()), Parsed::Cut);
    assert_eq!(read("prose", "", &|| false, |_| ()), Parsed::NoGrammar);
    // Deeper than a tree may be, and longer than a text may be.
    let deep = format!(
        "fn f() {{ {}1{}; }}\n",
        "(".repeat(2_000),
        ")".repeat(2_000)
    );
    assert_eq!(read("rust", &deep, &|| false, |_| ()), Parsed::Cut);
    let long = "//".to_owned() + &" ".repeat(MAX_TEXT);
    assert_eq!(read("rust", &long, &|| false, |_| ()), Parsed::Cut);
}

/// The parser itself asks whether to stop, so a long text ends soon after.
#[test]
fn the_parser_is_stopped_inside_a_long_text() {
    let text = "fn f() { a(b, c); }\n".repeat(20_000);
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 3
    };
    assert_eq!(read("rust", &text, &stop, |_| ()), Parsed::Cut);
    assert!(asked.get() < 10, "{}", asked.get());
}

#[test]
fn a_file_with_a_parse_error_ties_nothing() {
    let good = "fn f() {\n    let a = 1;\n    g(a);\n}\n";
    assert_eq!(uses("rust", good, "a")[1].tie, Tie::Here(2));
    let broken = format!("{good}fn h( {{\n");
    let found = uses("rust", &broken, "a");
    assert_eq!(
        brief(&found),
        [
            (2, UseKind::Assignment, Tie::Open),
            (3, UseKind::Read, Tie::Open),
        ]
    );
}

#[test]
fn a_call_inside_macro_arguments_is_a_call() {
    let text = "use a::b;\nfn f() { println!(\"{}\", b(total)); vec![x.c(1), d::e(2)]; }\n";
    assert_eq!(
        called("rust", text, 2, 2),
        [
            ("b".into(), module(Origin::Rust(vec!["a".into()]), "b")),
            ("c".into(), Tie::Member),
            ("e".into(), Tie::Open),
        ]
    );
}

#[test]
fn a_language_without_its_own_rules_shows_calls_and_no_condition() {
    let text = "def f\n  total(1)\nend\nif ready\n  total(2)\nend\nx = total\n";
    let found = uses("ruby", text, "total");
    let seen: Vec<(usize, UseKind, bool)> = found
        .iter()
        .map(|used| (used.line, used.kind, used.guards.complete))
        .collect();
    assert_eq!(
        seen,
        [
            (2, UseKind::Call, true),
            (5, UseKind::Call, false),
            (7, UseKind::Mention, true),
        ]
    );
    assert!(found.iter().all(|used| used.tie == Tie::Open));
    assert!(!finds_every_call("ruby") && finds_every_call("java"));
}

#[test]
fn what_the_language_gives_every_file_is_elsewhere_unless_the_file_declares_it() {
    let text = "fn f() { Ok(1); String::from(x); }\n";
    let found = calls("rust", text, 1, 1);
    assert!(found.len() == 2 && found.iter().all(|used| used.tie == Tie::Elsewhere));
    let text = "def len(x):\n    return x\nlen(1)\nprint(2)\n";
    assert_eq!(uses("python", text, "len")[0].tie, Tie::Here(1));
    assert_eq!(uses("python", text, "print")[0].tie, Tie::Elsewhere);
}

// SPDX-License-Identifier: Apache-2.0
//! The written forms that a map takes for an assertion, and the macros whose
//! arguments it reads. The lists are closed: a name that is not in them, or that
//! the file declares itself, only mentions what it is given.
//! `map.test-assertion` publishes them.

/// The assertion forms of one language.
#[derive(Clone, Copy, Debug)]
pub struct AssertionForms {
    /// Language names of the index.
    pub languages: &'static [&'static str],
    /// Written as `name(…)`, or `name!(…)` in Rust.
    pub plain: bool,
    /// Values that the name may be called on, as in `self.assertEqual(…)`.
    pub on: &'static [&'static str],
    /// Arguments before the first compared one.
    pub skip: usize,
    /// Names that look at one argument.
    pub one: &'static [&'static str],
    /// Names that look at two.
    pub two: &'static [&'static str],
    /// The module that has to provide the value, if one does.
    pub module: Option<&'static str>,
    /// Where the name or the value may be imported from, when the file imports
    /// it. For Rust the first segment of the path.
    pub imported: &'static [Provider],
}

/// A module, and what it calls the value. An empty name is the whole module,
/// as in `import * as assert`. Without a list it is the name in the file.
pub type Provider = (&'static str, &'static [&'static str]);

/// The assertion function of Node, or its strict form.
const NODE: &[&str] = &["default", "", "strict"];

/// Modules that provide `expect(value)` of [`EXPECTATIONS`], when a file
/// imports it.
pub const EXPECT_MODULES: &[Provider] = &[
    ("@jest/globals", &[]),
    ("@playwright/test", &[]),
    ("bun:test", &[]),
    ("expect", &["expect", "default"]),
    ("vitest", &[]),
];

const SCRIPT: &[&str] = &["javascript", "typescript", "tsx"];

pub const ASSERTIONS: &[AssertionForms] = &[
    AssertionForms {
        languages: &["rust"],
        plain: true,
        on: &[],
        skip: 0,
        one: &["assert", "debug_assert"],
        two: &[
            "assert_eq",
            "assert_ne",
            "debug_assert_eq",
            "debug_assert_ne",
        ],
        module: None,
        imported: &[("std", &[]), ("core", &[])],
    },
    AssertionForms {
        languages: &["python"],
        plain: false,
        on: &["self"],
        skip: 0,
        one: &[
            "assertTrue",
            "assertFalse",
            "assertIsNone",
            "assertIsNotNone",
        ],
        two: &[
            "assertEqual",
            "assertNotEqual",
            "assertIs",
            "assertIsNot",
            "assertIn",
            "assertNotIn",
            "assertAlmostEqual",
            "assertNotAlmostEqual",
            "assertGreater",
            "assertGreaterEqual",
            "assertLess",
            "assertLessEqual",
            "assertCountEqual",
            "assertSequenceEqual",
            "assertListEqual",
            "assertTupleEqual",
            "assertSetEqual",
            "assertDictEqual",
            "assertMultiLineEqual",
        ],
        module: None,
        imported: &[],
    },
    AssertionForms {
        languages: SCRIPT,
        plain: true,
        on: &[],
        skip: 0,
        one: &["assert"],
        two: &[],
        module: None,
        imported: &[
            ("assert", NODE),
            ("assert/strict", NODE),
            ("chai", &[]),
            ("node:assert", NODE),
            ("node:assert/strict", NODE),
            ("vitest", &[]),
        ],
    },
    AssertionForms {
        languages: SCRIPT,
        plain: false,
        on: &["assert"],
        skip: 0,
        one: &["ok"],
        two: &[
            "equal",
            "notEqual",
            "strictEqual",
            "notStrictEqual",
            "deepEqual",
            "notDeepEqual",
            "deepStrictEqual",
            "notDeepStrictEqual",
        ],
        module: None,
        imported: &[
            ("assert", NODE),
            ("assert/strict", NODE),
            ("chai", &[]),
            ("node:assert", NODE),
            ("node:assert/strict", NODE),
            ("vitest", &[]),
        ],
    },
    AssertionForms {
        languages: &["go"],
        plain: false,
        on: &["assert", "require"],
        skip: 1,
        one: &[
            "True", "False", "Nil", "NotNil", "NoError", "Error", "Empty", "NotEmpty",
        ],
        two: &[
            "Equal",
            "NotEqual",
            "EqualValues",
            "Contains",
            "NotContains",
            "ElementsMatch",
            "Len",
            "Greater",
            "Less",
        ],
        module: Some("github.com/stretchr/testify"),
        imported: &[],
    },
    AssertionForms {
        languages: &["java"],
        plain: true,
        on: &["Assert", "Assertions"],
        skip: 0,
        one: &["assertTrue", "assertFalse", "assertNull", "assertNotNull"],
        two: &[
            "assertEquals",
            "assertNotEquals",
            "assertSame",
            "assertNotSame",
            "assertArrayEquals",
        ],
        module: None,
        imported: &[("org.junit.", &[]), ("org.testng.", &[])],
    },
    AssertionForms {
        languages: &["csharp"],
        plain: false,
        on: &["Assert"],
        skip: 0,
        one: &[
            "True",
            "False",
            "Null",
            "NotNull",
            "IsTrue",
            "IsFalse",
            "IsNull",
            "IsNotNull",
            "Empty",
            "NotEmpty",
        ],
        two: &[
            "Equal",
            "NotEqual",
            "AreEqual",
            "AreNotEqual",
            "Same",
            "NotSame",
            "Contains",
            "DoesNotContain",
        ],
        module: None,
        imported: &[],
    },
];

/// The checks that end `expect(value)` in JavaScript and TypeScript.
pub const EXPECTATIONS: &[&str] = &[
    "toBe",
    "toBeCloseTo",
    "toBeDefined",
    "toBeFalsy",
    "toBeGreaterThan",
    "toBeGreaterThanOrEqual",
    "toBeLessThan",
    "toBeLessThanOrEqual",
    "toBeNull",
    "toBeTruthy",
    "toBeUndefined",
    "toContain",
    "toContainEqual",
    "toEqual",
    "toHaveLength",
    "toHaveProperty",
    "toMatch",
    "toMatchObject",
    "toStrictEqual",
];

/// Rust macros that evaluate their arguments as written: those of the standard
/// library, `log`, `tracing`, `anyhow` and `serde_json`.
pub const READING_MACROS: &[&str] = &[
    "anyhow",
    "assert",
    "assert_eq",
    "assert_ne",
    "bail",
    "concat",
    "dbg",
    "debug",
    "debug_assert",
    "debug_assert_eq",
    "debug_assert_ne",
    "ensure",
    "env",
    "eprint",
    "eprintln",
    "error",
    "format",
    "format_args",
    "include_bytes",
    "include_str",
    "info",
    "json",
    "matches",
    "option_env",
    "panic",
    "print",
    "println",
    "todo",
    "trace",
    "unimplemented",
    "unreachable",
    "vec",
    "warn",
    "write",
    "writeln",
];

/// Crates whose macros [`READING_MACROS`] holds.
pub const MACRO_CRATES: &[&str] = &[
    "std",
    "core",
    "alloc",
    "log",
    "tracing",
    "anyhow",
    "serde_json",
];

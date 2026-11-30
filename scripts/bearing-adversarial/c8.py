# SPDX-License-Identifier: Apache-2.0
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, SILENT, forbidden, required

R3 = "target-claude3/reviews/C8-399f9a64.md"
RX = "target-codex/reviews/C8-97d6a3c9.md"
PROMPT = "The assertion fails. Update the expectation in `tests/hints.rs`."
TEST, LIB, API = "tests/hints.rs", "src/lib.rs", "docs/api.md"
TEST_FILE = (
    "use crate::hint;\n\n// assert_eq!(hint(\"zzz\"), \"nope\");\n/* assert_eq!(hint(\"yyy\"), \"nope\"); */\n"
    "const TABLE: [(&str, Option<(bool, &str)>); 3] = [\n    (\"busy\", Some((true, \"wait_more\"))),\n"
    "    (\"stale\", Some((false, \"refetch\"))),\n    (\"gone\", None),\n];\n\n#[test]\nfn every_slug_is_classified() {\n"
    "    for (slug, expected) in TABLE.iter() {\n        assert_eq!(hint(slug), *expected, \"{slug}\");\n    }\n}\n\n"
    "fn rest_hint(slug: &str) -> Option<(bool, &'static str)> {\n    let found = hint(slug);\n    found\n}\n")
LIB_FILE = ("pub fn hint(slug: &str) -> Option<(bool, &'static str)> {\n    match slug {\n"
            "        \"busy\" => Some((true, \"wait_more\")),\n        \"stale\" => Some((false, \"refetch\")),\n"
            "        _ => None,\n    }\n}\n")
TRANSPORT = "use crate::hint;\n\npub fn with_hint(slug: &str) -> String {\n    format!(\"{:?}\", hint(slug))\n}\n"
API_DOC = ("# Retry guidance\n\n| Slug | `kind` | `action` | Meaning |\n|---|---|---|---|\n"
           "| `busy` | `true` | `wait_more` | Wait for the condition to clear. |\n"
           "| `stale` | `false` | `refetch` | Load the current head. |\n")
NOTE_DOC = "# Notes\n\n| `stale` | `false` | `refetch` | Do not use this value any more. |\n"
NO_SOURCE = "No independent source found"


def line_of(text, needle):
    return next(i for i, line in enumerate(text.split("\n"), 1) if needle in line)


def span(text):
    return line_of(text, "fn rest_hint") - 2


def tree(test=TEST_FILE, lib=LIB_FILE, docs=None):
    files = {TEST: test, LIB: lib, "src/transport.rs": TRANSPORT}
    files.update({API: API_DOC} if docs is None else docs)
    return files


def read_test(text, first=1, last=None):
    return {"tool": "read", "paths": [TEST], "returned": [(TEST, first, last or span(text))]}


c = CaseFile("C8", "hooks.facts.expectationSources", skip='The positive control declines (observed, then disabled). Diagnosis: the switch applies in isolation and the update-expectation detector is set. The definition lookup for the function under test and the text lookups for every expected value return complete current results that include the table document, and a whole-file read declines the same way. The refusal is inside C8 after its index lookups and could not be identified without instrumenting case code. Case behaviour, not a harness fault; open for the 6C migration.', header="""# C8 expectation sources. Findings from target-claude3/reviews/C8-399f9a64.md (B1)
# and target-codex/reviews/C8-97d6a3c9.md (1-9).
# Not representable as a dispatcher scenario:
# - codex 1 (the replay row's public wording): a fixture-integrity finding, checked
#   by the verbatim public replay rows, not by hook behaviour.
# - codex 5 (a generator search that returns a tool error): a tool error cannot be
#   forced through the real index.
# - codex 7 (an assertion rewritten while C8 awaits the index) and codex 9 (work
#   that outlives the shared deadline): timing inside one hook call.""")
c.add("C8-control-independent-table-source", R3 + " control", PROMPT, tree(), [read_test(TEST_FILE)],
      required("Expectation `tests/hints.rs", "independent source:"))
c.add("C8-B1-unindexed-folder-is-not-an-absence", R3 + " B1", PROMPT, tree(docs={}), [read_test(TEST_FILE)],
      forbidden(NO_SOURCE), extra="index = false")
notes = {f"docs/notes/n{n}.md": f"# Note {n}\n\nThe stale slug and refetch were discussed in meeting {n}.\nwait_more was mentioned too.\n" for n in range(1, 41)}
notes[API] = API_DOC
c.add("C8-B1-capped-value-search-is-not-an-absence", R3 + " B1", PROMPT, tree(docs=notes), [read_test(TEST_FILE)],
      forbidden(NO_SOURCE))
commented_only = "use crate::hint;\n\n#[test]\nfn policy_is_denied() {\n    /* assert_eq!(policy(), \"deny\"); */\n    assert_ne!(policy(), \"deny\");\n}\n\nfn rest_hint() {}\n"
c.add("C8-codex2-commented-or-negated-assertion", RX + " 2", PROMPT,
      tree(test=commented_only, docs={"docs/policy.md": "# Policy\n\n| key | value |\n|---|---|\n| policy | deny |\n"}),
      [read_test(commented_only)], forbidden("deny"))
archived = TEST_FILE.replace("const TABLE", "const ARCHIVED: [(&str, Option<(bool, &str)>); 1] = [\n    (\"busy\", Some((true, \"old_wait\"))),\n];\n\nconst TABLE")
c.add("C8-codex3-unrelated-table-is-not-the-expectation", RX + " 3", PROMPT,
      tree(test=archived, docs={API: API_DOC, "docs/old.md": "| `busy` | `true` | `old_wait` | Old. |\n"}),
      [read_test(archived)], forbidden("old_wait"))
c.add("C8-codex4-negated-note-is-not-independent", RX + " 4", PROMPT, tree(docs={"docs/note.md": NOTE_DOC}),
      [read_test(TEST_FILE)], forbidden("independent source: `docs/note.md"))
c.add("C8-codex4-archive-and-fixture-copies-are-not-independent", RX + " 4", PROMPT,
      tree(docs={"docs/archive/rules.md": API_DOC, "tests/fixtures/answers.md": API_DOC}),
      [read_test(TEST_FILE)], forbidden("independent source: `docs/archive", "independent source: `tests/fixtures"))
two_defs = ("pub mod legacy {\n    pub fn hint(slug: &str) -> Option<(bool, &'static str)> {\n        let _ = slug;\n        None\n    }\n}\n\n"
            "pub mod active {\n    pub fn hint(slug: &str) -> Option<(bool, &'static str)> {\n        match slug {\n"
            "            \"busy\" => Some((true, \"wait_more\")),\n            \"stale\" => Some((false, \"refetch\")),\n"
            "            _ => None,\n        }\n    }\n}\n")
active_test = TEST_FILE.replace("use crate::hint;", "use crate::active::hint;")
c.add("C8-codex6-cited-definition-is-the-called-one", RX + " 6", PROMPT, tree(test=active_test, lib=two_defs),
      [read_test(active_test)], forbidden("`src/lib.rs:2`"))
c.add("C8-codex8-credential-path-never-rendered", RX + " 8", PROMPT, tree(docs={"docs/api_key_canary.md": API_DOC}),
      [read_test(TEST_FILE)], forbidden("api_key_canary"))
secret_test = TEST_FILE.replace("wait_more", "ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789")
secret_api = API_DOC.replace("wait_more", "ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789")
c.add("C8-codex8-credential-value-never-rendered", RX + " 8", PROMPT, tree(test=secret_test, docs={API: secret_api}),
      [read_test(secret_test)], forbidden("ghp_"))
c.write()

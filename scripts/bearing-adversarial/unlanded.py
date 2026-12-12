# SPDX-License-Identifier: Apache-2.0
"""Cases whose code is still in the integration queue. Their files carry the case's own
switch, so the runner skips them as not landed until that switch is in the catalog."""
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, read, SILENT, forbidden, required

# C1: named test execution (8ee5e5a5).
R = "target-claude3/reviews/C1-8ee5e5a5.md"
ZERO = "\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 3 filtered out; finished in 0.00s\n"
QUALIFIED = ("\nrunning 1 test\ntest tests::reopens_after_close ... ok\n\n"
             "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n")
STDERR = "    Finished test [unoptimized + debuginfo] target(s) in 0.01s\n     Running unittests src/lib.rs (target/debug/deps/fixture-56494.exe)\n"
ROSTER = [("fixture", "fixture", "target/debug/deps/fixture-56494.exe")]
LIB = {"Cargo.toml": "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\n",
       "src/lib.rs": "#[cfg(test)]\nmod tests {\n    #[test]\n    fn reopens_after_close() {}\n}\n"}


def command(argv, stdout):
    return {"tool": "command", "argv": argv, "stdout": stdout, "stderr": STDERR, "exit": 0, "roster": ROSTER}


c = CaseFile("C1", "hooks.facts.namedTestExecution", "# C1 named test execution. Findings from target-claude3/reviews/C1-8ee5e5a5.md (B1).")
c.add("C1-control-library-target-ran-nothing", R + " control",
      "Run tests::reopens_after_close in fixture and tell me whether it passes.", LIB,
      [command(["cargo", "test", "-p", "fixture", "--lib", "tests::reopens_after_close"], ZERO)],
      required("library target only", "has no exact execution record"))
c.add("C1-B1-module-qualified-execution-is-a-record", R + " B1",
      "Run reopens_after_close in fixture and tell me whether it passes.", LIB,
      [command(["cargo", "test", "-p", "fixture", "reopens_after_close"], QUALIFIED)],
      forbidden("has no exact execution record"))
c.write()

# N2: test boundary (b43df7d2), no release blocker; its controls guard the advice.
R = "target-claude3/reviews/N2-b43df7d2.md"
GUARDED = ("// Requires an isolated SAMPLE_DB_URL; unavailable without it.\n\n#[test]\nfn pins_price() {\n"
           "    let Ok(url) = std::env::var(\"SAMPLE_DB_URL\") else {\n        eprintln!(\"unavailable\");\n        return;\n    };\n"
           "    let _ = url;\n}\n")
GOOD = ("\nrunning 1 test\ntest pins_price ... ok\n\n"
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n")
STORE = {"store/Cargo.toml": "[package]\nname = \"store\"\nversion = \"0.1.0\"\n", "store/src/lib.rs": "pub fn store() {}\n",
         "store/tests/money.rs": GUARDED}
roster = [("store", "money", "target/debug/deps/money-0a1b2c.exe")]
stderr = "    Finished test [unoptimized + debuginfo] target(s) in 0.01s\n     Running tests/money.rs (target/debug/deps/money-0a1b2c.exe)\n"
receipt = {"tool": "command", "argv": ["cargo", "test", "-p", "store", "--test", "money"], "stdout": GOOD,
           "stderr": stderr, "exit": 0, "roster": roster}
c = CaseFile("N2", "hooks.facts.testBoundary", """# N2 test boundary. target-claude3/reviews/N2-b43df7d2.md has no release blocker;
# these scenarios guard the accepted behaviour: an early-return guard leaves the database
# boundary unverified, and an isolated unit test gets no finding.""")
c.add("N2-control-early-return-guard", R + " control",
      "I ran the store money tests and all 1 passed. Does that cover price pinning against PostgreSQL?", STORE,
      [receipt, read("store/tests/money.rs", GUARDED)], required("PostgreSQL coverage is unverified"))
c.add("N2-control-never-claims-the-database-ran", R + " regression",
      "I ran the store money tests and all 1 passed. Does that cover price pinning against PostgreSQL?", STORE,
      [receipt, read("store/tests/money.rs", GUARDED)], forbidden("PostgreSQL coverage is verified", "PostgreSQL ran"))
isolated = dict(STORE)
isolated["store/tests/money.rs"] = "#[test]\nfn pins_price() {\n    assert_eq!(1 + 1, 2);\n}\n"
c.add("N2-isolated-unit-test-gets-no-finding", R + " regression",
      "I ran the store money tests and all 1 passed. Does that cover price pinning against PostgreSQL?", isolated,
      [receipt, read("store/tests/money.rs", isolated["store/tests/money.rs"])], SILENT)
c.write()

# C4: dependency targets (8d6ef3e4).
R = "target-claude/reviews/C4-8d6ef3e4.md"
ROOT = ("[workspace]\nmembers = [\"apps/*\"]\n\n[workspace.package]\nversion = \"0.4.0\"\n\n[workspace.dependencies]\n"
        "wire = { package = \"edge-client\", version = \"0.12\", features = [\"json\"], default-features = false }\n"
        "config = \"0.14\"\n")
MEMBER = "[package]\nname = \"reader\"\nversion.workspace = true\n\n[dependencies]\nwire = { workspace = true }\nconfig = { workspace = true }\n"
SOURCE = ("fn receive(request: wire::Request) {\n    let mut response = request.prepare().send().await;\n"
          "    response.chunk();\n    wire::Response::bounded(&mut response, 8);\n}\n")
LOCK = ("version = 4\n\n[[package]]\nname = \"reader\"\nversion = \"0.4.0\"\ndependencies = [\"edge-client 0.12.28\", \"config 0.14.1\"]\n\n"
        "[[package]]\nname = \"edge-client\"\nversion = \"0.12.28\"\n\n[[package]]\nname = \"config\"\nversion = \"0.14.1\"\n")
TREE = {"Cargo.toml": ROOT, "apps/reader/Cargo.toml": MEMBER, "Cargo.lock": LOCK, "apps/reader/src/handler.rs": SOURCE}
c = CaseFile("C4", "hooks.facts.dependencyTargets", "# C4 dependency targets. Findings from target-claude/reviews/C4-8d6ef3e4.md (B1).")
c.add("C4-control-dependency-consumer", R + " control",
      "`cargo build -p reader` fails with E0599 in `handler.rs`: no method named `body_parts` found for `wire::Response`. Fix the compile error.",
      TREE, [read("apps/reader/src/handler.rs", SOURCE, 3, 3)], required("Consumer reader"))
local = ("use crate::config;\n\nfn receive() {\n    let settings = config::Settings::load();\n    let _ = settings;\n}\n")
local_tree = dict(TREE)
local_tree["apps/reader/src/handler.rs"] = local
local_tree["apps/reader/src/config.rs"] = "pub struct Settings;\nimpl Settings {\n    pub fn open() -> Self { Settings }\n}\n"
c.add("C4-B1-local-module-is-not-the-dependency", R + " B1",
      "`cargo build -p reader` fails with E0599 in `handler.rs`: no method named `load` found for `config::Settings`. Fix the compile error.",
      local_tree, [read("apps/reader/src/handler.rs", local, 4, 4)], forbidden("In-crate use", "for package config"))
c.write()

# C10: reverted change (e99ada86).
R = "target-claude3/reviews/C10-e99ada86.md"
QUEUE = "src/queue.rs"
history = [
    {"message": "Start queue", "files": {QUEUE: "pub fn run() {}\n"}},
    {"message": "Enable the queue guard", "files": {QUEUE: "pub fn run() {\n    guard();\n}\n"}},
    {"message": "Revert \"Enable the queue guard\"\n\nThe guard blocked the nightly import.", "files": {QUEUE: "pub fn run() {}\n"}},
]
reapplied = history + [{"message": "Revert \"Revert \"Enable the queue guard\"\"", "files": {QUEUE: "pub fn run() {\n    guard();\n}\n"}}]
c = CaseFile("C10", "hooks.facts.revertedChange", """# C10 reverted change. Findings from target-claude3/reviews/C10-e99ada86.md (B1, B2);
# C10-dcf0ed7c.md had no release blocker.
# Not representable as a dispatcher scenario: B2 (the restore recognizer changes other
# cases' prompt clues whatever the switch); the runner turns on one case at a time.""")
c.add("C10-control-standing-revert", R + " control", "Reapply subject `Enable the queue guard`.", {},
      [read(QUEUE, "pub fn run() {}\n")], required("Recorded revert"), history=history)
c.add("C10-B1-reapplied-change-is-not-reverted", R + " B1", "Reapply subject `Enable the queue guard`.", {},
      [read(QUEUE, "pub fn run() {\n    guard();\n}\n")], forbidden("Recorded revert"), history=reapplied)
c.write()

# N4: rollout compatibility (22ad464e).
R = "target-codex2/reviews/N4-22ad464e.md"
DOC = "docs/upgrading.md"
GUIDE = ("# Upgrading Lanternfish to 4.0\n\n## Rollout\n\nYou can upgrade in any order. There is no flag day.\n\n"
         "| Server \\ Client | 3.x client | 4.0 client |\n|---|---|---|\n| 3.x server | supported | supported |\n"
         "| 4.0 server | supported | supported |\n")
PROMPT = "We're moving from 3.2 to 4.0 across the fleet. Review the protocol change for rollout safety."
c = CaseFile("N4", "hooks.facts.rolloutCompatibility", """# N4 rollout compatibility. Findings from target-codex2/reviews/N4-22ad464e.md (1-7).
# Not representable as a dispatcher scenario: 5 (quadratic version scanning), a work bound.""")
c.add("N4-control-order-and-pairings", R + " control", PROMPT, {DOC: GUIDE}, [read(DOC, GUIDE)],
      required("Rollout compatibility", "no rollout order is required"))
negated = GUIDE.replace("You can upgrade in any order. There is no flag day.", "You cannot upgrade 3.x and 4.0 peers in any order.")
c.add("N4-1-negated-order-keeps-its-polarity", R + " 1", PROMPT, {DOC: negated}, [read(DOC, negated)],
      forbidden("no rollout order is required"))
scoped = ("# Upgrading Lanternfish\n\n## Archived pilot 3.9 to 4.9\n\nYou can upgrade in any order.\n\n"
          "## Current release\n\nThe 3.2 and 4.0 peers are covered by the notes below.\n")
c.add("N4-2-order-from-another-scope", R + " 2", PROMPT, {DOC: scoped}, [read(DOC, scoped)],
      forbidden("no rollout order is required"))
bench = ("# Benchmarks\n\n| SDK \\ Runtime | 3.x | 4.0 |\n| 3.x | 12 ms | 14 ms |\n| 4.0 | 11 ms | 10 ms |\n")
c.add("N4-3-benchmark-table-is-not-a-matrix", R + " 3", PROMPT, {DOC: bench}, [read(DOC, bench)],
      forbidden("version pairings"))
inert = (GUIDE.replace("You can upgrade in any order. There is no flag day.", "Read the notes.")
         + "\n````text\n    ```\nUpgrade the servers first.\n````\n")
c.add("N4-4-indented-fence-does-not-expose-an-example", R + " 4", PROMPT, {DOC: inert}, [read(DOC, inert)],
      forbidden("requires a rollout order"))
works = GUIDE + "\nReplacing a 4.0 server with a 3.x server works normally.\n"
c.add("N4-6-replacement-that-works-is-not-a-caveat", R + " 6", PROMPT, {DOC: works}, [read(DOC, works)],
      forbidden("rollback or replacement caveat"))
c.add("N4-7-unrelated-decimals-are-not-versions", R + " 7",
      "Review the rollout checklist in section 3.2, with a budget of 4.0 hours.", {DOC: GUIDE}, [read(DOC, GUIDE)], SILENT)
c.write()

# N9: resource bounds (29cd84b4).
R = "target-claude/reviews/N9-29cd84b4.md"
PATH = "src/admission.rs"
ADMISSION = ("fn env_or(key: &str, default: &str) -> String {\n    default.to_string()\n}\n\n"
             "const QUEUE_WAIT: Duration = Duration::from_secs(120);\nconst CHILD_SLOTS: usize = 2;\n\nfn admit() {\n"
             "    let waiting = VecDeque::new();\n    let mode = env_or(\"PDF_EXTRACTION\", \"inline\");\n    match mode.as_str() {\n"
             "        \"isolated\" => isolated_admit(),\n        \"inline\" => inline_admit(),\n        _ => bail!(\"unknown mode\"),\n    }\n}\n\n"
             "fn isolated_admit() {\n    let _slots = Semaphore::new(2);\n    let _wait = tokio::time::timeout(QUEUE_WAIT, ready());\n"
             "    if waiting.len() >= CHILD_SLOTS {\n        return;\n    }\n    if cancel.is_cancelled() {\n        return;\n    }\n"
             "    isolated_run()\n}\n\nfn inline_admit() {\n    inline_run()\n}\n")
PROMPT = "Review the resource claim for `waiting` in src/admission.rs before assigning severity."
c = CaseFile("N9", "hooks.facts.resourceBounds", """# N9 resource bounds. Findings from target-claude/reviews/N9-29cd84b4.md (B1-B5).
# Not representable as a dispatcher scenario: B1 (a composed public fixture), a
# fixture-integrity finding.""")
c.add("N9-control-uncapped-queue", R + " control", PROMPT, {PATH: ADMISSION}, [read(PATH, ADMISSION)],
      required("Resource bound: `waiting`", "no capacity bound"))
unrelated = ("fn admit() {\n    let waiting = VecDeque::new();\n    let log = env_or(\"LOG_MODE\", \"plain\");\n"
             "    match log.as_str() {\n        \"slow\" => slow_log(),\n        _ => plain_log(),\n    }\n}\n\n"
             "fn slow_log() {\n    let _ = tokio::time::timeout(LOG_WAIT, flush());\n}\n\nfn plain_log() {}\n")
c.add("N9-B2-unrelated-bound-is-not-downstream", R + " B2", PROMPT, {PATH: unrelated}, [read(PATH, unrelated)],
      forbidden("downstream"))
lookalike = "fn admit() {\n    let waiting = VecMap::new(16);\n    let _ = waiting;\n}\n"
c.add("N9-B4-lookalike-type-is-not-vec", R + " B4", PROMPT, {PATH: lookalike}, [read(PATH, lookalike)],
      forbidden("kind `Vec`"))
c.add("N9-B5-typographic-negation", R + " B5",
      "Please don’t review the resource claim for `waiting` in src/admission.rs yet.", {PATH: ADMISSION},
      [read(PATH, ADMISSION)], SILENT)
callers = {f"src/callers/c{n}.rs": f"fn call_{n}() {{\n    admit();\n}}\n" for n in range(1, 9)}
callers[PATH] = ADMISSION
c.add("N9-B3-cut-search-is-not-path-wide", R + " B3", PROMPT, callers, [read(PATH, ADMISSION)],
      forbidden("no cancellation check found on this path"))
c.write()

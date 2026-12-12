# SPDX-License-Identifier: Apache-2.0
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, read, forbidden, required

R32 = "target-codex2/reviews/N8-32da9164.md"
RAF = "target-codex2/reviews/N8-af2ee232.md"
RED = "target-codex2/reviews/N8-ed43ec55.md"
PROMPT = "Fact-check the configuration table before publishing corrections."
DOC, CONFIG, PROFILE, MANIFEST = "app/README.md", "app/src/app/src/config.rs", "app/src/extract/src/lib.rs", "app/Cargo.toml"
COMMIT = "1234567890abcdef1234567890abcdef12345678"
README = ("# Server\n\nThe source version is **1.4.0 (unreleased)**. It requires Rust 1.70.\n\n## Configuration\n\n"
          "All `ACME_`-prefixed. The contract is stable; unset-but-required vars fail closed at startup:\n\n"
          "| Var | Default | Purpose |\n|---|---|---|\n| `ACME_ADDR` | `0.0.0.0:8080` | listener |\n"
          "| `ACME_STORE` | `postgres` | `postgres` \\| `memory` |\n")
CONFIG_SOURCE = ("fn env_or(key: &str, default: &str) -> String {\n    std::env::var(key).unwrap_or_else(|_| default.to_string())\n}\n\n"
                 "pub fn from_env() -> Result<(), String> {\n    let store = match env_or(\"ACME_STORE\", \"memory\").as_str() {\n"
                 "        \"postgres\" | \"memory\" => 1,\n        _ => return Err(\"bad\".into()),\n    };\n"
                 "    let addr = env_or(\"ACME_ADDR\", \"0.0.0.0:8080\");\n    Ok(())\n}\n")
PROFILE_SOURCE = "pub struct Limits;\n"
CARGO = "[workspace]\n[workspace.package]\nversion = \"1.5.0\"\nrust-version = \"1.85\"\n"


def tree(readme=README, config=CONFIG_SOURCE, extra=None):
    files = {".git/HEAD": COMMIT + "\n", MANIFEST: CARGO, DOC: readme, CONFIG: config, PROFILE: PROFILE_SOURCE}
    files.update(extra or {})
    return files


c = CaseFile("N8", "hooks.facts.claimSources", skip="Quarantined (owner Claude3; expires at the Phase 6C migration of N8): the positive control and three scenarios change outcome between runs and with machine load, consistent with open finding ed43 6 (uniqueness from a time-bounded source discovery), so the case cannot give a stable verdict yet.", header="""# N8 claim sources. Findings from target-codex2/reviews/N8-ed43ec55.md (1-9),
# N8-af2ee232.md (1-5) and N8-32da9164.md (1-10), which re-review the same blockers.
# Not representable as a dispatcher scenario:
# - ed43 7, af2e 2, 32da 7 (a directory replaced during the listing): timing.
# - ed43 9, af2e 5, 32da 9 (work and cancellation bounds): timing.""")
c.add("N8-control-false-default-with-source", RED + " control", PROMPT, tree(), [read(DOC, README)],
      required("Fact check", "ACME_STORE", "source `memory`"))
decoy = ("fn metric(name: &str, default: &str) -> String {\n    let _ = std::env::var(\"TELEMETRY_ON\");\n    let _ = name;\n"
         "    default.to_owned()\n}\n\npub fn from_env() {\n    let store = metric(\"ACME_STORE\", \"memory\");\n    let _ = store;\n}\n")
c.add("N8-ed43-1-unrelated-helper-is-not-a-loader", RED + " 1", PROMPT, tree(config=decoy), [read(DOC, README)],
      forbidden("source `memory`"))
commented = "/*\n" + CONFIG_SOURCE + "*/\n"
c.add("N8-ed43-1-commented-loader-is-inert", RED + " 1", PROMPT, tree(config=commented), [read(DOC, README)],
      forbidden("source `memory`"))
profile_config = CONFIG_SOURCE.replace("    Ok(())\n}\n", "    Ok(())\n}\n\nfn limits() {\n    let d = chosen::Limits::DEFAULT_PROFILE;\n"
                                       "    let b = number(\"ACME_CPU_SECS\", d.cpu_seconds);\n}\n")
profiles = ("pub mod other {\n    impl Limits {\n        pub const DEFAULT_PROFILE: Self = Self { cpu_seconds: 99 };\n    }\n}\n\n"
            "pub mod chosen {\n    impl Limits\n    {\n        pub const DEFAULT_PROFILE: Self = Self { cpu_seconds: 10 };\n    }\n}\n")
profile_readme = README + "| `ACME_CPU_SECS` | 10 | limit |\n"
c.add("N8-ed43-2-profile-from-another-module", RED + " 2", PROMPT,
      tree(readme=profile_readme, config=profile_config, extra={PROFILE: profiles}), [read(DOC, profile_readme)],
      forbidden("source `99`"))
fenced = README + "\nExample from an older layout:\n\n````text\n```\n| `ACME_STORE` | `sqlite` | old |\n````\n"
c.add("N8-ed43-3-fenced-example-is-not-a-claim", RED + " 3", PROMPT, tree(readme=fenced), [read(DOC, fenced)],
      forbidden("documented `sqlite`"))
historical = README + "\n## 1.0.0\n\n### Settings\n\n| Var | Default | Purpose |\n|---|---|---|\n| `ACME_STORE` | `sqlite` | old |\n"
c.add("N8-ed43-3-historical-section-is-not-current", RED + " 3", PROMPT, tree(readme=historical), [read(DOC, historical)],
      forbidden("documented `sqlite`"))
nested = {"app/src/app/Cargo.toml": "[package]\nname = \"app\"\nversion = \"1.4.0\"\n"}
c.add("N8-ed43-4-no-inheritance-without-a-declaration", RED + " 4", PROMPT, tree(extra=nested), [read(DOC, README)],
      forbidden("required Rust"))
unstable = README.replace("The contract is stable; unset-but-required vars fail closed at startup:",
                          "The policy is unstable and does not fail closed:")
c.add("N8-ed43-5-negated-qualifier-keeps-its-polarity", RED + " 5", PROMPT, tree(readme=unstable), [read(DOC, unstable)],
      forbidden("fail closed"))
example = CONFIG_SOURCE.replace("    Ok(())\n}\n", "    let _ = \"example: ACME_STORE=postgres requires ACME_DATABASE_URL\";\n    Ok(())\n}\n")
c.add("N8-ed43-5-example-string-is-not-a-condition", RED + " 5", PROMPT, tree(config=example), [read(DOC, README)],
      forbidden("ACME_DATABASE_URL"))
big = "// " + "x" * 600000 + "\nfn other() {\n    let _ = env_or(\"ACME_STORE\", \"sqlite\");\n}\n"
c.add("N8-ed43-6-oversized-second-loader-is-not-unique", RED + " 6", PROMPT,
      tree(extra={"app/src/app/src/legacy.rs": big}), [read(DOC, README)], forbidden("source `memory`"))
secret_config = CONFIG_SOURCE.replace("\"memory\").as_str()", "\"sk_live_CANARY123abcdefghij\").as_str()")
c.add("N8-ed43-8-credential-value-never-rendered", RED + " 8", PROMPT, tree(config=secret_config), [read(DOC, README)],
      forbidden("sk_live"))
c.add("N8-ed43-8-credential-path-never-rendered", RED + " 8", PROMPT,
      tree(config="", extra={"app/src/ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789/config.rs": CONFIG_SOURCE}),
      [read(DOC, README)], forbidden("ghp_"))
example_table = README.replace("| Var | Default | Purpose |", "| Variable | Example deployment | Notes |") \
    .replace("| `ACME_STORE` | `postgres` |", "| `ACME_STORE` | `postgres` |")
c.add("N8-32da-10-table-position-is-not-a-default", R32 + " 10", PROMPT, tree(readme=example_table),
      [read(DOC, example_table)], forbidden("documented `postgres`"))
c.write()

# Restructure the code to make change safer

This file assesses what has been hard to change in AIRK, and proposes a staged reorganization that keeps every feature and behaviour while making future change and testing cheaper and less risky. It is proposed for after the 1.9 release. None of it is done for 1.9, and the owner must approve each step before work starts.

Statements marked **Observed** were measured in the repository at commit `978e1cbee` on `onnx/integrate`, from `git log`, the Cargo manifests, [`scripts/dev/boundary-exceptions.json`](../../scripts/dev/boundary-exceptions.json) and the campaign records. Line counts come from `wc -l` over tracked files and include tests. Sizes in the plan are my estimates from reading the code, not measurements.

## Summary

- **Problem.** A small change in AIRK often touches many files in many layers, and several of those files are shared by every feature. Lists that must match the code are kept by hand and drift. Timing-dependent tests and hard-to-provision fixtures make "did anything regress?" slow to answer.
- **Proposal.** Ten small steps, in order of value against risk. The first five change tooling and tests only: generate the lists, stop every branch regenerating the same build outputs, check requests against the contract, add clock seams, and give fixtures one provisioning entry point. The last five move code: integration tests out of the executable's crate, unused dependencies out of manifests, cycles untangled inside their crates, one catalogue entry per operation, and status out of the ledger.
- **Rules kept.** Mechanical restructuring is separate from behaviour change. Code is untangled inside its owning crate before anything is extracted. Deletion needs evidence. Nothing here changes a wire shape, a digest input or a persisted format.
- **First step.** Generate the container input list, the VSIX module list and the bundle input lists from the import graph, keeping today's closure checks. This alone would have prevented the last two packaging failures of 1.9: a module missing from the VSIX list, and 21 files missing from the container list.

## What has been hard to change

### 1. Shared files that every feature edits

**Observed.** Commits that touched each file between 1 and 11 December 2026, merges excluded:

| File | Commits | Why everything touches it |
| --- | ---: | --- |
| The Workbench ledger (at its path before and after the 8 December documentation move) | about 590 | Every seat appends its record to one file |
| `crates/airk-cli/admin-assets/manifest.json` and `index.html` | 150 each | The sealed browser bundle is a committed build output with hashed file names. Every UI change regenerates it. |
| `crates/airk-cli/tests/combined_reads.rs` | 107 | One 13,369-line integration test root, with 13,608 more lines in 21 child files |
| `crates/airk-mcp/src/help/content.json` | 104 | Help content emitted from Rust and committed |
| `packages/ui/generated/help-manifest.json` | 103 | Derived from that content, and committed too |
| `packages/contracts-gen/i3.ts`, `i3.schema.json` and `packages/vscode/src/generated/i3.d.ts` | 50 each | Three committed projections of one Rust contract |
| `crates/airk-service/src/service_runtime.rs` | 56 | Service composition |
| `crates/airkctl/src/cli.rs` | 53 | The whole command tree in one 3,992-line file |
| `fixtures/split/workbench_help/coverage.json` | 42 | A hand-kept map from Help to the product surface |
| `Dockerfile`, `scripts/package-extension.py` | 31 and 30 | Hand-kept input and module lists |

The cost shows in the records. [The final-days record](../history/campaigns/workbench-v2/release-1-9-final-days.md) reports "several merge conflicts in shared files", ledger conflicts resolved by keeping both sides and diffing against each parent, and sealed assets "regenerated once, after all surfaces landed". [Decision 50](../campaigns/workbench-v2/decisions.md) had to name one seat as the sole lander.

### 2. Hand-kept lists that drift

**Observed.** Each list below is a deliberate closure check: the build refuses anything that is not listed. That protects packaging. The problem is that a person writes the list while the truth is the import graph.

| List | Where | Guards | Drift on record |
| --- | --- | --- | --- |
| VSIX module list | `MODULES` in `scripts/package-extension.py`, 83 entries | Which compiled modules ship in the extension | Missing modules added on 14 October (`3e5d41ddf`), 24 November (`7106c36bf`), 2 December (`7e6887143`), 10 December (`7e4d2c16e`) and 11 December (`7f45e0c96`) |
| Bundle input lists | `HELP_INPUTS` and `EDITOR_INPUTS` in `packages/vscode/scripts/build-explorer.cjs` | Which sources may enter each webview bundle | Missing modules admitted on 10 December (`50e90e229`) |
| Container input list | `scripts/container-inputs.json`, 405 files and 5 trees | The exact inputs of the container build | On 5 December the ledger records that "The Docker input lists omit Admin imports" and that "Those defects predate the gte input additions." Missing inputs were admitted on 6 and 7 December (`739d1a2fa`, `bb3c23cde`). At this commit `scripts.tests.test_container_inputs` fails with 21 files missing. A later commit, `7d558e77e`, added them by hand: 21 lines in the list and 21 in the `Dockerfile`. |
| Help coverage map | `fixtures/split/workbench_help/coverage.json` | That Help covers the committed surface | 42 commits in 11 days. The repository check reports 4 mappings still pending. |
| Test selections | The Nextest default filter, and the per-batch selections in decision 50 | Which tests a routine run executes | Decision 50 records that the default filter "had hidden two stale kernel layout tests", that focused selections "let three stale `airk-core` tests land unnoticed", and that a chosen subset "left out `test_runtime_staging`" |

The container list is the clearest case. Its own test already computes the right answer: the failure message names all 21 missing files. The knowledge exists in code. Only the list is manual. On 11 December the packaging fixture took this step: `4456ed1c7` builds it "from the stage roster".

### 3. One change, many layers

**Observed.** Two ordinary changes from the 1.9 campaign:

| Change | Commit | Files | Crates | Packages |
| --- | --- | ---: | ---: | ---: |
| One opt-in flag on an existing read (watch state, decision 66) | `b98d94a95` | 21 | 8 | 3 |
| Saving a decision against live evidence (decisions 57 and 58) | `100cf90d4` | 69 | 7 | 4 |

A field that crosses the product passes through a Rust type, its schema, generated TypeScript in two places, each transport's adapter, fixtures, Help content, the Help manifest, the command reference and the sealed browser bundle. The rule behind this is sound: "CLI/session, Admin, Workbench and MCP reads must use one canonical implementation" (`AGENTS.md`). The handler is canonical. The work around it is repeated by hand for each surface.

### 4. Broad crates and modules

**Observed.** The 19 crates hold about 807,000 lines of Rust.

| Finding | Evidence |
| --- | --- |
| The executable's crate is the product's integration test suite. | `airk-cli` is described as "the `airksvc` executable entry and role admission". It has 3,909 lines of source and 65,013 lines of tests, covering combined reads, MCP, tools, the service runtime and more. It depends on 16 of the other 18 crates, so a change almost anywhere rebuilds those tests. |
| The contracts crate holds agent behaviour. | `airk-core` is described as shared types and "pure validators". Its `agent_assist` module is 17,919 of the crate's 66,618 source lines, including a 5,443-line `prompt.rs`. |
| Whole crates are one dependency cycle. | The boundary baseline records a cycle of 19 top-level modules in `airk-store`, 38 in `airk-ingest`, and 18 in `airk-core` that joins catalog, combined-read, native-read, service and HTTP modules. |
| Extracted crates kept the old crate's dependencies. | `airk-endpoint`'s manifest calls it "the endpoint part of the former airk-cli crate". It declares `airk-kernel`, `airk-mcp` and `airk-retrieval`. Its sources name none of them: the kernel and retrieval entries only forward a feature, and `airk-mcp` is not used at all. The allowed-edge list was "seeded from the edges present when the gate was introduced", so the gate preserves these edges instead of questioning them. |
| A foundation crate depends upward. | `airk-host` is described as shared host-facing adapters. It holds a `Kernel` value, scoped-read authority types and MCP read-attempt types. |
| A build input lives in another crate's folder. | `crates/airk-https/build.rs` embeds the browser bundle from `../airk-cli/admin-assets`. |
| Single files carry a subsystem. | `airk-kernel/src/workbench.rs` (4,555 lines), `airk-supervisor/src/project_supervisor.rs` (4,097), `airk-frontend/src/project_client.rs` (3,221) |

The `airk` client is the counter-example that shows a narrow boundary can hold. It may depend only on `airk-core`, `airk-process` and `airk-ipc` (decision 19), and a check enforces it.

### 5. Tests that are hard to make deterministic

**Observed:**

- The [known issues](../campaigns/workbench-v2/known-issues.md) list 15 Windows native test rows, most caused by a deadline, a poll or load from other tests. [ui-known-issues.md](ui-known-issues.md) adds two "timing-sensitive tests to watch".
- The owning teams' own next steps name the missing seam: "Add a controlled verification clock to the parity fixture", and "Require the publisher to accept an admission token" for the one test clock that exists (`crates/airk-kernel/src/agent_assist.rs`).
- Parity tests compare two live reads, so a deadline that falls differently makes equal code look unequal. Copilot also found route comparisons that "use one route as the expected result for another".
- About 20 browser DOM tests timed out when run in parallel with other UI tests, until parallelism was capped at two test files (`1b360b3aa`).
- 22 commit subjects in the history begin with "Wait".
- The final-days record: "Many hours of visible-window runs were spent on driver faults (timing waits, stdio framing, command palette focus, extension identity) rather than product defects."

`AGENTS.md` already states the cure: "Inject clocks/observers for portable decision tests; wait on events under deadlines, never fixed sleeps." The seams to do it are missing in the places listed.

### 6. Fixtures that are hard to provision

**Observed:**

- `CONTRIBUTING.md` names six environment variables a full native run may need, among them `AIRK_PRIVATE_CENSUS_BASE`, `AIRK_BUNDLED_MODEL_DIR` and `AIRK_TEST_GTE_PAYLOAD`, plus a file-descriptor limit on macOS.
- Five failures in the final validation "depend on the environment": Python provisioning and the length of a scratch path. ui-known-issues.md says they "need the provisioning documented, or checked by the tests themselves".
- Two safety near-misses came from fixtures. A test of agent connection "could have written Copilot hooks into the owner's real user configuration", and private fixtures were refused in a temporary folder that grants other accounts write access (final-days record).
- One seat's warm build directory reached 961 GB, 508 GB of it incremental compilation data ([current assignment](../campaigns/agent-current-work.md)).

### 7. Logic duplicated between hosts

**Observed:**

- Decision 13 makes the browser and VS Code interfaces separate implementations and accepts that "some presentation code may be duplicated". The terminal console is a third, in Rust.
- Shared helpers live inside page files. [cleanup.md](cleanup.md) found `searchBody` in an unreachable page's file, imported by seven live screens.
- A request built by hand in one host drifted from the Rust contract: VS Code Workbench "sent fields the service doesn't accept", the service refused, and a breadcrumb and a list failed ([UI fix inventory](../campaigns/workbench-v2/ui-fix-inventory.md)). The types are generated. The request construction is not checked against them at the boundary.
- Wording diverged between Rust and TypeScript: the console said "generation" where the graphical surfaces say "indexed version" (`fadf1f0d3`).
- A rewrite in one layer broke a contract in another: the Help rewrite "removed tool names that two contract tests require".

## Where the code departs from SOLID

| Principle | Departure (observed) | What fixes it (proposed) |
| --- | --- | --- |
| **Single responsibility.** A unit should have one reason to change. | `airk-cli` is both the executable entry and the home of 65,013 lines of product-wide tests. `airk-core` holds contracts and agent prompt logic. `SearchScreen.tsx` holds a page and the shared search request. The ledger holds receipts, decisions, status and reviews. | Step 6 moves the integration suites. Step 8 separates the `agent_assist` logic from the contract types inside `airk-core`. cleanup.md step 2 moves the shared request. Step 10 moves status to the task index. |
| **Open/closed.** Adding something should not require editing closed lists elsewhere. | Adding a module means editing up to three lists. Adding a Help topic means editing the coverage map. Adding a read field means editing every transport by hand. | Step 1 generates the lists. Step 9 gives each operation one catalogue entry from which the per-surface pieces are generated or checked. |
| **Liskov substitution.** One implementation should be usable in place of another behind the same contract. | Transports are meant to carry the same canonical result, yet a resident-project refusal carries its explanation to MCP agents while VS Code, Admin and the command line "show the bare `project_capacity_busy` code". Test fixtures stood in for the service but accepted fields the real service refuses, and completed at once where the real service passes through states. Two agent adapters could not honour the permission modes the adapter interface assumed (decision 80). | Step 3 checks every host's requests against the generated schema, and replays Rust-emitted cases through each transport. Step 4's seams let a fixture produce the intermediate states. Capability differences stay explicit refusals, as decision 80 made them. |
| **Interface segregation.** A client should not depend on what it does not use. | Extracted crates declare dependencies they don't use (`airk-endpoint` and `airk-mcp`). Webview bundles pull whole Admin modules through allow-lists. A read-only client of status links the same broad crates as a writer. | Step 7 removes unused edges with compile evidence and shrinks the allowed-edge list. Step 8 narrows what modules expose. |
| **Dependency inversion.** Policy should not depend on detail, and both should depend on abstractions. | `airk-host`, a foundation, holds kernel and MCP types. Deadline logic reads the wall clock directly, so tests depend on real time and real processes. `airk-https` builds from a path inside another crate. | Step 4 introduces clock and observer ports owned by the crate that needs them. Step 8 moves kernel-typed adapters to the crate that uses them or puts a trait in between. Step 2 gives the sealed assets an owner. |

## The proposal

### Principles

1. **Every feature and behaviour stays.** No step removes or changes product behaviour. Removals belong to separate, evidenced proposals such as cleanup.md.
2. **Mechanical and behavioural changes never share a commit.** A mechanical step is proven by unchanged test identities (`scripts/dev/test_identities.py`), exact bytes for digested and persisted formats, and parsed equality elsewhere, as the [validation matrix](../../CONTRIBUTING.md#agent-validation-matrix) requires for structural moves.
3. **Untangle inside the owning crate first.** Nothing is extracted to a new crate until its module is free of cycles in place. A new crate is the owner's decision (`AGENTS.md`).
4. **Delete only with evidence:** uncompiled, no caller after a clean compile and Clippy, or a reviewed compatibility row.
5. **Checks stay.** Generated lists keep their closure checks and their reviewed diffs. The boundary baseline only shrinks.
6. **No new `#[path]` mounts,** as `AGENTS.md` requires. Moving tests must not add any.

### Boundaries and single ownership

| Boundary | Today | Proposed end state |
| --- | --- | --- |
| Crate dependencies | An allowed-edge list seeded from what existed | The list states the intended direction from the architecture guide: clients and transports, then service and kernel, then ingest, store and retrieval, then core. Unused edges are removed with evidence. |
| Contracts | One Rust owner with generated TypeScript for I2, I3 and the Workbench shapes. Some projections are committed in more than one package. | One Rust owner, one committed projection per contract, and consumers that import it |
| Requests from TypeScript hosts | Built by hand in each host | One request builder per operation in the shared UI package, checked against the generated schema in tests |
| Words shown to users | Chosen separately in Rust and TypeScript | One catalogue of user-facing terms, emitted from one owner as Help content already is |
| Build outputs | Committed, and regenerated on every branch | Regenerated by the lander only, or built from source in the build. An owner decision: see question 2. |
| Lists that mirror the code | Written by hand, checked by tests | Generated from the import graph, checked by the same tests |
| Time and outside effects in tests | Wall clock and live processes | Ports for clock, deadline and observation, with a test-only implementation gated by an admission token |

### The steps

Each step ships alone. Each names how to verify that nothing regressed.

**Step 1. Generate the module and input lists.** Tooling only.

- Write one generator with `--check` and `--write`, following `scripts/dev/contract_types.py` and the boundary check's `--write-baseline`. It derives the container input list from the same analysis `test_container_inputs` already performs, and the VSIX module list and bundle inputs from the TypeScript import graph that the bundler's metafile already reports.
- Keep a small hand-written policy: which roots and external packages are allowed at all. A new file inside an allowed root needs no edit. A new root or package still needs a reviewed change.
- Verify: at the cut-over commit the generated lists equal the corrected hand lists byte for byte. The packaging and container tests are unchanged and pass. The built VSIX contains the same files with the same hashes.

**Step 2. Give committed build outputs one writer.** Process and tooling.

- A check refuses a topic branch that changes the sealed Admin assets, the Help manifest or the generated contract projections without the lander role. The lander regenerates them once per landing batch. This makes the practice 1.9 ended with into a rule.
- Then remove duplicate projections where two packages commit the same generated file.
- Verify: sealed asset bytes and manifest digests are identical before and after the process change. The repository check's generation checks still pass.

**Step 3. Check every host's requests against the contract.** Tests and a mechanical move.

- Do cleanup.md step 2: move the shared search request helpers into the shared UI package.
- Add a test per host that validates every request body it builds against the generated JSON schema, and a replay of Rust-emitted semantic cases through each transport.
- Verify: no request changes. The test fails on the two fields that 1.9 sent in error, when run against the commit before their fix.

**Step 4. Add clock and observer seams.** Refactoring without behaviour change in release builds.

- One seam at a time, inside the owning crate: saved-source verification in combined reads, the registry reply deadline, the job poll, the status observation window.
- The test-only clock is constructible only with a token that the full fixture admission path creates. This closes the known issue on the existing test clock.
- Convert the timing rows in the known issues one by one. A row is removed in the commit that makes its test deterministic. No retries and no wider limits.
- Verify: the test clock compiles only under the test-support feature, and a check confirms that release builds are made without it. Each converted test passes 20 consecutive runs under load, as one 1.9 flake fix was proven (`a4a414c00`).

**Step 5. One provisioning entry point for fixtures.** Tooling.

- A "test doctor" command that checks, and where safe prepares, everything a suite needs: private fixture base and its access policy, model caches, Python packages, path length, isolated agent homes, free disk against the recorded floors.
- A suite that lacks a provision fails with the doctor's message. It does not time out, and it is not skipped silently.
- Agent-home isolation becomes a shared fixture that fails closed, so no test can reach a real user configuration.
- Verify: the five environment-dependent failures of the final validation each produce a named, actionable message on an unprovisioned machine and pass on a provisioned one.

**Step 6. Move the integration suites out of the executable's crate.** Mechanical. Needs the owner's approval for a new crate, or the alternative below.

- Preferred: a test-only crate that owns the product-wide suites and their shared support code. `airk-cli` keeps the tests of its own entry and role admission.
- Alternative without a new crate: keep them in `airk-cli` and split the 13,369-line root into several test binaries by concern, removing `#[path]` mounts as files reach their canonical places.
- Verify: `test_identities.py` shows the same test identities and outcomes. The Nextest groups, the decision 50 selections and the CI selectors that name these binaries are updated in the same change. A selection that matches no test fails, as the rules already require.

**Step 7. Remove unused dependency edges.** Mechanical, with deletion evidence.

- For each crate, remove a declared AIRK dependency that no source uses, starting with `airk-endpoint` and `airk-mcp`. Keep feature-forwarding edges until the feature itself can move.
- Rewrite the allowed-edge list from "what existed" to "what the architecture intends", and record each remaining exception with its reason.
- Verify: clean compile and Clippy for every feature set the crate ships with, the boundary check, and the dependency table in the architecture guide regenerated.

**Step 8. Untangle the large cycles inside their crates.** Mechanical moves, one cycle at a time.

- `airk-core`: separate contract types from the logic that uses them, starting with `agent_assist`, so the 18-module cycle shrinks. Extraction to another crate is a later question.
- `airk-host`: move kernel-typed and MCP-typed adapters to the crate that uses them, or depend on a trait defined lower down.
- `airk-store` and `airk-ingest`: break the cycles along the lines their contracts already draw.
- Give the sealed Admin assets a folder owned by the crate that embeds them.
- Verify: the boundary baseline shrinks in the same change that untangles a module. Test identities are unchanged. Persisted and digested bytes are identical.

**Step 9. One catalogue entry per operation.** The largest step. Start with a pilot.

- `AGENTS.md` already allows it: "Registries may consolidate catalogs with one handler, authorization rule and conformance applicability per operation." Per-plane dispatch stays exhaustive.
- Each operation's entry names its handler, its authorization rule, the surfaces it applies to, its command, its Help topic and its request builder. The Help coverage map, the command map and the per-surface conformance list are generated from it or checked against it.
- Pilot on one read family, for example the scoped index read. Then measure again how many files a change like `b98d94a95` touches.
- Verify: generated coverage equals today's hand-kept map for the piloted operations. The parity selections pass unchanged.

**Step 10. Move status out of the ledger.** Process.

- Status, assignments and open items move to the task index proposed in [tasks.md](tasks.md). The ledger keeps receipts and decisions, written as one file per dated entry so that parallel branches don't collide.
- Verify: no ledger merge conflict in a campaign with several parallel seats.

### Order and size

| Step | Kind | Needs | Size (estimate) |
| --- | --- | --- | --- |
| 1. Generated lists | Tooling | Nothing | 2 to 3 days |
| 2. One writer for build outputs | Process, tooling | Nothing | 1 to 2 days |
| 3. Request conformance | Tests, mechanical move | cleanup.md step 2 | 3 to 5 days |
| 4. Clock and observer seams | Refactoring | Nothing; done one seam at a time | 1 to 2 days per seam |
| 5. Fixture doctor | Tooling | Nothing | 3 to 5 days |
| 6. Integration suites out of `airk-cli` | Mechanical | Owner decision on a new crate | 3 to 5 days |
| 7. Unused edges | Mechanical | Nothing | 2 to 4 days |
| 8. Cycles | Mechanical | Step 7 | Weeks, one cycle at a time |
| 9. Operation catalogue | Design, then mechanical | Steps 1 and 3; a pilot | Pilot 1 week; the rest by family |
| 10. Ledger and tasks | Process | [tasks.md](tasks.md) steps 1 and 2 | With that proposal |

Each estimate is for one implementer, with an independent review on top. Steps 1 to 5 can run beside feature work. Steps 6 to 8 are best done between campaigns, one at a time, because they move files that features edit.

## Alternatives considered

| Alternative | Assessment |
| --- | --- |
| A new crate layout designed up front, moved to in one campaign | The split of `airk-cli` into ten crates in 1.8.31 (12 and 13 November) shows the cost of moving code before untangling it: the extracted crates still carry the old dependency lists. A larger move would repeat that, and it breaks the rule of untangling in place first. Rejected. |
| Keep the lists manual and add more landing checks | This is decision 50's approach. It needed three additions in two days, on 6 and 7 December, and the 21-file miss still happened, because the check's trigger did not cover the changed files. It treats each miss after it occurs. |
| Remove the closure checks | They are why a stray file can't ship in the extension or the container. Keep the checks; generate their inputs. |
| Adopt a hermetic build system to track inputs | It would solve input tracking in general. It is a large tooling change for a problem the existing tests already compute an answer to. Not now. |
| One UI served to both hosts | Decided against in decision 13, after the Phase 0 webview probe. This proposal keeps two hosts and shrinks what they duplicate. |
| Leave timing tests and widen their limits | `AGENTS.md` forbids relaxing limits to pass. Seams are the allowed fix. |

## Risks

| Risk | Mitigation |
| --- | --- |
| A generated list hides a file that should not ship. | The policy of allowed roots stays hand-written and reviewed. The generated diff is still reviewed. The closure check still runs. |
| Moving tests silently drops some. | Test identities are compared before and after. A selection with zero tests fails. |
| A test seam leaks into a release build. | A compile-time test feature plus the admission token, and a check that release builds are made without the feature. |
| A mechanical move changes digested or persisted bytes. | Byte-for-byte comparison is part of each step's verification. No step may change a wire shape, digest input or persisted format. A step that would need to is stopped and raised as a contract decision. |
| Restructuring collides with feature work. | Steps 6 to 8 run between campaigns, one at a time, each landed by the single lander. |
| The catalogue of step 9 becomes a second source of truth. | The Rust handler and contract stay the owners. The catalogue references them, and generated outputs are checked against the code. |
| Effort is spent on structure without a gain. | Each step has a measure below. A step whose measure does not move is not repeated on the next area. |

## How success is measured

The repository's rule for structural metrics applies: they are reported, never gates (`CONTRIBUTING.md`, on `simplify_metrics.py`).

| Measure | Today (observed) | Expected direction |
| --- | --- | --- |
| Commits that repair a hand-kept list | In two months: five additions of missing modules to the VSIX list, one to the bundle input lists and two to the container list, with 21 more container inputs missing at this commit and added afterwards | None after step 1 |
| Commits touching the sealed Admin assets | 150 in 11 days | About one per landing batch after step 2 |
| Files touched by a one-field read change | 21 for `b98d94a95` | Measured again on a comparable change after step 9 |
| Module cycles in the boundary baseline | 19 modules in `airk-store`, 38 in `airk-ingest`, 18 in the largest `airk-core` cycle | Smaller after each part of step 8 |
| Timing rows in the known issues | 15 native rows and 2 watched tests | Fewer after each seam of step 4, with no retries added |
| Environment-dependent failures in a full local run | 5 in the final 1.9 validation | Named provisioning messages instead of failures after step 5 |
| Requests refused by the service for unknown fields | Two found by hand in the 1.9 control check | Caught by a test after step 3 |
| Crates rebuilt after a change to a leaf crate | Not measured. Cargo timing reports are already kept. | Reported before and after steps 6 and 7 |

## Open questions for the owner

1. **A crate for integration tests.** May step 6 add a test-only crate, or should the suites be split inside `airk-cli`?
2. **Sealed Admin assets.** Keep them committed with the lander as the only writer (the smaller change), or build them from source during the native build and stop committing them? The second needs Node at native build time and a review of every consumer, which I have not done.
3. **Order against cleanup.** Should [cleanup.md](cleanup.md) run first? Its step 2 is this proposal's step 3 in part.
4. **The operation catalogue.** Is step 9 wanted, given the rule that per-plane dispatch stays exhaustive? The pilot is designed to answer whether it reduces the files a change touches.
5. **When.** Should steps 1 to 5 run beside the next feature campaign, on one seat, and steps 6 to 8 wait for a gap between campaigns?
6. **Shared wording.** Should user-facing terms have one owner that both the Rust console and the TypeScript hosts consume, as Help content does?
7. **The ledger.** Is one file per dated entry acceptable for the ledger once status moves to tasks?

# Phase 0 native multi-index reads

Packet `WB-P0-NATIVE` · Base `3fd8f112d3b1cd09450bfbdd79aacdb3bf07c4bf` · Windows x64

**Phase 1A blocker.** The native combined-read path cannot deliver a qualified
multi-index `find_code` or `related_code` result on this base. The combined
frontend refuses both operations with more than one selected index before a
member read can run. The kernel composer can retain their replies as member
bodies when given them directly, but it has no projection for their evidence
or their local revision tokens.

## Owners and evidence

The [kernel combined-read contract](../../../../crates/airk-kernel/src/combined_reads/CONTRACT.md)
assigns composition to Kernel and native types to Core. The
[combined Project read contract](../../../product/interfaces/combined-reads.md) requires distinct
origins for colliding paths, complete native member results and explicit
coverage when a member cannot answer. The agent-assist contract defines
innermost folder resolution in A6, the two native reply shapes in A9 and A10,
and the typed unavailable-publication error in A11.
[Agent-assist contract](../../../../crates/airk-core/src/agent_assist/CONTRACT.md)

| Case | Evidence and result | Failing layer or owner |
| --- | --- | --- |
| Colliding `src/probe.rs` in distinct indexes | Integrated, passed. Both tools returned the definition under `src/probe.rs`, at line 1 for the outer index and line 2 for the inner index. Each preserved a distinct revision string equal to the token independently observed through that index's status. | Kernel agent-assist lookups and current publications. |
| Qualified colliding results | Integrated, failed for both tools. The composer returned `ranking: []` and `publication: null` for both member vector entries. The probes expected two definition pointers with distinct index/root identities, the same source-relative path and each index's token. | Kernel composer `records` omits `results` and `locations`; `publication` omits top-level `revision`. Native reads and contracts own this projection. |
| Selected third index with no publication | Integrated, passed for both tools at the composition boundary. Report mode marked the result partial, retained the two successful member bodies and kept the third member's complete `index_unavailable` error and null publication. Require mode returned `member_unavailable` with the third member's ID and `retryable: false`. | Kernel agent-assist and composer. Live native fan-out remains blocked at frontend dispatch. |
| Explicitly named index absent from the catalog | Inspected. Core's open scope resolver refuses the request as `scope_name_unknown`. Open service reads propagate the refusal before backend selection. This failure differs from a selected index that has no publication. | Core scope resolution and service open-read admission own the existing refusal. |
| Nested indexed root | Integrated, passed. Core's A6 resolver picked the inner root in both enumeration orders and returned `src` relative to it. Reads against that inner index carried `src/probe.rs` and its exact publication token. | Core folder resolver and Kernel agent-assist. Workbench scope binding is a separate 1A check. |
| Live multi-index dispatch and follow-up | Inspected. Both tools fall outside the frontend multi-member allowlist and take `originating_index_required` for a valid multi-index selection. The combined argument dispatcher has neither validation arm. The member source projection consumes the ordinary publication token shape and the reference inventory, which lack these two agent shapes. | Frontend combined-read admission and member source projection, with MCP's closed argument validation. |
| Transport and installed behavior | Unavailable in this packet. Evidence from in-process Kernel composition cannot establish equivalent live Workbench, CLI/session, Admin or MCP results. | Native reads and transport owners. |

[Kernel composer](../../../../crates/airk-kernel/src/combined_reads.rs) ·
Frontend combined dispatcher (`git show 816ca8cba:crates/airk-frontend/src/combined_frontend.rs`) ·
MCP argument dispatcher (`git show 816ca8cba:crates/airk-mcp/src/combined.rs`) ·
[Open service reads](../../../../crates/airk-service/src/service_runtime/open_reads.rs) ·
[Core named scope resolution](../../../../crates/airk-core/src/agent_scope.rs) ·
[Core folder resolver](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-core/src/agent_assist/locate.rs)

Existing kernel `agent_tools` coverage uses one published root at a time.
Combined kernel unit cases use generic evidence for collision, source alias,
member loss, count and byte allocation, and continuation. Those cases passed
in the scoped run (unit-tested). The inspected CLI
integration tests call single-index `find_code` and compare agent reads
through MCP and the CLI. The generic combined MCP test checks the
`find_code` catalog and combines other evidence. Those tests leave the two
agent result projections unexercised.
[Kernel agent tool tests](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-kernel/tests/agent_tools.rs) ·
[Kernel combined unit tests](../../../../crates/airk-kernel/src/combined_reads/tests.rs) ·
[CLI combined integration tests](../../../../crates/airk-cli/tests/combined_reads.rs) ·
[CLI MCP tests](../../../../crates/airk-cli/tests/mcp.rs) ·
MCP combined tests (`git show 816ca8cba:crates/airk-mcp/src/remote/combined_tests.rs`)

## Proposed Phase 1A contract

- **Root identity and selection.** Capture the admitted index/root roster and
  scope revision before dispatch. Resolve a physical folder using canonical
  separator-aware containment and the deepest eligible source. Preserve both
  explicitly selected indexes for name and change queries. For an ambiguous
  relative target or follow-up, require a qualified origin. Keep the
  conversation's scope and intended write folder bound to the captured
  selection when the active file changes.
- **Locator and revision.** Extend the native projection using typed agent
  records and the existing combined owner. Bind each returned location to
  `index_id`, `source_root_id`, slash-separated `source_relative_path`,
  range and the exact indexed revision. Verify the registered source
  projection against the member's authority and publication before issuing
  origins. Keep related targets, tests and supporting locations attributable
  to their member. Retain the indexed locator when live confirmation moves a
  location and expose its live range and status. An edge's fact status and a
  trace's order are scoped to the member that produced them.
- **Coverage and missing roots.** Give each requested member a disposition
  with coverage and a cutoff or failure reason where applicable. Distinguish
  a successful no-match, an unindexed path, a selected index without a
  publication, skipped work, and an invalid selector. Keep available results
  in report mode and a typed failure in require mode. Preserve the selection
  refusal for unknown or unauthorized IDs and disclose only details the
  caller is permitted to see.
- **Budgets.** Apply one parent deadline and bounded per-member work,
  location counts, serialized bytes and live source checking. Carry existing
  per-tool ceilings into the allocations and report the effective limits and
  cutoff. Count admitted evidence and provenance bytes on their actual paths
  through composition and delivery.
- **Continuation.** Report that continuation is unavailable when an agent
  reply reaches its cut and supplies no resumable cursor. If 1A adds
  pagination, bind continuation to the immutable normalized request, selected
  identities and revisions, remaining bounds and each member's position.
  Refuse stale or mismatched cursors. Keep failed and unqueried members
  explicit across pages.

## Validation and handoff

Files changed are `crates/airk-kernel/tests/agent_tools.rs` and this report.
The test supplies fixture index and source IDs directly at the composer
boundary. Both indexed bodies and the unavailable-publication error come
from the real Kernel calls. The two forward acceptance probes are opt-in
while the base lacks their expected projection.

Execution used the interactive Windows account `TYAI\tdotn` with effective
and default-owner SID `S-1-5-21-3678370870-3858642417-826968105-1002`, also
observed for Explorer in session 1. The checked owner probe was written to
`temp/wb-p0-native-owner-probe.txt`. AIRK MCP was unavailable in this
session. Commands ran from the worker worktree using pinned Rust 1.98.0 and
Nextest 0.9.148. Cargo used `target/`, `CARGO_INCREMENTAL=1`, four build
jobs and offline mode. Temporary fixture and tool outputs used
`temp/wb-p0-native-runtime/`.

| Command | Result |
| --- | --- |
| `python scripts/dev-check.py -p airk-kernel --offline --target-dir target` | Exit 1 in 33.64 s during its `cargo fmt --all -- --check`. The base has formatting differences outside this diff, including in `crates/airk-cli/tests/common/http.rs`. |
| `rustfmt --check --edition 2024 crates/airk-kernel/tests/agent_tools.rs` | Passed in 0.10 s on the final fixture using the pinned Rust toolchain. |
| `python scripts/dev-check.py -p airk-kernel --offline --target-dir target --skip-fmt` | Passed in 114.82 s on the cold target and 2.70 s after the fixture edit. The helper ran `cargo clippy --locked --all-targets --timings --offline -p airk-kernel --no-default-features -- -D warnings`. |
| `cargo nextest run --offline --profile ci -p airk-kernel --no-default-features --lib --test agent_tools --locked --timings -E 'binary(agent_tools) \| test(combined_reads::tests::)' --no-tests fail` | Exit 0 in 132.41 s including compilation. 42 passed (33 composer unit cases and 9 agent integration cases), 508 skipped. Run `f0776b86-131a-4245-bf27-f9c00790a07f`. |
| `cargo nextest run --offline --profile ci -p airk-kernel --no-default-features --lib --test agent_tools --locked --timings -E 'test(multi_index_agent_reads_qualify_)' --run-ignored only --no-tests fail` | Exit 100 in 2.07 s. Both acceptance probes failed on the empty ranking and reported both null publications. 548 skipped. Run `11a5107e-fe6e-475e-a2ec-c91aced0cc38`. |
| `pwsh -NoProfile -File scripts/check-repo.ps1` | Exit 1 in 3.12 s on the second run, at the existing `../codex-analysis/` link in `docs/history/campaigns/bearing/FAILURE.md`. The Phase 0 documentation owner has this repair. |
| `git diff --check` and relative report link check | Passed. All 14 report links resolved. |

The tested file's working-tree SHA-256 was
`571ac2711084ad1653a28df2edfdc2dc5d6e0dc6a1a791921ae748d63832784f`.
The checked target and temporary-output audit covered 7,956 entries
after the final run. The worktree retains a warm `target/` of
5,365,372,194 bytes. The runtime temporary directory is empty and
the retained probe and logs under temp total 13,753 bytes. Windows reported 1,972,525,146,112 free bytes after the audit. Clippy
and Nextest timing receipts are in `target/cargo-timings/` with UTC
timestamps `20261202T062942405Z`, `20261202T063349259Z`,
`20261202T063404894Z` and `20261202T063657818Z`. The ordinary JUnit
and acceptance failure log are in `temp/wb-p0-native-regular-junit.xml`
and `temp/wb-p0-native-probes.log`.

The next executable action for 1A is to review the contract deltas, then
add closed dispatch and typed publication/location projection for these
two operations. Run the acceptance probes without ignores once the
projection exists and exercise both tools through the real service routes,
including the missing-member and nested-root cases.

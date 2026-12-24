# Indexed call candidates and temporary read retries

> **Archived page.** It describes AIRK 1.4 to 1.8. For AIRK 1.10, read [the architecture guide](../../../architecture/airk-architecture.md).

These are 1.4.0 development contracts for the default native clients. Final installed-platform qualification remains open in the [completion checklist](../../../history/service-implementation-checklist.md).

## Terminal method-name discovery

`airk_code_facts` accepts a case-sensitive terminal native call method name. For example, `name: "reclaim_objects", kind: "call"` finds the retained written targets `x.reclaim_objects` and `x.next().reclaim_objects`. Results keep the complete written name, source hash and original citation. Native calls carry `candidate: true` in rich, compact and minimal evidence; imported assertions keep their own producer basis. This is syntax matching, with no receiver/type/runtime resolution. Dynamic subscripts and unsupported generic target expressions do not acquire invented terminal names.

New captured inputs carry posting format one, and terminal-name memberships participate in the same authenticated map, journal, budgets and publication as artifact updates. Replacements and deletions retire memberships using the prior capture's format. An authenticated per-incarnation marker permits selective exact-name discovery when the complete incarnation uses the new postings. Older incarnations use bounded authenticated file/kind candidates until a fresh rebuild; missing terminal postings never establish absence in that fallback. The legacy capture encoding remains canonical and readable. Imported producer identifiers do not acquire native method aliases.

## Temporary publication rejection

Ordinary format-140 publication continues serving the coherent committed generation. If read admission is temporarily unavailable, MCP returns an error whose JSON body contains `status: "retry"`, `retryable: true`, a bounded `retry_after_ms` (currently 25), and `action: "repeat_same_request"`. The code is `selection_busy` or `publication_busy`. Retain the same explicit revision and other arguments when retrying; a superseded exact revision still expires normally. AIRK does not automatically replay an ambiguous exchange.

The 1.8.8 candidate retains the correction introduced on `5d8912b1...`:
genuine bounded quota-ledger
**read admission** uses the existing `selection_busy` hint with a **25 ms** delay.
Repeat only the identical read within its original deadline. Ledger mutations and
jobs are not replayed; job diagnostics retain `quota_ledger_busy`. Generic lookalike
text, permission failures and corruption do not acquire this hint.

Only confirmed selection-lock contention, genuine typed quota-ledger read admission, the typed current-index applying gate, and SQLite BUSY/LOCKED errors from read-only operations receive hints. Permissions, corruption, I/O failures, unsupported state and expired revisions remain distinct errors. Text resembling a busy error does not make an error retryable. A retry result contains no invented publication, `items`, source freshness or empty-success claim. Usage records the actual error result; failed reads do not advance status receipts.

Development tests exercise real SQLite read exclusion and a subsequent exact-token retry, classify SQLite error codes independently of their wording, and reject false retry hints for permissions/corruption/expired revisions. Existing Windows/Linux publication tests establish committed-reader behavior separately from this rejection path. Evidence from macOS execution and installed-editor acceptance remains part of final qualification.

October 23, 2026 development evidence: Windows/non-root Linux passed 24 MCP tests, nine real stdio tests and fourteen service process regressions. Windows passed 221 store unit tests; Linux passed 220. Core checks passed 48 unit tests plus ten location/mapping integrations. Five Linux code-graph tests include real Python/Rust/TypeScript dotted/chained calls, exact case, source updates and reopen; the new cross-language test also passed on Windows. Legacy/current posting-format tests verify exact candidates, canonical legacy encoding and safe membership retirement. A real exclusive SQLite fixture verifies the typed rejection and exact-token retry. Four Linux service-publication regressions passed independently. Windows all-feature/all-target workspace Clippy and sequential workspace documentation tests passed; Linux CLI all-target Clippy, formatting and whitespace checks passed. Python contracts passed 129 with four skips; repository checks passed. Extension tests from the preceding checkpoint passed 144 with six skips; this checkpoint changes no extension code.

The primary call-discovery Linux image is `7874db2be0909bbe585d97379594c5c5d88c8caeb94789f6040bf9a9064bb3e3`; the read-retry/native fixture is `2daff64ae66b634f12a7c641e56e26428c87d8d685317ee22251b64ce47b65fc`. Final candidate-label, 510-byte initialize guidance, store, MCP, CLI parity and Clippy review used `ce8c440a4c28907ed210ae268f45953f86fc09b9eb7d549364b0b68293eb5d28`. These are local development fixtures. macOS execution and installed-editor acceptance remain unqualified; no VSIX was built.

Physical compression repacks now retain the authenticated capture’s prior posting format. The writer rejects a format change during physical-only maintenance, so a repack cannot create phantom terminal-name memberships that would break later replacement or deletion. A regression compresses a legacy capture, checks exact source bytes and completes deletion afterward; ordinary read APIs continue projecting the same artifact.

The 1.8.14 adoption path separately preserves archived artifacts marked `LegacySavedOrigin`. Kernel repacking leaves those retained bytes unchanged and reports them in `RepackReport.skipped_legacy`, distinct from `skipped_large`. It does not reinterpret historical extraction as a current semantic payload. This report belongs to the native Kernel API; it does not add a CLI, MCP or Workbench repack command.

Repack review evidence, October 23, 2026: the new legacy-format compression/deletion regression and all eight Agent Lean/repack integrations passed on Windows and non-root Linux. Linux also passed 24 MCP tests. Windows all-feature workspace Clippy, Linux CLI all-target Clippy, formatting, UTF-8 and whitespace checks passed. The isolated Linux image is `9898d86a662ab4e32115c64fc8a3c551ca8edbee1f7206a5a25f64cc609d783f`.

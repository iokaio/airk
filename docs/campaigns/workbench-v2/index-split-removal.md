# Index split removal (decision 85)

Inventory for removing the **index split** feature (one index's sources moved into
a new destination index). Branch `prep/remove-index-split`, base `e2900939b`
(`tylerje/wb-integ`), rebased on 7 December 2026 onto `aac104db6`, which carries
decision 85 (`53137e1c4`). Status: **approved and removed.** The coordinator
approved the inventory with D1, D2 and D3 as recommended. Commits: inventory
`65c1b7ff6`; native owners with D1 and D2 `c7191ed4c` (the funding module was
typed on the removed split types, so the two removals are one commit and every
commit builds); Admin and VS Code surfaces `0960cde35`; fixes `c2ada9bc9` and
`4cdc516f8`; docs, CONTRACTs and Help `134e73c1d`; typed old-format refusal
`ae73f3802`; then this record.

"Split" also names the airk/airksvc process split (plan `docs/split/`, fixture
directory `fixtures/split/`, `split step …`/`split G…` comments, `SplitExtension`
in the VS Code composition root, `viewMessageSplit.test.ts`, `runtime_pair/split_tests.rs`,
`catalog_upgrade/split_pair_tests.rs`, `runtime_metadata/split_build.rs`,
`SplitRuntimeMetadata`, `scripts/dev/split_*.py`, `scripts/split_receipts.py`) and the
crate split (`docs/history/campaigns/simplify/airk-cli-split*.md`). None of those are touched.

Evidence rule: every row is owned by index split. "Callers" means callers outside
the index split owners listed here, found by `git grep` at `e2900939b`. Each
deletion is confirmed afterward by a warnings-denied Clippy build with no remaining
caller (CLAUDE.md "Delete code only with evidence").

## 1. Surfaces (one row per surface the coordinator listed)

| Surface | Found | Action |
|---|---|---|
| Admin web | `packages/admin/src/indexLibrary.tsx` `SplitPanel`/`SplitApply` (index detail split controls, l.1627–2000); `operations.ts` 7 `catalogSplit*` ops; `preparedMutations.ts` split rows; `api.ts` `catalog_split_apply_outcome_unknown` and `catalog.split_recover` receipt handling; bundled `crates/airk-cli/admin-assets/app.*.js` | Remove; rebuild assets with `scripts/build-admin-assets.py` |
| Workbench web (`packages/ui`) | No split code. `packages/ui/generated/help-manifest.json` lists `explorerHelp/indexing-split.md` | Regenerated with Help |
| Workbench console (`airk workbench`) | None (`layout.rs` "split" is a pane width) | None |
| VS Code Explorer / panels / webviews | `indexingSplit.ts` (whole file); `indexingCatalogController.ts` split review/apply/status/recover (42 refs); `indexingCatalog.ts` `SplitReview`, `canReviewSplit`, `split*` view fields, `split_transfer` decision kind; `explorerWebview/libraryView.tsx` split views; `explorerWebview/indexing.tsx` `review_split`/`split_pending` labels and "Review splits…" text; `explorerControl.ts` `catalogSplitSourceState`/`catalogSplitStatus` bindings; `indexLibrary.ts` `split` library method; `explorerContracts.ts` `LIBRARY_METHODS` `'split'`; `serviceClient.ts` split calls (42); `serviceIntents.ts` split intents (19); `intentAcceptedEvidence.ts` split evidence (35); `management/contracts.ts` 7 ops + "split" in the Indexes description; `adminUiContract.ts`/`adminUiHost.ts` split op rows | Remove |
| VS Code commands, menus, context menus, package.json contributions, walkthroughs, settings, status texts | `package.json`/`package.nls.json`: none. No command or setting is split-specific | None |
| VS Code Help | `packages/vscode/src/explorerHelp/indexing-split.md` (whole file); `indexing-library.md` l.11/15 mention split | Delete topic; edit library text |
| I3 operations | `catalog.split_draft`, `split_source_state`, `split_apply`, `split_status`, `split_receipt`, `split_recover`, `split_recovery_receipt`; confirmation `split_original_index`; outcome `catalog_split_apply_outcome_unknown` | Remove rows from `fixtures/split/i3/admin_operations.json`, `native_outcomes.json` (3 recovery cases), `recovery_reviews.json`, regenerate via `admission_cases.py`; Rust: `airk-endpoint/src/admin_contract/mod.rs` (`SplitOriginalIndex`, recovery map, unknown-outcome code), `airk-https/src/admin_plane/{mod,mutations,confirm}.rs` (`split_owner`, recovery receipt, projection), CONTRACT.md rows |
| I2 | No split-only exit code or error line (`fixtures/split/i2/*` matches are process-split prose) | None |
| I1 / session relay | `CatalogSplitStatus` is a `session` relay row (VS Code library status read) | Remove the row and the expectation in `airkctl/src/cli/session/tests.rs:1335` |
| Native wire types | `airk-core/src/service.rs`: `ControlMethod::CatalogSplit{Draft,SourceState,Apply,Status,Receipt,Recover,RecoveryReceipt}`, matching `ControlResponse` variants, `CatalogOutcomeObservation::IndexSplit`; `airk-core/src/catalog_split.rs`, `catalog_split_draft.rs` (all types) | Remove |
| Generated schemas / TypeScript | `packages/contracts-gen/i3.schema.json`, `i3.ts`, `packages/vscode/src/generated/i3.d.ts` | Regenerate with the existing generator |
| MCP tools | None. No tool, help entry or instruction is split-specific (`scope_instructions.rs` match is unrelated text) | None |
| Error codes / refusal reasons | `catalog_split_apply_outcome_unknown`, `split_metadata_needs_attention`, `split_child_needs_attention`, `split_native_advance_needs_attention`, `split_already_complete`/`split_still_unknown`/`split_receipt_missing` cases, "split work requires …" and "active split owns this participant …" refusals | Remove with owners |
| CLI (`airk`, `rk`): commands, subcommands, flags, completions, CLI reference, usage/error text | None. No `airk`/`rk` command or flag is split-specific; `docs/cli-reference.md`, `cli_commands.json` and completions have no index-split entry | None (verified by grep) |
| Bundled Help (`docs.md`, `content.json`, manifest, Admin/VS Code Help views, agent_assist/airk_help catalog) | `crates/airk-mcp/src/help/docs.md:782` "set up, rename, split and retire"; mirrored in `content.json:7560` | Edit text, regenerate `content.json` and Help projections |
| Advice (combined reads) | `airk-core/src/combined_reads/recommendations.rs:139` `DifferentLifecycles` → action `review_split` with split wording; test rows `combined_reads/tests.rs:130`, `airk-cli/tests/combined_reads.rs:4450` | **Decision D3** |
| README files | Root `README.md`: only dated historical notices ("Advanced split source checkpoint", "split candidate") — history, kept. `packages/vscode/README.md`, `docs/ai/*`: none. `llms.txt`: not in repo. `site/index.html` (airk.ioka.io): none | None |
| User / reference docs | `docs/index-splitting.md` (whole file, user guide); `docs/README.md:242` row; `docs/product/setup/admin-pages.md:78` "split state"; `docs/campaigns/workbench-v2/management-parity.md` l.94/195/279, `help-plan.md:186`, `retirement.md` l.78/149, `phase0/surface-inventory.md` l.165, `design-recommendations.md:446` and mockup footnote `design/mockups/new-screens.json:666` | Delete guide and row; edit current docs to drop split. Phase 0 inventory and design originals are dated records: add a one-line removal note, not rewrite |
| CONTRACTs | `airk-core/src/catalog_split/CONTRACT.md`, `airk-store/.../catalog/split/CONTRACT.md` (whole files); `airk-https/src/admin_plane/CONTRACT.md` l.181/405/419; record-pruning, retention, quota funding and jobs CONTRACT text where it names split | Delete/edit |
| Integrated-suite plan and runbook | No split case found in `scripts/integrated-suite/*` or the Workbench suite docs; `scripts/check-runtime-upgrade.py:1905-1912` checks `existing_index_split_baseline` (`policy_contract >= 2`) on upgrade | Remove that receipt check |
| Release notes | `docs/releases/release-1.9.0.md` | Add removal note. Past notes (`release-1.8.8/1.8.9`) stay |
| Known issues | `docs/campaigns/workbench-v2/known-issues.md` l.44 (`split_semantic_ready…`), l.51 (`post_p14_completed_plain_shared_root…`), l.14 ("Split and retirement under heavy concurrent load") | Remove l.44, l.51; reword l.14 to retirement only |
| Nextest config | `.config/nextest.toml:49-60` `test(/^split::/)` overrides | Remove |
| Boundary exceptions | `scripts/dev/boundary-exceptions.json:413,426` (`combined_reads/split.rs` path mount) | Remove |

## 2. Native owners (Rust)

| Crate | File / item | Evidence of split-only use |
|---|---|---|
| airk-core | `catalog_split.rs` (1306), `catalog_split/grouping_tests.rs`, `catalog_split/CONTRACT.md`, `catalog_split_draft.rs` (190) | Types used only by the split owners below |
| airk-core | `source_policy/split.rs` + `split/tests.rs` (`SplitDestination`, `SplitPolicyPlan`); `PolicyChange::SplitTransfer`/`SplitRemainder` in `source_policy.rs`/`mutation.rs` | Only produced by split review; `catalog_source_change_control.rs:682` refuses `SplitRemainder` outside split |
| airk-core | `retention.rs:410` `SplitExtractionPolicyReference` | Only kernel/store split inheritance |
| airk-core | `service_configuration.rs` `ProjectConfiguration::SplitWork` | Only split jobs |
| airk-core | `service.rs` split `ControlMethod`/`ControlResponse` variants, `CatalogOutcomeObservation::IndexSplit` | §1 |
| airk-kernel | `split.rs` (206), `split_execution.rs` (109); `lib.rs` `split_authority`/`SplitKernelAuthority`/`with_split_job_access`/split evidence constraint; `extraction.rs` `split_retained_policy_reference`, `install_split_retained_policy` | Called only from supervisor split worker and catalog split control |
| airk-store | `service/registry/catalog/split.rs` (3466), `split/finalization.rs`, `split/grouping.rs`, `split/tests.rs`, `split/grouping/tests.rs`, `split/finalization/checkpoint_tests.rs`, `split/CONTRACT.md` | Split owner |
| airk-store | `catalog/service_catalog_setup_storage_split.rs` and `PreparedSplitStorage`/`prepare_split_storage`, `split`/`split_seal` fields in `service_catalog_setup_storage.rs` | Only split preparation |
| airk-store | `service/collection/split.rs` (1013), `collection/split/terminal.rs` (`SplitBuildPermit`, `split_access`), `retention_barrier.rs:196-246` split permit branch, `retention_inheritance.rs` (whole file) | Only split build permits |
| airk-store | `current/journal.rs` `reconcile_native_split_metadata`, `require_funded_split_scope`, `reconcile_plain_split_funding`, split settlement | Only split worker settlement |
| airk-store | `quota/funding.rs` + `funding/tests.rs` (operation funding, `split-allocations` dir) and its hooks in `quota.rs`, `quota/current.rs`, `quota/retired.rs`, `quota/setup.rs`, `quota/clean_break.rs`, `collection.rs`, `collection/purge.rs`, `service_data_scope_clean_break_replay_tests.rs` | `FundingRequest::for_split` is the only constructor → **Decision D2** |
| airk-store | `catalog/operations/fences.rs:561` `catalog_split_seal_pending_original`; `catalog/source_change.rs` split claim/validate/retirement hooks; `catalog/record_pruning.rs` finished-split pruning; `catalog/retirement_evidence.rs` active participant check; `checkpoint/receipts.rs` `catalog_split_final_*` classifier; `registry/jobs.rs` split eligibility, `RUN_WHILE_PAUSED` SplitWork clause and its test | Hooks into shared owners; the hook is removed, the owner stays |
| airk-store | `catalog.rs` `SPLIT_V2_SCHEMA`/`SPLIT_V3_SCHEMA`, `apply_split_v2_layout`, `apply_split_extraction_v3_layout`, `policy_layers` levels 2–3, `CatalogLayout::Schema12Policy2/3`, policy contract 4 marker; `service_catalog_split_v2.sql`, `service_catalog_split_extraction_v3.sql`; `catalog/policy.rs` split rows; `adopted_layout.rs` | Policy contracts 2–4 are installed only by an accepted split (genesis starts at 0, policy 1 is source policy) → **Decision D1** |
| airk-catalog-control | `catalog_split_control.rs` (1224) + `tests.rs`; `catalog_index_setup.rs` `review_split`/`split_format_request`/`prepare_split`; `catalog_source_change_control.rs` `split_cutover*`, active-split retirement refusal | Split owner |
| airk-service | `service_management.rs` `advance_split`, 7 dispatch rows, `split_native_advance_needs_attention`; `service_management/split_fixture.rs` | Split owner / test fixture |
| airk-supervisor | `project_worker_split.rs` + `project_worker_split/ignore_fixture.rs`; `project_worker.rs` split fence/observer branch (l.925-1020); `guarded_qualification_tests/split_tests.rs` | Split worker |
| airk-https / airk-endpoint | §1 I3 row | |

## 3. Tests removed (reason: feature removed by decision 85; removing commit recorded in `native-test-removals.md`)

- `airk-cli` `combined_reads`: `split.rs` (5 tests incl. `split_semantic_ready_destination_has_real_paid_vectors_and_complete_transports`, `split_actual_service_provider_cutover_retains_complete_rpc_cli_mcp_evidence`, `post_p14_completed_plain_shared_root_destination_retires_without_changing_original`), `split_metrics.rs` (helper). `deleted_source_recovery.rs` uses `split::pause_quiescent_original` and `stop_split_service`: those helpers move into `deleted_source_recovery.rs` (kept, not split-specific behavior).
- `airk-cli` `catalog_management`: `split_review_and_original_recovery_receipt` and `actions.rs` `split_and_recover`.
- `airk-store`: `catalog/split/tests.rs` (23), `grouping/tests.rs` (6), `finalization/checkpoint_tests.rs` (1), split rows in `quota/funding/tests.rs`, `quota/retired/tests.rs`, `jobs.rs` (`paused_native_control_matches_exact_sql_classification_for_all_split_purposes`), clean-break replay funding cases.
- `airk-catalog-control`: `catalog_split_control/tests.rs` (4). `airk-core`: `catalog_split/grouping_tests.rs` (1), `source_policy/split/tests.rs` (3). `airk-supervisor`: `split_tests.rs` (3). `airk-https`: split rows in `admin_plane/tests.rs`, `tests/preparation.rs`, `mutations/projection_tests.rs`.
- `airk-store` genesis schema-identity tests for `policy2*`/`policy3*` fixtures (D1).
- Admin: `test/catalogSourceJourney.mjs` `reviewSplit`/`recoverSplit`, `catalogJourney.mjs` split steps, split rows in `r04Outcomes.test.mjs`, `r17Preparation.test.mjs`.
- VS Code: `test/indexingSplit.test.ts` (20), `test/fixtures/split.ts`, split assertions in `explorerShell.test.ts` (`canReviewSplit`), `indexLibrary.test.ts`, `intentAcceptedEvidence.test.ts`.

## 4. Shared, kept

- Process split and its docs/fixtures (above); `fixtures/split/**` directory and all non-split rows.
- Source policy (policy contract 1), permanent exclusions, trim, retirement, index setup, catalog fences, record pruning (non-split kinds), checkpoint receipts, jobs, quota reservations, collection retention barrier — only their split hooks go.
- `docs/split/`, `docs/history/`, past release notes, `docs/research/*`, Bearing/arbiter records, `scripts/arbiter/research/**` sources, the root README's dated notices, ledgers and `docs/campaigns/workbench-v2/decisions.md`.

## 5. Decisions needed

- **D1 Persisted catalog layouts.** Policy contracts 2, 3 and 4 and their SQL tables (`index_split_*`) exist only for split. Recommendation: remove them. A catalog with `policy_contract >= 2` is an old format and is refused (clean break, no migration); `SUPPORTED_POLICY_CONTRACT` drops to 1; delete the 11 `policy2*`/`policy3*` airk-state-1 and airk-state-1-terminal fixtures and their genesis/terminal identity tests; update `scripts/dev/derive_terminal_registry_schema.py`/`s3_capture_schema.py` inputs. This changes the airk-state/1 accepted set, so it needs your recorded contract decision. Alternative: keep layouts 2–3 readable and the SQL files, remove only producers (leaves dead tables and readers).
- **D2 Operation funding.** `quota/funding.rs` and its hooks through quota, current, retired, clean break and journal are reachable only from split. Recommendation: remove with split in a separate commit after the Clippy evidence. Alternative: leave it dormant as a deferred follow-up (smaller diff, dead code remains).
- **D3 Advice.** `DifferentLifecycles` recommends `review_split`. Recommendation: keep the situation, change its action to `use_query_scope` with text "Use query filters or set up a separate index for the other group"; drop `review_split`/`split_pending` labels. This changes an `airk.recommendations/1` action value (no schema bump: one value disappears). Alternative: remove the situation.

## 6. Size

The estimate was about 20,000 Rust lines and 1,500 TypeScript lines across 11 crates and 3 packages. The actual commits and their counts are in section 7.

## 7. Outcome (6 December 2026)

**D1 condition.** A read-only SQLite check of the installed 1.8.220 catalog
(`%LOCALAPPDATA%\AIRK Service\state\service\service-1.4.sqlite3`, user version
13) found `policy_contract` 0 and no `index_split_*` table; its schema-11 backup
had none either. The munarium and airk-smoke `index.sqlite3` files have no split
table. Genesis writes contract 0, permanent exclusions write 1, and only the
accepted split transaction wrote 2, 3 or 4. D1 therefore proceeded:
`SUPPORTED_POLICY_CONTRACT` is 1, the policy-2/3 layouts and SQL are gone, and a
catalog recording a higher contract is refused as an old format.

**Fixtures.** Deleted: the six policy-2/3 retained captures in
`fixtures/schema/airk-state-1` and the five policy-2/3 terminal layouts. The
U105 description layer keeps its independent fixture: the retained
`fixtures/split/agents/registry-policy3-descriptions` capture now derives
`service-1.4.terminal-policy1-descriptions` without the split tables
(`scripts/dev/derive_terminal_registry_schema.py`).

**Kept and moved (shared owners).** `Collection::select_for_diagnostics` lived
in the split module but serves ordinary diagnostic reads; it moved to
`collection.rs` without its split branches. The quiescence helper
`pause_quiescent_original` moved to `combined_reads/retention.rs`. The two
anchored-replace tests moved to the setup-storage test modules because
retention migration still uses `replace_file_to`.

**Removed because nothing called them after the split owners left**
(warnings-denied Clippy reported them dead): `FileStore::duplicate_split_pin`,
`CleanBreakNamespaceOwner::namespace`, `Quota::verify_current_allowance`,
`extraction_policy_bytes_at`, `SetupDirectory::replace_file` (both platforms),
`Kernel::current_file_info`, `CurrentGrant::require_release_authority` (empty
after funding), the catalog `MutationContext`, the
`terminal_operation_receipt` test re-export, Admin `parseCount`,
`parseJsonArray` and `short`, VS Code `MAX_ACCEPTED_INTENT_SLOTS` and the
library `operation` field, the `inherited_from` deny field (set only by split)
and the `notify` dev-dependency of `airk-cli`.

**Size (before the rebase).** Native owners: 161 files, 572 insertions,
36,597 deletions including the deleted fixtures; funding: 9 files, 4,432
deletions; surfaces: 37 files, 124 insertions, 1,372 deletions plus the
rebuilt Admin bundle.

**Typed refusal (review P1-1).** The policy marker is classified first, before
any schema, shape, migration or record processing. A catalog with policy
contract 2 or higher, or any `index_split_*` object, returns
`catalog::SplitCatalogRetired`, code `index_catalog_split_retired`, from every
open path and the catalog bootstrap, and nothing is written. Catalog opens
have no other typed newer-format refusal, so contracts above 4 get the same
code. The installer's runtime-contract check returns it for 2 to 4 and keeps
its existing typed `RuntimeContractUnsupported` above 4. The service returns
the code on every management reply, so the CLI, MCP, Admin and VS Code carry it
unchanged.

**Tests.** Each removed test, its reason and its removing commit are in
[native test removals](native-test-removals.md#decision-85--index-split-removed-6-december-2026).

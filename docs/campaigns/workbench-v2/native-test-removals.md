# Workbench native test removals

## Qwen build and release tooling

Decision 74 retired the hosted Qwen model lane and the Windows-only
provider payload it built. `test_windows_payload.py` covered the old
provider projection, static notice roster and workflow context.
`test_signing_transfer.py` exercised the signed executable projection and
assembly with separately restored vendor files. The current Windows
installer still uses the existing PE signing checks. The package and
release tests now exercise the built-in model catalog, install paths,
compiled model hashes and portable manifests.

## Answer progress heartbeats

Decision 72 retired Answer and Gather Context. Commit `bf9893113` removed the
MCP progress reporter, which emitted heartbeats only for Answer. The HTTP
regression `mcp_refuses_answer_and_completes_offered_read_with_progress_token`
checks that Answer returns `UNKNOWN_TOOL` and that a public `find_code` call
with a progress token returns the complete result without progress events.
[Workbench decisions](decisions.md)

The public `/mcp` Bridge admits six advertised names and dispatches
`find_code` to the backend entry `airk_find_code`. The test fixture echoes that
backend name. The operator JSON route `POST /api/v1/tools/airk_find_code`
accepts the native name directly through its own read session.
[MCP transport contract](../../../crates/airk-mcp/src/remote/CONTRACT.md)

## Plain storage

The kernel tests below exercised storage boundaries that the plain index no longer uses. Current regressions preserve the applicable refusal, publication, and source-custody checks.

| Removed test or expectation | Retired boundary | Current regression |
| --- | --- | --- |
| `real_diskann_reopens_appends_and_changes_one_record_without_copying_the_graph` | Appending and mutating the external DiskANN graph of the retired current store. | `current_reader_refuses_the_legacy_graph_store_without_modifying_it` checks the typed refusal and verifies that the legacy database and ownership bytes stay intact. |
| `captured_diskann_afterimages_recover_after_private_state_is_gone` | Replaying external graph afterimages and legacy private state. | `current_reader_refuses_the_legacy_graph_store_without_modifying_it` keeps the old-format refusal. Current SQLite evidence survives publication interruption in `coordinator_process_exit_preserves_committed_evidence_without_live_sources`. |
| `repack_preserves_evidence_and_is_idempotent_in_both_directions` | Rewriting per-file retained payloads between the old repack encodings. | `plain_repack_keeps_compressed_evidence_and_its_publication` checks committed SQLite compression, exact evidence, and the unchanged publication during repeated repack preparation. |
| `repack_recovers_twice_at_each_journal_boundary` | Reopening the retired repack journal at its crash stages. | `plain_repack_refuses_invalid_bounds_and_enters_no_legacy_journal_stage` checks a typed bounds refusal and the absence of a legacy journal stage. |
| `repack_crash_child` | Child process used only to stop the retired repack journal at its intermediate stages. | The current bounded repack path has no replay journal. The plain repack and SQLite process-exit regressions exercise the surviving boundaries. |
| `coordinator_process_exit_replays_captured_components_without_live_sources` | Captured component replay through the old prepared/applying journal. | `coordinator_process_exit_preserves_committed_evidence_without_live_sources` checks the prior and committed publication at SQLite process-exit boundaries with no live-source recovery. |
| `enrichment_started`, `enrichment_prepared`, and the phase-token order in `editor_semantic_batches_resume_after_reopen_and_preserve_scope_and_pause` | Observable stages of separate legacy preparation and replay. | The same test observes each plain `enrichment_committed` publication and checks its exact cumulative count of 32, 64, or 65 after pause and reopen. |

These changes correspond to `1664937de`, `733ee00e6` and `1c231380d`.

## Private native admission

The plain publication uses strict reads only. The format-bound native
checkpoint change in `7eba5dc1a` makes positive private admission for a
plain publication an obsolete expectation.

| Removed test | Retired assertion | Current regression |
| --- | --- | --- |
| `sealed_native_kernel_preserves_read_context_validators_file_info_search_and_relationships` | A sealed native owner admits relaxed read projections on the plain layout. | `ordinary_readers_refuse_private_ranges_and_keep_exact_strict_values` and `strict_selected_lines_match_chunked_values_and_exact_conditional_preimages` check refusal and literal strict evidence, locations and conditional bindings. |
| `sealed_native_rebuild_restores_strict_reads_after_private_damage` | A plain collection enters private admission and recovery after damage. | `automatic_verify_restores_missing_plain_fts_before_canonical_search` checks private admission refusal, strict read success and ordinary verification of damaged plain FTS evidence. |
| `fresh_physical_verify_retires_uncertain_owner_and_preserves_old_reader_revocation` | Positive private recovery and revocation of a reader on the plain format. | The strict verification test keeps the active plain repair and reader path. The private-owner recovery contract remains with the native owner for the supported predecessor format. |
| `untouched_windows_bind_and_retained_producer_layout_qualifies_native_boundary` | Positive Windows private admission through an ordinary retained legacy fixture. | `plain_native_owner_refuses_fast_path_and_preserves_strict_evidence` creates an active plain publication, expects the typed refusal and reads the same committed strict evidence. |
| `native_original_data_root_handle_blocks_owned_path_replacement` | The private admission path pins the original data root against replacement. | The active plain fixture expects the private-owner refusal before a native owner or private read is exposed. Existing relocation and reader exclusion regressions cover the active gates. |

The producer integration tests used to compare imported facts, relationships
and path selectors against an optional private projection. With `7eba5dc1a`
the plain import uses strict reads. The tests still verify the fixture's
facts, citations, removal and reopen behavior. They also check that this
publication cannot admit a private projection.

## Atomic genesis and source priority

`atomic_genesis_publishes_configuration_without_weakening_scope` and
`multi_root_plain_genesis_admits_whole_scope_and_refuses_unbound_roots`
exercise the first plain publication. An initialized empty publication has
its configuration already committed. The retired intermediate authenticated
head without configuration is outside this layout. Existing
`configuration_ahead_of_the_publication_is_pending_reconcile_not_refusal`
retains retry coverage for a deliberately advanced saved configuration.

Decision 72 commit `062c32d85` seeded `plain_genesis` with a scope row at
generation zero for
`authenticated_genesis_waits_for_configuration_without_weakening_scope` and
`genesis_multi_root_scope_with_configured_roots_is_pending`. The plain
bootstrap in `3f3baa75a` writes scope, collection configuration and the lexical
commit in the same batch. The service lifecycle from `227a80860` uses that
same bootstrap. Before the batch, there is no authenticated scope row. The
two atomic genesis tests above replace the seeding fixture and cover both
single-root and multi-root admission.

The source-priority check in `source_and_replacement_publish_without_helper_and_semantics_resume_in_bounded_turns`
requests a yield at `enrichment_committed`. The next batch observes the
request. The test requires exactly 32 committed items before the yield and
requires completion from retained work after the source has been moved.

## Retired current foundation

The engine in `d6fd72a77` and the base writer in `3f3baa75a` replaced the
`current.sqlite3` journal and external graph. These tests only built that
predecessor layout.

| Retired test | Plain-index coverage |
| --- | --- |
| `current_store_commits_verified_fts_with_graph_in_one_head` | `current_missing_fts_restore_publishes_once_and_preserves_pinned_readers` checks one atomic lexical repair publication with the committed vectors still readable. `direct_index_reports_one_lexical_write_for_one_semantic_file` verifies lexical evidence and completed semantics from the direct entry point. |
| `coordinator_admission_and_captured_source_failures_leave_the_head_unchanged` | `a_failed_batch_leaves_the_previous_publication_untouched` verifies atomic failure. `coordinator_process_exit_preserves_committed_evidence_without_live_sources` verifies the committed and interrupted captures. |
| `coordinator_reuses_shared_vectors_tombstones_and_resurrects_exact_ids` | `vectors_are_searchable_after_commit_and_shared_by_key` verifies canonical sharing. `exact_units_reuse_across_publications_and_moves_but_group_edits_recompute` verifies exact input identity across publications and renames. |
| `ready_recovery_releases_failed_prepare_allowance_only_after_lexical_verification` | The plain writer has no Prepared journal grant. `settlement_checks_all_live_children_before_cleanup_and_preserves_other_owners` and `process_exit_releases_reservations_and_cleans_only_owned_staging` exercise current quota custody and settlement. |
| `restart_verifies_captured_fts_before_replay_or_prepared_abort` | `detached_missing_fts_row_repair_is_atomic_and_preserves_snapshots` checks bound FTS repair and both snapshots. `snapshot_verify_rejects_missing_fts_rows` checks the physical Verify failure. |

## External embedding packs and full reindex

The plain writer in `3f3baa75a` replaced the external embedding-cache
publication with canonical vector keys in the index. The tests
`current_cache_manifest_is_authenticated_and_foreign_packs_are_not_adopted`
and `relocation_keeps_exact_graph_reuse_and_reclaims_unreferenced_cache_packs`
only qualified the retired cache. `vectors_are_searchable_after_commit_and_shared_by_key`
and `exact_units_reuse_across_publications_and_moves_but_group_edits_recompute`
exercise retained vector identity and reuse. Exact inputs under the same model
also reuse their vectors during a full reindex.

## Plain snapshots and source policy

`active_requests_exclude_update_relocation_and_removal_but_idle_kernels_do_not`
and `current_fact_reads_hold_publication_gate_until_request_release` expected
the retired current journal to exclude ordinary updates. The plain writer in
`3f3baa75a` keeps the committed snapshot readable across ordinary publication.
`active_requests_pin_evidence_and_exclude_relocation_and_removal`
and `current_fact_reads_keep_their_snapshot_across_ordinary_publication`
check that boundary. `restrictive_policy_cannot_succeed_with_a_snapshot_that_retains_denied_content`
covers the stronger exclusion required for source-policy removal.

## Retired bootstrap and transaction overlays

`interrupted_runtime_bootstrap_completes_before_any_source_scan`,
`completed_bootstrap_does_not_queue_recovery_on_every_reopen`,
`diagnostic_open_preserves_an_interrupted_applying_journal`, and
`managed_diagnostics_owner_opens_while_rollback_overlay_refuses_reads_and_writer`
qualified the retired bootstrap recipe, Applying journal, or rollback overlay.
The plain writer in `3f3baa75a` initializes its publication atomically.
`plain_bootstrap_reopens_and_refuses_a_malformed_retired_recipe_without_writes`
covers normal reopen and a malformed recipe beside committed data.
`retired_rollback_journal_requires_reset_and_preserves_files` covers a legacy
journal without replay. Both use the typed incompatible-format refusal.

## Plain payload and FTS integrity

The plain writer in `3f3baa75a` stores authenticated extraction and retained
source bytes in `payloads`. The retired external source and extraction object
checks in `retained_diagnostics_verify_both_inputs_without_live_sources_and_expire_pages`
now exercise absent rows and digest mismatch. Both return the same public
damage kind. The private diagnostic distinguishes the causes.

`warm_search_rejects_changed_postings_even_for_an_empty_result` and the
retired segment check in `missing_model_and_missing_persistent_generation_fail_explicitly`
are replaced by Verify checks on plain FTS5. Ordinary reads use pinned snapshots.
The vector test `warm_and_fresh_queries_reject_changed_authenticated_components`
checks current model files, authenticated payloads and the generation header.
The retired graph record and lexical-document blob have no plain counterpart.

Commit `185371c87` makes decoded or digest-confirmed payload corruption
typed damage. The recovery audit still preserves the ordinary Verify cursor
and receipt history, while both damage stores now record the confirmed
damage. A legacy projection audit keeps its original observation dates.
Restoring the payload bytes leaves the old incarnation ineligible for a
clean proof. The rebuilt incarnation can issue a clean proof while the
original source and old damage record remain intact.

## HTTPS retirement and endpoint publication

`an_old_https_installation_upgrades_to_plain_http_and_its_owned_ca_is_removed`
used to require the old port. Fresh installation publishes a new endpoint
and clients reconnect to the endpoint AIRK reports. The test now compares the
ready control response with its persisted descriptor and requests the tool
catalog on that port. It still checks exact trust retirement and repairs the
agent entry that names the old HTTPS URL.
[Reconnecting after a replacement](../../product/setup/agent-integration.md#reconnecting-after-a-replacement)

Plain publications use strict reads. Commit `7eba5dc1a` deliberately returns
`NativeBoundaryUnavailable` before a plain index can acquire the native owner
capability used by the retired Merkle publication. The replacement test,
`plain_publication_refuses_native_owner_and_strict_reads_preserve_damage_reporting`,
asserts that typed refusal after validating the private boundary. It also checks
that strict reads reject damaged retained bytes while preserving the published
revision, another retained artifact, and both originals.
[Native owner admission](../../../crates/airk-store/src/service/collection/integrity/native_owner.rs)

| Removed test | Retired behavior and removing commit |
| --- | --- |
| `native_owner_fresh_process_rechecks_damage_behind_cursor_after_dual_write_failure` | Reopened a failed Merkle owner session and rechecked the prior damage behind its cursor. The plain reader refuses native owner admission under `7eba5dc1a`. The replacement preserves the damage refusal through strict reads. |
| `native_owner_second_process_death_rechecks_required_first_page_in_third_epoch` | Resumed the Merkle fast path's recovery cursor after two process deaths. The plain reader has no such owner session after `7eba5dc1a`. |
| `native_owner_healthy_clean_process_reopen_does_not_consume_exceptional_audit` | Reopened a Clean Merkle owner session while preserving its exceptional audit. The plain reader never installs that Clean owner under `7eba5dc1a`. |
| `native_owner_recovery_process` | Owned subprocess entry point run by the three Merkle recovery scenarios above. Their retired native owner capability (`7eba5dc1a`) left no caller, and `a9ad78b9e` removed the child alongside them. |

Plain split settlement measures retained growth without a funded Current
journal child under `39231d519`. The release removes a funding parent with
no children after acknowledgment. The replacement coverage still drives
native cutover and retirement while checking the original's exact ordinary
credit. Store split contract (removed by decision 85)

| Replaced test | Retired behavior and replacement |
| --- | --- |
| `post_p14_completed_shared_root_current_owned_destination_can_retire_without_changing_original` | `39231d519` removed the separate funded journal child for a plain split. The new shared-root case checks live cutover, immediate parent settlement, ordinary credit and native destination retirement. |
| `post_p14_interrupted_final_funding_retirement_preserves_ordinary_current_progress` | `39231d519` retired the separate Current child that the test expected to outlive plain cutover. Its replacement interrupts actual parent acknowledgment after cutover, reopens across the durable gap after physical settlement, and verifies one exact acknowledgment with the original credit intact. |

## Decision 74 · Built-in gte (5 December 2026)

| Retired native tests | Reason |
| --- | --- |
| Service `model_download` origin/redirect controls, and `workbench_scoring/acquisition` plus `acquisition/cache` and `cache/stream_tests` | The production service has no scorer downloader, origin policy, confirmation, cache writer or acquisition recovery. The test origins and stream fixtures had no surviving caller. |
| Service `workbench_scoring/smoke` and original `scoring_qualification` (producer, resident, image, quality and resource suites) | Their frozen Qwen tensors, external data, GPU placement rows and pre-staged signed Windows offer no longer describe a shipped graph or release operation. The gte smoke exercises the same model load and scalar inference used by the service. |
| Core `workbench_scoring/tests.rs` and `workbench_scoring/proof.rs` coverage | Qwen profile and origin declarations and their pre-Decision 74 qualification records no longer have a reader. Gte load verifies the complete build-bound roster. |
| Retrieval `source_cannot_insert_control_markers` and `frozen_reference_rows_preserve_exact_scoring_tensors` | Qwen prompt escaping, left padding and the no/yes readout had no caller after removing the Qwen compiler. The gte tokenizer witness binds the query-first cross-encoder pair and right padding. |
| `first_install_scoring_downloads_only_after_owner_opt_in_with_verified_fallback` | Its two real download origins and import/cache state have no product counterpart. The missing-payload fallback and owner status are exercised by the retained service and transport tests. |
| `workbench_scoring_cli_preserves_empty_cache_status_and_enforces_acquisition_binding` and the browser owner confirmation tests | Offer confirmation, profile-binding arguments and cache controls were removed. The real owner pipe, CLI and Admin status still compare full results, and the browser decode control rejects the retired operations. |
| Console `scoring_download_requires_run_after_entering_the_offer_answer` and CLI `workbench_scoring_confirmation_binds_exact_offer_and_cancel_starts_nothing` | The console and CLI now toggle the native owner settings directly. A download answer no longer invokes a command. |
| Browser Workbench Edge test for the Qwen offer, Cancel and Download, and the native Help ranking case for `local Qwen model` | Decision 74 removes runtime acquisition. The replacement Edge test reads the built-in model, verification, active route and independent settings. It checks that opening status sends only the read. The ranking case retains its top-three assertion for the current model query, `local gte model`. |
| `scripts/workbench-scoring/test_qwen_graph.py` and `scripts/tests/test_workbench_scoring_smoke_launcher.py` | The export graph and the Qwen-specific ignored selector retired. The gte model test feature exercises the publisher graph through the active production runtime. |

The release workflow and container input list move to gte in the packaging
stack. The retired release wrappers, reference generator, model locks,
manual catalog and origin fixture had no active consumer after that change.
The independent gte witnesses replace the native smoke tensors. The
Windows provider builders remain available for their ORT build receipts.

## Python tests for the archived Arbiter research

Decision 72 retired the Arbiter and Focus research implementations. The
following discovery modules still imported those implementations in the
Workbench checkout. Use `git show af034101d^:scripts/tests/<module>.py` to
inspect the original tests alongside the implementation at that revision.
The current Workbench and its published formats have their own test suites.
The confirmation-span and repository-label modules reached deleted sources
only when PyArrow was available.
[Decision 72](decisions.md) · [Study data retention](../../history/campaigns/arbiter/study-data-retention.md)

| Area | Removed modules | Retired boundary |
| --- | --- | --- |
| Source admission and review | `test_active_confirmation_groups`, `test_aws_native_source_reads`, `test_repository_label_schema`, `test_repository_premerge_topology` | Retired Arbiter source-admission and topology studies |
| Compact training and Cutlass | `test_compact_cutlass_bound_reference`, `test_compact_cutlass_cal`, `test_compact_train_batch_reference` | Retired Compact training, calibration and reference runners |
| ContextBench | `test_contextbench_confirmation_rights`, `test_contextbench_confirmation_spans`, `test_contextbench_derived_spans`, `test_contextbench_fd_inventory`, `test_contextbench_native_source_reads` | Retired ContextBench fixture admission and source verification |
| Retained training installations | `test_development_reuse_installation`, `test_grouped_train_reuse` | Retired Arbiter training installation reuse harness |
| TechQA | `test_techqa_delivered_evidence`, `test_techqa_full_menus`, `test_techqa_menu_exposure`, `test_techqa_menu_freeze`, `test_techqa_native_source_reads`, `test_techqa_normal_visibility`, `test_techqa_predispatch_pilot`, `test_techqa_publisher_judgments`, `test_techqa_stage_arms`, `test_techqa_validation_metadata` | Retired TechQA corpus, publisher, prompt menu and pilot research |

## Bearing hook context

Decisions 9 and 10 removed automatic hook additions and froze the old
prompt-gated cases. The retired integration targets expected the running
service to produce those additions and reveal detectors. The former replay
drivers and test code are available at the last Bearing-compatible revision
for each study. The public regression source used in this cleanup is
`ef7557ea4`; use `git show ef7557ea4:<path>` to inspect any removed test.
The preserved Bearing refs and the public and private study inputs retain
their original identities. [Decisions 9 and 10](decisions.md) ·
[Reviewed source inventory](phase0/surface-inventory.md) ·
[Retirement and surviving coverage](hooks-retirement.md)

| Removed live test identities | Retired behavior | Surviving checks |
| --- | --- | --- |
| `bearing_adversarial` cases C1–C10 and N1–N42, plus `harness_expects_only_the_switch_detector`, `harness_waits_for_the_probe_to_confirm`, `harness_probe_wait_fails_at_its_deadline` and `history_commit_references_resolve_to_full_shas` | Prompt-detector selection and positive controls for automatic hook additions. The four harness cases applied only to that suite. | `legacy_hook_requests_cannot_add_context_or_write_an_unbound_trail` checks legacy prompt and hook requests. The explicit session map, covering tests and Related retain their own native admission checks. |
| `bearing_replay` and its fourteen support tests listed below | Grading additions in active sessions, including historical source materialization and private study result handling. | The replay and its helper tests remain readable through the preserved revision. Live tests continue to check scoped recording and source custody. |
| `failure_link_native_replay` and `failure_link_native_replay_proves_a_rebuild_and_rejects_cached_code` | Rendering a test-to-edit link or its shadow trace from an observed test failure. | The remaining receipt tests check typed command outcomes, stale instance refusal, wrong-image refusal and silence for unbound events. |

The history and replay support tests were specific to the archived runner.
The shared HTTP, I4 and registry ownership tests still run in the active
integration binaries.

| Archive area | Removed support tests |
| --- | --- |
| Historical fixture materialization | `materializes_pinned_tag_and_branch_with_only_declared_worktree_files`, `missing_ref_fails_and_names_the_ref`, `public_n32_uses_pinned_history`, `ref_commit_mismatch_fails_and_names_the_ref`, `refuses_over_bound_depth_object_count_and_expanded_size` |
| Replay request validation | `a_conditional_addition_must_qualify_the_fact_before_the_deadline`, `a_named_missing_expectation_file_fails_the_run` |
| Private replay grading | `merges_both_books_and_selects_and_grades_held_out_aliases`, `refuses_case_source_and_checkout_collisions_without_private_details`, `absent_book_keeps_the_public_run`, `report_uses_only_the_opaque_key_and_status_for_private_rows`, `private_supervision_discards_both_streams_and_panic_payloads`, `private_worker_returns_only_the_grade_status`, `merges_evaluator_batches_and_reports_status_counts_without_scenario_details` |

Decision 72 also removed the Arbiter declaration generator case from
`test_editor_declarations_are_exact_canonical_bytes_and_checked` and the
Focus-only `test_focus_requires_explicit_private_source` and
`test_focus_refuses_tracked_output_before_input_reads`. The I3 declaration
case continues to verify current alias bytes, tampering and missing output.

## Current CLI and MCP surface

| Removed test inputs | Retired behavior | Surviving checks |
| --- | --- | --- |
| Root `status` spelling in `airkctl_reads_print_what_airk_printed` | The client now exposes `index status` and retains the native tool through `tools call airk_status`. | The headless journey exercises `index status` and the read parity fixture still compares the full `airk_status` envelope. |
| Implicit adoption of a prepopulated standalone data root in `current_recovery::cli_and_mcp_recover_captured_updates_after_process_exit_and_expire_old_tokens` | A foreign or unbound data root requires the original service or fresh storage. [Storage ownership implementation](../../../crates/airk-store/src/service/data_scope.rs) | `separate_services_cannot_register_the_same_owned_data_root_or_change_its_evidence` checks refusal. The recovery fixture keeps the prepared and applying crash boundaries through the scoped and open CLI on the original private service. Plain SQLite recovery retains the last committed revision. The fixture expires the old token by indexing the verified source change through its native job. |
| `cold-empty` and `cold-zero` in `current_recovery::cli_and_mcp_recover_captured_updates_after_process_exit_and_expire_old_tokens` | The installed writer uses the plain `index.sqlite3` store. It does not load a `current.sqlite3` rollback overlay. | `service_wal_admission_refuses_empty_and_zeroed_rollback_sidecars_without_writing` still checks both legacy sidecar shapes and exact file preservation. [Plain index contract](../../../crates/airk-store/src/index/CONTRACT.md) |
| Public HTTPS `search_passages`, `airk_search`, `parse`, `airk_diagnostics` and indexed range calls in the outage, selection contention and Current recovery fixtures | The approved six-tool public MCP surface excludes these operations. [Decision 64](decisions.md) | The outage fixture asserts exact HTTP refusals and compares the surviving pipe and CLI paths. Contention and Current recovery still check the retained native and CLI tools. |

## Decision 85 · Index split removed (6 December 2026)

Decision 85 removed the index split feature. Every test below covered only
split behavior, so it has no surviving owner. Native owners, the operation-funding subsystem (D2) and their tests went in
`c7191ed4c`, and the Admin and VS Code surfaces in `0960cde35`.
[Removal inventory](index-split-removal.md)

| Removed tests | Removing commit | Reason |
| --- | --- | --- |
| `airk-cli` `combined_reads` `split::` (5): `split_actual_service_provider_cutover_retains_complete_rpc_cli_mcp_evidence`, `split_semantic_ready_destination_has_real_paid_vectors_and_complete_transports`, `post_p14_completed_plain_shared_root_destination_retires_without_changing_original`, `post_p14_interrupted_plain_funding_acknowledgment_settles_once_after_reopen`, `split_actual_service_cancel_has_exact_receipt_without_affecting_healthy_index`; helper module `split_metrics.rs` | `c7191ed4c` | Native split, cutover, funding and cancellation journeys. The shared quiescence helper moved to `combined_reads/retention.rs`. |
| `airk-cli` `catalog_management` `split_review_and_original_recovery_receipt` | `c7191ed4c` | Split review and recovery receipt journey. |
| `airk-core` `catalog_split::grouping_tests` (1), `source_policy::split::tests` (3); the split-transfer case of the unblock test | `c7191ed4c` | Split request grouping and partition plans; `DenyReason::SplitTransfer` no longer exists. |
| `airk-store` `catalog::split::tests` (23), `split::grouping::tests` (6), `split::finalization::checkpoint_tests` (1), split storage preparation (3) | `c7191ed4c` | Split owner, grouping, finalization and sealed preparation. Its two anchored-replace tests cover the shared directory replace and moved to the setup-storage test modules. |
| `airk-store` genesis policy-2/3 rows of the retained and terminal reader tests | `c7191ed4c` | The ten policy-2/3 fixtures were deleted (D1). `description_layer_over_policy3_reproduces_its_reviewed_fixture` became `description_layer_over_policy1_reproduces_its_reviewed_fixture`; the grant-removal tests now start from policy 1. |
| `airk-store` `jobs::tests::paused_native_control_matches_exact_sql_classification_for_all_split_purposes` (split cases) | `c7191ed4c` | Renamed `paused_native_control_matches_exact_sql_classification`; the non-split cases remain. |
| `airk-catalog-control` `catalog_split_control::tests` (4) | `c7191ed4c` | Split read, apply, recovery and inheritance control. |
| `airk-supervisor` `guarded_qualification_tests::split_tests` (3), `project_worker_split` (4 tests and the `abrupt_paid_capture_child` entry) | `c7191ed4c` | Split worker build, witness, cancellation and qualification. |
| `airk-https` `r04_split_native_unknown_can_only_read_its_original_receipt`, `r04_split_double_lost_replies_keep_the_original_receipt_identity`, `r18_split_recovery_retains_evidence_without_any_of_its_three_native_keys`; split cases of the R04 fixture roster and R17 preparation loop | `c7191ed4c` | Split recovery custody. The policy-resume variants remain. |
| `airk-cli` `deleted_source_recovery` | `c7191ed4c` | `explicit_retirement_allows_fresh_subset_index_without_split` was renamed `explicit_retirement_allows_fresh_subset_index`; `shared_split_quota_owner_reaps_an_unheld_best_effort_reservation` was renamed `quota_owner_reaps_an_unheld_best_effort_reservation`. Neither used split. |
| `airk-store` `quota::funding::tests` (16), `quota::funding::retired` (1), `quota::retired::tests::admitted_funding_is_preserved_instead_of_implicitly_adopted_for_retirement`, three clean-break funding replay tests, the funded step of `metadata_only_shared_root_retirement_never_disposes_credit_without_advisory` | `c7191ed4c` | Operation funding existed only for split (D2). |
| VS Code `indexingSplit.test.ts` (20), the two split cases of `intentAcceptedEvidence.test.ts`, the split library read assertions | `0960cde35` | Split review, journal, evidence and status read. Capability tests now observe `capabilities` instead of `canReviewSplit`. |
| Admin `custody split recovery keeps submitted intent after form edits and cannot mint a new key while unresolved`, the split variants of the R04 and R17 loops, the split steps of the browser catalog journey | `0960cde35` | Admin split panel and recovery. The policy variants remain. |
| Assertions changed, not removed | `c2ada9bc9`, `4cdc516f8` | `recommendations_narrow_disjoint_prefixes_and_cover_all_decision_rows` and `recommendations_keep_native_cli_mcp_parity_and_execute_copied_examples` now check the new different-lifecycles wording; `catalog_activation_checks_formats_instead_of_trusting_equal_application_versions` expects policy contract 2 to be refused; `activated_format_serves_actual_control_and_post_start_writes_refuse_restore` requires source-policy contract 1. |

## Decision 86 · GPU scoring routes removed (7 December 2026)

Decision 86 made 1.9 scoring CPU-only. Every test below covered only a GPU
scoring route, the FP16 graph or the removed status fields, so it has no
surviving owner unless the last column names one. All went in `299979f1f`.

| Removed tests | Removing commit | Reason |
| --- | --- | --- |
| `airk-service` `workbench_scoring::runtime::tests` (6): `requests_score_on_cpu_while_the_gpu_warms_off_the_request_path`, `a_closed_core_ml_bucket_scores_on_cpu_and_opens_in_the_background`, `a_gpu_deadline_retries_once_on_the_injected_clock_then_records_the_refusal`, `a_missing_prerequisite_is_recorded_without_a_retry`, `a_settings_change_during_the_warm_up_discards_it_without_a_refusal`, `gpu_refusal_is_observable_before_the_cpu_attempt_settles` | `299979f1f` | Background GPU warm-up, Core ML bucket opening and GPU refusal recording no longer exist. The two revocation tests remain. `0d2d15e3d` adds the deadline-prefix tests. |
| `airk-service` `workbench_scoring::fallback_tests` (7): `background_gpu_deadlines_and_prerequisites_map_to_their_reasons`, `core_ml_is_admitted_from_macos_15_with_the_setting_on`, `older_or_unknown_macos_falls_back_with_os_unsupported`, `cuda_admission_does_not_read_the_os_version`, `the_setting_turns_the_gpu_route_off`, `a_build_without_a_gpu_route_reports_no_gpu_route_first`, `core_ml_failures_map_to_their_typed_reasons` | `299979f1f` | GPU admission and the `fallback_reason` mapping were removed. |
| `airk-service` `workbench_scoring::model::tests` (2): `a_non_finite_panel_logit_never_passes_the_gate`, `core_ml_pairs_use_the_smallest_static_bucket_that_holds_them` | `299979f1f` | The Core ML FP32 admission gate and static buckets were removed. `mixed_length_padded_input_cannot_enter_ort` went in `0d2d15e3d`: the scorer no longer builds a padded batch, and `run_pair` takes whole pairs only. |
| `airk-service` `workbench_scoring::coreml` (4) and `coreml_cache` (11) tests | `299979f1f` | The files were deleted: the macOS version floor, the bucket memory admission and the compiled-cache purge served only Core ML. |
| `airk-service` `workbench_scoring::gpu` (2): `layered_admission_errors_keep_their_typed_prerequisite_reason`, `placement_requires_gpu_math_and_only_bounded_cpu_shape_helpers` | `299979f1f` | The file was deleted with the CUDA scoring session. |
| `airk-core` `tests/workbench_scoring_status.rs` (4): `fallback_reason_is_absent_on_the_wire_when_none`, `every_fallback_reason_round_trips_with_its_snake_case_name`, `unknown_null_or_misspelled_fallback_reasons_refuse`, `metal_backend_with_apple_vendor_reports_core_ml_without_a_reason` | `299979f1f` | The field and enum were removed. `the_cpu_status_round_trips_without_gpu_fields` and `the_removed_gpu_fields_refuse` replace them. |
| `airk-cli` `i4_fixture` `isolated_i4_starts_and_scores_on_cpu_without_the_optional_cuda_provider` | `299979f1f` | It needed the `gte-cuda` feature. `isolated_i4_scores_screen_context_from_the_built_in_cpu_model` remains. |
| `airkctl` `scoring_status_text_reports_model_integrity_route_and_effective_settings`: the eleven `CPU fallback:` line cases | `299979f1f` | The fallback line was removed. The test still checks the model, verification, route and settings lines. |
| `airk-core` `workbench_scoring_settings_enter_the_resolved_digest`: the `workbench.scoring.gpu` column | `299979f1f` | The setting row was removed. The digests return to the values recorded before `a47e4b5fd`. |
| `airk-mcp` Help content cases for `gpu-scoring-status`, `gpu-scoring-windows`, `gpu-scoring-linux` and `gpu-scoring-macos` | `299979f1f` | The four Help topics were removed. |
| `scripts/tests/test_static_onnx_coreml.py` (8) | `299979f1f` | The Core ML variant of the static ORT provisioner was removed. |
| `scripts/tests/test_package_workbench_coreml.py` (5) | `299979f1f` | The packager no longer derives a Core ML graph. |
| `test_package_portable.py`: the macOS catalog assertions; `test_service_runtime_build.py`: the `gte-cuda` feature assertion | `299979f1f` | One catalog serves every platform, and the CUDA pair builds `airk-cli/gpu-cuda` only. |
| VS Code `management.test.ts`: the Metal route line | `299979f1f` | No GPU route label remains. The test checks the CPU line. |
| `airk-core` `service_resources::gpu_opt_in_tests` and `airk-host` `service_resource_policy::gpu_opt_in_tests` (both files) | The settings-removal commit of decision 86, point 7 | The GPU opt-in record and its reset rule were removed. The host policy test now covers reading a file that still carries the removed keys. |
| `airk-cli` `service_runtime`: `stored_enabled_gpu_default_resets_once_and_the_users_choice_survives_restart`, `answering_the_gpu_reset_notice_with_off_clears_it_and_new_state_starts_off`, and the GPU loop of the capacity test | The same commit | The `set_gpu_allowed` method no longer exists. The capacity test still checks every concurrency setting. |
| `airk-https` `gpu_policy_mutation_dispatches_only_the_requested_boolean` | The same commit | The `service.allow_gpu` operation was removed. |
| Admin `resourcesSummary` (2 GPU cases) and `serviceSetup.dom` (5 GPU cases); VS Code `explorerManagement` (3 GPU cases) | The same commit | The GPU rows, buttons and reset notice were removed. Each file gained a case that the surface offers no GPU setting. |

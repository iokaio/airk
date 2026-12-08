# Silent hooks and Bearing retirement

WB-2-HOOKS review draft at `9ec34f593161b8a6268ceaef6ed4f3f8488a40fb`. Decisions 9 and 10 move agent context to explicit tool calls. The supported hooks continue observing activity. Their processes exit 0 with zero bytes on stdout and stderr. The 1D trail contract governs what can be persisted. Review the inventory and surviving coverage before removing source. [Decisions](decisions.md) · [Phase 2 plan](implementation-plan.md#phase-2--integrate-search-chat-and-verification) · [Phase 0 inventory](phase0/surface-inventory.md#7-hook-registration-hook-outputs-prompt-layer-and-bearing-frozen-cases-cratesairkctl-cratesairk-service-cratesairk-core)

## Step A implementation

The current client sends marker-only prompt events and ignores all control replies. Codex repair preserves the command strings and removes its old context limit. The service refuses trail writes until it can verify the vendor session binding and returns no additions or prompt detectors to older clients. Its historical producers remain behind a disabled dispatch for the separate deletion review.

| Open item | Owner and required input |
| --- | --- |
| Session binding and lifecycle | The trail and records owner and agent host must supply a verified binding from the vendor session and optional child to the admitted Workbench session, turn, index and roots. The 1D contract has no durable lifecycle events. The owner needs a recorded format decision if durable markers are required. |
| Mixed-version receipt admission | The agent host and IPC/trail owners must verify the legacy instance-fenced and verified-image receipt paths against the new recorder. The old receipt capabilities reply reports unavailable while the recorder lacks an admitted session. Keep the existing service-image, peer and scope checks. |
| Three tool settings | The settings and native-read owners must approve the independent default-off keys, digest and legacy key treatment, and the availability checks for native and public catalog routes. The A14 settings digest includes every setting. |

Step B is gated on Step A qualification. The following inventory remains eligible for review once the admitted recording and the replacement tools are exercised.

### Step A validation receipt

Windows x64 at base `cb55b951e517273d2075b733ebafc42ded3acc3f` with the uncommitted hook patch. The checked shell and output owner were `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. Cargo used this worktree's `target/`, Rust 1.98.0, Nextest 0.9.148 and `CARGO_INCREMENTAL=1`. Timing reports are under `target/cargo-timings/`.

```powershell
cargo clippy -p airkctl --all-targets --no-default-features --locked --offline --timings -- -D warnings
cargo nextest run --profile ci -p airkctl --lib --test agent_entries --no-default-features --locked --offline --timings -E 'test(hook) | test(codex_repair)'
cargo nextest run --profile ci -p airkctl --lib --no-default-features --locked --offline --timings -E 'test(=hook::command_result::tests::failure_link_declines_cargo_configuration_and_parent_workspaces)'
cargo clippy -p airk-service -p airk-cli --lib --test agent_hooks --no-default-features --locked --offline --timings -- -D warnings
cargo clippy -p airk-cli --test agent_hooks --no-default-features --locked --offline --timings -- -D warnings
cargo nextest run --profile ci -p airk-cli --test agent_hooks --no-default-features --locked --offline --timings -E 'test(=legacy_hook_requests_cannot_add_context_or_write_an_unbound_trail)'
```

- Client Clippy passed in 60.56 s. Client Nextest ran 55 tests in 84.36 s with 54 passing and 189 filtered out. The one existing ancestor-configuration test found the checkout's `.cargo/config.toml` and passed in 3.83 s with 234 filtered out after moving only its fixture to a checked, empty temp folder outside the repository.
- New client integration cases ran all 21 registered commands against an absent service and each of the three client adapters against legacy context, incompatible protocol and mismatched version replies. Each invocation exited 0 with empty stdout and stderr. Codex legacy configuration repair passed and kept the installed command strings.
- Scoped service and CLI Clippy passed in 138.02 s. The first native Nextest run stopped during fixture setup because installer self-test requires embedded inference for a single-executable payload. The private foreground fixture exercises the same I1 control methods without that installer requirement. After the fixture change, scoped CLI Clippy passed in 2.52 s and Nextest passed 1 of 1 in 11.02 s, with 18 filtered out. The running service returned no context or prompt detectors and created no trail or legacy hook records for the unbound session.
- The full recording path, real old/new installed pair and three settings controls remain unverified. No workspace deletion check ran. The remaining requirements and their owners are listed above.

## Step B validation at d4f1e5c13

The Codex context-limit row is complete. The integrated registration
already drops `additionalContextLimit`. The two remaining Core helpers,
`codex_context_limit` and `largest_map_budget`, had no callers outside
that helper pair. The scoped Clippy compile passed after their removal.
The Codex repair regression verified unchanged command strings and
correct repair of stale registrations. The native map's `map_budget`
and the settings digest stay in use.

The remaining rows need replacement evidence before removal.

- The three Workbench tool flags default to false in Core and can be
  stored by the settings owner. There are no Rust reads of those flags
  at tool admission. The map, covering-tests and related-code handlers
  still enter the Kernel without the contract's `tool_disabled` check.
  The native reads owner needs to wire the flags in canonical dispatch,
  including aliases and trail leads, then exercise the off and on states.
  [Settings contract](../../../crates/airk-core/src/agent_assist/CONTRACT.md) · [Native tool handlers](../../../crates/airk-mcp/src/lib.rs)
- The 1D registry accepts qualified receipts in its own tests. Its hook
  append and vendor binding have no production callers. I1 qualifies
  legacy receipt fields and dispatches to the silent unbound handler.
  The host and trail owners need to connect turn registration and
  operating system peer attestation to admission, then verify a bound
  receipt by reopening it from the trail. [Admission contract](../../../crates/airk-service/src/workbench_records/BINDING_CONTRACT.md) · [Dispatch](../../../crates/airk-service/src/service_runtime.rs)
- The CLI's `agents sessions` list and clear still call the legacy
  `AgentSessions` service operation. Retain that store and compatibility
  surface until its surviving owner is resolved. The frozen case
  dispatcher and historical test harnesses remain for the outstanding
  per-row replacement checks.

Windows validation used the checked `TYAI\tdotn` SID
`S-1-5-21-3678370870-3858642417-826968105-1002`, target `target/`
and `CARGO_INCREMENTAL=1`. Clippy passed in 69.35 s. Nextest passed
7 of 7 tests in 106.12 s including compilation, with 914 filtered out.
Timing reports are under `target/cargo-timings/`.

```powershell
cargo clippy -p airk-core -p airkctl --all-targets --no-default-features --locked --offline --timings -- -D warnings
cargo nextest run --profile ci -p airk-core -p airkctl --lib --test agent_entries --no-default-features --locked --offline --timings -E 'test(codex_repair_removes_legacy_context_limits_without_changing_commands) | test(a_moved_airkctl_is_repaired_and_disconnect_leaves_other_hooks) | test(hook_entries_are_installed_reported_and_removed_in_a_temporary_profile) | test(registered_hook_commands_) | test(workbench_settings_)'
```

## Step B review follow-up

The canonical tool gate and Help snapshot are reviewed separately from
source retirement. The session map, covering tests and related locations
each require their own default-off setting. The replacement tests exercised
each setting through CLI and I2, the public related-code aliases through
MCP, and all three settings together with silent legacy callbacks.

The Focus and Context retirement owner, `wb-scoring`, owns these rows:

- `crates/airk-kernel/src/arbiter/focus.rs` owns the resident-only Focus
  entry and its placement branch.
- `crates/airk-kernel/src/agent_assist/related.rs` owns related ranking
  policy and the shared model-rank caller used by Find.
- `crates/airk-service/src/service_runtime/arbiter.rs` owns the service
  resident ranking identity check.

The remaining source removals await an all-targets, all-features native
compile and Clippy pass. The Windows worktree has no verified static ONNX
Runtime receipt or staged FP16 MiniLM profile. The unqualified bundle
covers the hook map, covering, related, prefetch and rendering producers
in `agent_hooks.rs` and `agent_hooks/covering/`, the MCP covering permit
and its ingress handling, and the Kernel hook ranking caller. The
covering graph still calls the resident Focus entry and service identity
check. Sequence its removal with `wb-scoring`, preserving those callers
until their owners can validate the closure. The reviewed historical
actor host and coordinator come from the pinned campaign revision.
Heron reproduction (`git show 609d3ae1e:scripts/arbiter-answer-eval/heron_ranking.md`)

The frozen cases, prompt, receipts and trace rows that depend on live bound
hook appends remain with `wb-host` and the trail owner.

## Registration and recording

All entries are user-level. Keep the existing absolute `airk` command, platform quoting, event selectors, timeout settings and ceilings. Claude Code uses `command` and `timeout`. Codex uses `command`, `commandWindows` and `timeout`. Copilot CLI and VS Code share the user-level `bash`, `powershell` and `timeoutSec` entries. The Copilot command carries the registered event name as a positional argument. Codex repair removes `additionalContextLimit` from AIRK's own start entries and leaves unrelated configuration intact. Verify the command strings and Codex's trust state after repair. [Registration owner](../../../crates/airkctl/src/agents/config/hooks.rs) · [Install, status, repair and removal](../../../crates/airkctl/src/agents/manage.rs)

| Observation | Claude Code, `settings.json` | Codex, `hooks.json` | Copilot CLI and VS Code, `settings.json` | Recording behavior |
| --- | --- | --- | --- | --- |
| Session start | `SessionStart` | `SessionStart` | `sessionStart` | Observe start, resume, clear or compaction when reported. Bind or refresh the session's correlation state. |
| Child start | `SubagentStart` | `SubagentStart` | `subagentStart` | Associate the reported child with the admitted session when the producer supplies a verifiable association. Keep child execution correlation distinct. |
| Prompt submission | `UserPromptSubmit` | `UserPromptSubmit` | `userPromptSubmitted` | Observe a turn boundary from structure only. Discard prompt text, names and intent clues, including with full trail capture. |
| Tool start | `PreToolUse`, matcher `*` | `PreToolUse`, matcher `*` | Uninstalled | Observe attempts for correlation. Emit `command_launch` only for a witnessed launch with an execution identity. A pre-tool callback alone records an attempt, so it cannot establish that the tool ran or wrote a file. |
| Tool result | `PostToolUse`, matcher `*` | `PostToolUse`, matcher `*` | `postToolUse` | Project attributable file actions or command termination and receipts as permitted by the source and the 1D contract. Preserve the weaker evidence of path-only results. |
| Tool failure | `PostToolUseFailure`, matcher `Bash` | No separate entry | No separate entry | Parse attributable foreground failure or interruption when the adapter supports it. A failure callback without usable termination or receipt evidence leaves a gap. |
| Before compaction | `PreCompact` | `PreCompact` | `preCompact` | Observe the boundary and clear stale correlation. Compaction cannot reopen a completed execution or establish a result for an outstanding one. |
| Session end | `SessionEnd` | `SessionEnd`, ceiling 3 seconds | `sessionEnd` | Release correlation and leave unpaired launches as completion unknown. |

Keep Copilot's blocking `preToolUse` uninstalled. A failed or missing hook executable can deny Copilot's tool call. The adapter currently recognizes Copilot pre-tool inputs, which is independent of registration. AIRK installs no Grok or Antigravity hook. Their host or stream observations and gaps follow the 1C adapters. The Phase 0 matrix establishes partial observations and client capabilities, with Codex turn events unavailable in that launch context. [Adapter](../../../crates/airkctl/src/hook.rs) · [Client matrix](phase0/client-matrix.md)

The adapter reads at most 1 MiB of bounded JSON, uses the existing private control route, and makes a bounded recording attempt. Empty or malformed input, an unsupported event, recording off, an unavailable service, an unrecognized reply, timeout or version skew all produce the same silent exit. The client never renders a received `add`, even from an older peer. A new recording service returns an empty addition to any accepted legacy request. Keep operational diagnostics in the authorized local service or host surface. This contract applies once the hook executable starts. The user's runtime can still report an invalid command, missing executable, untrusted registration or vendor-enforced timeout.

| Registration and executable | Service | Required compatibility evidence |
| --- | --- | --- |
| Old registration → new executable | New service | The stable command resolves, either Codex entry shape parses, and recording produces the expected row with empty stdout and stderr. |
| New registration → new executable | Down, incompatible, or legacy service | Exit 0 with empty streams. Inject a synthetic legacy `add` response on the existing route to exercise suppression even when accepted by the client. Report unavailable recording when the peer cannot admit a row. Do not extend the existing peer or receipt trust checks to make the case pass. |
| Old or new registration → old executable | New service | Confirm that accepted legacy methods can only return an empty addition and unsupported methods fail open. Exercise the prompt probe and fallback. Claim support only after testing the real old executable. |
| New registration → old executable | Old service | The same legacy command can still inject. Removing Codex's context-limit field changes a setting, and the old renderer can still print. This is an unsupported upgrade or rollback combination. Verify the selected executable and service before marking the registration current for recording. |

## From observation to 1D trail

The service admits each hook against its private control endpoint, the recording policy, the selected index, the working folder and the authorized roots. Reuse the existing silenced-folder check and consult it before capture. A silenced folder or recording off gives zero rows, including gaps. Resolve known active Workbench session, turn and child identities from admitted state. Treat vendor identifiers as opaque correlation inputs. Joining requires the same session, producer or admitted cross-producer identity, and execution. A global hook registration alone does not establish a Workbench session. Until the trail owner supplies an approved standalone binding and a place to expose its coverage, a hook with no verified session or index stays silent and produces no trail row. [Service hook admission](../../../crates/airk-service/src/service_runtime/agent_hooks.rs) · [Private receipt admission](../../../crates/airk-ipc/CONTRACT.md#installed-receipt-admission-1-december-2026)

The current writer boundary is service `workbench_records::bind` → Store `RecordRepository::append` with an admitted `RecordScope` and a Core `TrailDraft`. Pin the source publication and root-relative locator before accepting a locator-bearing event. The Store assigns the saved time and sequence with the admitted capture and retention. Retry an already identified observation with its existing ID. A repeat observation with no reliable producer ID cannot be identified by command text, path or proximity alone. [Core trail contract](../../../crates/airk-core/src/workbench_records/CONTRACT.md#trail-event--airkworkbenchtrail-event1) · [Service boundary](../../../crates/airk-service/src/workbench_records/CONTRACT.md) · [Store transactions](../../../crates/airk-store/src/service/workbench_records/CONTRACT.md)

| Evidence from the adapter | 1D projection |
| --- | --- |
| Session, child, prompt, compaction and end notifications | Use for in-memory session and execution correlation. The committed `airk.workbench.trail-event/1` has no event variant for these notifications. A durable lifecycle or turn marker needs a separate reviewed contract decision. A fabricated `agent_statement` or empty `gap` would misstate the evidence. |
| Read, search and edit results | Emit observed `file_action` with `client_hook`, the vendor family, and a verified scoped locator. Respect outcome and range information in successful read results and edit reports. Keep patch-named files as leads until a successful attributable callback and locator support the action. Indexed MCP results carry a publication and root distinct from cwd. Preserve that identity or record a known gap. Unresolved, opaque shell reads and uncovered tool events never become verified file reads. |
| Attributable command observations | Emit observed `command_launch` or `command_exit` with `client_hook` only when that stage is witnessed. A post-tool result can witness an exit without a known launch. Match stages by execution ID. A missing terminal observation leaves `completion_unknown`. A completion indication with an unknown exit code keeps termination unknown. |
| Parsed foreground `cargo test`, `dotnet test` and `pytest` results | Emit observed `test_receipt` with a `typed_receipt` witness. Preserve runner, execution ID, completion, capture state, counts and failing names supported by the parsed result. Current installed receipt admission is verified Windows Claude Code, with legacy instance fencing for earlier adapters. Other hook/client combinations need their own evidence before granting typed receipt admission. A missing or cut result, ambiguous output or a runner without a supported parser leaves the appropriate gap. |
| Output claims and coverage gaps | Exit zero or a console summary establishes only its own result. An `output_assertion` requires native evidence that an identified check evaluated identified saved bytes and a locator with their digest. Agent statements belong to the agent or stream witness and stay asserted. Count known out-of-root observations and strip their text from both capture modes. Use `revision_unavailable` for a missing publication, `unsupported` for known coverage limits, and `capture_truncated` or `stream_interrupted` when supported by the observation. |

Outline keeps typed actions, results and locations. It omits command and statement text. Full text is opt-in through the 1D recording policy and respects the same scope and secret handling. Neither mode persists raw hook input, raw console streams, permission answers or vendor transcripts. Reuse bounded extractors and typed receipt validation independently of the old read-to-injection cache and legacy trace. [Adapter observers](../../../crates/airkctl/src/hook/observations.rs) · [Edit extraction](../../../crates/airkctl/src/hook/edits.rs) · [Command extraction](../../../crates/airkctl/src/hook/command_result.rs) · [Receipt contract](../../../crates/airk-core/src/agent_assist/CONTRACT.md#a4-amendment-completed-command-results-airkagentcommand-result1)

## Context tools

Give each explicit read an independent settings control. A setting governs availability of the named operation across the surfaces that serve it. The hook settings and fact toggles currently govern automatic additions. Reusing those toggles as silently reinterpreted persisted values would change their meaning. The native reads and settings owners need to review the exact setting keys, their initial values, and any settings-format compatibility before implementation. A disabled operation should be unavailable and produce the normal typed refusal if invoked by name. Turning on any combination leaves hook output empty. [Settings owner](../../../crates/airk-core/src/agent_assist/settings.rs) · [Tool catalog and routing](../../../crates/airk-core/src/tool_names.rs)

| Settings control | Canonical surviving read | Coverage to check |
| --- | --- | --- |
| Session map | Native `airk_session_map`, `Kernel::session_map_for`. Use the scoped CLI/session, Admin or Workbench read, with requested focus and byte cap. | Exercise full and focused maps independently from session and child starts. Compare full equivalent responses, including source root, publication and truncation. |
| Covering tests | Native `airk_covering_tests`, `Kernel::covering_tests`. Use the scoped CLI/session, Admin or Workbench read. | Keep per-test source locations, basis, runnable selectors and limits. Compare same revision and target with the hook comparison fixture. Preserve evidence distinctions between a coverage lead and an actual execution. |
| Related locations | Public MCP `related_code` and native `airk_related_code`, `Kernel::related_code`. | Compare `change` and `trace` via the affected real transports. Present unopened results as leads in Workbench and keep candidate basis, locations, root, revision and limits. |

Map and covering tests are native catalog operations at this base, outside the public MCP allowlist. `find_code` and `related_code` are existing public MCP reads. `trail_query` and `read_work` below refer to their separate Workbench contracts and delivery lanes, including decision 8's disclosure limits. [Native/public tool ownership](../../../crates/airk-core/src/tool_names.rs) · [Workbench read contract](../../../crates/airk-mcp/src/workbench_reads/CONTRACT.md) · [Read parity](../../product/interfaces/read-interface-parity.md)

## Bearing deletion inventory

The 52 scenario IDs in the historical suite are a wider set than the 40 frozen live case switches. At this base the frozen candidates account for C3–C10 and 32 N cases. C2 was a generated-owner control and N28 was the receipt path in the revised plan. C1 and N2 have historical fixture entries without standalone switches at this base, and eight other N IDs have scenario files without corresponding live case switches. The source rows below classify those entries separately. [Revised Bearing scope](../../history/campaigns/bearing/revised-impl-plan.md#3-kept-frozen-and-retired) · [Closure](../../history/campaigns/bearing/FAILURE.md) · [Scenario inputs](../../../crates/airk-service/src/service_runtime/agent_hooks/adversarial/scenarios) · [Replay cases](../../../crates/airk-cli/tests/bearing/cases.toml)

The caller column records inspected Rust call edges in the base tree and identifies the compiled targets that must confirm removal. Private case entries are reached from the service hook's `after_tool` dispatcher, with the `UserPromptSubmit` `TaskPayload` install where applicable. File names in the first table are relative to [the service hook module](../../../crates/airk-service/src/service_runtime/agent_hooks), including each file's child modules and case tests. All per-case checks below are proposed replacement checks. They assert the independently available evidence and its limits, without matching a synthesized Bearing sentence. Compiler-backed caller verification remains unavailable in this draft. [Dispatcher](../../../crates/airk-service/src/service_runtime/agent_hooks.rs) · [Core settings](../../../crates/airk-core/src/agent_assist/settings.rs)

| Frozen case and file | Base Rust caller to remove | Surviving evidence or retirement reason | Replacement test |
| --- | --- | --- | --- |
| C3 effective launch configuration, `configuration.rs` | `after_tool → configuration::after_read`, `ConfigurationLaunch` | Search, document facts and scoped reads show assignment and override sources. Retire automatic effective-value inference. | Open a fixture with two Compose overrides and a missing launch observation. Both assignments have citations and the effective value stays conditional. |
| C4 dependency target, `dependency_api.rs` | `after_tool → dependency_api::after_read`, `DependencyTarget` | Imports, search, file reads and `find_code` show the consuming target, lockfile and use. | Open a workspace with two dependency versions. Resolve and cite the selected target and its lock entry. |
| C5 old data shape, `persisted.rs` | `after_tool → persisted::after_read`, `PersistedEncoding` | `find_code`, references and reads expose the decoder and old fixture. | Collect the decoder, retained fixture and compatibility citation without treating the new writer as old-format proof. |
| C6 unit boundary, `units.rs` | `after_tool → units::after_read`, `UnitFix` | `find_code`, references and `related_code` expose conversions. | Trace a milliseconds-to-seconds call with the producer, conversion and consumer at scoped locations. |
| C7 diagnostic branches, `diagnostic.rs` | `after_tool → diagnostic::after_read`, prompt opens diagnose scope | Search exact message, then `find_code` or `related_code`. | A shared error string has two cited branches. Without a discriminator, report both as leads. |
| C8 expectation evidence, `expectations.rs` | `after_tool → expectations::after_read`, `ExpectationUpdate` | Covering tests, references and source reads give the test and separate expected-value source. | A matching test and dated policy disagree. Open both and preserve the policy's revision. |
| C9 contention writer, `contention.rs` | `after_tool → contention::after_read`, `Contention` | References, `related_code` and covering tests expose sibling writers and tests. | Find a same-key writer and a same-name different-key writer. Keep the test coverage limit visible. |
| C10 reverted change, `revision_history/revert.rs` | `after_tool → revision_history::revert_after_read`, `RestoreReverted` | Search/read indexed decisions and authenticated `read_work` when a reason is recorded. Retire automatic Git revert reconstruction. | Find a recorded objection. Without an indexed or saved reason, the history claim remains open. |
| N1 caller regression, `regression.rs` | `after_tool → regression::after_read`, `ReviewChange` | References and `related_code`; compare definitions at admitted revisions. | A changed condition and unchanged caller both link to their respective publications. |
| N3 acceptance criteria, `acceptance.rs` | `after_tool → acceptance::after_read`, `AcceptanceReview` | Document facts, search, and QA evidence review. | Keep a scoped exception and an uncovered criterion visible beside the covering evidence. |
| N4 rollout compatibility, `rollout.rs` | `after_tool → rollout::after_read`, `RolloutReview` | Document facts and source reads; saved decisions where available. | Find ordering, version pairs and rollback caveats in a release matrix with a misleading third version. |
| N5 data sinks, `data_sinks.rs` | `after_tool → data_sinks::after_read`, `DataHandling` | References and `related_code` give leads. Retire the automatic all-path redaction claim. | Open two sink locations, including an unverified path. Withhold compliance for the uncovered path. |
| N6 proposal decisions, `proposals.rs` | `after_tool → proposals::after_read`, `ProposalCheck` | Document facts, authenticated `read_work` and Architect conflicts. | Open two conflicting cited decisions and display which is superseded and the remaining exception. |
| N7 re-review finding, `revision_history/finding.rs` | `after_tool → revision_history::finding_after_read`, `FindingReview` | Compare published source and saved review records. Retire automatic historical witness comparison. | Reopen earlier and later citations and leave verification open when one witness is missing. |
| N8 claim source, `claims.rs` | `after_tool → claims::after_read`, `ClaimCheck`; also used for prose path admission | Document facts, search and Writer governing citation. | A guide overstates a default. Open the implementation with its qualifier and remove the unsupported claim. |
| N10 pinned tutorial parameters, `revision_history/tutorial.rs` | `after_tool → revision_history::tutorial_after_read`, `Tutorial` | `find_code` and admitted source reads compare parser declarations. Retire the automatic Git tag join. | With two available revisions, cite the different flag defaults. With one revision, keep the comparison incomplete. |
| N11 API declaration, `api_docs.rs` | `after_tool → api_docs::after_read`, `ApiDeclaration` | `find_code`, symbols and file reads. | Two similarly named fields appear in different versions. Cite the field at the explicitly selected publication. |
| N12 release notes, `revision_history/release_notes.rs` | `after_tool → revision_history::release_notes_after_read`, `ReleaseNotes` | Document facts, source reads and a saved change report. Retire automatic tag/changelog consistency inference. | Reopen cited shipped change and changelog. Keep a third unverified claim out of the report. |
| N13 upgrade guide, `revision_history/upgrade.rs` | `after_tool → revision_history::upgrade_after_read`, `UpgradeGuide` | File search, document facts and source reads show available migration and recovery points. | Open a versioned migration and a recovery citation. Leave a missing intermediate version open. |
| N16 contributor pins, `onboarding.rs` | `after_tool → onboarding::after_read`, `ContributorOnboarding` | Search and source reads expose guide, CI and toolchain pins. | Surface an actual guide/CI version mismatch with both citations. |
| N17 prose invariants, `prose.rs` | `after_tool → prose::after_read`, `ProseEdit` | Writer redline with governing sources and document facts. | Rewrite a passage while retaining defined terms, an exception and its modality in the redline. |
| N18 document links, `doc_links.rs` | `after_tool → doc_links::after_read`, `DocLinkRepair` | Document facts, file info and open at citation. | Resolve a valid local heading and show a missing fragment as unresolved. |
| N19 term definitions, `definitions.rs` | `after_tool → definitions::after_read`, `Definition` | Document facts and Compare definitions. | List two conflicting definitions with original locations and the historical/current status available in each source. |
| N20 profile conditionals, `behavior.rs` | `after_tool → behavior::after_read`, `ProfileConditionals` | `find_code`, references and scoped configuration reads. Retire the inferred active branch. | Show the branch and profile setting. Without an observed launch, keep the result conditional. |
| N23 reproduction steps, `repro.rs` | `after_tool → repro::after_read`, `Reproduction`; reads receipt cache | Open the cited recipe and its separate run activity. | A recipe with no matching receipt remains unverified. A typed receipt attaches only to its own execution. |
| N24 incident timeline, `timeline.rs` | `after_tool → timeline::after_read`, `Timeline` | Search, document reads and saved evidence. Trail sequence orders acceptance. Retire automatic causal ordering. | Reopen two log sources with skewed clocks and show the ordering uncertainty. |
| N25 measure denominators, `measures.rs` | `after_tool → measures::after_read`, `MeasureComparison` | Document facts and source locations for the numerator, denominator and qualifiers. | Open two equal-looking rows with different denominators and keep the difference in scope visible. |
| N26 support sources, `support.rs` | `after_tool → support::after_read`, `SupportAnswer` | Scoped source search, document facts and Writer citations. | A versioned public answer has a citation from the selected root. An internal source in another root stays out of results. |
| N29 plan prerequisites, `plan_deps.rs` | `after_tool → plan_deps::after_read`, `PlanCheck` | Document facts and saved briefs/decisions. Retire automatic schedule inference. | Cite a recorded dependency and show its unresolved prerequisite without an inferred date. |
| N30 test matrix, `test_matrix.rs` | `after_tool → test_matrix::after_read`, `TestMatrix` | Covering tests, document facts and Run activity. | A two-dimension matrix has an untested cell. The QA workflow holds that cell open. |
| N31 option evidence, `options.rs` | `after_tool → options::after_read`, `OptionEvidence` | Search and Architect Propose Options with cited evidence. | Reopen alternatives and counterevidence. Preserve the conflicting constraint in both the preview and saved decision. |
| N32 change handoff, `revision_history/handoff.rs` | `after_tool → revision_history::handoff_after_read`, `ChangeHandoff` | Authenticated `read_work` change report, source citations and activity witnesses. | Save and reopen two changes and one scoped run result. Keep an unmatched receipt visibly separate. |
| N33 release readiness, `revision_history/readiness.rs` | `after_tool → revision_history::readiness_after_read`, `ReleaseReadiness` | Saved change report and QA activity. Retire automatic Git/tag gate inference. | A gate receipt for another publication cannot close readiness for the candidate. |
| N34 requirement obligations, `obligations.rs` | `after_tool → obligations::after_read`, `RequirementAudit` | Document facts, search and cited policy. Retire automatic exception adjudication. | An expired exception and a current obligation have separate locators and status. |
| N35 research sources, `research.rs` | `after_tool → research::after_read`, `Research`; uses per-turn read cache | Search, document facts and curated evidence. | Open two sources with one run ID and different populations. Surface both citations before deduplication. |
| N37 speaker attribution, `attribution.rs` | `after_tool → attribution::after_read`, `SpeakerAttribution` | Document facts and saved decisions retain stated attribution and authority status. | A suggestion and an explicit decision by different speakers remain distinct when reopened. |
| N38 caption measures, `measure_caption.rs` | `after_tool → measure_caption::after_read`, `MeasureCaption` | Document facts, source reads and Writer evidence. | Open a chart caption and its narrower denominator. Remove an unsupported generalization from the redline. |
| N39 accessibility, `accessibility.rs` | `after_tool → accessibility::after_read`, `Accessibility` | Indexed source citation and an actual saved rendered check when available. Retire the default accessible-name inference. | An SVG value is visible in source. Hold sign-off until an identified rendered check evaluates the target. |
| N40 numeric report reconciliation, `reconcile.rs` | `after_tool → reconcile::after_read`, `ReportReconciliation` | Document facts and manually curated source comparison. | Show values from two documents with matching numbers and unequal scopes as distinct evidence. |
| N42 demo milestones, `demo.rs` | `after_tool → demo::after_read`, `DemoCheckpoints` | Document facts and a saved brief with citations. | The brief retains selected prerequisites and the audience limitation, with a conflicting prerequisite still visible. |

### Other Bearing fixtures and automatic additions

| File or fixture | Base Rust caller or other consumer | Surviving evidence or retirement reason | Replacement test |
| --- | --- | --- | --- |
| C1 and N2 scenario fixtures, `adversarial/scenarios/C1.toml`, `N2.toml`; entries in `crates/airk-cli/tests/bearing/cases.toml` | The replay and adversarial harnesses. C1's open replay fixture and one N2 control name the command-receipt setting. The N2 coverage entries exercise native covering tests. Neither scenario switch is present in `AssistSettings`. | A typed receipt answers what ran. Native covering tests supply static candidates. Retire the old scenario framing. | Run a named-test invocation that selects zero tests and a separate early-return boundary test. Preserve zero selection and keep the unwitnessed boundary open. |
| C2 `generated.rs` | `after_tool → generated::after_read`. `generated::within` and `ends_event` also serve hook dispatch and prompt probing. The direct CLI test expects an addition. | Developer evidence desk Find generated source uses search, file reads, imports or `find_code`. Retire automatic generated-owner injection and shared dispatch helpers once their last callers move. | A generated file has a maintained generator and a handwritten neighbor. Open the generator/output relationship by cited source and confirm both reads are silent. |
| N28 `receipts.rs` and child tests | Prompt and post-tool paths in `answer`, failure-link observation, `admission.rs` and `repro.rs`. CLI tests assert named prompt creation and one-time delivery. | Retire prompt-gated receipt caching and rendering. Keep Core parser/capture, safe IPC admission and typed trail receipts. | Two identical command lines produce distinct execution IDs. A failed receipt stays with its own execution. A rerun that never completes stays unknown. |
| N9, N14, N15, N21, N22, N27, N36 and N41, `adversarial/scenarios/<ID>.toml` | Historical adversarial schema/harness only. The scenario switches are absent from live `AssistSettings` and have no current dispatcher arm. | No compiled producer to replace. Ordinary evidence remains available for bounds, runbooks, architecture, issue routing, logs, decisions, reports and upgrade sources. | Compile the removal tree and check those eight switches against the source catalog. A case with no active producer should have no replacement hook behavior. |
| `adversarial.rs`, `adversarial/`, `crates/airk-cli/tests/{bearing_adversarial,bearing_replay}.rs`, `tests/{adversarial,bearing}/` under `airk-cli` | Service `#[cfg(test)]` module, CLI auto-discovered test targets and `scripts/dev/bearing-grade.ps1`; `scripts/bearing-adversarial/` references the scenario path. | Remove live tests and fixtures dedicated to expected Bearing additions after review. Identify historical replay and generator scripts that require a Bearing revision and preserve the closure's retained replay and analysis tools. | Compiler/Clippy prove the remaining targets compile, and the repository link check accounts for documentation references. The replacement tests keep independent expectations without deriving them from the retired catalog. |
| `failure_link.rs` and its tests, `crates/airk-core/src/agent_assist/hook/failure_link.rs`, `crates/airk-cli/tests/bearing_failure_link.rs` | Pre/post branches and `failure_link_enabled` in service, method admission in `service_runtime.rs`, and `airk`'s feature-gated `replay_paired_hook_fixture`. Adapter `edits.rs` and `command_result.rs::start` currently use the same evidence types. | Retire the synthesized test-to-edit join, shadow path and output-enabled test fixture. Preserve attributable command observation and scoped edit-range parsing through the trail owner. Leave the held C# and Python joins on the preserved Bearing ref. | A test failure and an edit coexist in one session. Read distinct evidence in the trail, keep any related-but-unopened location as a lead, and verify zero hook output. |
| `agent_hooks.rs` `map_at_start`, `after_tool_read`, `related_after_read`, `prefetch`; `covering.rs`, `render.rs`, `budget.rs`, `admission.rs` | Hook dispatch and case modules. `covering/ranking.rs` issues hook-only background Focus work via `covering.rs`. The map, covering and related native endpoints call their own Kernel reads. | Retire hook-time retrieval, reranking, rendering, fact charging and repeated-map/fact rules. Keep explicit reads and the normal call-time budgets of those reads. | Each setting alone enables its named explicit read. Run start/read/edit hooks with all settings on and instrument the service for zero hook-driven reads, rank calls or added text. |
| `crates/airkctl/src/agents/{manage.rs,config/hooks.rs}` and `crates/airk-core/src/agent_assist/settings.rs` Codex output-limit path | `manage.rs` constructs `Wanted::codex_context_limit` from `AssistSettings::codex_context_limit`. Registration `entry` uses `MAP_EVENTS` for `additionalContextLimit`. Configuration and CLI tests expect that field. | Retire the managed output-limit field and its caller chain. Preserve unrelated map size settings if the on-demand read still uses them. Review compatibility for stored keys with the settings owner. | Repair an old Codex configuration containing the field. Check AIRK entries, command strings, event ceilings, and byte preservation for unrelated settings and hooks. |
| `crates/airk-mcp/src/{hook_rank_permit.rs,lib.rs,local.rs}`; settings rows and hook-only ranking/model branches | `covering.rs` issues the permit. `CoveringTestsArgs`, local routing and the covering handler accept and consume it. Kernel `related.rs` also has a hook-specific model caller. | Remove the prompt-clue permit corridor after checking native callers, including the ingress argument schema and catalog. Keep ordinary `related_code` ranking policy and native covering reads. | Explicit covering tests return the same qualified facts without a hook permit. Hook callbacks never invoke scoring. Treat changes to active request or response shapes as compatibility decisions before editing. |
| `crates/airkctl/src/hook.rs` `render_claude`, `render_copilot`, `render`; associated tests | `run`, renderer tests and the paired Bearing test export. CLI `Command::Hook` is the public entry point. | Remove rendering and continue the recording adapter. | Spawn the real command for the three registrations under all mixed combinations above, with both output streams captured byte-for-byte. |
| `crates/airkctl/src/{hook/prompt_context.rs,hook.rs}` prompt extraction and `crates/airk-core/src/agent_assist/{prompt.rs,prompt/}` | Adapter prompt request/fallback, `hook.rs` re-exports, Core session state, service prompt dispatcher, MCP hook ranking permit and old test harnesses. `prompt/` includes `cue.rs`, `intent.rs`, `request.rs`, parity fixtures and the test-only `source_grounding_study.rs`. | Retire prompt inspection, case activation and prompt-derived ranking. Preserve private study data and historical study tooling. | Submit a vendor prompt containing canary identifiers and a fake secret. Inspect transport payloads, private persisted bytes and diagnostics for zero canary text or clue derivatives. Verify turn correlation by the next eligible event. |
| `AgentHookPromptContext`, legacy `HookEventKind::UserPromptSubmit` fields and hook reply additions in `crates/airk-core/src/{service.rs,agent_assist/hook.rs}` | I1 dispatch and request budgets, Admin and management exhaustive matches, old and new adapter requests, capability and replay tests. | Keep legacy wire compatibility as needed for a silent mixed pair. Verify accepted legacy fields can be ignored and legacy replies contain no addition. Remove or revise published shapes only after a recorded contract decision. | Drive the real legacy prompt probe and fallback against the new service. Verify bounded refusal or compatible empty reply, zero client output, and no vendored prompt data in the trail. |
| `revision_history.rs` and its shared `store.rs`, `verified.rs`, `recognizers.rs` and version/history helpers under `revision_history/` | Frozen revision-history producers, `regression.rs` (`ReviewRange`), `api_docs.rs` (`declaration_history`), and their tests. | Retire shared helpers when the last frozen caller is removed. Current native source reads remain with their own publication and revision contracts. | In the N1 and N11 replacement checks, compare only admitted publications and keep unavailable history visible. Compiling the service and integration targets verifies the old shared caller graph is gone. |
| `agent_hooks/{frontmatter,layout,projection,search,text,evidence,session_evidence}.rs` and children, `agent_assist/{session.rs,hook/evidence.rs}` | Frozen cases, ordinary hook admission/ranking, old turn tickets, receipt/reproduction caches, and internal tests. `hook/evidence.rs` also supplies bounded adapter evidence and the public `airkctl::project_indexed_result` export through `hook/indexed_result.rs`. | Prune case-only callers after compiler proof. Move any retained source admission or locator projection to its actual owner. Keep public indexed-result projection and bounded evidence needed by the trail. | Reuse indexed-envelope tests and prove a real indexed result pins the correct publication and range. A neighboring root, stale publication or candidate-only location cannot establish a read. |
| `agent-sessions.json`, `agent-trace.jsonl`, `agent-trace.1.jsonl`, `agent_assist/session.rs`, hook case settings and `AgentSessions` | Hook state load/save and trace emission, `airk agents sessions` list/clear, IPC enums and regression tests. Study scripts consume old trace files. `AgentSettings` also serves live on-demand reads and remains a shared boundary. | Retire writes of supplied-fact cache and hook-addition traces. Keep existing legacy files and study consumers available to the preserved revision. Review disposition of list/clear and legacy settings before removing their live dependencies. Keep `agent-silent-folders.json` and its user command. | With recording off or in a silenced folder, observe zero payloads and sequence allocations. With recording on, reopen accepted events using the Store and trail read. Preserve ongoing settings and old-file compatibility according to the reviewed contracts. |
| `crates/airk-service/tests/agent_hooks_evaluation_literals.rs`, `crates/airk-cli/tests/agent_hooks.rs`, `crates/airkctl/tests/agent_entries.rs` | Cargo auto-discovered targets. The literal audit scans hook, prompt and case modules. The CLI tests check injection, registered entry shape, receipt routing, transport parity and indexed-result behavior. | Remove expectations that require an addition. Keep generic checks for evaluation literals where their source scope survives, current registration and endpoint admission, native reads, and indexed observations. | Run the surviving registration, privacy and canonical-read tests with replacement hook/receipt cases. Update any path-based audit scope to match maintained sources. |

Bearing refs and the retained originals are preservation boundaries. Decision 10 leaves the `bearing-frozen/*` and `bearing-hold/joins-746c983d` references untouched. Preserve all folders and records in the Arbiter retention policy. The deletion table pertains to maintained source and fixtures on the Workbench branch. [Bearing closure](../../history/campaigns/bearing/FAILURE.md#what-remains) · [Study data retention](../../history/campaigns/arbiter/study-data-retention.md)

## Evidence and next review

Existing test anchors are the temporary-profile lifecycle in [`agent_entries.rs`](../../../crates/airkctl/tests/agent_entries.rs), the three neutral adapter translations and scoped indexed-result checks in [`hook/tests.rs`](../../../crates/airkctl/src/hook/tests.rs), the [Core receipt and wire cases](../../../crates/airk-core/src/agent_assist/receipt/tests.rs), the [dotnet and pytest console cases](../../../crates/airkctl/src/hook/command_result/tests/console.rs), the [native covering tests](../../../crates/airk-kernel/tests/covering_tests.rs), and the [CLI/MCP agent-read comparison](../../../crates/airk-cli/tests/mcp.rs). The [Store tests](../../../crates/airk-store/src/service/workbench_records/tests.rs) check disabled writes, capture, retry and concurrency. These identify the base test locations. The end-to-end hook-to-trail and settings-enabled tests in this draft are implementation acceptance criteria.

After contract review, the agent-host owner can port the recorder and adapt the registration tests. The trail and native-read owners need to settle lifecycle and standalone session correlation, typed receipt admission, the three settings controls, and any legacy wire and sessions-command changes before those behaviors are claimed. Preserve the existing wire schemas and 1D format until the owners have recorded any needed contract amendments. Implement and review the replacement tests before deleting reviewed source. Compare complete inputs and results on a disposable indexed fixture through real CLI/session, browser/VS Code and public MCP routes where available.

The deletion-branch check is a fresh compilation of the affected libraries, binaries and test targets with warnings denied, followed by focused Nextest without an empty selection. Use the worktree-owned target and reviewed feature scope. The implementation owner should start with:

```powershell
$env:CARGO_INCREMENTAL = '1'
cargo clippy -p airk-core -p airkctl -p airk-ipc -p airk-service -p airk-kernel -p airk-mcp -p airk-cli --all-targets --no-default-features --locked --timings -- -D warnings
cargo nextest run --profile ci -p airkctl --no-default-features --locked --timings -E 'test(hook)'
cargo nextest run --profile ci -p airk-kernel --no-default-features --locked --timings --test agent_tools --test covering_tests
cargo nextest run --profile ci -p airk-cli --no-default-features --locked --timings --test mcp -E 'test(find_code_and_related_code_read_alike)'
```

Add the new hook-to-trail integration, mixed executable/service and on-demand settings tests to the focused selection by their landed test identities. Include the workspace all-targets/all-features Clippy gate before declaring all caller paths removed. Capture removed names and compare Bearing ref identities before and after the implementation. [Validation matrix and command reference](../../../CONTRIBUTING.md#agent-validation-matrix)

Step 1 evidence is source inspection and documentation verification. The deletion tree does not exist yet. The Windows guard verified the effective account, default owner and ownership probe as `TYAI\tdotn`, SID `S-1-5-21-3678370870-3858642417-826968105-1002`. The Cargo cache and lock candidates passed checked ownership when rooted at the human-owned Cargo home. The broad user-profile boundary is SYSTEM-owned and was refused. Implementation builds can use the checked Cargo home and a checked worktree temp directory for child-process outputs. No Clippy, Nextest or vendor hook runs support this draft.

# README candidate notices before 1.9

These notices led the root README during the 1.8.x candidate series and the Workbench v2 work. They describe their original inputs and may name retired commands, layouts or setup behavior. They do not override the current product contract. They moved here from the root README on 12 December 2026, for the 1.9.0 release.


These dated notices describe their original inputs and may name retired commands, layouts or setup behavior. They do not override the current split contract above.

**README opening before the Workbench v2 rewrite (moved 6 December 2026).** These paragraphs led this README until the rewrite above. They are kept verbatim and describe their original sources; the Arbiter research credits moved to [Development and records](../../README.md#development-and-records).

**Current source version: 1.8.219.** This Workbench candidate bundles the gte scorer for offline Search and Screen context ranking. Both settings default on. This candidate uses CPU on every platform. [Source candidate](../../docs/releases/release-1.8.219.md)

**Agent tools in the 1.9 candidate.** On a connected index, ask the agent to use `find_code` to locate a definition, its uses, or a text passage. Give `related_code` a symbol, a path, or a proposed change to find relevant locations for a change or trace. Use `airk_help` for questions about AIRK. Use `read_document` for indexed Word, Excel and PDF text with original locators. `trail_query` and `read_work` read the Workbench trail and saved records. [Agent tool contract](../../crates/airk-core/src/agent_assist/CONTRACT.md)

The Bearing source follow-up gives case authors shared developer request recognition and bounded working-tree verification of session evidence. Each case decides when to engage. [Hook contract](../../crates/airk-core/src/agent_assist/CONTRACT.md#shared-bearing-activation)

The [Bearing phase 2 route proof](../../docs/history/campaigns/bearing/analysis/phase2-route-proof.md) records the installed Windows hook's Cargo receipt and delivery results.

The Windows Claude Code hook can send bounded `dotnet test` and pytest failure lists on the same installed receipt request as Cargo. [Console receipt contract](../../crates/airk-core/src/agent_assist/CONTRACT.md#console-failure-lists)

The phase 3 source adds an opt-in failure link for a witnessed Cargo library test failure after an edit. The switch defaults off and supports shadow tracing. [Failure-link decision](../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a73-prove-a-failure-link-from-a-reported-test-to-a-session-edit)

Install AIRK Service separately from the optional VS Code extension. The service works with the `rk` command-line shortcut (`airk`) and HTTP agents without VS Code. The [CLI guide](../../docs/cli.md#run-commands-with-rk) shows Windows, macOS and Linux installation/PATH requirements and local portable invocation. A verified portable pair supports package-local `./rk service setup --portable --program <absolute runtime folder>` on macOS/Linux or `.\rk.cmd service setup --portable --program <absolute runtime folder>` on Windows (see [portable invocation](../../docs/cli.md#run-commands-with-rk)); interrupted setup resumes with `service setup --resume <absolute original private request>`. Standard installers support explicit silent operation; verification, native ownership and any required reset acknowledgement still apply. See [installation](../../docs/product/setup/service-installation.md) and the generated [CLI reference](../../docs/cli-reference.md).

**Agent hooks in the 1.9 candidate.** Connecting Claude Code, Codex or VS Code / GitHub Copilot attempts to install user-level hooks. AIRK can create a missing hook file in an eligible private directory. An existing ordinary profile requires manual editing under AIRK's configuration retention policy. Run `rk agents hooks status --client codex` (or `claude` or `copilot`) for the file path, installed command and per-event status. Follow the [manual setup, repair and removal instructions](../../crates/airk-core/src/agent_assist/CONTRACT.md#manual-hook-setup-repair-and-removal). In Codex, open `/hooks` to review and trust them. Repeat this after a repair changes the command or its limits. A Codex sub-agent can see both the parent session's map and its own.

With covering tests enabled, a successful source read can add one representative test that directly uses a member in the returned lines. Set `hooks.covering.onRead` to `false` for edit-time suggestions only. Set `hooks.prompt.ranking` to `literal` to use clues from the current prompt when choosing between verified tests. The default is `off`. [Hook settings and delivery rules](../../crates/airk-core/src/agent_assist/CONTRACT.md)

In Copilot CLI 1.0.117, the main agent received covering tests after a tool call. Neither tested sub-agent received tool facts. The `explore` sub-agent missed its start map. The `general-purpose` sub-agent received one in the probe, although Copilot documents that it emits no start event. Map delivery to either sub-agent is unreliable. VS Code delivery remains unverified. [Known client limits](../../docs/history/campaigns/arbiter/knownissues.md#agent-hooks-in-the-19-candidate)

In browser Admin, **Evidence** lets you inspect citations and check their sources. **Review** shows Git changes and candidate impacts and tests. In VS Code, the main **Workbench** editor lets you inspect cited evidence and choose what to send to an agent. Native Admin keeps credentials and request custody in the native owner; uncertain outcomes retain their original identity and never authorize automatic replay. Complete native evidence, provenance, continuations and errors remain available for inspection and export.

The service embeds MiniLM for indexed retrieval and gte-reranker-modernbert-base for offline Search reranking and Screen context selection. Both models run on the CPU. Both scoring settings default on. Run `airk scoring status` to inspect the model, verification and CPU scoring readiness. Product Help shares a generated catalog across interfaces and stays available where bundled.

**Agents need no token (U110, 15 November 2026).** Coding agents connect to the service's `http://127.0.0.1:<port>/mcp` endpoint with no credential; any `Authorization` header is ignored, and any local process that can reach 127.0.0.1 can read every index. Since local trust plan C (23 November 2026) loopback is plain HTTP: there is no AIRK CA or certificate trust step, and `rk agents endpoint` prints the URL. `rk agents connect --client claude|codex|vscode` (or **AIRK: Connect and Repair Agents**) writes the endpoint URL and `X-AIRK-Response-Mode` in the MCP entry and reports hook setup separately; `rk agents repair` strips tokens and credential helpers from older entries. Agent reads use the connection’s configured scope or the workspace default. Management lists indexes and index sets, and `rk scope defaults` shows saved workspace defaults. See [agent setup](../../docs/product/setup/agent-integration.md). In the current source, `rk --output json agents manual --client codex --project-folder "<absolute project folder>"` returns the exact target file, format and complete entry; replace `codex` with `claude` or `vscode` for those clients. Merge that entry into the named file while preserving other settings. Automatic editing can refuse a folder whose complete file and recovery copy cannot be protected. The UI exposes the same entry under **Set up manually**. Sealed Windows R3 assets, packages and signed client/model checks pass under their recorded candidate identity; installed qualification remains open. Regenerate the entry after a service port change. Older notices below that mention agent tokens, credential helpers or open connections are historical.

**Advanced split source checkpoint (13 November 2026).** P0 restores extracted
component test ownership and the `airk` one-shot command stack. The first P1
correction fences automatic scope switching/reselection and retains both
revocation obligations of an uncertain lease renewal. Exact-entry removal keeps
reviewed agent rows across confirmation and repair, revalidates live entries and
retains partial action errors. Admin job details and catalog pages fence stale
replies and retain retry successor receipts. Native Admin outcome handling and UI receipt controls retain original
requests through uncertain outcomes and page/index navigation within a live
browser session. Reload and browser reply-loss recovery remain unqualified. Candidate version remains 1.8.35;
existing installer/VSIX receipts describe their original
sources. See the [execution ledger](../../docs/history/campaigns/simplify/one-process-ledger.md).

**Split Phase 4: `airksvc` and `airk` (unpublished, non-shippable interim).**
`airksvc` is now the service only. `airksvc` with no arguments starts the installed
service in the background (through the `airk` installed beside it), or says
that it is already running. With any other arguments it says that `airksvc` takes
no commands and that `airk` is the CLI, and reports whether the service is
running; it starts nothing. `airk` is the command-line client. It carries
every surviving command with the same argument names and output, for example
`airk status`, `airk search`, `airk tools call`, `airk index`,
`airk service start|stop|status` and `airk agents connect`. Until the
Phase 7 setup role and installer replace them, the pre-split `runtime …`,
`setup`, `uninstall`, `host` and `service legacy …` operations are reachable
only as `airksvc __airk_role setup-interim <arguments>`. The installer and the VS
Code extension are being reworked under the [split plan](../../docs/split/split-plan.md)
(Phases 6–7). Until then, the installation and extension text below describes
the pre-split product; on this branch the extension still starts the retired
`airk service session`.

**Historical 1.8.35 split candidate (13 November 2026).** Its manifests and lockfiles were synchronized at 1.8.35 for the local Windows AIRK Service installer and VSIX; this notice describes that earlier checkpoint. The Explorer's Management › Agents connects Claude Code, Codex or VS Code / GitHub Copilot with one click through an **open** connection whose default scope is the window's search scope and follows it; agent choice is off by default, so an agent reads only, or narrows within, its assigned scope (with choice on it can list and name any index, `list_indexes`). Search scope is the union of the checked index sets and indexes, indexes and index sets have descriptions, multi-index reads take `limit_per_index` and read their indexes concurrently, the Workbench can read named indexes and sets, and `airk` gains `agents connect --open`, `agents default`, `tools call --index/--set/--connection` and `library describe` (U104–U109). See the [1.8.35 record](../../docs/releases/release-1.8.35.md). The 1.8.34 and earlier text below is dated history.

**1.8.34 split candidate (13 November 2026).** Manifests and lockfiles are synchronized at 1.8.34 for the local Windows AIRK Service installer and VSIX. A new index is readable at once (setup creates an index set named after it; older indexes get **Make readable** in AIRK Admin), AIRK Admin and the Explorer show live indexing progress, and the Explorer offers Index now, Pause/Resume, watching on/off, Retry and Cancel, usage and recent activity (U103). See the [1.8.34 record](../../docs/releases/release-1.8.34.md). The 1.8.33 and earlier text below is dated history.

**1.8.33 split candidate (13 November 2026).** Manifests and lockfiles are synchronized at 1.8.33 for the local Windows AIRK Service installer and VSIX. Index setup works on a new installation (the installer creates its data and cache folders; refused setups say why), path fields have a **Browse…** folder dialog served by the service, and AIRK Admin's Agents, Usage, Activity and Help pages are readable, with manual MCP configuration for each agent. See the [1.8.33 record](../../docs/releases/release-1.8.33.md). The 1.8.32 and earlier text below is dated history.

**1.8.32 split candidate (13 November 2026).** Manifests and lockfiles are synchronized at 1.8.32 for the local Windows AIRK Service installer and VSIX. 1.8.31 never created its index catalog: the service now creates it on its first start, so the Index library, AIRK Admin and index creation work on a new installation; `airk` commands also find the installed service without `--service-runtime-dir`. See the [1.8.32 record](../../docs/releases/release-1.8.32.md). The 1.8.31, 1.8.30, 1.8.29, 1.8.27, 1.8.26, 1.8.25 and 1.8.24 text below is dated history.

**1.8.31 split candidate (12 November 2026).** Manifests and lockfiles are synchronized at 1.8.31 for the local Windows AIRK Service installer and VSIX that complete index creation: the admin Index library and Usage pages, `airk library` and service management commands, typed confirmation for destructive steps, Storage cleanup and Windows sign-in startup, window search scopes, and a read-only Explorer Indexing view with **Open AIRK Admin**; see the [1.8.31 record](../../docs/releases/release-1.8.31.md). The 1.8.30, 1.8.29, 1.8.27, 1.8.26, 1.8.25 and 1.8.24 text below is dated history.

**1.8.30 split candidate (12 November 2026).** Manifests and lockfiles are synchronized at 1.8.30 for the rebuilt local Windows AIRK Service installer and VSIX (upgrades with VS Code open, setup's process scan, stdio agent-entry cleanup, downloads link); see the [1.8.30 record](../../docs/releases/release-1.8.30.md). The 1.8.29, 1.8.27, 1.8.26, 1.8.25 and 1.8.24 text below is dated history.

**1.8.29 split candidate (12 November 2026).** Manifests and lockfiles are synchronized at 1.8.29 for the rebuilt local Windows AIRK Service installer and VSIX (stuck pre-split retirement taken over, installer progress page); see the [1.8.29 record](../../docs/releases/release-1.8.29.md). 1.8.28 was not used; the 1.8.27, 1.8.26, 1.8.25 and 1.8.24 text below is dated history.

**1.8.27 split candidate (12 November 2026).** Manifests and lockfiles are synchronized at 1.8.27 for the rebuilt local Windows AIRK Service installer and VSIX (Management version line); see the [1.8.27 record](../../docs/releases/release-1.8.27.md). The 1.8.26, 1.8.25 and 1.8.24 text below is dated history.

**1.8.26 split candidate (12 November 2026).** Manifests and lockfiles are synchronized at 1.8.26 for the rebuilt local Windows AIRK Service installer and VSIX (old-extension guard, Windows upgrade process scan); see the [1.8.26 record](../../docs/releases/release-1.8.26.md). The 1.8.25 and 1.8.24 text below is dated history.

**1.8.25 split candidate (12 November 2026).** Manifests and lockfiles are synchronized at 1.8.25 for the rebuilt local Windows AIRK Service installer (pre-split retirement fix); see the [1.8.25 record](../../docs/releases/release-1.8.25.md). The 1.8.24 text below is dated history.

**1.8.24 first split candidate (12 November 2026).** Manifests and lockfiles are synchronized at 1.8.24 for the local Windows AIRK Service installer and UI-only VSIX of the split; see the [1.8.24 record](../../docs/releases/release-1.8.24.md). The 1.8.23 text below is dated history.

**Stopped source checkpoint (10 November 2026).** Manual installation of the
1.8.23 candidate reported an HTTP cleanup refusal. The native eligibility fix
is committed but untested. No installer was rebuilt for that fix. Installer
repair, builds and qualification are stopped at the user's direction; retained
artifact receipts describe their original inputs.

**1.8.23 Windows debug manual-test candidate (10 November 2026).** This
unpublished correction removes automatic index creation from Reconnect and makes
installation through **1.9.0 inclusive** fully uninstall the owned predecessor,
including the same build, before starting empty. Ordinary editor reopening only
reconnects. The [1.8.23 working record](../../docs/releases/release-1.8.23.md) describes
the source changes and remaining gates. The Windows debug runtime, native ZIP and VSIX have been built and package-verified. Native/extension source manifests and lockfiles are now
synchronized at 1.8.23; scoped native and extension checks and package verification passed. Full release qualification remains pending.

The previous [1.8.22 manual-test artifact](../../docs/releases/release-1.8.22.md) failed
this policy: Reconnect created an index before rejecting its valid search scope.
Its original version, hashes and failed evidence remain unchanged. The
[task ledger](../../docs/history/campaigns/simplify/one-process-ledger.md#manual-test-installer-correction-10-november-2026)
records reproductions and source validation. Installed-editor acceptance and Linux/macOS qualification of 1.8.23 remain
pending. Publication remains a separate action.

**One resident process:** exactly one `airk.exe` stays resident per user and
installation: the AIRK service. Indexing, cleanup and source watching run
inside it. Each VS Code window adds one window helper (`airk session`
after the split) that exits with the window. Commands you type, installer steps, at most one
PDF parser and a `tools shell` you open are the only other AIRK processes.
Stable, preview and custom installations each have their own service. See
[process ownership](../../docs/architecture/process-model.md).

**Service lifecycle:** every installation and upgrade registers per-user login
startup (Windows Task Scheduler or a Linux user systemd unit), unless you ran
`runtime login uninstall` (now reachable only through the interim setup role). The service never exits when idle, keeps
running after VS Code closes and starts again after a reboot. If the operating
system refuses the registration, AIRK starts on demand instead and reports why.

**Agents connect directly over HTTP:** agents use the service's
`http://127.0.0.1:<port>/mcp` endpoint, and no AIRK process runs per agent.
The endpoint takes no token or credential. After a replacement, use
**AIRK: Connect and Repair Agents** to repair an agent entry for an existing
index. See [agent setup](../../docs/product/setup/agent-integration.md#reconnecting-after-a-replacement).

**Fresh installation.** Setup completes the owned predecessor's uninstall
before placing the new install, including when reinstalling the same build.
The successor starts with a fresh installation identity, catalog and state.
Choose sources and index them in **Index library**. Setup leaves original
source files alone and blocks if it cannot prove shutdown or complete owned
cleanup. Reopening the editor reconnects to the current service.

1.9 is the first compatibility baseline. Compatibility work starts after
that release. See [installation and recovery](../../docs/product/setup/service-installation.md#workbench-clean-reinstall).
Management → Service → Runtime → **Complete runtime diagnostics** opens, copies
or exports the full cached native JSON with its capture time. It makes no new
native read; summary copies disclose their subset. Cached data is not live proof.

Historical r26/r29 packaging and pre-baseline migration experiments retain their
original identities in the working records and fixture compatibility matrix.
They do not define the current clean-break path. The authentic two-index
1.8.11 to 1.8.16 native reset passed within its recorded scope; installed-editor
and broader release qualification remain separate.

The [1.8.16 rebuild record](../../docs/product/setup/upgrade-rebuild-fallback.md) documents the
earlier reset experiments and their qualification.

[Standalone CLI onboarding](../../docs/product/setup/agent-integration.md#standalone-onboarding-without-vs-code)
is implemented on this branch for setup without VS Code: native service
discovery, reviewed index scope and protected client launch. Scoped CLI tests
pass; actual client launch and installed acceptance remain pending. After split
Phase 4, `setup` is reachable only through the interim setup role and agent
enrollment is `airk agents connect`; neither edits `PATH`.
Standalone Windows/macOS/Linux installer source installs only the CLI/native
server; the VS Code extension remains a separate optional distribution.
Actual installer builds, signing and publication remain pending.
The [standalone Windows EXE](../../installers/windows/README.md) now adds its literal
`{app}\runtime` directory to user `PATH` only after native setup succeeds.
Its pending-to-owned receipt preserves existing raw entries and registry value
type; uninstall removes only the exact owned literal after confirmation and
successful native uninstall. This differs from the VSIX's existing reviewed
terminal integration. Inno compilation and real registry/signing round-trips
remain unqualified; the 13 static/mocked checks are not installed acceptance.

Installation does not replay saved indexes. It verifies predecessor process
exit and removes owned index storage, state and executables; incomplete or
unproven cleanup blocks successor setup. Existing terminals need reopening
to inherit installed CLI PATH changes. The 1.8.23 candidate required **Restart Extensions** when VS Code
still had the older loader in memory.
Public-release and full-matrix qualification remain incomplete. The
[working record](../../docs/releases/release-1.8.23.md) records the Windows debug candidate and pending installed acceptance scopes and preserves failed evidence.

**1.8.23 builds on the unpublished One AIRK implementation; its Windows debug candidate is built and package-verified.** The [One AIRK implementation](../../docs/history/campaigns/one-airk/one-airk.md) supplies the single-executable HTTPS runtime. The [1.8.23 working record](../../docs/releases/release-1.8.23.md) tracks this correction; 1.8.22 retains its failed manual-test evidence, and the 1.8.20, 1.8.19 and 1.8.18 records are dated history. The 1.8.16 and 1.8.14 records retain historical implementation evidence. Earlier binaries keep their original versions and hashes.

Legacy runtime, launcher and index formats are cleanup inputs. Installation
does not preserve their indexing authority or recreate their indexes. Old
AIRK-owned indexes, state, runtimes and launchers are removed only through proven
ownership and lifecycle checks. Unknown historical or unowned residue is reported
and cannot be treated as proven cleanup; this is not a universal purge of every
historical installation. Explicit new index setup establishes new authority.
Installed/platform qualification is recorded separately.

The service publishes its current loopback endpoint on `127.0.0.1` over
plain HTTP. Setup can retire the verified trust material of an owned HTTPS
predecessor. See the [local HTTP API](../../docs/product/interfaces/local-http-api.md) for endpoint
discovery and request admission.

The 1.8 candidate saved dismissed notices for the workspace across panel and window reloads. Its loader reopened the Explorer panel after detecting an extension replacement if the panel had been open. Installed-editor acceptance was recorded separately.

**Inherited 1.8.12 behavior:** Indexing has three tabs: **Search scope** selects local indexes and index sets with checkboxes; **Index library** creates and manages indexes, including **Delete index**; **Index sets** organizes reusable search groups. Choose indexes or sets and apply the selection; access details are handled internally. See the [historical 1.8.12 working-build record](../../docs/releases/release-1.8.12.md) for behavior and validation. The earlier 1.8.11, 1.8.10 and 1.8.9 records retain their dated evidence.

**MCP QA follow-up:** the working source preserves structured read failures, discloses unobserved filters and relationship limits, and aligns context inputs across interfaces. Terse capability replies summarize operation schemas; Full retains them. Validation results and remaining limits are recorded in the [QA evaluation](../../docs/history/reviews/mcp-qa-1.8.9.md).

Opening a trusted folder does not register or index it. Use **Indexes > Index library** to create an index with reviewed sources, storage and watching. In **Search scope**, check the indexes or index sets to search and apply the selection. Evidence reads and source verification do not start indexing.

**Setup and uninstall:** Successful setup or reconnection clears obsolete failure warnings. Current setup failures remain visible, and uninstall removes empty shell startup files that AIRK created. See [setup and uninstall guidance](../../docs/product/setup/vscode-extension.md) and the [branch review](../../docs/history/reviews/branch-v190-review-2026-11-06.md).

**Missing sources and storage:** the working source adds [reviewed index
retirement and cleanup](../../docs/product/setup/service-project-retirement.md) for removed files or folders.
The separate explicit legacy-index upgrade recovery and its **AIRK: Review
unavailable legacy upgrade index retirement** command were removed on
9 November 2026 with the in-place catalog upgrade; an older installation takes
the [clean break](../../docs/product/setup/service-installation.md#unavailable-legacy-index-during-upgrade)
instead. Healthy indexes keep their independent evidence; old grants are never silently narrowed. Post-P14
recovery has selected Windows native/process and Mac portable validation. Full
workspace and final installer qualification remain separate; see the working-build
record for current results and earlier failures.


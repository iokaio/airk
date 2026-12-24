# AIRK 1.9.1 implementation plan

> **Archived page.** It describes AIRK 1.9, the fixes planned for 1.9.1. For AIRK 1.10, read [the roadmap](../../../roadmap/README.md).

## Windows 1.9.15 owner test build, 18 December 2026

This update governs the current private build. The earlier screen and wave sections below record the larger 1.9.1 campaign. The owner held the installer for both fixes. [Decisions 169–175](../../../campaigns/workbench-v2/decisions.md) assign coordination to Codex, implementation to GPT-6.3 Astra and independent review of work by Astra to Antigravity. Grok reviewed the earlier timing and version commits by Sol. The [test log](user-test-run.md#issues) and [ledger](../../../campaigns/workbench-v2/ledger.md) carry observations and receipts.

| Step | Acceptance check | State |
| --- | --- | --- |
| UT-115 · Slow service startup | Allow 90 seconds after launch, 60 seconds per startup Health reply and 30 seconds for ordinary Health. Respect earlier deadlines. Retry only transient Health reads within the same readiness window. Confirm child exit, fatal errors, a delayed reply and original-request recovery. | The old code reproduced the frame timeout. Scoped Clippy and 20 selected tests passed on the correction. Grok reported no release blockers. |
| UT-117 · Shared Windows project folders | Every supported agent CLI must be able to connect despite inherited and Codex sandbox Modify grants. Test the existing project configuration for Claude Code, Codex and GitHub Copilot. Save a private, durable copy first. Verify and edit the same file under exclusive access. Preserve permissions and unrelated entries. Refuse unsafe or conflicting targets without overwriting them. Verify recovery after an interrupted write. Keep the current replacement method for private files. | Astra committed the change. The Windows run passed 86 selected tests using real NTFS files and simulated sharing grants. Antigravity found no blockers. Live laptop testing remains. |
| Integrate and review | Resolve blocking findings, verify both changes together, check synchronized 1.9.15 versions, generated assets, repository checks and whitespace. Preserve decision 168 and its four Windows exceptions. | Both reviews complete. Combined Clippy, 110 focused Windows tests, 37 installer-source tests, repository and version checks passed at 1dae9dd21. |
| Deliver one signed installer | Verify the signed Windows service installer, version, payload and SHA-256. Copy it to D:\airkinstallers\Windows\1.9.15 and verify the copy. No VSIX, other platforms, local installation or publication. | Signed and verified at the requested destination. Only the Windows installer was built. |
| Owner laptop test | Run the upgrade, check service health, version and setup receipt. Use Connect in a shared project and confirm existing entries and permissions survive. Keep the earlier extension warning (UT-116) separate until its skipped file and reason are known. | Installer delivered. Owner testing remains unverified. |

The owner will test the installer. Under decision 175, suspend 1.9.x after the backup push. No PR, publication, deployment or announcement.

AIRK 1.9 will not be announced until 1.9.1 lets a new user get from a clean installation to a reviewed agent turn without help: install, add and index a folder, search it, inspect a passage, add it to context, choose an agent, preview and send. Every step must either work or say, next to the control, why not and how to fix it. This plan turns the [1.9.1 fix inventory](README.md) into work packages that the Claude Opus 5.5 coordinator can dispatch to Orca workers, and orders them so that shared foundations land before the screens that use them.

**Scope.** The work is remediation items 1 to 21 in the [fix order](README.md#fix-order). [Decision 135](../../../campaigns/workbench-v2/decisions.md) removed item 8a, Gemini CLI. The owner's nine choices of 13 December 2026 and decision D-03 settle the conflicts with the [simplification proposal](simplification.md#owner-choices-on-the-conflicts-13-december-2026). Each package also carries the simplification recommendations that the [Effect on the 1.9.1 plan](simplification.md#effect-on-the-191-plan) table marks as replacing or changing it, and those it marks as supporting where the package already changes that control. On 13 December 2026 the owner also made the ten After designs the target for 1.9.1 and added the ten changes they show that no package carried ([decision 113](../../../campaigns/workbench-v2/decisions.md)); see [Screens](#screens). Other simplification work enters only by owner direction and gates only the work it changes. [Decisions 109 to 111](../../../campaigns/workbench-v2/decisions.md) fix the contract changes: one route per Workbench rail entry and live vector-build file counts beside `WorkProgress`. Decision 135 replaced 111.

**Authority.** The owner authorized implementation on 13 December 2026: the pairs may start, agents may make local signed-off commits on package branches, and `fix/1.9.1-fixes` may be pushed to `origin` as a backup. No pull request, merge to `main` or publication is authorized. The inventory states that the owner approves each fix before work starts, so each package begins only after the coordinator records that approval and any owner decision the package still depends on. [AGENTS.md](../../../../AGENTS.md) and [CONTRIBUTING.md](../../../../CONTRIBUTING.md) govern execution identity, validation and release.

**Gates before announcement.** 1.9.1 is ready to announce only after all of the following:

- every package is integrated on `fix/1.9.1-fixes` with an independent review;
- no finding is Open in the [findings tracker](findings-tracker.md), and every changed control has a complete [control record](#proof-for-every-changed-control);
- every [end-of-wave check](#end-of-wave-checks) has passed;
- the owner has approved before-and-after screenshot galleries for every changed screen;
- every control has a tested failure state;
- a cheap seven-agent UI audit of the candidate finds no remaining blocker;
- an agent and then the owner have walked the first-run path on a clean machine with a clean user profile and no agents configured;
- the candidate passes [Before a release PR](../../../../CONTRIBUTING.md#before-a-release-pr) on Windows, in WSL and on Mac Neo, including the guarded installed suite and the owner's manual checklist;
- hosted CI has run once as confirmation, and the owner has authorized each release step.

**Critical path.** Land readiness and action feedback after the shared catalogs, then finish the Search → Inspect → Add to context journey and link it to the reviewed turn. The route contract and navigation catalog must land before the browser route and first-run entry points. All paths converge at one signed candidate, the clean-machine walks, local qualification, hosted confirmation and the authorized release. The 25 packages hold the requirements. They are built and approved as ten finished screens and the native work under them, in three implementation lanes and four waves, with the journey and all three platforms checked after each implementation wave. The owner added the third pair (lane C) on 13 December 2026.

## Work package sources

Each row is one set of requirements: its remedy, findings, acceptance and owned files. [Screens](#screens) decides what is dispatched together, in which lane and in what order. Where a row or a package block below names a different pair or dependency, the Screens section governs. Pair A is Claude Opus 5.5 with Antigravity; pairs B and C are each Codex GPT 6.2 Sol with Copilot on MAI Code 2, in separate seats. Grok 4.6 is a review seat outside the pairs ([decision 140](../../../campaigns/workbench-v2/decisions.md)). Sizes are S (one focused change), M (several files on one or two hosts) and L (cross-host, or native plus UI). Each package's dispatch block under [Package details](#package-details) gives the rest.

| Package | Goal | Governing source | Pair | Category | Size | Depends on |
| --- | --- | --- | --- | --- | --- | --- |
| WP-01 | Setup readiness and first run | [Remediation 01](setup-readiness-and-first-run.md) | A | product code, tests | L | G-OWNER, WP-02, WP-21, WP-08 catalog |
| WP-02 | Action feedback and errors | [Remediation 02](action-feedback-and-errors-fix.md) | A | product code, tests | M | G-OWNER |
| WP-03 | Installer first run | [Remediation 03](installer-first-run-fix.md) | C | product code (installers), docs, tests | M | G-OWNER, WP-05, WP-08 hook command |
| WP-04 | VS Code entry points | [Remediation 04](vscode-entry-points-fix.md) | B | product code, tests | L | WP-01, WP-02, WP-08 |
| WP-05 | Projects and terminology | [Remediation 05](project-spaces-and-terminology-fix.md) | A | product code, docs, tests | M | G-OWNER |
| WP-06 | Navigation between Management and Workbench | [Remediation 06](management-workbench-navigation-fix.md) | B | product code, tests | M | WP-21, WP-05, C-109, G-EVIDENCE |
| WP-07 | Agent conversation readiness | [Remediation 07](agent-chat-readiness-fix.md) | A | product code, tests | L | WP-01, WP-02, WP-08, WP-16 bookmark, WP-19 helper text |
| WP-08 | Agent catalog and discovery | [Remediation 08](agent-discovery-fix.md) | B | contract, product code, tests | L | G-OWNER, G-EVIDENCE, decision 112 (recorded) |
| WP-08a | Gemini CLI as a Workbench agent | Removed by [decision 135](../../../campaigns/workbench-v2/decisions.md) | — | — | — | — |
| WP-09 | Storyboard content and real review entry points | [Remediation 09](design-sample-content-fix.md) | A | product code, docs (Help), tests | M | G-OWNER (sample content), WP-21 |
| WP-10 | Inspect a passage where it was selected | [Remediation 10](inspect-passage-fix.md) | A | product code, tests | S | WP-02, WP-14, G-EVIDENCE |
| WP-11 | Add a passage to context with a visible outcome | [Remediation 11](add-to-context-fix.md) | A | product code, tests | M | WP-10, G-EVIDENCE |
| WP-12 | Evidence desk actions | [Remediation 12](evidence-desk-actions-fix.md) | A | product code, tests | M | WP-11 |
| WP-13 | One search behavior across hosts | [Remediation 13](search-consistency-fix.md) | A | product code, tests | L | WP-12, G-OWNER |
| WP-14 | Search status and collapsed details | [Remediation 14](search-notices-collapse-fix.md) | A | product code, tests | S | WP-02 |
| WP-15 | Context, pins and source comparisons | [Remediation 15](context-briefs-conflicts-fix.md) | A | product code, tests | M | WP-13, WP-09, WP-19, G-OWNER |
| WP-16 | Browser Workbench routes and retained state | [Remediation 16](browser-workbench-navigation-fix.md) | B | product code, tests | M | C-109, WP-21 |
| WP-17 | Browser Management pages | [Remediation 17](browser-management-pages-fix.md) | B | product code, tests | L | WP-01, WP-02, WP-18, WP-21, G-OWNER |
| WP-18 | Vector-build progress presentation | [Remediation 18](index-build-display-fix.md) | C | product code, tests | M | C-110 |
| WP-19 | Terminal input and recovery | [Remediation 19](terminal-workbench-fix.md) | C | product code, docs (Help), tests | M | G-OWNER, WP-05 |
| WP-20 | VS Code Management | [Remediation 20](vscode-management-fix.md) | C | product code, tests | M | WP-01, WP-18, WP-21, WP-08 |
| WP-21 | Navigation, terminology and Help catalog | [Remediation 21](shared-catalogs-and-wording-fix.md) | A | product code, docs, tests | M | G-OWNER, WP-05 |
| C-109 | Native admission for seven Workbench routes | [Decision 109](../../../campaigns/workbench-v2/decisions.md) and [remediation note](browser-workbench-navigation-fix.md) | B | contract, tests | S | G-OWNER |
| C-110 | Native vector-build progress contract | [Decision 110](../../../campaigns/workbench-v2/decisions.md) and [remediation note](index-build-display-fix.md) | C | contract, product code, tests | M | G-OWNER |
| C-111 | Gemini Workbench permission contract | [Decision 111](../../../campaigns/workbench-v2/decisions.md) and [remediation note](gemini-workbench-agent.md) | B | contract, tests | S | G-PROBE (mode admission only) |

## Gates that packages wait on

- **G-OWNER.** The coordinator records the owner's approval of the package's fix and of every owner decision still open in its dispatch block, with the recommendation it put to the owner. Reuse recorded approvals when they cover the same scope. An open decision holds only the work it changes.
- **G-PROBE.** The Gemini probe is cancelled (decision 135). At campaign start, compare the five existing agent CLIs' installed versions with their last qualification. Re-probe any changed or unqualified version before relying on it, and repeat that check on every CLI update. Record exact binaries, supported modes, observed behavior and receipts. Start with the qualified test fixture, and use the owner-provisioned CLIs for the installed journeys.
- **G-EVIDENCE.** The laptop observations the remedies still need ([#6](management-workbench-navigation-fix.md#evidence-still-needed), [#8](agent-discovery-fix.md#evidence-still-needed), [#10](inspect-passage-fix.md#evidence-still-needed), [#11](add-to-context-fix.md#evidence-still-needed)), recorded in the ledger. A package that names it may start its shared work without the evidence, but does not close the step that depends on the diagnosis until the evidence is recorded or the coordinator records that it is unavailable.

## Pairs, skills, reviews and Cargo targets

- **Pair A, Claude Opus 5.5 with Antigravity,** takes the shared UI foundations and the Workbench search, result, context and conversation packages, which share `packages/ui/src/workbench/roleSurface.ts` and the VS Code Workbench panel. Opus leads cross-host TypeScript; Antigravity brings its 1.9 cross-host review and Help ownership.
- **Pair B, Codex GPT 6.2 Sol with Copilot on MAI Code 2,** takes the native contracts, agent discovery and adapters, progress, terminal and installers, plus VS Code entry points, VS Code Management, browser navigation and browser Management pages. Sol leads Rust and contracts; Copilot leads host TypeScript delivery, which it owned in 1.9.
- **Pair C, a second Codex GPT 6.2 Sol with Copilot on MAI Code 2 pair in its own seats,** takes the work from lane B that touches no shared catalog or route files: the vector-build progress contract (C-110) and its presentation (WP-18), terminal input and recovery (WP-19), the installers (WP-03) and VS Code Management (WP-20). Lane B keeps the route and permission contracts, the agent catalog, navigation, VS Code entry points and the browser Management pages.
- **Skill.** `peer-implementation` (both peers alternate as writers) for packages that set a shared pattern or cross the Rust–TypeScript boundary, where two perspectives during design prevent rework. A producer with `peer-review` (one writes, the other reviews read-only before handoff) for contained packages. Each dispatch block names the choice and why.
- **Fresh pair per package.** Each package gets a new host and a new companion, so no pair runs long enough to lose context. The host launches its companion in the same worktree and passes it the dispatch brief. The pairs in this plan are explicit assignments and override the recommended workers in the peer skills. The `plan-coordinator` workflow is not used: it needs quality profiles this repository does not have, and a four-reviewer, two-adjudicator round is too heavy for each package.
- **Peer records.** Pairs keep turn records, assessments and scratch files under the ignored `.peer-skills-and-workflows/` folder of their worktree, never in tracked paths. The coordinator keeps the facts that matter in the ledger. An unresolved dispute after three rounds goes to the owner through the coordinator, with both positions unchanged.
- **Independent review.** Each change has a reviewer who did not write it. The other peer reviews the changes from the producer. The owner set the strategy on 14 December 2026 (decision 140). A large or behavior-heavy screen gets two independent reviewers: a Codex GPT 6.2 Sol seat that did not write the code, which runs it and tries to break it, and Grok 4.6, which checks it against the drawings, the wording and the edge cases. Their findings go back as one batch of fixes, then Sol rechecks once. Grok does no rechecks. The coordinator checks small fixes against a test that failed before the fix. Only a problem that blocks the release earns another round ([decision 143](../../../campaigns/workbench-v2/decisions.md)). Grok only reviews and writes no product code. The reviewer repeats the real-service check for a sample of the package's control records, including every control behind a blocker finding. The coordinator independently reviews every integration, including contract and security changes. Perform separately required formal reviews through their existing owners.
- **Cargo.** Each pair has one worktree with one Cargo target inside it, and only that pair's current driver runs Cargo there. The Mac Neo target (`192.168.68.60`) has one owner at a time: pair B by default. The coordinator hands it to pair C for a batch, and back, only after the current owner has cleaned it and its compiler processes have exited. "Cargo: none" means the package runs no Cargo.

## Command catalog

Dispatch blocks name commands by these IDs. Select the affected crate, test expression or package, report the selected test count, and treat zero selected as a failure. The [command reference](../../../../CONTRIBUTING.md#agent-command-reference) and [validation matrix](../../../../CONTRIBUTING.md#agent-validation-matrix) own these commands.

| ID | Commands | Use for |
| --- | --- | --- |
| K-DOCS | `pwsh -NoProfile -File scripts/check-repo.ps1` and `git diff --check`. Add `python scripts/dev/d6_archive_docs.py --check` for docs and release source | repository rules, links and whitespace |
| K-UI | `npm run typecheck --prefix packages/admin` and `node --test <affected files from packages/admin/test and packages/ui/test>`. Run `npm run build --prefix packages/admin` and `npm run check --prefix packages/admin` for regenerated assets. Batch `npm test --prefix packages/admin` at integration when required and for release | shared UI and browser changes |
| K-VSC | `npm run compile --prefix packages/vscode`, then from `packages/vscode` run `node --test <affected out/test/*.test.js or authored .mjs test files>`. Include `scripts/management-dom.test.mjs` for Management DOM changes. Batch `npm test --prefix packages/vscode` for release | VS Code extension changes |
| K-RUST | `cargo fmt --all -- --check`; `python scripts/dev-check.py -p <crate>`; `cargo nextest run --profile ci -p <crate> --locked --timings -E '<expression>'` | Rust changes, per crate |
| K-GEN | run the owning Rust schema test (`cargo test -p airkctl --lib contract_schema --locked --timings` for I2, or `cargo test -p airk-endpoint --lib admin_contract_schema_matches_the_checked_in_copy --locked --timings` for I3). Emit the schema and semantic cases through their owners, render with `python scripts/dev/contract_types.py <contract> --write` when the approved shape changes, then use `--check` | TypeScript generated from a Rust-owned contract |
| K-PARITY | the [per-surface selections](../../../product/interfaces/read-interface-parity.md#current-per-surface-selections) through the canonical handlers and affected real transports | any change to a CLI, Admin, Workbench or MCP read |
| K-SCRIPTS | `python -m unittest discover -s scripts/tests -p '<affected test file pattern>' -v`. For installer source and shortcut checks select `test_service_installer_source.py` and `test_installer_shortcuts.py`. For release restore dependencies, run `npm run compile --prefix packages/vscode`, then run full Python discovery | installer, packaging and script tests |
| K-NATIVE | `python scripts/check-service-clients.py --runtime-dir <matched-debug-pair-dir> --files 16 --model --report <receipt.json>` | native service, MCP or agent-launch changes |

## Shared steps with one owner

Several remedies describe the same step. Only the named package implements it; the others consume it.

| Step | Owner | Consumers |
| --- | --- | --- |
| VS Code Management readiness banner | WP-01 | WP-02, WP-20 |
| `requireReady` single notification (`alreadyNotified`) | WP-02 | WP-01, WP-04 |
| Copilot "in this window" switch and its gates | WP-08 | WP-01 (row R10), WP-20 |
| "Save this folder as the default scope" after connect and on `scope_required` | WP-08 | WP-01, WP-04 |
| "Index this folder" keeping its root (`openIndexing`) | WP-13 | WP-01 |
| `airk workbench --web` helper banner and failure messages | WP-19 | WP-07 (browser helper card) |
| Setup checklist component | WP-01 | WP-17 (browser Overview), WP-20 (VS Code Overview) |
| Shared progress formatter | WP-18 | WP-17, WP-20 |
| Destination catalog and the seven-entry rail | WP-21 | WP-06, WP-09, WP-16, WP-20 |
| User terms (`terms.ts`) | WP-05 | every package that changes visible text |
| Compose bookmark message | WP-16 | WP-07 |
| Pin to brief inside the opened passage (choice 3) | WP-10 | WP-13, WP-15 |

## Package details

Each block lists the simplification recommendations the package carries from the [Effect table](simplification.md#effect-on-the-191-plan), the files it owns, its pair and skill, its Cargo owner, its acceptance (always including a failure state shown next to the control), its commands and any owner decision still open. Open owner decisions go through G-OWNER with the stated recommendation.

### WP-01 · Setup readiness and first run

- **S-IDs.** S-165 rejected by choice 8 (controls that cannot act stay listed with a reason); supports S-007, S-014.
- **Owns.** New `packages/ui/src/setupReadiness.ts` and `packages/ui/src/setupChecklist.ts`; `packages/admin/src/overview.tsx` (checklist panel); `packages/vscode/src/management/panel.ts` and `packages/vscode/src/editorWebview/management.tsx` (readiness banner); `packages/vscode/src/workbench/panel.ts` (`SearchState.readiness`); `packages/vscode/src/airkctl/bootstrap/controller.ts` (every unmet prerequisite at once); the VS Code empty scope view in `packages/admin/src/workspaceDefaults.tsx` (shared with the editor). WP-05 and WP-19 present applicable readiness rows in the terminal from the same native observations.
- **Pair and skill.** A, `peer-implementation`: it sets the gating pattern every later package follows. **Cargo:** none.
- **Acceptance.** Unit tests with hand-written expected rows for a fresh install, a stopped service, an untrusted window, an index still building, an index in no project and a ready install. Each gated control stays visible, is disabled and shows the row's sentence and action beside it; Management still opens Service and recovery and Help while the service is stopped.
- **Commands.** K-UI, K-VSC, K-DOCS.
- **Owner decisions.** Client composition in `packages/ui` for 1.9.1 or a new `setup.readiness` operation (recommend client composition; an operation needs a contract decision). Search is never blocked on vectors, agents or scoring (recommend confirm). After connect, offer to save a scope default rather than save it automatically (recommend offer). Copilot stays opt-in per window (recommend keep).

### WP-02 · Action feedback and errors

- **S-IDs.** Changes S-143 (one label for the details disclosure, per D-12); supports S-006, S-075.
- **Owns.** New `packages/ui/src/workbench/actionFeedback.ts`; the `ActionStatus` renderer in `packages/ui/src/workbench/roleSurface.ts`; `presentError` in `packages/ui/src/errorCatalog.ts` and `packages/ui/src/additionalErrorMessages.ts`; `packages/vscode/src/workbench/panel.ts` and `webview.ts` (per-action state, coded refusals); `requireReady` in `packages/vscode/src/serviceExtension.ts`; `packages/admin/src/BrowserProjects.tsx`, `BrowserProjectPage.tsx` and `impact/BrowserImpact.tsx`; `ReportExport` in `packages/admin/src/usage.tsx`; the 401 page script and its CSP hash in `crates/airk-https/src/admin_plane/access.rs`.
- **Pair and skill.** A, `peer-implementation`: eight later packages consume the shared action state. **Cargo:** pair A target for the 401 page and CSP test in `airk-https`.
- **Acceptance.** A failed result action sets only its own `actions` entry and leaves `state.error`, `busy` and the search summary unchanged; a failed search reads "Search failed. <reason>". Every refusal reaching the webview carries a catalogued code; an uncoded host sentence is shown instead of the generic fallback; a failed copy selects the text and says how to copy it; a command run while the service is stopped gives one notification.
- **Commands.** K-UI, K-VSC, K-RUST (`airk-https`, Admin access/CSP), K-DOCS.
- **Owner decisions.** Decided 13 December 2026: `project_capacity_busy` gets improved catalog text now, and the full Core message stays a deferred 1.9.x item. Action errors appear only inline, and the page notice is kept for page-level failures.

### WP-03 · Installer first run

- **S-IDs.** None.
- **Owns.** `installers/windows/airk-service.iss` (finish `[Run]` entry, `SetupSucceeded`, finish text, plan page wording, shortcut name); the Linux `install.sh.in` and macOS install scripts (one shared finish template); `installers/linux/README.txt.in` and `installers/macos/README.txt.in`; the "AIRK Admin" sweep; tests in `scripts/tests`.
- **Pair and skill.** C, producer with `peer-review`: a contained installer change. **Cargo:** none for installer source and packaging checks.
- **Acceptance.** A packaging test finds the `[Run]` entry with `postinstall`, `skipifsilent` and the failure check; a failed finalization offers no launch; a silent install opens nothing; a fresh install shows "Review the installation plan" without the checkbox, and a predecessor fixture shows it; Unix PATH advice names the folder that holds `airk`, with and without `~/.local/bin`; both README first lines are valid single-encoded text; no user-visible "AIRK Admin" remains. The installed checks run in the release stage.
- **Commands.** K-SCRIPTS, K-DOCS.
- **Owner decisions.** Settled by decision 128: one "AIRK Management" shortcut, no offer to create `~/.local/bin`, and the uninstall file-in-use issue stays a known issue.

### WP-04 · VS Code entry points

- **S-IDs.** S-132 decided by choice 6 (the side bar always shows a small panel and never opens the Workbench or closes itself); S-134 rejected by choice 7 (gated commands stay listed and explain why); supports S-129, S-130, S-131, S-133, S-136.
- **Owns.** `packages/vscode/package.json` (walkthrough on context keys, command categories and titles, settings groups, the `editor/context` entry); `packages/vscode/src/serviceExtension.ts` (status bar command per state, gated notification, startup toast, install modal, review-setup-attempt state); the Activity Bar view provider; the launcher in `packages/vscode/src/workbench/index.ts`.
- **Pair and skill.** B, `peer-implementation`: a wide extension change with many states. **Cargo:** none.
- **Acceptance.** For `not_installed`, `stopped`, both `gated` kinds, `unverified` and `ready`, the status bar command and tooltip match the remedy's table; a gated window shows one notification; a failed setup attempt never renders as success; an empty selection opens the input box; the side bar panel lists setup state, Open Workbench, Open Management and recent projects and never opens the Workbench by itself.
- **Commands.** K-VSC, K-DOCS.
- **Owner decisions.** Keybinding for Search selection (recommend none). "Not now" lasts one window session (recommend).

### WP-05 · Projects and terminology

- **S-IDs.** Replaces S-022 (the Access tab goes, so it is not renamed); changes S-009, S-015, S-068, S-114; supports S-017, S-029, S-055, S-064, S-139.
- **Owns.** New `packages/ui/src/terms.ts`; visible strings in `packages/admin`, `packages/ui` and `packages/vscode`; `packages/admin/src/indexLibrary.tsx`, `BrowserProjects.tsx` and `BrowserProjectPage.tsx` (refresh callback, dead ends, Make readable only when needed); `crates/airkctl/src/cli/workbench/chat/live/project.rs` and `live.rs` (empty picker, `refresh`, setup key); `--for-folder` in `crates/airkctl/src/admin.rs`; the glossary in `docs/architecture/airk-architecture.md`.
- **Pair and skill.** A, producer with `peer-review`: the decisions are settled and the work is a sweep plus small fixes. **Cargo:** pair A target, for `airkctl`.
- **Acceptance.** A lint of rendered text rejects "index set", "project space", "Workspace switching", "Unnamed workspace" and "Switch workspace" outside JSON, details and IDs; a new folder's project appears without a reload; the empty picker offers Add a folder; the terminal's empty picker prints both setup commands and shows the service-start hint only when the catalog read failed; `--for-folder` prefills Add a folder.
- **Commands.** K-UI, K-VSC, K-RUST (`airkctl`), K-DOCS.
- **Owner decisions.** None open: "project", the terminal setup key and `--for-folder` were decided on 13 December 2026.

### WP-06 · Navigation between Management and Workbench

- **S-IDs.** Replaces S-002 (one Workbench entry instead of repairing the Investigate group); changes S-009, S-029, S-064 (the picker page becomes the project list and selector); supports S-001, S-018, S-059, S-119.
- **Owns.** `packages/admin/src/app.tsx` (sidebar Workbench entry, title bar link), `BrowserProjects.tsx` (picker page), `packages/admin/src/browserRoutes.ts` (picker route), `onUseScope` from `packages/admin/src/indexLibrary.tsx`; the native Management route allowlist in `crates/airk-endpoint/src/admin_contract/local.rs`; the `airkctl` page catalog if the CLI entry is approved; `--show-index` (`AdminPage` in `crates/airkctl/src/cli.rs` and `crates/airkctl/src/admin.rs`); opening the Workbench from an index in `packages/vscode/src/editorWebview/management.tsx` and `packages/vscode/src/management/panel.ts`.
- **Pair and skill.** B, producer with `peer-review`. **Cargo:** pair B target for `airk-endpoint` and `airkctl`.
- **Acceptance.** For zero, one and two projects the sidebar Workbench entry reaches the picker or the right `/workbench/search`; every Management page shows it; an index in no project shows "Not in a project" with Make this folder searchable; VS Code never opens a Workbench on the old scope for an index outside the window's folders; `airk open --page index-library --show-index <index>` opens that index's details, an unknown index says so on the page, and the flag with any other page is refused with a message instead of being ignored.
- **Commands.** K-UI, K-VSC, K-RUST (`airk-endpoint`, `airkctl`), K-DOCS.
- **Owner decisions.** The `manage/projects` picker route, and whether `airk open --page projects` works (recommend the browser route only). The browser route itself needs native admission and its own recorded route decision. Decision 109 covers the seven Workbench routes. Decided 13 December 2026: `--show-index` is fixed here. The command accepts and documents it today but ignores it; WP-05 found this while implementing `--for-folder`.

### WP-07 · Agent conversation readiness

- **S-IDs.** S-099 decided by choice 4 (Propose Options and Use in draft are removed; of step 8 only Stop outside the menu remains); changes S-101, S-103, S-116, S-168; supports S-100, S-102, S-118. D-03 (S-070): the conversation opens by default and collapse is remembered per user. The collapsed Chat header shows a draft or a permission request and the pane reopens when the turn needs attention.
- **Owns.** `packages/ui/src/workbench/composeDraft.ts` (`composerReadiness`, level and permission labels); `packages/admin/src/BrowserComposer.tsx`, `composerApi.ts` (billing) and `AgentProfiles.tsx`; `packages/vscode/src/editorWebview/editorShell.tsx`, `packages/vscode/src/workbench/webview.ts` and `panel.ts` (agents load on ready, working folder, Preview without a prior search); the terminal default agent in `crates/airkctl/src/cli/workbench/chat/live.rs`.
- **Pair and skill.** A, `peer-implementation`: one readiness function across two hosts and the terminal. **Cargo:** pair A target, for `airkctl`.
- **Acceptance.** A hand-written test per readiness row gives its message; both hosts disable Preview and Send with that line; a browser without the helper shows the card with `airk workbench --web --project <id>`; with context off both hosts show "0 bytes will be sent"; an unavailable selected agent stays selected with its reason; changing the selected folder invalidates the preview; the collapsed Chat header keeps the draft and brings a permission request back into view; without `--adapter` the terminal starts on an installed agent, or in search-only mode with the stated message.
- **Commands.** K-UI, K-VSC, K-RUST (`airkctl`), K-NATIVE if agent launch changes, K-DOCS.
- **Owner decisions.** Allow sub-agents in the graphical hosts: remove the dead checkbox and point to the terminal (recommend, per D-07 and F-04). The name for the `automatic` level. Attachment budget added to the browser or removed from VS Code.

### WP-08 · Agent catalog and discovery

- **S-IDs.** Changes S-050, S-051, S-052, S-124; supports S-049, S-122.
- **Owns.** A Rust catalog module in `airk-core` beside `crates/airk-core/src/workbench_owner/inventory.rs` (one row per agent: id, display name, executable candidates, connect support, hooks, sign-in command and check, Workbench modes), emitted as a schema with Rust-emitted semantic cases and generated TypeScript; Windows user `PATH` and npm shim discovery and Unix login-shell `PATH` in `inventory.rs`; an explicit "no sign-in command" in `crates/airkctl/src/workbench/auth.rs`; `crates/airkctl/src/agents.rs` and `agents/config.rs`; the Rust hook-removal command in `crates/airkctl/src/cli.rs` for the installer; the sixteen catalog consumers enumerated in the remedy, including `packages/admin/src/AgentProfiles.tsx`, `packages/admin/src/agents.tsx`, `packages/ui/src/workbench/roleSurface.ts`, `packages/vscode/src/airkctl/agents/index.ts` and the terminal agent display in `crates/airkctl/src/cli/workbench/chat/live.rs`; the connection follow-up and Copilot switch in `packages/vscode/src/serviceExtension.ts`; browser Agents and read-only settings in `packages/admin/src/settings.tsx`.
- **Pair and skill.** B, `peer-implementation`: a new shared native contract with many consumers. The contract and generated types land first, then the consumers. **Cargo:** pair B target.
- **Acceptance.** Inventory tests with injected folders and `PATH` find an npm shim under a custom prefix, a WinGet link and an agent present only on the user's `PATH`, and report an absent agent as "Not found" with the folders searched; expected lists are written in the test, not taken from the catalog; a source scan fails on a new literal agent list; the browser never shows "Not checked" for a column it cannot check; the VS Code Agents page names each Copilot gate in turn; **Check installed agents and sign-in** returns results from a real `airk` process and shows progress and any failure beside the button (`OWNER-01`).
- **Commands.** K-RUST (`airk-core`, `airkctl`), K-GEN, K-UI, K-VSC, K-SCRIPTS (installer hook list), K-NATIVE, K-DOCS.
- **Owner decisions.** The catalog contract is recorded as [decision 112](../../../campaigns/workbench-v2/decisions.md) (13 December 2026). Decided 13 December 2026: the browser Connection and Sign-in columns are dropped and the check is relabelled, with no new status read; browser agent settings stay read-only and show the terminal command.

### WP-08a · Gemini CLI as a Workbench agent

Removed on 14 December 2026 by [decision 135](../../../campaigns/workbench-v2/decisions.md). Google Antigravity (`agy`) is the Google agent that AIRK supports. SCR-06 takes the one remaining part: the reason shown when AIRK finds Gemini CLI.

### WP-09 · Storyboard content and real review entry points

- **S-IDs.** S-078, S-098, S-117, S-148, S-151 decided by choice 1 (role guides become Help articles; reviews start from New review, a comparison or a saved record); changes S-067 (Run activity and Change reports fold into Activity), S-146 (Find saved decisions becomes the Records list), S-149 (review forms are always editable); supports S-086, S-088, S-091, S-092, S-094, S-150, S-154, S-156. S-098's launcher is removed only once a case decision opens from its record row.
- **Owns.** `ROLE_GUIDES` in `packages/ui/src/workbench/search.ts`, `runLabels` in `packages/ui/src/workbench/runReview.ts` and `reviewLabels` in `packages/ui/src/workbench/editorialReview.ts`; the destination mapping in `packages/ui/src/workbench/shell.ts`; launchers removed from Search in `packages/admin/src/BrowserWorkbench.tsx` and `packages/vscode/src/editorWebview/editorShell.tsx`; `packages/ui/src/workbench/caseScreen.ts`, `packages/admin/src/CaseReview.tsx` and `packages/vscode/src/editorWebview/editorReviews.tsx` (pick a witnessed run, list missing inputs, "Word document (DOCX)" label); new Help articles for role guidance.
- **Pair and skill.** A, producer with `peer-review`. **Cargo:** none.
- **Acceptance.** No production bundle contains "settlement date", "Cut scene", "payout" or "exporter patch"; Search has no role selector or review launcher; New review is reachable from Records; a review without its inputs lists each missing input beside the disabled button; opening a witnessed run fills only its observed identifiers, and the reviewer still supplies both expected hashes; an empty picker explains how to obtain a witness; saved case requests still carry `format: 'manuscript_docx'`.
- **Commands.** K-UI, K-VSC, K-DOCS.
- **Owner decisions.** Which sample features are removed outright and which wait for real data (the README's blocking decision). What Change reports opens (D-05; recommend saved change reviews within Activity).

### WP-10 · Inspect a passage where it was selected

- **S-IDs.** Supports S-072; choice 3 puts Pin to brief inside the opened passage, which this package builds.
- **Owns.** The in-place inspector in `SearchResult` in `packages/ui/src/workbench/roleSurface.ts`; one-click inspection and per-row state in `packages/admin/src/WorkbenchSearchScreen.tsx`; Open file decided before the click in `packages/vscode/src/workbench/panel.ts`.
- **Pair and skill.** A, producer with `peer-review`. **Cargo:** none.
- **Acceptance.** With 32 results, inspecting result 20 opens it in view with focus on its heading; the button shows "Inspecting…"; a failed read shows its alert inside that result with Try again; Open file is disabled with "This folder is not open in this VS Code window." when it cannot open; the workspace-route panel test reads the source without the scope refusal.
- **Commands.** K-UI, K-VSC, K-DOCS.
- **Owner decisions.** None beyond WP-02's error placement.

### WP-11 · Add a passage to context with a visible outcome

- **S-IDs.** None.
- **Owns.** `contextResult` in `packages/vscode/src/workbench/panel.ts`; the add button states in `SearchResult`; the browser attach outcome in `packages/admin/src/WorkbenchSearchScreen.tsx` and its search port.
- **Pair and skill.** A, producer with `peer-review`. **Cargo:** none.
- **Acceptance.** Add to context on a Passages result adds one item and raises the byte count; a refused read shows the alert on that result and leaves the search status unchanged; a truncated reply shows "Truncated to N bytes" or the narrowing message; a reply with no origin shows the provenance refusal; nothing is ever silent. A test reproduces the refusal recorded under G-EVIDENCE.
- **Commands.** K-UI, K-VSC, K-PARITY if the source read changes, K-DOCS.
- **Owner decisions.** None.

### WP-12 · Evidence desk actions

- **S-IDs.** Changes S-080 (Passage to check is filled from Search results), S-082 (the Impact naming applies in Activity); supports S-079, S-081.
- **Owns.** `EvidenceRow` and `projectEvidenceRows` (citation fields; a view model, not a wire shape); the shared result card under `packages/ui/src/workbench`; `packages/vscode/src/editorWebview/evidenceDesk.ts`; `packages/admin/src/WorkbenchEvidenceScreen.tsx`; refusal text in `packages/admin/src/impact/BrowserImpact.tsx`.
- **Pair and skill.** A, producer with `peer-review`. **Cargo:** none.
- **Acceptance.** The Evidence desk consumes Passages results from Search and each passage row keeps index ID, path, lines, revision and hash (expected rows written out); each card offers Inspect passage, Open file, Add to context and Check citation in both hosts; with no folder chosen the form says "Choose folders for this window first"; a `tool_disabled` refusal names the tool and where to turn it on.
- **Commands.** K-UI, K-VSC, K-DOCS.
- **Owner decisions.** None.

### WP-13 · One search behavior across hosts

- **S-IDs.** Changes S-069, S-071, S-089, S-113 (one query field, so no separate header-search rule is built); S-072 decided by choice 3 (no Pin on each row); supports S-073, S-077, S-112.
- **Owns.** `SEARCH_KINDS` and the search form in `packages/ui/src/workbench/search.ts`; Load more and the continuation in the browser search port and `WorkbenchPanel`; removal of the duplicate list (`#results`, `#search`, `#coverage`, `#counts`) from `packages/vscode/src/workbench/webview.ts`; `openIndexing(root)` from `registerWorkbenchVscode`; the missing-folder list; browser tree actions and saved searches.
- **Pair and skill.** A, `peer-implementation`: it changes the search behavior both hosts render. **Cargo:** none.
- **Acceptance.** Both hosts list the same kinds with Passages first; a reply with a cursor shows Load more, and a changed query clears it; a reply cut without a cursor says "Results were cut short; narrow the search"; a Code search whose members all fail raises the first member's reason; no `#results` element remains; Index this folder opens Add a folder with its root; the search field is disabled on an unindexed project.
- **Commands.** K-UI, K-VSC, K-PARITY, K-DOCS.
- **Owner decisions.** Default search type (recommend Passages). Tree Add to context opens the source view for a line selection (recommend; S-069 moves the action to the selected file).

### WP-14 · Search status and collapsed details

- **S-IDs.** Supports S-075, S-143.
- **Owns.** The notice grouping helper in `packages/ui/src/workbench/search.ts` and its rendering on both hosts.
- **Pair and skill.** A, producer with `peer-review`. **Cargo:** none.
- **Acceptance.** 25 partial and 2 unavailable outlines form two counted groups with each path once; after a partial search the details section is closed and the first result is within the first screen at 1080 pixels; the detailed notices, complete folder coverage and raw results remain available after expansion; a failed search and missing indexes stay visible outside the collapsed section; "passages scored" appears once.
- **Commands.** K-UI, K-VSC, K-DOCS.
- **Owner decisions.** None.

### WP-15 · Context, pins and source comparisons

- **S-IDs.** Changes S-083 (the brief reopen fix lands in the one Context list), S-152; supports S-086, S-087, S-104, S-139.
- **Owns.** The context-button label helper and typed review-port outcomes in `packages/ui`; pending adds per result in `WorkbenchPanel`; the cap on active items in both hosts and the terminal; provenance text; Cancel for Edit excerpt; the scope-change notice; `/evidence` reporting in `crates/airkctl/src/cli/workbench/chat/live.rs`.
- **Pair and skill.** A, producer with `peer-review`. **Cargo:** pair A target, for `airkctl`.
- **Acceptance.** At the 128-item cap, removing one item lets one add succeed, and Forget removed items empties the restorable list; `context` then `pin` before the read resolves gives one pinned item and one native read; a scope change keeps the typed message, removes old-scope items and says how many; a terminal add whose preview fails reports the add and the preview failure separately.
- **Commands.** K-UI, K-VSC, K-RUST (`airkctl`), K-DOCS.
- **Owner decisions.** Removed items keep their own bound (recommend). Claim statements feed the editorial review (recommend).

### WP-16 · Browser Workbench routes and retained state

- **S-IDs.** Replaces S-082 (both Evidence panes need not stay mounted); changes S-065, S-091; S-067 decided by choice 2 (addresses and kept state for the seven entries only); supports S-069, S-076, S-077, S-083, S-094, S-095, S-096, S-142.
- **Owns.** `go` in `packages/admin/src/BrowserWorkbench.tsx` (history routing, no reloads within the project); the seven routes from C-109 in `packages/admin/src/browserRoutes.ts` and `main.tsx`; removal of the second activity row; record lookup through the service for bookmarks; the compose bookmark message; saved sessions, the Jobs and logs index, the folder chooser and export labels.
- **Pair and skill.** B, producer with `peer-review`. **Cargo:** none.
- **Acceptance.** After adding context, clicking each rail entry never drops the context count; each of the seven entries has a distinct address and Back restores the previous one; only Service and scoring open a new tab; a bookmarked record opens with empty `localStorage`; an unknown compose id shows "This conversation was not saved in this browser" with a link to Records.
- **Commands.** K-UI, K-DOCS.
- **Owner decisions.** Whether a compose link reopens a saved conversation (recommend only the message for 1.9.1).

### WP-17 · Browser Management pages

- **S-IDs.** Replaces S-057, S-059, S-061, S-128; changes S-006, S-016, S-021, S-039, S-043, S-047, S-065; supports S-003, S-005, S-012, S-020, S-023, S-033, S-038, S-046, S-048, S-054, S-055, S-058, S-060, S-066, S-110, S-127, S-157.
- **Owns.** Browser Management pages in `packages/admin/src`: `localScoring.tsx`, `settings.tsx`, Service and recovery, Jobs and logs, page accumulation in `overview.tsx`, `indexLibrary.tsx`, Help routing in `main.tsx`, the session gate and sign-out in `app.tsx`, Folder defaults and the project pages; deletion of the dead non-browser shell code in `app.tsx` as its own mechanical commit.
- **Pair and skill.** B, `peer-implementation`: many pages under one rule set. **Cargo:** none, unless the restart or log-authorization decisions add native work.
- **Acceptance.** No disabled checkbox poses as a control; a read-only setting shows its banner with a copyable command; Run verification requires the typed prefix; the restart action names the stop and both start commands; two Load more reads keep both pages' rows and the selection; a Help URL with `?guide=` opens that guide on a direct load; each gate kind shows a copyable command; Sign out ends the session.
- **Commands.** K-UI, K-RUST if native work is approved, K-DOCS.
- **Owner decisions.** The browser changes scoring, record and agent settings, or stays read-only with commands (recommend read-only, per D-07). `service.restart` relaunches in place (recommend no for 1.9.1). `airk open` lands on Overview for a new installation (D-01; recommend yes). A service session reads one folder's logs (recommend no; use Open logs in project).

### WP-18 · Vector-build progress presentation

- **S-IDs.** Changes S-026 (the vector wording goes on the surviving header line); supports S-007, S-027.
- **Owns.** Vector-build events and publication counting in `crates/airk-kernel/src/service_execution/progress.rs`; the shared progress formatter in `packages/ui`, moving the job-kind logic out of `workProgressDisplay` in `packages/vscode/src/explorerStatus.ts`; `packages/admin/src/progress.tsx`; matching wording in `airk index status`.
- **Pair and skill.** C, producer with `peer-review`. **Cargo:** pair C target.
- **Acceptance.** A tracker test turns a vector-build event sequence into the Embedding phase, the file counts and one publication per committed batch; the progress page shows "Vectors: N of M files" and never "0 of 0 captured files"; before the first batch, and after a service restart until the build reports, it shows "Building vectors" with its start and last-activity times; Overview, the index progress view and the VS Code explorer render the same rows for one observation.
- **Commands.** K-RUST (`airk-kernel`, `airkctl`), K-UI, K-VSC, K-PARITY, K-DOCS.
- **Owner decisions.** None beyond decision 110.

### WP-19 · Terminal input and recovery

- **S-IDs.** Changes S-161, S-164 (the palette is grouped under All commands); S-160 decided by choice 9 (a plain "[project] / [view]" label; F1 and typed commands switch views); supports S-158, S-162, S-180, S-181.
- **Owns.** `crates/airkctl/src/cli/workbench/chat/live.rs`, `live/terminal/keys.rs` and `live/terminal/windows.rs` (Enter, Ctrl+C, Ctrl+Q, footer, Windows paste burst, header label); picker feedback in `live/project.rs`; `--web` messages and banner in `crates/airkctl/src/cli/workbench.rs` and `crates/airkctl/src/workbench/host/browser.rs`; `airk open` feedback in `crates/airkctl/src/admin.rs`; `send` hidden from help; the console parity table in bundled Help.
- **Pair and skill.** C, producer with `peer-review`. **Cargo:** pair C target.
- **Acceptance.** Enter on a typed `/search x` runs it and a pasted `/send` line does not; idle Ctrl+C twice exits, and once during a turn stops it; an invalid picker entry prints its reason; each `--web` failure code prints its own message, and a failed desktop launch prints the URL; `airk workbench send` is hidden and still refuses; the Windows paste behavior is checked by hand in Windows Terminal and conhost and recorded.
- **Commands.** K-RUST (`airkctl`), K-DOCS.
- **Owner decisions.** Enter runs slash commands (recommend yes). Cursor movement in the input line (recommend defer).

### WP-20 · VS Code Management

- **S-IDs.** Changes S-115 (the Impact button moves to Activity); S-124 decided by choice 5 (Agents shows connections and their actions; each agent's skills, recording and policy move to its own settings page); supports S-120, S-121, S-122, S-142.
- **Owns.** The `overview` screen and catalog rail in `packages/vscode/src/management/contracts.ts` and `webview.ts`; in `packages/vscode/src/editorWebview/management.tsx`, the Agents page and per-agent settings page, disabled-button reasons, one Export control and the focused index view; the loading shell timeout.
- **Pair and skill.** C, `peer-implementation`: the per-agent settings page is new layout. **Cargo:** none.
- **Acceptance.** AIRK: Open Management opens Overview with the setup checklist; the rail matches the browser's entries; each disabled agent action shows its reason; "selected" export is disabled until a row is ticked and exports keep every field; a loading shell that times out shows the readiness reason with Try again.
- **Commands.** K-VSC, K-DOCS.
- **Owner decisions.** Help as a rail screen or a separate editor (recommend keeping the editor, with the browser's rail label and position).

### WP-21 · Navigation, terminology and Help catalog

- **S-IDs.** Changes S-003 (a Settings group), S-065, S-067 (seven Workbench destinations); supports S-001, S-157.
- **Owns.** New `packages/ui/src/destinations.ts` with per-host targets; `WORKBENCH_NAVIGATION` in `packages/ui/src/workbench/shell.ts`; `MANAGE_VIEWS` and the sidebar in `packages/admin/src/browserRoutes.ts`; `MANAGEMENT_SCREENS` in `packages/vscode/src/management/contracts.ts`; the `pageName` and `helpLink` helpers; new `packages/ui/README.md` for wording rules; an agreement test with `PAGES` in `crates/airkctl/src/admin.rs`; the old project names in Help article text (`crates/airk-mcp/src/help` and its generated copies), starting from the list in WP-05's report.
- **Pair and skill.** A, `peer-implementation`: every navigation consumer depends on it. A mechanical refactor with the same labels and targets lands first, then label changes in a separate commit. **Cargo:** pair A target, for the `airkctl` agreement test.
- **Acceptance.** Each host's navigation derived from the catalog matches a hand-written expected table; the Rust and TypeScript page lists agree with a documented exclusion list; a destination unavailable on a host shows its reason rather than vanishing or being renamed; the mechanical commit changes no rendered label or target; Help articles use "project" outside commands, JSON and IDs, and WP-05's name lint runs over them with no Help exclusion left.
- **Commands.** K-UI, K-VSC, K-RUST (`airkctl`), K-DOCS.
- **Owner decisions.** Decided 13 December 2026: the catalog is TypeScript with a Rust agreement test, and each destination has one label everywhere, with one term each for attached material, the details disclosure and export (D-12). The exact words are shown in the scope gallery.

### C-109 · Native admission for seven Workbench routes

- **Owns.** View admission in `crates/airk-endpoint/src/admin_contract/local.rs`, the Rust-owned admitted-view roster, parser tests and Rust-emitted cases. Generate the TypeScript route input through the approved path before WP-16 binds the browser parser.
- **Pair and skill.** B, producer with `peer-review`, plus coordinator contract review. **Cargo:** pair B target.
- **Acceptance.** Each of the seven entries chosen in S-067 parses and is admitted; an unknown view is refused as today; `compose` and `records` IDs are still validated; old `search`, `compose` and `records` addresses still land; no scope identifier or draft text enters an address. The exact route list is recorded with the change.
- **Commands.** K-RUST (`airk-endpoint`, `local_trust_cases` and the new route cases), K-GEN, K-UI, K-DOCS.

### C-110 · Native vector-build progress contract

- **Owns.** Live vector file counts `vector_selected_files` and `vector_completed_files`, taken from `selected_artifacts` and `completed_artifacts` in `Tracker::indexed` (`crates/airk-kernel/src/service_execution/progress.rs`) and carried beside progress as transient metadata, following `WaitObservation`, from the worker to the Admin and CLI replies. The coordinator reserves the exact native files from the pair's list. Also the TypeScript type generated from the Rust owner, and `docs/archives/architecture/service/service-progress.md`.
- **Pair and skill.** C, `peer-implementation`, plus coordinator contract review. **Cargo:** pair C target.
- **Compatibility.** [Decision 110](../../../campaigns/workbench-v2/decisions.md) was amended on 13 December 2026: the counts are live only. `WorkProgress` and `ProgressObservation` use `deny_unknown_fields` and are persisted by `crates/airk-store/src/service/registry/progress.rs`, so neither changes. A store test replays a payload with the extra fields and shows that the strict reader refuses both the read and the next write; it records why the counts are not saved. Today's TypeScript readers of progress are hand-written (`packages/vscode/src/explorerContracts.ts`, `packages/admin/src/progress.tsx`); the new fields come from a Rust-emitted schema through `scripts/dev/contract_types.py`, not a hand edit.
- **Acceptance.** Persisted progress bytes are identical to 1.9.0's for the same observation; the replies carry the counts during a vector build, only for the matching job, grant and fencing generation; a reply outside a vector build is byte-identical to today's; the native Progress request carries the counts only when it sets `include_vector_counts`, which defaults to false and is omitted when false, and which no external client sets because a 1.9.0 service refuses it; a completed count above the selected count is refused or dropped; after a service restart the counts are absent until the build reports; every reader that can meet the new fields is named, with the 1.9.0 extension tested; the generated type check passes.
- **Commands.** K-RUST (`airk-core`, `airk-kernel`, `airk-store`), K-GEN, K-DOCS.

### C-111 · Gemini Workbench permission contract

- **Current state.** `AgentCli::Gemini` and its setting key `workbench.permissions.gemini` already exist in `crates/airk-core/src/agent_assist/settings/workbench_permissions.rs`, and the generated `AgentCli` unions in `packages/vscode/src/generated/i2.ts` and `i3.d.ts` include `gemini`. The remedy's "What exists today" table is out of date on this point.
- **Owns.** Proof of compatibility, with implementation and regeneration only where something is missing: settings without a Gemini entry still load; the Gemini key round-trips; only probe-proven modes are admitted (enforced with WP-08a).
- **Pair and skill.** B, producer with `peer-review`, plus coordinator contract review. **Cargo:** pair B target.
- **Acceptance.** `python scripts/dev/contract_types.py i2 --check` and `i3 --check` report no drift; a settings file written by 1.9.0 loads unchanged; a mode outside the probe's admitted set is refused in an independent permission-policy fixture. WP-08a proves the refusal through the real adapter.
- **Commands.** K-RUST (`airk-core`), K-GEN, K-DOCS.

## Screens

**Decision 113 (owner, 13 December 2026).** The first scope gallery showed one package's small changes to each screen, and the result looked almost the same as 1.9.0. The owner approves and the pairs build **finished screens** instead. The target for each is the After panel of its [mockup](simplification-mockups/README.md), as corrected by the [owner's nine choices](simplification.md#owner-choices-on-the-conflicts-13-december-2026) and D-03. Where no mockup exists, the target is the finished drawing the owner approves.

A screen delivery meets every acceptance item and closes every finding its package parts bring to that screen. A package is complete when its last screen lands.

| Screen | Target | Requirements it finishes | Changes added by decision 113 | Lane | Starts after |
| --- | --- | --- | --- | --- | --- |
| SCR-01 Browser projects and indexes | 08 | WP-05 for browser Management, `terms.ts` and `--for-folder`; WP-06 except its VS Code part; WP-21 `destinations.ts` and the browser Management sidebar; from WP-17, the index list, index page, Add a folder and Folder defaults | S-004, S-010, S-013, S-024, S-028, S-030, S-056 | A | nothing |
| SCR-02 Browser Search with the conversation | 01, 05 | Shared modules and browser parts of WP-01 (readiness), WP-02 (action feedback), WP-07, WP-10, WP-11, WP-13 and WP-14; WP-05 project selector; WP-09 removal of role guides and launchers from Search; WP-16 routes and kept state; WP-21 Workbench rail | S-074, S-106, S-107 | A | SCR-01 |
| SCR-03 VS Code Search and agent turn | 02, 10 | VS Code Workbench parts of WP-01, WP-02, WP-05, WP-07, WP-09, WP-10, WP-11, WP-13, WP-14 and WP-21 | S-106, S-107, S-108 | A | SCR-02 |
| SCR-04 Evidence and Context, both hosts | 09 | WP-12; WP-15 except its terminal part | S-105 | A | SCR-03 |
| SCR-05 Records and Activity, both hosts | 03 | The rest of WP-09, including the review forms and Help articles; WP-16 record lookup and export labels; WP-21 Help article wording | S-097, S-145 | B | SCR-03, SCR-08 |
| SCR-06 Agents, both hosts, and VS Code Management | 04 | WP-08 consumers and visible parts; WP-20; WP-05, WP-06 and WP-21 for VS Code Management | S-123 | C | SCR-01, SCR-10, native agent catalog; its Overview checklist waits for the SCR-02 readiness module |
| SCR-07 VS Code status bar and setup | 06 | WP-04; WP-01 for VS Code Management, the side bar and the installer bootstrap | S-106 as built by SCR-03 | B | SCR-06, SCR-02 readiness module |
| SCR-08 Browser Overview and other Management pages | 07 | The rest of WP-17; WP-01 browser Overview; WP-02 Management banners, exports and the 401 page; WP-18 display in every host; the local model check that SCR-01 removes from Add a folder, placed on Local scoring status (S-014, required before the candidate) | S-008; S-004 as built by SCR-01 | C | SCR-02, C-110 |
| SCR-09 Terminal | drawing | WP-19; the terminal parts of WP-05, WP-07, WP-15 and WP-18 (`airk index status`) | none | C | C-110 |
| SCR-10 Installers | drawing | WP-03 | none | C | SCR-09, WP-08 hook command |

**Progress, 13 December 2026.** SCR-09 landed at `7d791281a` and its follow-up at `054f213a0`; its F4 key and `airk open` messages landed at `718b11174`. SCR-10 landed at `1babc4b06`; its installed checks wait for the test build. SCR-01 landed at `55b767a9a` on 14 December. The first part of SCR-07 landed at `79d4d79bd` on 14 December: the side bar sections, status bar, Get Started steps, command names, installation and the review of a failed installation. The second part landed at `9bf875171`: the side bar, status bar and Get Started steps now show whether a folder is indexed, in a project and ready to search. SCR-06 landed at `963843aa7`: the Agents screens in both hosts and VS Code Management. The last held part of SCR-07 landed at `86c697599`: the Management notice, the VS Code Overview checklist and adding a folder in the editor. The first parts of SCR-08 (`3d6e4570b`) and SCR-05 (`46a0fab25`) landed on 14 December: running a verification, the sign-in page, Local scoring, Record settings, and review forms that name what is missing. SCR-02, the browser Search with the agent conversation, landed at `47db7ec66` on 14 December. The browser part of SCR-05, Records and Activity, landed at `9ddd273f2` on 14 December; its VS Code part started after SCR-03 landed. The rest of SCR-08, browser Management, landed at `f88540043` on 14 December. The unused non-browser Management code was removed at `9083c8516`. SCR-03, the VS Code Workbench with Search and the agent conversation, landed at `d387889f1` on 14 December. The VS Code part of SCR-05 landed at `a428fdac1` on 15 December: Records, Activity, the reviews, export and import, and opening a recent project or an index from Management. SCR-04, Evidence and Context in both hosts, landed at `18887c51c` on 15 December, so every screen is in. The close-out of the audit findings that were still open in the code landed at `9074b44cf` on 15 December. The findings that remain open need an installed candidate, except "Billing: Unknown", which does not change in 1.9.1.

**Added on 13 December 2026: upgrade in place on Linux and macOS** (decision 131). Lane B built it (decisions 132 and 133), and it landed at `c870348b3`. No installed upgrade has run yet. SCR-06 moves to lane C, after SCR-10 and SCR-01, so that the Agents screens do not wait. A person on the published 1.9.0 can install 1.9.1 over it and keep the indexes, settings and records. The proof starts from the real 1.9.0 packages and covers interruption and resume, a service that does not start, a refused downgrade, and foreign files. SCR-10 adds the matching text for both platforms after the native change is approved.

Native work with no screen of its own: C-109, C-110 and C-111 (landed), the WP-18 kernel progress events (landed), the WP-08 discovery, catalog contract, settings edits and hook command (landed), and the Linux and macOS upgrade (landed at `c870348b3`; installed journeys wait for the test build).

**Rules.**
- A shared module lands with the first screen that uses it, and keeps the other hosts working until their own screen lands.
- The pair of SCR-01 drops wording or layout steps that the finished screen makes unnecessary. It records each one in its report with the finding it closes.
- Each screen is one package branch, `fix/1.9.1-scr-<nn>`. SCR-01 continues on `fix/1.9.1-wp-05`, which already holds the project wording module and `--for-folder`.
- Each screen updates the selectors for the labels it changes in `scripts/integrated-suite` and `scripts/ui-review`, in a separate commit that lands with the screen. A check is never removed or loosened without a listed reason. Scripts that need an installed build stay unverified until the installer run.
- A screen handoff names every package acceptance item it meets and every one it leaves to a later screen, by screen number. An item left to nobody blocks the handoff.
- SCR-02, SCR-03, SCR-06 and SCR-08 use `peer-implementation`. The others use a producer with `peer-review`. The independent reviewers follow decision 140: Codex GPT 6.2 Sol and Grok 4.6 for a large or behavior-heavy screen. From 14 December 2026 (decision 143), SCR-04 and SCR-05 have no Copilot build partner, and no partner signs off finished work.

**Choices made for SCR-01** (decision 114). Projects is its own browser Management page with its own side-menu entry. S-010, S-013, S-024, S-028 and S-056 are added to 1.9.1 and built with SCR-01: one link per index row, extra folder fields behind Advanced, raw settings in Details, retirement under Advanced in Settings, and Review removal only when a saved default is selected.

**Choices made for SCR-02** (decision 116). The browser has no Allow sub-agents control, and the preview names the terminal command. Search starts with Passages. A file in the project tree opens before it can be added. The preview shows the evidence limit, with no browser control to change it. The middle permission level is called "Edit automatically" in every host. S-107, one activity timeline, is added to SCR-02 and SCR-03.

**Choices made for SCR-03** (decision 117). In both hosts, the review of an outgoing message takes the place of the search results while the user reads it. VS Code keeps its control for the evidence size limit, on the Context page that SCR-04 builds. The browser only shows the limit.

**Context limits for SCR-09 and SCR-04** (decision 123). The limit of 128 counts active context items only. Up to 32 removed items are kept separately and can be restored. SCR-09 builds this in the terminal; SCR-04 builds it in the browser and VS Code.

**Context after a project loses part of a folder** (required in SCR-04, 14 December 2026). A project can hold only a subfolder of a source folder. If that part changes, the browser still keeps a passage that is now outside the project, both for an add under way and for an item already in Context. The service refuses it at Preview. SCR-04 checks the passage's path against the project's present folders and says why it was removed or not added.

**Changes not in 1.9.1 unless the owner adds them.** These 20 simplification recommendations are in neither a package nor an After design. The coordinator lists the ones that touch a screen when that screen's drawing goes to the owner.

| Screen | Recommendations |
| --- | --- |
| SCR-04 | S-085 Compare sources as an action in Context |
| SCR-05 | S-093 impact tasks in a Review changes view; S-126 saved activity and guides leave Record settings |
| SCR-06 | S-053 policy details behind Advanced; S-137 impact and export pickers on the selected item; S-138 one navigation in result panels |
| SCR-08 | S-040 index settings leave Usage; S-042 one Export; S-044 Resources collapsed; S-045 one recovery route |
| SCR-09 | S-159, S-163, S-167, S-170, S-171, S-172, S-174, S-175, S-176, S-179: shorter lists and commands offered where they apply |

## Waves

Run one Opus–Antigravity lane (A) and two Codex GPT 6.2 Sol lanes (B and C). Lanes B and C worked with Copilot until 14 December 2026; decision 143 ended that. Each lane runs its row left to right. A dependency means the named result is integrated, or the specific part where the [Screens](#screens) table names one. Wait only on prerequisites that apply to the next edit, and release independent work as soon as its prerequisites land.

Before any lane edits product files, freeze the governing SHA and review the owner approvals applicable to each package. Verify the configured model and subscription checks for every seat, the local execution identities, spare disk and validated target paths. Reproduce the laptop cases in parallel with approval preparation. A missing laptop reproduction leaves its diagnosis open and the associated contract or transport change unproven. Independent work can proceed. Record the branch scope, decisions and receipts in the [Workbench ledger](../../../campaigns/workbench-v2/ledger.md). [Assignment and seat policy](../../../campaigns/agent-current-work.md) · [Subscription dispatch checks](../../../history/campaigns/bearing/subscription-dispatch.md)

### Wave 1 · The browser journey and native contracts

| Lane A in order | Lane B in order | Lane C in order | Checkpoint |
| --- | --- | --- | --- |
| SCR-01 → SCR-02 | C-109 → C-111 → WP-08 native work (all landed) | C-110 → WP-18 kernel events | In the browser, a new user adds a folder, searches, opens a passage, adds it to context and reaches a reviewed turn. |

Serialize schema and generated declaration edits across all lanes. Review Rust contract owners, semantic fixtures and generated outputs before a consumer starts.

### Wave 2 · VS Code, agents, terminal and installers

| Lane A in order | Lane B in order | Lane C in order | Checkpoint |
| --- | --- | --- | --- |
| SCR-03 | Linux and macOS upgrade → SCR-07 | SCR-09 → SCR-10 → SCR-06 | The same journey works in VS Code and the terminal, starting from an installer. |

### Wave 3 · Evidence, records and Management

| Lane A in order | Lane B in order | Lane C in order | Checkpoint |
| --- | --- | --- | --- |
| SCR-04 | SCR-04 and SCR-05 drawings → SCR-05 and review of lane A | SCR-08 → prepare the installed upgrade rehearsal → page tests for each agent on each surface | Every changed screen matches its approved drawing. The coordinator resolves the sample-content decision before SCR-05 edits that depend on it. |

A lane may start its next screen early when the prerequisites have landed and no other lane holds the files.

### Wave 4 · Candidate and release

| Coordinator | Independent work | Checkpoint |
| --- | --- | --- |
| Freeze the versioned source and candidate artifacts, oversee local qualification and assemble the owner checklist. | The [user testing pair](user-test-run.md) reviews the code before the candidate is built, then tests the candidate. The seven auditors inspect the same candidate. The agent and owner run independent clean-machine walks. Verify the authorized release outputs after hosted confirmation and rehearsal. | The owner can approve release steps using results tied to the exact candidate. |

## Worktrees, file ownership and integration

Use three Orca worktrees, `airk-191-opus`, `airk-191-sol` and `airk-191-sol2`, each with its own warm target. The three must not share a target. The coordinator records the actual worktree, resolved target and named Cargo owner. Create each local package branch as `fix/1.9.1-<id>` with the package ID in lowercase, based on the latest reviewed `fix/1.9.1-fixes` SHA that contains its prerequisites. Both peers share the package worktree during an implementation turn. Change branches only after the lane's writes and Cargo descendants have settled. The worktrees start from `fix/1.9.1-fixes`, not from `main`. Reuse evidence on unchanged input identities.

Reserve the exact paths from the dispatch block before a writer begins. Apply these locks even when two packets touch different functions in one file:

| Shared paths | Scheduling rule |
| --- | --- |
| Rust schema emitters, `scripts/dev/contract_types.py`, `packages/contracts-gen` and extension generated declarations | Serialize publication of the contract and generated outputs. Qualify the consumer against the landed snapshot. |
| `browserRoutes.ts`, `main.tsx`, `app.tsx`, `overview.tsx`, `BrowserProjects.tsx`, `BrowserWorkbench.tsx` and `indexLibrary.tsx` | Hand the file from the catalog or route owner to the affected browser package after its prerequisite integrates. Check every pair's file list before dispatch. |
| `roleSurface.ts`, `search.ts`, `WorkbenchSearchScreen.tsx`, `editorShell.tsx`, extension Workbench `panel.ts`, `webview.ts` and registrar | Keep result and composer writes in the ordered A lane. The owner of the B navigation change takes the relevant paths after any active conflicting write lands. |
| VS Code Management `panel.ts`, `contracts.ts`, `editorWebview/management.tsx` and `serviceExtension.ts` | Finish the prerequisite readiness, error or catalog edit first. Rebase the later consumer on it before it writes. |
| `airkctl` Admin and live terminal modules, installer hook maintenance and bundled Help | Reserve the individual files before edits. The catalog owns the hook command. The installer owns its invocation in Inno Setup. Land terminal changes before composer or context changes write to the same live module. |

A lane keeps a handoff slot until the coordinator integrates the package, returns it for correction or records a blocker and releases its file locks. At most two completed handoffs can await review across all three lanes, so with three lanes the coordinator pauses the lane whose next package is least on the critical path when the queue is full. Stop new implementation dispatches when two are waiting, review one at a time and resume when a slot opens. Hold a conflicting dispatch until its file owner lands. Clear it earlier only by narrowing the verified file lists to disjoint edits.

**Commits.** Agents commit locally on their package branch with `git commit -s` at each completed step, so long packages are never left uncommitted. Commits carry the human's sign-off and no agent trailers. Agents never push, rebase a shared branch or write to `fix/1.9.1-fixes`. Mechanical changes and behavior changes stay in separate commits.

**Landing.** Packages land one at a time:

1. The independent reviewer clears the work, and the owner has approved its changed screens.
2. The coordinator reviews the combined diff and returns gaps to the pair.
3. The coordinator has the package branch rebased on the current `fix/1.9.1-fixes`, and the affected tests rerun on the result. A changed conflict resolution goes back to the reviewer.
4. The coordinator fast-forwards `fix/1.9.1-fixes` to it, updates the findings tracker and ledger, and pushes the branch to `origin`.
5. If a landed package breaks something, revert it and return it to its pair. Do not patch over it on the integration branch.

Check the DCO trailer on every commit. Record the exact source and artifact identities, commands and timings, owner decisions, unresolved issues and next executable action. The package branches stay local. A push of `fix/1.9.1-fixes` starts no CI: `ci.yml` runs on `main` and on pull requests. PR, merge off the integration branch, publication and deployment follow their own owner authorizations.

## Proof for every changed control

AIRK 1.9 passed its tests while controls did nothing, because tests and galleries checked what was drawn and not what happened. Every control a package adds or changes therefore needs a control record in the package report. A package with an incomplete record is not ready for review.

| Field | Content |
| --- | --- |
| Control | Host, screen and label |
| Path | Handler, message or request, native operation, and the state or storage it changes |
| Works | The action run against a real private service built from this source, and the result read back by a different route than the control's own display. For example, after Add to context, the preview bytes contain the passage. |
| Fails | The main unmet prerequisite or refusal, the message shown beside the control, and the recovery action |
| Recovers | The same control working after the recovery, without a reload |
| Guard | An automated test that fails when the connection behind the control is broken, and how that was shown: break the handler or message once, see the test fail, restore it |
| Findings | The tracker IDs it closes |

Rules:

- A mocked renderer test or a screenshot alone does not complete a record.
- When a state cannot be reached on a real service, the record says so, names the fixture used, and the coordinator decides whether that is enough.
- A read-only or navigation control records its destination and the state kept on return. A removed control records the check that it is gone on every host.
- Use a private service, private profiles and fixture folders. Never use the owner's installation, profiles or indexed source folders.
- Tests that act as a user approximate a real user (owner's rule, 13 December 2026). They work at about twice human speed, with about 100 ms between key presses, and wait for each visible result before the next action, with a deadline a user would accept. They never assume that a local reply is instant, and they do not use fixed sleeps in place of waiting. Text arrives in one burst only when the test is about pasting. For each page read, one test delays the reply and checks that progress shows, the page stays usable and the read settles.

## End-of-wave checks

After the last package of waves 1, 2 and 3 lands, and before the next wave's packages land, the coordinator has these run on the integrated commit and records the receipts:

1. **Journey.** On a matched debug pair with a private service and clean profiles, walk the part of the first-run path the wave has reached, in the browser, VS Code and the terminal: add and index a folder, search, inspect, add to context, choose an agent, preview, send. Steps that a later wave fixes are listed as expected failures before the walk. A step that worked after an earlier wave must still work.
2. **Platforms.** Run the affected Rust crates' Nextest selections and the affected Admin and VS Code tests on Windows, in WSL limited to 2 CPUs and 7 GB, and on Mac Neo. When a failure appears on one platform, look for the same pattern on all three before fixing it.
3. **Tracker.** Every finding of a landed package is Closed, Not valid, Removed or Deferred, or its remaining work is named.

Work already started in the next wave may continue. A failure blocks landing until it is fixed or recorded as belonging to a later package.

## Owner screenshot approvals

Every changed screen is approved, by the owner or under the [delegation below](#owner-screenshot-approvals), from numbered galleries of full pages, in dark and in light, and approves a screen again whenever it changes after approval. These rules come from the [1.9 UI fix inventory](../../../campaigns/workbench-v2/ui-fix-inventory.md#how-a-fix-counts-as-done), and the remediation inventory requires owner approval of each fix before work starts. The 1.9 galleries checked layout and wording only, so each 1.9.1 gallery also answers the product-fit questions from the 1.9 postmortem: what each changed control does, what it shows when its prerequisite is missing, and whether any content comes from a design sample.

**Stages.** A screen passes three approvals. To limit interruptions, the coordinator batches them: drawings are put to the owner one or two screens at a time, and change galleries in groups that finish close together. A package does not wait for a group if it blocks the critical path.

1. **Finished drawing, before implementation.** It blocks the visible change only. Shared modules, native work and tests that change no screen may start earlier. The pair draws the finished screen at full size, with the product's own styles, shell, spacing and real control labels. Each drawing shows the whole screen as 1.9.1 will ship it, including parts that other screens' shared modules supply. It never shows one package's step. Beside it are today's screen and the After panel, and a short list of every difference from the After panel with the reason. The drawing covers the normal state and the empty, loading and failed states. The owner approves the whole screen.
2. **Change, before integration closes.** The pair captures every changed screen and every failure state in the package's acceptance, on each host the package changes, in dark and light. The gallery puts each capture beside the approved drawing and lists every difference. The coordinator integrates only after the owner approves; a rejected screen returns the work for correction, and the corrected screens are approved again.
3. **Candidate, before the release candidate is cleared.** The coordinator captures the installed candidate's screens for every package, and the owner approves any screen that differs from its stage 2 approval. The clean-machine walk's screenshots are part of this stage.

**Who approves (owner, 13 December 2026).** "As long as the first few are being done as designed in the initial planning and I approve them, you can approve them all as that will confirm the plan is aligned with the goal."

- The owner approved the SCR-01 drawings with the decision 114 choices on 13 December 2026: "new screens look good -- i think the pairs are on the right track -- i would like to review two more sets before having you take over approval". The coordinator reads the two sets as the SCR-02 and SCR-03 drawings. The coordinator checks that the revised SCR-01 set adds only those choices and review corrections.
- The owner approved the SCR-02 drawings (decision 116) and the SCR-03 drawings (decision 117) on the same day. The coordinator now approves every remaining drawing and built capture, including the built captures of SCR-01, SCR-02 and SCR-03. The coordinator first looks at every screen, in dark and light, beside its After panel and, for built captures, its approved drawing.
- The coordinator still brings these to the owner: a screen that departs from its After panel in a way the owner's recorded choices do not cover; an open product decision; and adding or dropping scope. The terminal and installers have no After panel, so the coordinator judges them against their remedy and the owner's choices, and shows the owner the result.
- Each coordinator approval is recorded as the coordinator's, never as the owner's. The owner can reopen any screen. The candidate stage and the owner's own clean-machine walk do not change.

**Captures.** Use the existing harnesses: `scripts/appearance-review/capture.mjs` for before-and-after webview pairs in both themes, `scripts/release-screenshots/capture-project-pages.mjs` for browser pages against fictional data, `scripts/release-screenshots/capture-vscode.cjs` for an installed VSIX, and `scripts/release-screenshots/capture-console.py` for the terminal at 120 columns ([capture rules](../../../../scripts/release-screenshots/README.md)). Capture full pages from private browser and editor profiles with fictional fixture projects; no screen may show local paths or another real folder. Failure states are captured from a real private service where the harness can reach that state, and from the package's DOM test fixture otherwise, with the gallery saying which. Galleries and receipts stay in a private run folder outside the repository.

**Receipts.** The coordinator records each approval in the [Workbench ledger](../../../campaigns/workbench-v2/ledger.md): package, stage, gallery folder, source commit or candidate identity, harness and fixture, screen numbers in dark and light, the owner's words and date, and any rejected screens with their reasons. Approving a gallery approves those screens; it does not dispatch other work.

**Package-to-gallery map.** This lists the states each package brings to the screens that finish it. Mockups are those whose "1.9.1 items" column in the [mockup table](simplification-mockups/README.md) names the package; "none" means every screen needs a new capture or a proposed screen.

| Package | Gallery surfaces | Mockups | New captures beyond the mockups |
| --- | --- | --- | --- |
| [WP-01](#wp-01--setup-readiness-and-first-run) | Browser Overview checklist; VS Code Management banner; Workbench readiness notice in both hosts | 06, 07 | each readiness row's unmet state; the installer bootstrap checklist; the terminal's printed rows |
| [WP-02](#wp-02--action-feedback-and-errors) | Result-action busy, error and retry states; copy feedback; Management banners; 401 page | 01, 02, 07 | every inline alert with Try again and Details; copy success and failure; the 401 page |
| [WP-03](#wp-03--installer-first-run) | Windows finish and plan pages; macOS and Linux finish text; Start-menu shortcut | none | all, from a clean-profile install, with and without a predecessor |
| [WP-04](#wp-04--vs-code-entry-points) | Status bar per state; side-bar panel; walkthrough; notifications; install modal | 06 | walkthrough steps; gated notification; review-setup-attempt failure; search-selection input box |
| [WP-05](#wp-05--projects-and-terminology) | Indexes and sources; project picker; add-folder result; terminal picker | 01, 02, 03, 05, 08, 09, 10 | empty picker; add-folder result with Open in Workbench; terminal empty picker |
| [WP-06](#wp-06--navigation-between-management-and-workbench) | Browser sidebar and title bar; project picker page; index detail link | 07, 08 | VS Code scope review opened from an index; "Not in a project" |
| [WP-07](#wp-07--agent-conversation-readiness) | Conversation column in both hosts; agent picker; terminal start | 01, 02, 03, 05, 06, 09, 10 | each `composerReadiness` state; the helper card; collapsed column; terminal search-only start |
| [WP-08](#wp-08--agent-catalog-and-discovery) | Browser Agents page; VS Code Agents connections | 04 | "Not found" with folders searched; each Copilot gate; browser connect card |
| [WP-08a](#wp-08a--gemini-cli-as-a-workbench-agent) | Removed by decision 135 | none | none |
| [WP-09](#wp-09--storyboard-content-and-real-review-entry-points) | Search without launchers; Records New review; case review; review forms; role Help articles | 03 | witnessed-run picker; missing-input lists; Help articles |
| [WP-10](#wp-10--inspect-a-passage-where-it-was-selected) | Opened passage in place in both hosts | 01, 02 | inspection failure in place; Open file disabled with reason |
| [WP-11](#wp-11--add-a-passage-to-context-with-a-visible-outcome) | Add to context states in both hosts | none | Adding, added and refused states; truncation and provenance refusals |
| [WP-12](#wp-12--evidence-desk-actions) | Evidence desk cards and form in both hosts | none | card actions; disabled form with reason; `tool_disabled` refusal |
| [WP-13](#wp-13--one-search-behavior-across-hosts) | One query field, kinds and results in both hosts | 01, 02 | Load more; cut-short message; disabled search on an unindexed project |
| [WP-14](#wp-14--search-status-and-collapsed-details) | Search status line and collapsed details in both hosts | 01, 02 | collapsed and expanded pair at 1080 pixels; failed search outside details |
| [WP-15](#wp-15--context-pins-and-source-comparisons) | Context list, pins and comparison in both hosts; terminal evidence output | 09 | the cap with restorable items; scope-change notice; terminal add and preview failure |
| [WP-16](#wp-16--browser-workbench-routes-and-retained-state) | Seven-entry rail and its pages in the browser | 01, 02, 03, 04, 05, 09, 10 | compose bookmark message; bookmarked record; Records export label |
| [WP-17](#wp-17--browser-management-pages) | Every changed browser Management page | 04, 07, 08 | read-only banners; Run verification; stop confirmation; session gates; Help guide link |
| [WP-18](#wp-18--vector-build-progress-presentation) | Progress on Overview, index progress and VS Code explorer | 07 | vector build before and after the first batch |
| [WP-19](#wp-19--terminal-input-and-recovery) | Terminal console views and launch messages | none | footer and view label; picker errors; each `--web` failure; `airk open` output |
| [WP-20](#wp-20--vs-code-management) | VS Code Management Overview, rail, Agents and per-agent settings, export | 04 | per-agent settings page; export control; loading-shell timeout |
| [WP-21](#wp-21--navigation-terminology-and-help-catalog) | Rails and sidebars on every host | 04, 07, 08 | VS Code Management rail; Help opened from a link on each host |
| [C-109](#c-109--native-admission-for-seven-workbench-routes) | No screen of its own | — | shown in WP-16 |
| [C-110](#c-110--native-vector-build-progress-contract) | No screen of its own | — | shown in WP-18 |
| [C-111](#c-111--gemini-workbench-permission-contract) | No screen of its own | — | none |

## Release qualification

### Per-package and integration checks

The non-author reviews each package. The coordinator reviews each integration and the combined candidate before expensive runs. Every changed control has a complete [control record](#proof-for-every-changed-control). Use hand-written expectations for catalog coverage and refusal behavior. Keep affected reads and exports equivalent across their real transports, including scope, provenance, omitted fields, continuation and retry. [Validation matrix](../../../../CONTRIBUTING.md#agent-validation-matrix) · [Read parity](../../../product/interfaces/read-interface-parity.md)

Batch compatible selected suites at integration and at the [end of each wave](#end-of-wave-checks). Reuse receipts for unchanged inputs. Run the final workspace battery at the release gate, with scoped checks for individual fixes. Test harness changes independently against a known-bad case. Capture product observations, original payload and stderr before cleanup. A missed selector, an unreached step or a harness failure needs diagnosis before a product verdict. Record commands, feature selections, nonzero test counts, exact source and artifact identities, timings, and actual liveness and cleanup. These controls apply lessons 2.10–2.13 and section 6 of the 1.9 postmortem (`D:/postmortem.md`). [Command reference](../../../../CONTRIBUTING.md#agent-command-reference)

### Freeze the candidate

Use matched debug runtimes and reviewed fixtures for iteration. Once the candidate is ready to package, synchronize the workspace version in `Cargo.toml`, all local crate entries in `Cargo.lock`, and `packages/admin` and `packages/vscode` manifests and both root version entries in each npm lockfile. Run `python scripts/release-version.py check --expected <version>` with that number (decision 151). Regenerate versioned native Help, Rust-emitted fixtures and the shared Help manifest. Compile and seal the matching browser and extension assets before the native build. Retain the source SHA, package/build receipts, signatures and SHA-256 values. If a changed installable candidate is needed after allocating 1.9.1, take the unused-version decision to the owner before distributing it. [Versioning](../../../development/versioning.md) · [Build order](../../../development/ci-and-builds.md)

Draft the release notes under the number of the final build, review the root README and docs index, and update the Marketplace and VSIX text in `packages/vscode/README.md` and the reviewed product screenshots. Describe the first-run repairs, progress and limitations from measured results. Keep the 1.9.0 publication record tied to its own release. Review each proposal with its category stated in words and its user-visible effect before approval. Run the checks that hosted CI will run on the proposed source, including the archive check for docs. Preserve the line breaks in any authorized PR body.

### Candidate gates before the release PR

| Gate | Owner and result |
| --- | --- |
| Cheap seven-agent UI audit | The coordinator dispatches seven independent read-only reviews of the same frozen source and candidate. Use the [original seven-seat roster and surface inventory](README.md#how-this-inventory-was-made), with Antigravity seats in place of the two Claude seats (decision 164). Cover browser Management and Workbench, VS Code Workbench and Management, shared UI, terminal and installers. Each audit traces controls and their failure states, checks meaningful outcomes and flags sample content. Compare findings after the reviews. Reproduce suspected release blockers and resolve confirmed ones. Record deferrals with the reason and owner disposition where required. |
| User testing | A Fable and Astra pair reviews the finished code and the test plans, then uses every surface of the installed candidate as a person would, with Claude Code, Codex and Copilot doing real work in munarium. Nothing is committed there. A Sol and Opus pair fixes the issues; from 17 December 2026 Antigravity replaces every Claude Code worker seat, including the checker and the fix partner, and a Grok seat reviews code ([decision 164](../../../campaigns/workbench-v2/decisions.md)). Follow the [1.9.1 run plan](user-test-run.md) and its finish conditions (decision 129), with its reduced selection of agent turns (decision 143). All nine combinations of agent and surface need a pass ([Agents and surfaces](user-test-run.md#agents-and-surfaces)). The other gates stay. |
| Clean-machine first-run walks | An agent and the owner each begin on a clean machine with a clean user profile, no configured AIRK project and no agents configured. Start from the signed candidate. Install → add and index a folder → search → inspect a cited passage → add it to context → choose and set up an agent → preview → explicitly send one reviewed turn. Walk no-project, missing-agent or sign-in, untrusted editor, missing-helper and text-ready/vector-building states in the affected hosts. Every step works or explains the prerequisite and recovery at the point of use. Complete the recovery and finish the turn. Keep a checklist and screenshots beside the installed suite, with version, digests, success or refusal and the actual user action. Keep private paths and credentials out of review captures. |
| Windows source and matching artifacts | The platform owner runs the version, repository, boundary, archive and whitespace quick gates, then required workspace Clippy with warnings denied, the pinned default Nextest suite, Admin and VS Code suites, full Python discovery, and development VSIX staging. Complete the rest of Required qualification, including native preflight and command/asset checks, and the scoped small-host reproduction for affected native, MCP, installer and smoke-test changes. Record exact selectors and prove any failure claimed to predate the candidate on the base. |
| Linux in WSL | The platform owner uses a fresh clone in WSL2 limited to 2 CPUs and 7 GB, runs workspace Clippy and debug Nextest `ci` with all features plus doctests. Locate and budget the VHD and swap physical volumes before starting. Use the documented constrained container or dedicated distribution. Remove verified disposable images and volumes and retain the receipts. |
| Mac Neo | The platform owner verifies the SSH user UID against the logged-in human before each batch, then runs `cargo nextest run --profile ci --workspace --all-features --locked --timings` with the pinned toolchain and provisioned inputs, in the dedicated target on `192.168.68.60`. Retain receipts outside that target. Verify compiler descendants have exited and clean the target after every batch, including failures. |
| Installed suite and manual checklist | Build the signed installer, portable archive and universal VSIX using the documented local wrappers. Verify signatures, inventories and model smoke results. On the authorized Windows workstation, prove the previous uninstaller succeeds. Run the guarded integrated suite against the exact signed disposable candidate, including install, upgrade, repair, interrupts, cleanup and the package-specific cases. Run `scripts/check-service-install.py --runtime <runtime> --preserve-pair-metadata` and `scripts/check-publication-faults.py --binary <airksvc> --airkctl <airk> --preserve-pair-metadata --attempts 1` on Windows, WSL and Mac Neo. Include the section 6A cases and the edit witness on all three platforms, preserving each host's real evidence. Verify teardown of the disposable install, startup task and PATH. Reinstall the maintainer candidate and reindex as authorized. Record installed scoring timings against the previous candidate. The owner completes the installed manual checklist. The previous uninstall must succeed and required receipts must be present. A failed manual checklist item blocks the PR unless the owner explicitly defers it as a known issue under CONTRIBUTING. |

Follow the full [Before a release PR](../../../../CONTRIBUTING.md#before-a-release-pr) and [Required qualification](../../../../CONTRIBUTING.md#required-qualification) procedures on the frozen source, with the [local build wrappers](../../../../CONTRIBUTING.md#local-product-builds), [guarded integrated suite](../../../../scripts/integrated-suite/README.md) and [manual checklist](../../../campaigns/workbench-v2/ui-manual-verification-1.9.md). After local gates pass on unchanged inputs, use free hosted CI once for confirmation and observe required protected-branch checks. Diagnose any failure locally against the identified inputs before deciding whether a new qualification is needed.

### Rehearsal, publication and announcement

1. Before a full rehearsal, check signing paths, notarization credentials and Apple agreements, and the Marketplace verification path. When an authorized workflow change affects signing, notarization or Marketplace verification, exercise the affected release-only steps on an authorized throwaway candidate early. Separate product and CI changes in the approval request.
2. Open and merge the protected release PR only when authorized, with Required checks and signed-off satisfied. After main checks pass, nominate the exact protected main SHA. Use **GitHub release** with publication off. Decisions 105–108 retain the standard-runner native paths with only the real-model indexing and retrieval canary in the hosted release jobs. Local qualification owns installed lifecycle and abrupt-kill, and the release build omits the Linux container. Keep the approved scorer self-test behavior.
3. Inspect the successful signing rehearsal and record the run ID, attempt, tag, channel, receipts and hashes for the assembled installer, portable archive, native packages and universal VSIX. After the owner approves the assembly and authorizes publication, publish using the same SHA, channel and original signed run ID. Verify the tag, public GitHub asset hashes and approved downloads deployment. Publish the matching VSIX through **Extension release** when separately authorized, then verify the Marketplace listing and downloaded bytes.
4. Announce 1.9 only after the authorized publication and readback succeed. Keep any partial publication bound to the original signed artifacts and rerun only the failed publication step as authorized.

[Release workflow](../../../development/release-workflow.md#versioned-github-releases) · [Owner decisions 105–108](../../../campaigns/workbench-v2/decisions.md)

## Owner checkpoints and risks

The coordinator stops at each checkpoint below and routes it to its owner, stating the change's category in words (product code, contract, CI, docs or configuration) and its user-visible effect. A checkpoint blocks only the work named in its "Blocks" column; independent packages continue.

| ID | Stop point | Blocks | Decided by | Where the detail is |
| --- | --- | --- | --- | --- |
| OC-1 | Record the 1.9.1 assignment: branch `fix/1.9.1-fixes`, the three pairs, seat billing and quotas, and the ledger section for 1.9.1. The [current assignment](../../../campaigns/agent-current-work.md) still describes Workbench v2 on `feat/workbench2`. | every dispatch | owner, recorded by the coordinator | [Waves](#waves) |
| OC-2 | Approve each package's fix, and answer its open owner decisions. Packages with open decisions: WP-01, WP-02, WP-03, WP-04, WP-06, WP-07, WP-08, WP-09, WP-13, WP-15, WP-16, WP-17, WP-19, WP-20, WP-21. WP-09's sample-content decision is the one the inventory marks as blocking. | that package's dependent edits | owner | each package's "Owner decisions" line |
| OC-3 | Record a contract decision before code for any new wire, persisted or route shape: the WP-08 agent catalog; a `setup.readiness` operation if chosen (WP-01); a browser agent-status read if chosen (WP-08); the dedicated Management picker route and any CLI page added for it (WP-06); per-folder log reads if chosen (WP-17); any persisted progress change (C-110; decision 110 saves nothing). | the contract and its consumers | owner, with coordinator contract review | the named dispatch blocks |
| OC-4 | Simplification work beyond the Effect-table rows, such as the Records list (P-4) or the three-tab index page (P-7). | only the work it adds | owner | [Scope](#airk-191-implementation-plan) and [P-1 to P-9](simplification.md#prioritized-plan) |
| OC-5 | Approve screenshots at the scope, change and candidate stages. | implementation start, integration, candidate clearance | owner | [Owner screenshot approvals](#owner-screenshot-approvals) |
| OC-6 | Closed 15 December 2026: each private package set takes the next patch number, and the public release takes the number that is current when it is ready. | none | owner | [Decision 151](../../../campaigns/workbench-v2/decisions.md) |
| OC-7 | Decide whether to defer a failed manual checklist item as a known issue under CONTRIBUTING. | release PR | owner | [Candidate gates before the release PR](#candidate-gates-before-the-release-pr) |
| OC-8 | Push, open the PR, merge, nominate the rehearsal SHA, publish, release to the Marketplace and announce, each authorized separately. | that step | owner | [Rehearsal, publication and announcement](#rehearsal-publication-and-announcement) |
| OC-9 | Confirm the paid model budget for 1.9.1. Workbench capped paid test calls at $200 (Haiku first, Sonnet only to confirm); the agent's clean-machine turn draws on it. | paid runs | owner | [AGENTS.md](../../../../AGENTS.md#current-assignment) |
| OC-10 | Provide a clean machine and a clean user profile for the walks. | clean-machine walks | owner | [Candidate gates before the release PR](#candidate-gates-before-the-release-pr) |
| OC-11 | Not needed: decision 135 removed Gemini CLI. | none | closed | [Decision 135](../../../campaigns/workbench-v2/decisions.md) |

| Risk | Sign | Response |
| --- | --- | --- |
| Shared files churn between lanes | a dispatch needs a path another package holds | the locks in [Worktrees, file ownership and integration](#worktrees-file-ownership-and-integration); hold the dispatch, never share the path |
| Progress fields break stored state or older readers | the C-110 compatibility check fails | stop C-110 and WP-18's native part; take the persisted shape to the owner (OC-3) |
| A prepared machine hides first-run failures | tests pass only with agents or projects already set up | every package's acceptance includes a failure state; the clean-machine walks gate the release |
| Expected results come from the code under test | a test builds its expectations from a catalog or list it checks | reject in review; expectations are written by hand |
| A change is described by mechanism, not category | an approval request names files but not the category | restate it as product code, contract, CI, docs or configuration with its user-visible effect before asking |
| Release-only steps fail late | signing, notarization, Apple agreements or Marketplace verification untested since the last workflow change | dry-run those steps on a throwaway candidate first |
| Disk runs short | free space nears a floor during builds or WSL | D: keeps 214,748,364,800 bytes free. For C:, the written assignment sets 150 GiB (161,061,273,600 bytes, 6 December 2026) with a warning below 250 GiB, while later ledger receipts use 100 GiB; apply 150 GiB until the coordinator confirms the current floor with the owner. Record free space and reservations before each Cargo batch, and delete `target/debug/incremental` after each landing batch |
| A seat runs out of quota or capacity | a seat refuses or stalls | spot-check quotas before Wave 1; the coordinator reassigns within the three pairs or asks the owner; never substitute a model silently |
| Laptop evidence is unavailable | G-EVIDENCE cannot be collected | follow the G-EVIDENCE rule; the diagnosis-dependent step stays open and its claim unproven |
| Reviews back up | two completed handoffs await review | stop new dispatches and drain reviews, as the two-handoff limit requires |

## Dispatch brief and report

The coordinator fills in this brief from the package's table row and dispatch block, once its gates and checkpoints are clear, and sends it to the pair's host seat. Nothing in angle brackets may be left unfilled; write "none" where a field does not apply.

```text
Task: <ID> · <goal> — pair <A|B|C>, <host seat> with <companion seat>
Governing plan: docs/archives/roadmap/1.9.1/impl-plan.md at <SHA>; remedy <file>; decisions <numbers>
Owner approvals recorded: fix <ledger entry>; open decisions answered <ledger entries>; contract record <entry or none>
Identity: before any filesystem access, verify the effective account, SID and token owner
  as TYAI\tdotn, S-1-5-21-3678370870-3858642417-826968105-1002, matching the interactive user.
  Dot-source scripts/dev/assert-human-execution.ps1; run Assert-AirkHumanExecution;
  run Assert-AirkOutputParent before each write and Assert-AirkCreatedOutput on each output,
  including caches and child-process outputs. On Mac Neo, compare the SSH UID with the logged-in human first.
  Wrong or unknown identity: stop that operation and report it.
Worktree and branch: <worktree path>; fix/1.9.1-<id> from fix/1.9.1-fixes at <SHA>
Owned paths (exclusive for this task): <exact list>; locks held: <paths>; everything else is read-only
Category: <product code | contract | docs | CI | tests>; user-visible effect: <one sentence>
Skill: <peer-implementation | producer with peer-review>; driver order: <seat first>; no self-review
Cargo: <none | target path>, driven only by the current driver; disk reservation <bytes> on <volume>
Scope: S-IDs <list>; settled choices <choice numbers, D-03>; out of scope <list>
Acceptance: <each item from the dispatch block>, including the failure state <state> shown next to <control>
Commands: <K- IDs with the crate, test expression or package selected>
Screenshots: stage 1 draws the finished <screens> before implementation; stage 2 captures <screens and failure states>, dark and light
Commits: local, on the package branch only, `git commit -s`, no agent trailers
Findings: <tracker IDs>; one control record per changed control
Stop: no push, PR, publication or change outside the owned paths; ask the coordinator through Orca
  for any missing input or scope question; send one report when done.
```

```text
Report: <ID>, pair <A|B|C>, outcome <ready for review | blocked | failed>
Identity evidence: <guard output or ledger reference>
Branch: fix/1.9.1-<id>; base <SHA>; head <SHA>; working diff <hash when uncommitted>; files changed <list>
Acceptance: <item> → <pass | fail | unverified> with <test name or capture number>
Control records: <path>; <complete count> of <changed control count>; incomplete <list with reason>
Findings: <ID> → <closed | not valid | removed | still open> with <control record or test>
Commands: <command> → exit <code>, <selected test count>, <elapsed time>; Cargo target <path>, incremental <on|off>
Screenshots: <gallery folder>, stage <1|2>, screens <numbers>
Disk: free bytes before and after on <volume>; reclaimed <bytes>
Open items: <unresolved decisions, deviations, deferred work and owner>
Next action: <exact next step>
```

The independent reviewer receives the report and the diff, not the pair's reasoning, and reports findings against the same acceptance items.

## Verifying this plan

From the repository root, `python scripts/dev/d6_archive_docs.py --check` must report 0 problems. That check reads only tracked files, so while this plan is untracked, also check every relative link in it: each target file must exist, and each `#anchor` must match a heading or explicit anchor in its target. After any edit, check that every package keeps one table row, one dispatch block and one gallery map row, and that each part of it appears in the [Screens](#screens) table or its native work list, and that the [findings tracker](findings-tracker.md) still has at least one row for each of the 379 findings.

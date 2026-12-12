# UI fix inventory for AIRK 1.9

This file tracks every UI problem the owner, the design lead or a code reviewer found during the 1.9 interface redesign, and what became of each one. The coordinator keeps it current: each change is recorded when it is decided and again when it lands. For the full design, see [ui-redesign-proposal.md](ui-redesign-proposal.md) on `ui/redesign-proposal`. Decisions are in [decisions.md](decisions.md), and validation receipts are in [ledger.md](ledger.md).

## How a fix counts as done

A surface is done after all five of these:

1. **Design review.** The design lead (Codex Astra) approves every screen and state.
2. **Owner review.** The owner approves every numbered screen in dark and light. When a screen changes after approval, the owner approves the changed screen again.
3. **Code review.** An independent Copilot reviewer approves the code.
4. **Control check.** Every control on the surface has been checked: its handler, an end-to-end run against a real private service and an automated test. See the [control check](#control-check) section below.
5. **Merge.** The surface is merged into the integration branch, `onnx/integrate`.

## Status by surface

| Surface | Branch | Screens | Owner approval | Copilot | Control check | Merged |
| --- | --- | ---: | --- | --- | --- | --- |
| Shared foundation | `ui/foundation` | (shown on other surfaces) | n/a | Approved at `a75b89e53` | In progress | `c1475e1a6` |
| Help | `ui/help` | 43 | Approved | Approved at `102719271` | In progress | `3de5aa8f7` |
| Workbench (browser and VS Code) | `ui/workbench` | 46 | Approved, with changed rows 05, 19, 20 and 36 re-approved | Approved at `9bc8bd226` | In progress | `ccbda15fe` |
| Browser Admin | `ui/browser-admin` | 107 | Approved, with changed rows 25, 26, 27, 29, 106 and 107 re-approved | Approved at `7ddd743a5` | Done | Merged at caed864cd |
| VS Code panels and console | `ui/host-console` | 47 | Approved | Approved at `48d969b22`, including a security review of the Local records link | Done: 60 work, 37 fixed, 10 on the manual checklist. 8 audit rows fixed and re-approved at `ef6a78647` | Merged at `5b67eaf52` |
| VS Code Management | `ui/vscode-management` | 127 | Approved by the owner (128 entries, 11 Dec) | Approved at `735356b1a` | Done: 197 work, 16 fixed, 62 on the manual checklist | Merged; sealed Admin assets regenerated at `60cfe5db3` |

Merge order: foundation, Help, Workbench, Browser Admin, Management, then the VS Code panels and console.

## Owner decisions on the interface

| Date | Decision |
| --- | --- |
| 10 Dec | No raw JSON, internal IDs, internal field names or unexplained codes reach users. Raw data appears only behind a collapsed "Technical details", never on Help. |
| 10 Dec | One Light/Dark control replaces the AIRK-style and VS Code-native switch on every surface. Dark is the default. |
| 10 Dec | The title bar shows the logo and the view name ("AIRK Workbench", "AIRK Management", "AIRK Help") on the left and the switch on the right. The sidebar brand is removed. |
| 10 Dec | No "(v2)" appears in any label. The Help view is called "Help". |
| 10 Dec | Help is searched with free text. Nobody types a topic ID. |
| 10 Dec | The UI uses IDE density: 13–14 px text, compact rows, panels, tables and toolbars, and minimal whitespace. |
| 10 Dec | Exact native operations and request editors leave the UI and stay only in the `airk` CLI. |
| 10 Dec | Every screen and state keeps its navigation and a way back to the main view. |
| 10 Dec | The appearance control is a single slider switch, not two buttons. |
| 10 Dec | The owner approves every screen personally from numbered galleries of full pages. |
| 10 Dec | The console QA-run picker uses only existing scoped reads. Listing runs from earlier sessions is deferred until after 1.9 (see [known-issues.md](known-issues.md)). |
| 10 Dec | Help guides about the CLI or the agent tools may show the commands and tool names that users type. These guides are listed in a content test. |
| 11 Dec | Search shows one plain line per folder: folder, indexed version, freshness, how much was searched and why it stopped, completeness, verification, then warnings. |
| 11 Dec | Every control on every surface is checked: handler, an end-to-end run against a real private service, and an automated test. |

## Fixes found after first approval

| Found by | Surface and screens | Problem | Fix | Commit | Status |
| --- | --- | --- | --- | --- | --- |
| Owner | All | A white strip sat at the top, and no view named itself. | Title bar with logo and view name | `6d7714e02`, `dd099df22`, `5aba71367` | Merged |
| Owner | All | "(v2)" appeared in labels. | Labels removed, with a regression guard | `4bdbd032a` | Merged |
| Owner | Management, Help | Raw native results and JSON were dumped on screen. | Full redesign through the shared presenter | Per surface (see the status table) | Merged for Help; in progress for Management |
| Owner | Foundation captures | Result states were shown with no navigation. | Every state is rendered inside its page; captures are full pages | Per surface | Done |
| Owner | All | Light and Dark were two separate buttons. | A single accessible slider switch | `439c0c002` | Merged |
| Coordinator | Help 10, 16, 31, 37 | The "In this guide" box was empty. | The box is hidden when a guide has no sections | `f88618a99` | Merged |
| Design lead | Browser Admin 32–80 | The "Previous source read" heading appeared with nothing under it. | Empty disclosure removed | `edaf36ca6` | On branch |
| Design lead | Workbench 16, 35 | Navigation groups and the curated history section were empty. | Empty groups suppressed | `94db491e7` | Merged |
| Coordinator | Workbench 17–30, 41–46 | Navigation and agent-picker labels were cut mid-word at narrow widths. | The navigation collapses or fits at 600 px | `9bc8bd226` | Merged |
| Design lead | Management 79–81 | Navigation labels overlapped in a narrow VS Code column. | The narrow navigation was corrected | `f69e8242c` | On branch |
| Design lead | Management 1–5, 79–81 | The "Opening Management…" message stayed under the ready and error content on pages opened directly. | The loading message is cleared once content arrives | `f44a3728c` | On branch |
| Design lead | Management 79–81 | A long folder path in the Workspace selector pushed past the editor edge and hid the folder name and the selector arrow. | The selector fits the column and shortens long paths | `f44a3728c` | On branch |
| Coordinator | Console C07, C11 and the saved decision | The console said "generation" where the graphical surfaces say "indexed version". | Wording made consistent | `fadf1f0d3` | On branch |
| Design lead | Console C07 | The console showed "1 of 1" together with "More available". | Correct pagination wording | Pending | In progress |
| Design lead | Console C12 | "1 citations" appeared, and a citation box was empty. | Wording and content fixed | Pending | In progress |
| Design lead | Browser Admin 87–106 | Evidence and Run activity highlighted Search in the navigation. | The navigation highlights the current destination | Browser Admin branch | On branch |
| Workbench agent | Browser project pages | Fallback breadcrumbs showed the project ID. | Plain labels ("Workspace loading" and "Project unavailable") | Workbench and Browser Admin branches | Merged for Workbench; on branch for Admin |
| Foundation agent | Service status | A failed health read pointed users at "check the original outcome". | Plain read-only service guidance | `a52e9884e` | Merged |
| Copilot | Foundation | Four Admin tests failed. Unknown request states did not fail closed. Light-mode users saw a dark flash. | Fixed with tests | `a52e9884e` | Merged |
| Copilot | Foundation | The name check hid real names such as `2026001`. | Only identity-shaped values are hidden | `026286175` | Merged |
| Copilot | Help | Console previews showed markup and commands. 47 guides showed codes, IDs or JSON. Offline search did not stem words. Browser retry details were dropped. Rejected requests hung. | Shared preview rule, guides rewritten, stems in the manifest, retry kept, rejected requests answered | `b62871cbb` through `715852999` | Merged |
| Copilot | Workbench | A deleted file was still listed as packaged. Evidence rows dropped version, coverage and error details. Saved decisions could hang on "Loading". | Packaging lists fixed, evidence details shown, replies always sent | Through `9bc8bd226` | Merged |
| Copilot | Browser Admin Search | Per-folder version, freshness, coverage, warnings and verification were hidden behind Technical details, and the test had been loosened. | Owner-approved per-folder line, with the test assertions restored | `2e307da86`, `2116a8fcb`, `b87bda6aa` | On branch |
| Copilot | Browser Admin | Run activity dropped event subjects and order. Gate tests were missing. "Expired" was shown when the service was down. Light-mode users saw a dark flash. | Subjects and order shown, gate tests added, "Service unreachable" state, appearance applied before startup | `3d53d7c8d`, `8ed4539f5` | On branch |
| Copilot | Browser Admin tests | About 20 DOM tests timed out when run in parallel with the UI tests. | Parallelism capped at two test files; three consecutive clean runs (82 s, 93 s and 94 s; 583 passed, 0 failed, 0 timed out) | `1b360b3aa` | On branch |
| Copilot | Console | "Showing 1–1 of 1 · More available" appeared. Records lists hid that more records existed. Native dialogs had no tests. Reconnect asked for one consent covering both repairs and removals. | Fixed through `48d969b22`, Copilot-approved: pagination wording, "More records available", dialog tests. Reconnect gets separate consent: N10 asks for repairs and a new N10a asks for removals, listing by name and file only the entries still matching the review. N11 reports repair and removal outcomes separately. | Pending | In progress |

## Control check

Each surface's agent produces `temp/<surface>/control-verification.md` with one row per control: the screens it appears on, the control, its handler (file:line), the native operation or local behaviour, the result against a real private service, the test name and the status. The coordinator adds the totals here once each surface reports.

| Surface | Controls | Works | Fixed | Blocked |
| --- | ---: | ---: | ---: | ---: |
| Shared foundation | 26 | 22 | 0 | 4. Three are accepted: the "Request sent", "Request accepted" and "Change could not be confirmed" states can't be produced on demand, because the private service completes immediately; DOM tests cover them. One is fixed on the Management branch: Technical details on the Index Library didn't show the original input. It gets rechecked after the Management merge. |
| Help | 84 | 76 | 0 | 8, accepted: continuation and timed retry can't happen with the shipped guides and are covered by tests. Report a problem and Workspace Trust were confirmed working in VS Code. |
| Workbench | 214 | 161 | 22 | 31: states the private fixture couldn't produce, plus the VS Code clipboard and editing-level drives, on the manual checklist (items 42 and 46–56) |
| Browser Admin | 343 reachable (plus 321 fixture-only controls on 60 screens that users can't reach) | 327 | 9 | 7. All are states the fixture can't produce (loading notices, a retry delay, a scope mismatch, a long activity list), so they're on the manual checklist (items 11 and 43–45). |
| VS Code panels and console | 107 | 60 | 37 | 10: each passed against the real service and in its UI tests separately, but the combined path wasn't driven. These are on the manual checklist (items 12, 32 and 36–41). |
| VS Code Management | 275 | 197 | 16 | 62, grouped into manual checklist items 57–71. All 24 audit findings are fixed and approved at `735356b1a`. |

## Found by the control check, awaiting owner review

| Finding | Effect | Coordinator decision for 1.9 | Owner question |
| --- | --- | --- | --- |
| Browser Admin rows 22–80 and 86 ("Management bridge": Search, Code, Documents, Evidence and Review pages drawn inside Management) have no mounted route in the product, in the browser or in VS Code. The Investigate entries hand off to the matching scoped Workbench route instead, which the proposal allows. | The owner approved screenshots of pages that users cannot reach. Users reach the Workbench pages, which the owner also approved. | Keep the hand-off. Mark those rows as fixture only. Verify that every Investigate entry opens the right scoped Workbench route. Leave the unmounted bridge code in place for now. | Should the unreachable bridge pages be removed, or mounted as real Management pages, after 1.9? |

| Browser Management's Investigate → Review opened Workbench Search and told the user to go to the Evidence desk themselves. | Review didn't take the user where it promised. | Fixed at `9f194e5c9`: Review opens the Change files form in the scoped Workbench Evidence desk. Verified against the private service. | None, technical fix |

| The VS Code result panel's Help command opened Help but was labelled "Management", because the command moved outside the Management screen registry. | Wrong label | Fixed: the command is labelled "Help" (design-approved, W03) | None, technical fix |
| Workbench's Send button stayed enabled when the frozen review conflicted with the selected agent's editing level. | Send could be pressed when the turn could not go through. | Fixed on ui/workbench-verify: Send is disabled with guidance on what to change; 505 editor tests pass. | None, technical fix |
| In VS Code Workbench, after Stop the turn showed "Stopped" but the Stop button stayed enabled. | Stop looked pressable after the turn ended. | Fixed on ui/workbench-verify, with a regression test (in progress). | None, technical fix |
| After running a workflow guide, the screen showed only a completion count, with each step's results behind Technical details. | You couldn't see what each step found. | A new executed state, 06a, shows each step's outcome in plain words next to the Run control, and label wrapping is corrected. Fixed at `bb77ed747`; design-approved. | None, technical fix |
| Management 93: View planned checks showed "1 check shown", with the check itself only in Technical details. This is the same defect class as Workbench 06a (count-only presentation). | Counts without the items behind them | Each item is listed with its target, stage, proposed action and availability impact. All surfaces were swept for this class. Fixed and design-approved: Management 56, 57 and 93, plus new 95 (verification list with index, stage, action, impact and outcome); VS Code W06 (recorded events, with omissions told apart from limits) and new W07a (the connection and file that need follow-up); Workbench 39–40 copy (says whether the action runs a search or opens a guide). | None, technical fix |
| In VS Code Workbench, Evidence was disabled until you had run a search, and Open original failed when the Windows path's letter case differed from the indexed path. | Evidence was unusable at first, and some originals wouldn't open. | Fixed on ui/workbench-verify, with focused tests. | None, technical fix |
| VS Code Workbench sent fields the service doesn't accept: a status byte field on the readiness check, and response_mode on the saved-guide list. The service refused, so the breadcrumb disappeared and the guide list failed. | Lost breadcrumb and a failed guide list after a scope change | The requests now send exactly the documented input, and the guide list shows titles (`dda3d7222`, with host and DOM tests). | None, technical fix |
| Copilot on the Workbench fixes | The saved-guide list dropped its "more available" disclosure. A guide outcome could fall back to count-only. Two verification drivers didn't isolate agent homes. The browserManagementRecovery DOM test is flaky. | Disclosure restored, items listed, drivers isolated. The flake is fixed by awaiting the fixture load and each health poll within the existing 5-second deadline, proven by 20 consecutive clean runs (`a4a414c00`). | None, technical fix |
| Copilot on Management | 15 Admin tests and 2 VS Code tests fail on the branch. Index errors collapsed into one generic message (index_open_failed read as a timeout). Missing measurements collapsed into one row. Test replacements weren't recorded. | Merge integration first; every suite green with nothing loosened; distinct plain reasons per error; a per-measurement "Unavailable"; ledger reasons; the rail named "Workspaces"; no "undefined" names; per-screen key checks; deterministic flake fix (in progress). | None, technical fix |
| Management agent | Browser project → Logs: the route mounted Logs without the folder binding and hid its picker, so Check folder logs could never be enabled. | Folder logs on a project page didn't work. | Pass the project's named folders, and read the chosen folder's existing log binding. The request is unchanged, with a test and a live check (in progress). | None, technical fix |
| Design lead (audit) | Workbench → Briefs showed an empty Pinned evidence card. Workbench → Conflicts always said "Awaiting owner decision" and claimed the sources disagree, even with nothing selected. | Briefs: an empty card. Conflicts: a false statement. | Briefs: "No pinned evidence yet" with a way to pin. Conflicts: prompts you to choose passages, names what's selected, and claims a disagreement only when one is recorded. Copilot-approved and merged (`61c529cfd`). | None, technical fix |
| Design lead (provisional audit of the 604 original rows) | 27 occurrences still present or partly addressed on Management routes (`f5f38a105`), and 8 on the host and console (`2ea0bca93`: rows 480, 487, 491, 492, 531, 549, 558 and 568). Briefs and Conflicts (A01, A02) are closed on ui/workbench-briefs. | Raw or unfinished presentation left on those routes | Sent to each owner with file:line and the expected fix. All 8 host and console findings pass design review (new states W08–W09, N28–N30, C15–C19). Management is closing its 24; 023, 087, 088 and 110 pass, and 111 is returned for one-letter wrapping in the Workbench rail. The final audit runs on the sealed integration commit. | None, technical fix |
| Design lead (Management audit fixes) | In both hosts, once a newer receipt has confirmed, failed or settled a change, the older result on the page still says "pending", "running" or "unconfirmed". Screen 125 also shows a generic "Result available" panel. | Contradictory change status | The page must show the newest receipt's outcome. Returned to Management for screens 119–123 and 125 (in progress). Screens 115 and 116 now pass. | None, technical fix |

**Significant layout changes** (approved by the owner on 11 Dec) (design-approved; paths are in the design lead's screen list):

- N10a: a new separate confirmation for removing agent connections (`de2ba2823`).
- Workbench 06a: a new executed state for workflow guides that lists each step's result with its file, line, indexed version and coverage (`bb77ed747`).
- Management 95 and VS Code W07a: new readable lists that replace count-only summaries.
- Browser Admin 108–109, with 7–11 revised: Usage shows the daily measurement groups as tables and tells missing token counts apart from partial recording (`1bcb2d1f1`).

## Final source audit

On the sealed integration commit `60cfe5db3`, after every surface merged and the Admin assets were regenerated, the design lead rechecked all 604 original raw-data and unfinished-UI findings:

| Status | Count |
| --- | ---: |
| Corrected | 562 |
| Outside any route users can reach | 40 |
| Partly addressed | 2 (console 552 and 553: the screen evidence draft and /context list showed serialized JSON) |
| Still present | 0 |

Of the additional findings, Workbench A01 (Briefs) and A02 (Conflicts) are corrected. Console A03, where a sent screen showed its wire name, is still present. 552, 553 and A03 were then fixed on ui/console-final (`061a78abc`), approved by the design lead and Copilot, and merged. The full audit report is [ui-redesign-final-audit.md](ui-redesign-final-audit.md). The sealed Admin JS, CSS and entry HTML match the manifest.

**Final integrated count at `a1ac311d0`:** 564 corrected, 40 outside the released route, 0 partly addressed, 0 present and 0 unresolved. A01, A02 and A03 are corrected. No original blocker or major finding remains open.

## Full local validation

The full Windows validation ran on `60cfe5db3`, with a scoped delta run on `a1ac311d0`. These passed: Admin (606), VS Code (542), the VS Code compile and I2/I3 checks, the sealed Admin assets and staging, formatting, workspace Clippy with warnings denied, and the repository and whitespace checks.

These failed:

- **VSIX staging:** `savedSourceObservation` was missing from the packaging module list (introduced by `2116a8fcb`). Fixed and merged (`4456ed1c7`). Packaging fixtures are now generated from the staging roster, and all 36 packaging tests pass.
- **Help contract tests (3):** the Help rewrite dropped `airk_search` and `read_document` from the tools topic and the base instruction, and the I2 help_native fixture drifted. Fixed and merged (`8b5402a50`): tool names restored, the installed Help skill identifier kept stable, and the I2/I3 projections regenerated. The sealed Admin assets were refreshed (`869346762`).
- **Baseline at `5aba71367`:** 3 UI regressions (the two Help tests above, plus the record-witness parity driver waiting for the old console pagination marker, now being fixed on ui/parity-marker). 11 were already failing before the UI work: record-store SQLite 14, recorder binding, Windows relocation, and the skills roster. 5 depend on the environment (Python provisioning, scratch path length). 2 deadline-sensitive combined-read cases passed at base but have no UI change in their path.
- **The last hosted CI (`6d7714e02`, before the UI work) was already red.** Windows test_support panics, container and native builds failed. The fixes are on the unmerged `fix/ci-elevated-owner` branch (elevated Windows token owners, container smoke, and the default service memory budget the scorer needs), now in Copilot review before merging.
- **Original list of 18 other workspace Nextest failures:** combined-read timing, record-store bootstrap (SQLite 14), recorder binding, Windows relocation, Python fixture provisioning, and Workbench host fixture paths. These are being baselined against the pre-UI commit `5aba71367` to separate UI regressions from pre-existing or environment-dependent failures.

**Owner decisions on 11 Dec:** the significant layout changes are approved. The pre-existing test failures ship as known risks, listed in [docs/roadmap/ui-known-issues.md](../../roadmap/ui-known-issues.md). Removing the bridge pages is roadmap work after 1.9, in [docs/roadmap/cleanup.md](../../roadmap/cleanup.md). The UI list is done.

## Found on the installed 1.8.231

| Finding | Effect | Status |
| --- | --- | --- |
| VS Code Workbench search kept 'Searching' for 65.7 s, although the native reply arrived in about 9.6 s. The editor made 25 title and outline reads one after another before clearing the busy state. | Searches feel broken in VS Code. | Fix in progress on fix/workbench-search-latency; manual checklist item 16a. |
| The signed uninstaller exits 1: the custody check in `setup_role/inno.rs` admits only the DAT and EXE pair, but Inno also writes `unins000.msg`. 1.8.229 failed the same way. | Uninstall leaves its registration and PATH entry behind. | Release blocker; fix in progress on fix/inno-msg. The owner machine was recovered by moving the leftovers to a backup. |
| Scoring on the installed service, 24 munarium queries: scoring adds a median of 2.27 s, p90 2.98 s and a maximum of 4.34 s per search; 217 of 217 pairs were scored with no budget hits. | Within the 6 s and 12 s limits (decision 96). | Measured on the installed 1.8.231, 24 munarium queries. Scored search: median 3.76 s, p90 4.68 s, max 5.71 s. Unscored: median 1.44 s, p90 1.70 s, max 2.48 s. Scoring adds a median of 2.27 s. The ranking changes a lot: a median 8.5 of the top 10 change position, Kendall tau 0.044. |

**Installed suite on 1.8.231 (the guarded, disposable install):** 43 passed. 2 failed on the uninstaller defect, which is fixed. 39 failed for other reasons, many of them suite scripts not yet updated for the redesigned UI, plus the VS Code search delay. 38 were not reached. Triage and the suite update are in progress on fix/integrated-suite-1.9; the full rerun is on 1.8.232. munarium indexed in 31.4 minutes: 1,441 files, 6,331 chunks, 47,141 candle-cpu vectors.

**Owner manual checklist:** approved in full on the installed 1.8.231 (11 Dec).

## Deferred, with owner approval

| Item | Reason | Owner |
| --- | --- | --- |
| Listing witnessed QA runs from earlier sessions in the console picker | Needs a scoped list contract and a wire decision | Coordinator, after 1.9 |
| A project name made only of the letters a–f plus a digit (for example `decade1`) can be hidden as an ID | Cosmetic and rare | Coordinator, after 1.9 |

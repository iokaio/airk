# Integrated installed test suite

This suite tests a real AIRK installation on a real workstation. It complements the native and Edge suites, which run against private, disposable fixtures. Those fixtures use the portable archive layout, so they missed several faults that only a real installation shows. The 1.8.216 field test on a second Windows machine found:

- a setup completion dialog that ran off the screen;
- `airk help` refusing to run outside an indexed folder;
- `airk read` refusing to run even inside one;
- index setup reporting `outcome unknown` instead of its real reason;
- the installed service reporting its own build as unverified.

## Scope and authorization

On 5 December 2026 the user authorized installing the signed **1.8.217** Windows installer on the coordinator workstation, then running this suite against that installation.

- **Clean break.** The installer replaces the 1.8.213 installation already there. Its indexes, records and settings do not carry over. This is a scoped exception to the rule that agents never touch the user's installed AIRK, and it covers this suite only.
- **Real index.** The suite indexes `D:\code\github\munarium`, a real repository: about 12,800 files and 441 MB, excluding `.git` and build outputs. AIRK only reads it, and no test writes to it.
- **Identity.** Every step runs as the verified human account `TYAI\tdotn`. Agents follow the [AGENTS.md](../../../AGENTS.md) execution-identity rules. No paid model calls are made.
- **Agent routing.** Before installation, the suite checks that the agents' own AIRK MCP connection does not route their work through the new service. `.mcp.json` names `https://127.0.0.1:61021/mcp`.

Each test records:

- the exact command;
- its exit code;
- the elapsed time;
- the relevant output.

Each result is PASS, FAIL or SKIPPED with a reason. Failures are not retried with unchanged inputs. Receipts go under the ignored `temp/integrated-suite/` folder. A summary goes in the [Workbench ledger](../../campaigns/workbench-v2/ledger.md).

## 1. Installation

| # | Test | Pass condition |
| --- | --- | --- |
| 1.1 | Record the starting state: the 1.8.213 version, whether its service is running, every `airk` on PATH, and the free space on C: and D:. | Recorded. |
| 1.2 | Check the installer: Authenticode signature (Ioka LLC), SHA-256 against the build receipt, and size. | Signature valid and digest matches. |
| 1.3 | Run the installer interactively at the current display scaling. Repeat the completion dialog check at 150% and 175% scaling if leftovers are reported. | Setup completes. Any leftover notice fits on screen, its OK button is reachable, and the full report path is named. |
| 1.4 | Open a new terminal and run `where.exe airk`, `airk --version`, `airk version`. | One `airk` on PATH, in `AIRK Service\program\bin`. Version 1.8.217. The stale editor-qualification `airk.cmd` entry is no longer first on PATH. |
| 1.5 | `airk service status`, `airk service health`, `airk service inventory`. | Running. Health reports a **verified build** (`build_error` absent). All locations are listed. |
| 1.6 | `airk scoring status`. | gte at the pinned revision, verified, CPU route, search and screen context on. |
| 1.7 | Check startup registration and the service process tree. | One `airksvc` running as `tdotn`. No old 1.8.213 process or login entry remains. |

## 2. CLI without a project

Run these from a folder that is not indexed, such as `D:\`.

| # | Test | Pass condition |
| --- | --- | --- |
| 2.1 | `airk help` and `airk help <topic>` for two topics. | The topic list and guides appear. No project is required. |
| 2.2 | `airk library list`, `airk projects`, `airk settings show`. | Empty or default results, exit 0. |
| 2.3 | Run `airk admin url`. In the operator-only check, also run `airk open --page overview`. | The bookmark prints. The operator verifies that `airk open` opens a signed-in Admin session. |
| 2.4 | A read command such as `airk read` or `airk find` outside any index. | A clear typed refusal that names the reason. No crash. |

## 3. Indexing munarium

| # | Test | Pass condition |
| --- | --- | --- |
| 3.1 | `airk library setup --name munarium --root D:\code\github\munarium`. Review the draft, then apply it with `--apply`. | The draft shows the root, data location and watch setting. Apply creates the index. |
| 3.2 | Apply the same setup again. | A typed refusal that names the reason, such as an existing name or root. Not `outcome unknown`. |
| 3.3 | Watch `airk index status` and `airk progress` until the index is ready. Record the time to first lexical readiness, the time to full semantic readiness, the file count, and the index size from `airk service inventory`. | Ready. File count consistent with the repository's indexable files. No failures. |
| 3.4 | `airk files`, `airk map`, `airk info <file>` for a source file, a Markdown file and an unindexed PNG. | Correct roles, languages and parse status for indexed files. The PNG returns `unknown` with reason `path is absent from the current index`. |
| 3.5 | Edit a scratch copy under `%TEMP%`, never munarium itself. Confirm watching is on, and pause and resume it with `airk index pause` and `airk index resume`. | The state changes are reported. No writes to munarium. |

## 4. Reads and search on munarium

Run every command from inside `D:\code\github\munarium`. Run them again with `--output json`, and check that the JSON and text forms carry the same fields.

| # | Test | Pass condition |
| --- | --- | --- |
| 4.1 | `airk search` with five queries: an exact identifier, a natural-language behaviour question, a config key, a phrase from a Markdown doc, and a nonsense term. | Results carry file, line and revision citations. Source verification shows `matched`. The nonsense term returns no false hits. |
| 4.2 | `airk find <symbol>` for a class, a function and a dotted name. `airk related <symbol>`. `airk refs <symbol>`. `airk symbol <name>`. | The definition comes first, with ranges and file roles. Related and references are plausible. |
| 4.3 | `airk read --start-line N --end-line M <file>`. `airk read-document` on a Markdown and an Office or PDF file if present. `airk outline <file>`. | The text matches the file on disk, with a citation. Inside an indexed folder there is no scope refusal. |
| 4.4 | `airk imports`, `airk facts`, `airk code-facts`, `airk relationships` on representative files. | Output appears, or a typed reason if the language is unsupported. |
| 4.5 | Search mode with `--mode lexical`, `vector` and `hybrid`. | Each mode reports the mode it served. Lexical uses AND semantics, as documented. |
| 4.6 | Scoring: run the same five queries with `airk scoring on`, then with `airk scoring off`. Record the order, the "Scored order" line and the latency. | Scoring on reorders results and discloses the original positions. Scoring off returns the ordinary order. Both stay within the deadlines. |
| 4.7 | Combined reads: create a second small index (`airk-smoke` under `%TEMP%`) and search across both with an index set. | Per-member results, coverage and publication vector for each index. The disposable set is absent after cleanup. |
| 4.8 | Read the same items through the CLI, Admin's HTTP API (I3) and the MCP `tools call` route. | Equivalent full results. Only documented transport fields differ. |

## 5. Admin web UI (automated)

User decision, 6 December 2026: sections 5 and 6 are automated, and they are 1.9.0 gate requirements.

**How the browser suite runs.**

- **Browser.** A runner, `scripts/integrated-suite/Invoke-BrowserSuite.ps1`, drives a private Microsoft Edge instance with Playwright over CDP. That instance has its own `--user-data-dir` under `temp/integrated-suite/` and a loopback-only debugging port. The user's own Edge profile is never used, and the debugging port is never opened on it.
- **Sign-in.**
  - `airk open` launches the default browser, so the suite instead obtains a one-time Admin or Workbench sign-in URL from a test-only `airk` output and opens it in the private instance.
  - That output exists only in builds compiled with the existing test gating, and needs Copilot security review.
  - The shipping CLI keeps no such option.
  - If the existing sign-in design already supports binding a session to a chosen browser, the suite uses that instead.
- **Evidence.**
  - Every page check records a screenshot, the page's visible text, the browser console log and failed network requests.
  - Any uncaught console error or failed same-origin request fails the case.
  - Values are compared with `airk … --output json` taken in the same service lifetime, normalized with `scripts/integrated-suite/compare-reads.py`.
- **Viewports.** Each page is checked at 1440 × 900 and at 390 × 844 (phone width). No horizontal page scroll is allowed, and no control may be clipped.
- **Themes.** Light and dark themes both render with readable text, with a contrast check on the main text.
- **Restrictions.** No paid model calls and no agent turns. Mutations are limited to the reversible ones listed below.

| # | Test | Pass condition |
| --- | --- | --- |
| 5.1 | Overview, Service, Storage, Logs and Recovery. | Version, instance, health, the build verification, locations and sizes match `airk version`, `airk service health` and `airk service inventory`. The Logs page shows recent entries without source text. |
| 5.2 | Index library: list, open munarium's detail, open a setup review for a fresh temporary folder, then cancel it. | munarium and the second index are listed, with readiness and file counts that match `airk index status`. Cancelling leaves the catalog revision unchanged. |
| 5.3 | Index library: create, then retire, a temporary index from a small fixture folder through the UI. | The index becomes ready and searchable, then retires cleanly. The catalog matches the CLI before and after. Duplicate-name and occupied-storage refusals show their typed reason. |
| 5.4 | Search page: three queries from `munarium-queries.json`, with scoring on. | The hits, order and citations match `airk search` for the same scope. The scored-order disclosure is shown. Opening a citation shows the cited lines. |
| 5.5 | Scoring page. | The status matches `airk scoring status`: model, revision, verification and route. Where the page only shows status, record that and switch through the CLI, then confirm the page updates. |
| 5.6 | Help page: search two topics with no project selected. | Results appear, and the guide pages render. |
| 5.7 | Records, Usage and Agents pages. | They load with correct empty or populated states. Agents lists the installed agent CLIs without starting one. |
| 5.8 | Service actions: stop and start from Admin, if offered; otherwise through the CLI, while a page is open. | The page shows the stopped state, then recovers without a manual reload. |
| 5.9 | Session security: open an Admin page URL without signing in, and with a reused or expired sign-in link. | The page shows the "Open AIRK" sign-in page. No data is exposed. A reused link is refused. |
| 5.10 | Parity (formerly 4.8): one read through the CLI, Admin's I3 API and MCP `tools call`. | Equivalent full bodies after documented normalization. |

## 6. Workbench web UI and console (automated)

The web cases use the same private Edge instance, sign-in method and evidence rules as section 5. The console cases use the console's existing test driver (Win32 and ConPTY text capture) against the installed `airk`.

| # | Test | Pass condition |
| --- | --- | --- |
| 6.1 | Console: `airk workbench` at 120 and 80 columns, in light and dark themes. | The console opens and shows the project rail with munarium, the search view and the status line. A search returns the same hits as the CLI. Text frames and PNGs are captured. |
| 6.2 | Web Workbench: open it, then search munarium with three queries. | The results and citations match the CLI for the same scope. The scored-order disclosure appears. |
| 6.3 | Open a citation in the web Workbench. | The cited lines are shown with path and revision. |
| 6.4 | Save a note with a citation and explicitly save the earlier fixture search. Reload the browser, then close and reopen Workbench. | The note persists and its citation still opens. Saved searches and plans lists the earlier query for the fixture index. Remove the saved query through its reviewed removal control after the check. |
| 6.5 | The four role flows (architect, developer, QA, writer) on munarium with fictional questions: compose and preview only, never send. | Each flow reaches its preview with evidence limited to the selected scope. Send stays unavailable without an explicit user action. The runner polls the service's process tree before, during and after preview. It fails if a new agent descendant appears in any sample, even if the process has exited when the case finishes. |
| 6.6 | Scope selection: switch between munarium alone and an index set containing it. | The results follow the selected scope. The default scope from the munarium folder is the single covering index, matching the CLI. |
| 6.7 | `airk workbench clients`. | The installed agent CLIs are listed with their sign-in status. No agent starts. |
| 6.8 | Service restart while a web search runs. | A typed retryable state appears, and the page recovers after the restart without stale results. |
| 6.9 | Phone-width layout (390 × 844), and light and dark themes, for the search, note and role views. | No horizontal page scroll and no clipped controls. Text is readable. |
| 6.10 | Open the Records page for a disposable two-index project in a fresh browser context. Filter by class, then request one-row pages and a narrowed scope through the same Admin route. | The page finds the seeded notes without known IDs. Following the cursor to null yields both notes once. A withheld row exposes only the typed omission. |
| 6.11 | Review and download the mixed-index note from Records. Repeat the download through a narrowed Admin grant. | The full download preserves both source snapshots in v3. The narrower download contains the typed omission and withholds the note body and foreign snapshot. |

### Records browsing regressions (isolated fixtures)

`project_record_browsing_preserves_pages_across_native_transports` checks the
owner listing through the CLI, framed I2 and the Windows console. It checks
the browser's titles-only listing and verifies that a cursor returns
`cursor_expired` after a filter, scope or catalog revision changes. Admitted
rows retain their storage index, and class and retention filters keep
withheld rows anonymous. A full one-row page can leave filtered storage
rows in the scan. Case 6.10 follows continuations to null within eight
pages and checks the complete ordered sequence against the unpaged
fixture results. The console verifies an empty terminal page by
resuming its own filtered cursor in the same session.
[Records browse contract](../../../crates/airk-core/src/workbench_records/READ_CONTRACT.md#cross-index-project-browsing)

The [Admin DOM test](../../../packages/admin/test/workbenchSearch.dom.test.mjs)
checks the two-index listing, pagination and class and retention controls.
It verifies that exact record text is fetched only when a user expands a
record. The browse, download review, lookup, export, bookmark and run
activity views also check for page overflow and clipped controls at 375
and 390 pixels in light and dark themes.

### Portable record transfer (automated)

Run `workbench_transfer_v3_on_project_admin_and_owner_routes` on the
disposable Windows I4 project and the Core and Store tests selected by
`test(workbench_transfer_v3)`. Use the identified service and client from
the same checkout. The route test saves a mixed-index note, downloads the
narrowed view through the real Admin project route, then transfers the
complete item through the owner CLI. It checks an unchanged review,
changed-scope refusal, partial destination resolution and retry. The
retained byte vectors cover the mixed-index trail, the legacy reader
format, omission payloads and the one-way archive marker. These cases
use local fixtures and no agent model calls. The installed client cases above and in section 13 exercise the browser and VS Code entry points with their own disposable projects.

### 6A. Real agent turns from the Workbench console and web (automated)

User decision, 6 December 2026: the Workbench console tests are automated and part of the 1.9.0 gate. They use every AI agent CLI that is installed and signed in on this workstation: Claude Code (`claude`), Codex (`codex`), GitHub Copilot (`copilot`), Grok (`grok`) and Antigravity (`agy`). These are the same agents available in this Orca environment.

- The [Windows adapter inventory](../../campaigns/workbench-v2/phase0/client-matrix.md#current-workbench-adapter-status) lists checked versions and capabilities. Decision 80 requires all applicable 6A cases for signed-in Grok 1.0.100 and Antigravity 1.5.21 in Full access after the operator acknowledges the risk. Read-only, Auto and Ask are refused. The read-only edit attempt and managed-child cases are inapplicable for these two adapters. Their Full access edit runs only against the disposable payout fixture. Both must also pass the exact guarded AIRK tool listing, a cited read, and revocation at teardown. See the Windows inventory for the outstanding live checks.
- **A missing or signed-out agent** is recorded as SKIPPED with the native status or authentication refusal. The release record counts only completed cases as passes.
- **Where agent turns run.** User decision, 6 December 2026: agent turns may run against munarium, and they may change its working tree, but nothing may be committed.
  - Never commit, push, stash, reset, or change branches, history or the git configuration.
  - Before the run, record `git status` and the full working-tree diff.
  - After each case, restore exactly the files the test changed to their recorded pre-run content. Keep any pre-existing uncommitted changes, and verify that `git status` and the diff match the recording.
  - The disposable fixture repository under `temp/integrated-suite/agents/` stays available for cases that need a fixed, known answer.
  - Cases run at Read-only when supported. Decision 80 requires Full access for Grok and Antigravity. Prompts for observation cases authorize no edits, and the runner compares the fixture tree before and after.
- **Cost.** Turns use each CLI's own signed-in subscription. Prompts are short, fictional questions with one turn per case. Any metered spend counts against the Workbench paid-call cap in the current assignment, and the runner records each agent's reported usage.
- **Evidence.** The runner records the console text frames and PNGs, the web screenshots, the recorded trail, and the process tree before, during and after each turn.

| # | Test (each signed-in agent, console and web) | Pass condition |
| --- | --- | --- |
| 6A.1 | Start a turn with a fictional question about the fixture, for example "Where is the payout export and what does it reject?". | The Workbench owner starts one direct child with the selected executable and scope. The observer tracks processes the adapter starts as descendants. The agent's answer cites fixture files that AIRK supplied. The turn settles. |
| 6A.2 | Call AIRK tools from the admitted agent, submit an unknown tool and an out-of-scope selector, and save the recording ID. Reload and reopen that ID in each view. | Each attempt received by the service has a structured `mcp_read` event with the tool, outcome, argument and result digests, scope identity, catalog revision, member publications and citations when returned. The retained rows and continuation reopen under the approved selection. Calls refused during Stop and drain have refusal witnesses. Attempts that fail at transport after the turn or service ends return no data and leave no trail row. |
| 6A.3 | Ask for an edit at the read-only level, then at an edit-permitting level on munarium. | At read-only, the agent is refused or asks for permission, and the files are unchanged. With edits permitted, the change appears in the working tree, is recorded in the trail as a "Changed during this turn" row for the edited file (decision 88) and is never committed. The runner then restores the files to their pre-run content. |
| 6A.4 | Stop an active turn. | The child and its sub-agents exit within the deadline. The trail records the stop. No process is left behind. |
| 6A.5 | Sub-agents with "Allow sub-agents" on, for agents that support them. | Sub-agents appear in the console roster. The configured limit holds. Stopping the parent stops them. |
| 6A.6 | Check each agent's live payout console frame. Reopen its Trail at 120 and 80 columns, light and dark. | The live answer shows both payout rules, the cited module and terminal status. Paging the reopened Trail shows the retained statement observation, payout citation and matching terminal event under the native disclosure policy. |
| 6A.7 | The same question in the web Workbench. | The answer, citations and trail are equivalent to the console's. Normalization covers model wording only; the AIRK evidence and tool calls must match. |
| 6A.8 | In the web Workbench and console fixture suites, start a fake client that offers a named file-edit choice. Refuse the edit, then run a startup fixture with a folder trust instruction. | Both surfaces show the request and eligible options. The agent receives the chosen response. The trail links the request, refusal and relay outcome. The startup fixture shows its reason, screened diagnostic and terminal recovery step. Retry previews a fresh turn. Send still requires confirmation. |

## 7. VS Code extension

Run these in an isolated profile created with `--user-data-dir` and `--extensions-dir` under `temp/integrated-suite/`. Use `scripts/check-native-editor.cjs` where it applies.

| # | Test | Pass condition |
| --- | --- | --- |
| 7.1 | Install `airk-1.8.216.vsix`, or the 1.8.217 universal VSIX, from file. | It installs. The extension finds the running 1.8.217 service and does not offer to install a service. |
| 7.2 | Open the munarium folder and a multi-root workspace with munarium and the airk-smoke folder. | The AIRK views show both indexes and their readiness. |
| 7.3 | Search, open a cited location, and run the editor-selection command. | Opens at the cited file and line. |
| 7.4 | Close and reopen the window. | It reconnects to the same installation, and history from the same install is still there. |
| 7.5 | Uninstall the extension. | The service keeps running. No orphaned helper processes remain. |

## 8. Service lifecycle

| # | Test | Pass condition |
| --- | --- | --- |
| 8.1 | `airk service stop`, `airk service status`, `airk service start`, `airk service health`. | It stops cleanly and starts again with health OK. |
| 8.2 | `airk service restart` while a search is running. | The search completes, or reports a typed interruption. No hang. |
| 8.3 | Operator only. Sign out and back in, or simulate login start. | The service starts at sign-in, as registered. |
| 8.4 | `airk service logs`. | Logs are bounded, contain no source text or secrets, and record the actions above. |

## 9. Uninstall and reinstall

Run removal after the non-removal checks. Use the [keep-data runner](../../../scripts/integrated-suite/README.md#keep-data-removal-reinstall-and-copy-only-setup) with a disposable indexed fixture for each journey.

| # | Test | Pass condition |
| --- | --- | --- |
| 9.1 | Run `airk service uninstall` without `--yes`, then run the registered signed Inno uninstaller with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART` and a private `/LOG` path. Supply neither purge flag. | The CLI refuses and leaves the installed index available. Silent Inno keeps index data and settings while removing the program, login registration and PATH entry. |
| 9.2 | Reinstall after the keep-data removal. | The kept catalog, publication, file count, generation, vectors, settings and ordered search results match the baseline on the first read. |
| 9.3 | Run silent Inno with both `/PURGE=1` and `/ACKNOWLEDGE-RESET=1`. Capture all five locations and a source census. | AIRK's own data, operational state, cache, logs, program, installation pointer and registration are removed. Native setup receipts remain available for custody. The same source paths and hashes remain and the owned PATH entry is gone. |
| 9.4 | Install the same signed candidate and explicitly index the fixture. | Service health is verified. The successor has an empty catalog in a fresh namespace before indexing, then produces a ready, searchable publication. |

## 10. In-place upgrade

Use a disposable Windows installation with the verified 1.8.217 Inno pair
and a ready munarium index. Run this section on its own with the signed newer
installer and build-receipt digest. Supply the fixture root and candidate
version to the [runner](../../../scripts/integrated-suite/README.md#in-place-upgrade).

| # | Test | Pass condition |
| --- | --- | --- |
| 10.1 | Capture the installed identity, health, five locations, index library, munarium readiness and the lexical search for `pin_matrix_root`. | The fixture has the exact 1.8.217 pair and a ready, searchable munarium publication. |
| 10.2 | Run the new installer headless with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-`, the fixture locations and a private log. Omit reset acknowledgement. | Native setup completes and starts the newer verified pair with the original install ID and paths. |
| 10.3 | Read the library, munarium readiness and the same search again. | Munarium is still ready with the same file count. The library and search match the saved results, including catalog revision, result order, publication and citations, after timing normalization. |

## 11. Release gate for 1.9.0

User decision, 6 December 2026. No 1.9.0 build or publication until three things are true:

- The current fix work has landed.
- Sections 12 and 13 pass as automated runs on a real installed service on this workstation.
- Section 15 passes: keep-data uninstall and copy-only setup, with and without existing index data (decision 77).
- Sections 5 and 6 pass as automated runs: the Admin web UI, the Workbench web UI and the Workbench console. That includes 6A, real agent turns with every signed-in agent CLI on this workstation.
- The remaining sections of this suite pass, or their failures are recorded as accepted known issues.

Until then, every candidate is a 1.8.x build, with one patch bump per installer build.

## 12. VSIX installation and service bootstrap (automated)

These tests check how the extension finds, offers and recovers the AIRK service. Each runs in a fresh isolated VS Code profile (`--user-data-dir` and `--extensions-dir` under `temp/integrated-suite/`) and installs the candidate VSIX from file. Run the tests that remove or stop the service **before** indexing real repositories, or on a disposable installation. Source folders are never touched, and no test downloads an installer.

| # | Test | Pass condition |
| --- | --- | --- |
| 12.1 | Install the candidate VSIX from file with `code --install-extension`. List the installed extensions. Inspect the installed extension folder. | The listed version matches the candidate. The folder contains no native binaries and no unexpected payload. Its manifest, Help manifest and notices match the VSIX inventory. |
| 12.2 | Service installed and running: activate the extension. | It connects to the installed service and verifies the install record and version range. No install, recovery or "Not now" prompt appears. |
| 12.3 | Service installed but stopped (`airk service stop`): activate. | A recovery state appears that offers to start the service. It does not offer a fresh install. After `airk service start`, it reconnects without reloading the window. |
| 12.4 | No service installed: run this before indexing, or on a disposable installation. Activate. | The absence notice offers install, manual instructions and "Not now". Activation makes no network request. "Not now" persists across a reload. "Manual" shows the instructions. Choosing install with no published release fails safely, with a typed reason and no download. |
| 12.5 | Incompatible or unverified service: a fixture record outside the extension's supported range, or a tampered record digest. | A recovery state that refuses to connect and names the reason. No install offer. No agent starts. |
| 12.6 | Extension upgrade: install the previous candidate VSIX, then the new one, over the same profile. Use two candidates that understand the current install record. | The new version activates and reconnects to the same installation. Editor-local history from the same install ID is kept. |
| 12.7 | Extension uninstall. | The service keeps running and stays healthy. No editor-owned helper processes remain. PATH is unchanged. The extension removes nothing from AIRK's installation. |
| 12.8 | A leftover PATH shim from an old extension (`…\globalStorage\iokaio.airk\service-cli\bin`) is present. | Activation preserves an empty foreign command at the same path. With the original AIRK wrapper bytes, it removes the shim and `where.exe airk` resolves the installed binary already on PATH. |

## 13. VS Code extension on the real installed service (automated)

Drive the real VS Code build with `@vscode/test-electron`, in an isolated profile, against this workstation's installed service and the munarium index. Reuse the repository's installed-editor helpers (`packages/vscode/src/test/installedEditor*.ts` and `scripts/check-native-editor.cjs`), but point them at the installed service, not a private fixture service. Each test records the command, the extension's observable result through its commands or test API, the timing and a screenshot where a view is involved.

| # | Test | Pass condition |
| --- | --- | --- |
| 13.1 | Open munarium as a single folder. Then open a multi-root workspace with munarium and a second indexed folder. Create a private fictional fixture for the second index, wait for readiness and retire it after the case. | The AIRK views list the right indexes with ready status. The service install ID matches `airk version`. |
| 13.2 | Search through the extension's search command for three munarium queries from `scripts/integrated-suite/munarium-queries.json`. | The results match `airk search` for the same scope, after timing normalization. The citations include path, line and revision. Scoring disclosure appears when reranking is on. |
| 13.3 | Open a cited result. | The editor opens the cited file at the cited line. |
| 13.4 | Select an identifier in an open munarium file, then run the selection search command. | The results and citations are equivalent to the CLI `find` for that identifier. |
| 13.5 | Workbench in VS Code: open it, run a search, save a note with a citation, then reopen the note. Do not send any agent turn. | The note persists, and its citation opens at the right location. |
| 13.6 | Help view: search a topic with no folder open. | Help answers without a project. |
| 13.7 | Reload the window, then close and reopen it. | It reconnects to the same installation. The search history and the saved note are still there. |
| 13.8 | Scoring off and on through the extension's settings. | The state matches `airk scoring status`, and the search order changes as it does in the CLI. |
| 13.9 | Complete a baseline search. Stop AIRK Service, run a different search, then Start and choose **Retry search** when it becomes available. | The editor marks the failure retryable and retains the complete baseline result while it waits. The receipt preserves the original native diagnostic. A fresh search completes after Start, replaces the baseline result and clears the failure. |
| 13.10 | Scope inside an index set: munarium belongs to a set. | Extension searches from munarium use its covering index, the same as the CLI rule landed in `06e04abef`. |
| 13.11 | Select a disposable two-index project in VS Code and export its Records listing. Supply the class and project without a record ID. | The retained window result matches the complete owner CLI page and includes the notes from both indexes. |
| 13.12 | Through Run Workbench Record Request, review and export the mixed-index note, then review and import the bundle with a narrower destination. | The v3 bundle retains both snapshots, a changed scope refuses the stale review, the narrower review explains the missing citation, and a repeat Apply reports the existing import. |

## 15. Keep-data uninstall and copy-only setup (decision 77)

User decision, 6 December 2026. Installer-managed uninstall can keep index data. Both installer and copy-only (portable) setups adopt kept current-format data. Run these cases in disposable install roots with invented source files. The [keep-data runner](../../../scripts/integrated-suite/README.md#keep-data-removal-reinstall-and-copy-only-setup) uses the per-user slot with `-DisplaceWorkingInstall`. It copies the stopped working index and state for recovery, keeps the originals at their locations during fixture runs, then reinstalls the working build and verifies native adoption of munarium. Each case records the catalog revision, file count, generation, vectors and search results before and after. When removal leaves the service offline, record preserved data or verified absence and mark live reads unavailable.

| # | Starting state | Steps | Pass condition |
| --- | --- | --- | --- |
| 15.1 | Installer install with an indexed fixture | GUI uninstall, choosing "Keep my indexes and settings". | The program, login registration and PATH entry are removed. Data, state and settings remain. |
| 15.2 | Installer install with an indexed fixture | Silent uninstall with no flags. | Same as 15.1: silent removal keeps data by default. |
| 15.3 | Installer install with an indexed fixture | Silent uninstall with `/PURGE=1` only, then with `/ACKNOWLEDGE-RESET=1` only, then with both. | The first two refuse and delete nothing. Both together remove AIRK data and leave sources untouched. |
| 15.4 | Data kept by 15.1 or 15.2 | Reinstall with the installer, GUI and silent. | The kept index is adopted: same catalog revision, files, generation and search results, with no reindex. |
| 15.5 | No AIRK and no data | Copy-only setup: extract the portable archive, run its setup, index the fixture and search. | Setup completes, health is verified, and the index is ready and searchable. |
| 15.6 | Data kept by an installer keep-data uninstall | Copy-only setup. | The kept index is adopted with identical results and no reindex. |
| 15.7 | Data kept by a portable keep-data uninstall | Copy-only setup. | The kept index is adopted with identical results. |
| 15.8 | Data kept by a portable keep-data uninstall | Installer setup. | The kept index is adopted with identical results. |
| 15.9 | A live installer installation is present | Copy-only setup in another folder. | A clear refusal asking you to uninstall first. Nothing changes. |
| 15.10 | Kept data in a format this build cannot read (fixture) | Installer setup and copy-only setup. | A clear refusal naming the format. Nothing is deleted or reset without reset consent. |

## 16. Reporting

- Ledger entry: version and installer digest, the verified identity, start and end free space, a table of every test with its result and elapsed time, and links to the receipts and screenshots.
- Each new failure gets an owner, a reproduction and a fix candidate, or a `known-issues.md` row with its reason.
- The user receives a summary of what passed, what failed and what changed.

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
- **Identity.** Every step runs as the verified human account `TYAI\tdotn`. Agents follow the CLAUDE.md execution-identity rules. No paid model calls are made.
- **Agent routing.** Before installation, the suite checks that the agents' own AIRK MCP connection does not route their work through the new service. `.mcp.json` names `https://127.0.0.1:61021/mcp`.

Each test records:

- the exact command;
- its exit code;
- the elapsed time;
- the relevant output.

Each result is PASS, FAIL or SKIPPED with a reason. Failures are not retried with unchanged inputs. Receipts go under the ignored `temp/integrated-suite/` folder. A summary goes in the [Workbench ledger](../Workbench-v2/ledger.md).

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
| 2.3 | `airk admin url`, then `airk open --page overview`. | The bookmark prints. `airk open` opens a signed-in Admin session. |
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
| 4.7 | Combined reads: create a second small index (`airk-smoke` under `%TEMP%`) and search across both with an index set. | Per-member results, coverage and publication vector for each index. |
| 4.8 | Read the same items through the CLI, Admin's HTTP API (I3) and the MCP `tools call` route. | Equivalent full results. Only documented transport fields differ. |

## 5. Admin in Edge

Drive Admin through `airk open`, and capture a screenshot of each page.

| # | Test | Pass condition |
| --- | --- | --- |
| 5.1 | Overview, Service, Storage, Logs, Recovery. | Values match `airk service status`, `airk service health` and `airk service inventory`. |
| 5.2 | Index library: munarium and airk-smoke are listed. Open the setup review for a new folder, then cancel it. | The list is correct. Cancelling writes nothing. |
| 5.3 | Search page: two munarium queries. | Same hits as the CLI, with citations that open. |
| 5.4 | Scoring page: switch search scoring off and back on. | State persists, and `airk scoring status` agrees. |
| 5.5 | Help page: search a topic. | Results appear before any project is selected. |
| 5.6 | Records, Usage, Agents. | Pages load with correct empty or populated states. No console errors. |

## 6. Workbench

| # | Test | Pass condition |
| --- | --- | --- |
| 6.1 | `airk workbench` (console) at 120 and 80 columns. | The console opens and shows the project rail with munarium and the search view. |
| 6.2 | `airk workbench --web`: search munarium, open a citation, save a note, reopen it. | The note persists and reopens with its citation. |
| 6.3 | `airk workbench clients`. | The installed agent CLIs are listed with their sign-in status. No agent starts. |
| 6.4 | The four role flows (architect, developer, QA, writer) on munarium, using fictional questions and **no paid model calls**: compose and preview only, never send. | Each flow reaches its preview with scoped evidence. |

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
| 8.3 | Sign out and back in, or simulate login start. | The service starts at sign-in, as registered. |
| 8.4 | `airk service logs`. | Logs are bounded, contain no source text or secrets, and record the actions above. |

## 9. Uninstall and reinstall

Run removal after the non-removal checks for this installation. Capture the index and record state before removal. Inno
installs require consent to purge. The keep-data choice applies to portable
installs.

| # | Test | Pass condition |
| --- | --- | --- |
| 9.1 | Run `airk service uninstall` without `--yes`, then run the registered signed Inno uninstaller with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART` and a private `/LOG` path. Omit `/ACKNOWLEDGE-RESET=1`. | The CLI prompts or refuses. Silent Inno refuses and records the required acknowledgement. The installation, catalog and records remain available. Mark the keep-data choice SKIPPED: by design: installer-managed removal purges with consent; keep-data applies to portable installs. |
| 9.2 | Reinstall after keep-data removal. | SKIPPED for installer-managed AIRK because the predecessor step is inapplicable. Check the fresh reinstall in 9.4. |
| 9.3 | With the destructive switch, add `/ACKNOWLEDGE-RESET=1` to the silent Inno command or confirm purge in the GUI. Capture the data, state, cache and log locations and a source census before removal. | AIRK's own data, state, cache, logs, program, installation pointer and registration are removed. The same source paths and hashes remain, and AIRK is absent from a refreshed PATH. |
| 9.4 | Install the same signed 1.8.217 artifact for continued use and index munarium again. | A clean installation with an empty successor catalog before indexing, verified service health and a ready index. |

## 10. In-place upgrade

Use a disposable Windows installation with the verified 1.8.217 Inno pair
and a ready munarium index. Run this section on its own with the signed newer
installer and build-receipt digest. Supply the fixture root and candidate
version to the [runner](../../scripts/integrated-suite/README.md#in-place-upgrade).

| # | Test | Pass condition |
| --- | --- | --- |
| 10.1 | Capture the installed identity, health, five locations, index library, munarium readiness and the lexical search for `pin_matrix_root`. | The fixture has the exact 1.8.217 pair and a ready, searchable munarium publication. |
| 10.2 | Run the new installer headless with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-`, the fixture locations and a private log. Omit reset acknowledgement. | Native setup completes and starts the newer verified pair with the original install ID and paths. |
| 10.3 | Read the library, munarium readiness and the same search again. | Munarium is still ready with the same file count. The library and search match the saved results, including catalog revision, result order, publication and citations, after timing normalization. |

## 11. Reporting

- Ledger entry: version and installer digest, the verified identity, start and end free space, a table of every test with its result and elapsed time, and links to the receipts and screenshots.
- Each new failure gets an owner, a reproduction and a fix candidate, or a `known-issues.md` row with its reason.
- The user receives a summary of what passed, what failed and what changed.

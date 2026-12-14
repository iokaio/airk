# Workbench CLI

`workbench.rs` maps Workbench commands to the existing native tool and control handlers. It accepts the same scoped read arguments as `tools call` and requests full native responses by default. Text output renders the native result body with indentation. JSON output emits the complete native tool envelope on one line. Results and refusals preserve native coverage, truncation, continuation and retry details. `chat.rs` owns inert Core packet preview and the console entry.

Use `airk search --index <index> <query> --output json` for a complete result. Use `find` for definitions, references or indexed text through the native Find operation. Use `--args` or `--args-file` when passing a full native argument object. `airk workbench preview --scope-id <digest> --destination <candidate>` reads a UTF-8 prompt from stdin and returns a Core preview. The direct one-shot CLI also accepts `--prompt-file`. I2 preview accepts only bounded inline stdin, and refuses a prompt path before reading it. The supplied scope and destination are draft data. Terminal Send requires an authenticated terminal owner and a private, one-use admission claim. [I2 owner contract](../../contract/CONTRACT.md) · [Workbench design and parity map](../../../../../docs/campaigns/workbench-v2/cli-parity.md)

Use `airk project <project-id> --output json` to check the project's index
and source readiness. This calls the same authenticated description as browser
Workbench. Text output shows the same project, catalog revision, member states,
and truncation. An unknown ID returns `workbench_project_not_found`. This
read uses the direct owner so an I2 window cannot reach projects outside its
grant through the browser credential. Use
`find` with the explicit scope and native arguments when reproducing
the built-in editor code search.

`workbench preview --draft` reads one complete native `TurnDraft` JSON value
from stdin. It preserves the edited evidence, pins, history choices, visible
skill and attachment budget when freezing the packet. This preview is inert.
It grants no live owner or Send authority.

## Citation witnesses and subset exports

`citation open <path> --index <id> --revision <token> --known-hash <sha256> --start-line <n> --end-line <n>` opens retained lines through the native `read_file` operation. It keeps the exact indexed path and publication, with moves disabled. `citation verify` takes the same binding without the line range and calls native `file_info`. Both expose the dated saved-source verification, path and line basis returned by the service. Use `verify --require-match` to refuse a mismatch or incomplete saved-byte check. An unavailable or differently bound citation returns a typed refusal. Observations cover saved bytes and retained extraction. VS Code's dirty-buffer and editor-opening observations require that editor.

`result export retained` reads the shared Workbench capture document on stdin. It emits the same JSON or Markdown as browser and VS Code for the same native evidence, record or catalog capture. `result export catalog --filter <text> --format json` also accepts the earlier browser loaded-pages staging document and routes it through the same native formatter. `result export management --select <observation-id>` reads a complete VS Code Management export and keeps the selected observations in their original order, including native failures and continuations. Repeat `--select` for multiple observations. Both commands write to stdout from the retained input without repeating a service call.

## Owner settings

Use `airk settings show --output json` to read the current settings revision. Pass it as `--expected-revision` to `settings child-limit`, `settings tool` or `records settings set`. Reread the settings after a stale-revision refusal.

For a child limit above four, review the caution and confirm that exact limit with `--accept-caution-for`. The owner applies the limit and acceptance together. Lowering the limit to four or fewer without an acceptance clears the saved caution. `settings tool <session-map|covering-tests|related> <on|off>` changes an on-demand tool flag.

`records settings set <class>` accepts `--retention days_90|until_removed`. Activity and Conversation also support `--capture outline|full_text`. These changes apply to new writes. `records settings disclosure` displays the saved-work loopback policy and warning. Use `--full-text true` to enable full text for local MCP callers or `--full-text false` to return to titles and metadata.

Writes and the dedicated disclosure read require the direct owner channel. The global settings document omits the loopback disclosure value. Use `airk settings show`, `airk settings apply` and `airk records settings disclosure`.

## Integration at the current baseline

- Find, Related, Help, index status, Pause, Resume, Watch and service status use existing native operations. The native combined-read fixture compares Workbench and legacy I2 requests and compares the Workbench and MCP open-scope bodies. The four role fixtures exercise passage Search through the CLI and I2 against the native response. Public MCP omits passage Search and returns its typed refusal. Find, Related and Help use the actual MCP routes for parity.
- `records show <class> <id>` reopens an exact saved snapshot through `read_work`. `records trace <class> <id>` accepts native `--limit` and `--cursor` controls for retained references. A one-shot command must select one index with `--index`, `--set` or `--workspace`. An ordinary service Project binding cannot admit the record read. The I2 session can reuse its admitted scope. The owner CLI and I2 session receive full text and retained locators. Tokenless MCP starts with titles and metadata. Its full text setting is available to the direct owner CLI through `airk records settings disclosure`. The service enforces this distinction. Human output shows saved prose, citations, locators, reference availability and the continuation. `--output json` emits the full native tool envelope.
- `records list --project <id>` and the console's `/records` browse saved records across the admitted indexes in the Project. An omitted row reports why its scope excluded it without identifying the record. Use `--class` to filter by record class, `--retention` to filter by saved retention, and `--cursor` to continue with the same scope and filters. Lists and details render the admitted native disclosure. Change reports display all six questions, statement bases and typed links. Activity bodies appear only when provided by native disclosure. `trail` and `records read` also accept the native argument object. Per-class policy and retention use the owner-only routes.

## Interactive terminal Workbench

Use `airk workbench` or `airk workbench --console` from a foreground terminal on Windows, macOS or Linux. Supply `--project` to select a catalog project directly. Repeat `--index` to narrow its default read scope. The client uses the existing native W4 selection. It binds the private `terminal_console` host on all three platforms. Use `--adapter` and `--edit-mode` to choose a route from the configured client roster. `airk workbench --web` opens the browser Workbench.

F1 opens the command palette. Type to filter by command or description, use Up and Down to select a match, and press Enter to place it in the composer. Esc dismisses the palette. Use Up and Down in project, search, evidence and client lists. Enter opens the focused project or passage. On evidence and client rows it stages the displayed action for F2. F3 switches between the list and the complete response. Enter in the composer previews draft text, Shift+Enter adds a line where supported, and F2 runs a typed action. On macOS and Linux, Ctrl+J also adds a line. F6 requests confirmation for the shown preview. Submit the fresh code with F2. The native claim stays on the private channel. F8 or Ctrl+C stops the turn and F10 closes this console owner. On Linux kernels without socket peer pidfds, recording reports a gap and Send remains available. Children and the browser helper report that peer proof is unavailable. Operating modes are restored when the console exits or opens the existing feedback form.

At 120 columns, project and search views put scope beside the main panel. Narrower terminals stack the same regions. PgUp and PgDn page through long content. Set `AIRK_WORKBENCH_PLAIN=1` for a single column with text headings, or `NO_COLOR=1` to use the ordinary layout without color.

Use `/draft show` to inspect the draft and `/context list` to inspect evidence IDs. Add an excerpt as the native evidence JSON with `/context add`; retain its original text and qualified origin. Pin or unpin it, remove or restore it, restore the original text, replace the outgoing excerpt or trim by original UTF-8 byte offsets. The native preparation rejects a trim that splits a character or CRLF. `/context budget` sets the attachment cap in bytes.

Use `/history add` with a native role and text JSON object. Keep, exclude or undo a choice against the one-based entry number. `/skill list` reads the release instructions also used by the browser picker. `/skill select <name>`, `/skill base on|off` and `/skill clear` control those fragments. `/skill set` accepts the native name and text for an explicit skill. Each accepted edit assigns a fresh draft revision. An active turn keeps its frozen request and cursor.

Type `/help-chat` followed by a question and press F2 to preview a fresh, read-only Help turn without project evidence or children. Use F6 and the ordinary confirmation to Send. Claude Help chat requires an Anthropic API key and API usage may be billed. Use `/help <topic>` for canonical guide lookup on any supported console.

Type `/feedback` and press F2 to open the same issue review form as `airk feedback`. The console keeps its draft and any active turn while the form is open. If the service is stopped, run `airk service start`. An empty project needs an indexed scope.

Use `/trail` to open the recorded session for the last turn in this console. After reopening Workbench, use the displayed `/trail <session>` command to read that exact session. Use `/trail <session> <cursor>` for another page of the selected trail, or `/trail current` to query the current service session. The service controls which recorded text can be shown.

With `--output json`, redirect stdout to a separate sink for native results and typed events. Terminal paint and prompts use the diagnostics console. A redirected input gets typed one-shot guidance. Use the existing `workbench preview` command to prepare inert input in a pipe.

The console uses the native catalog, scoped tools, record and scoring operations directly. Decision 32 moves the general one-shots at the rename while keeping these operations available to the console. [Console plan](../../../../../docs/campaigns/workbench-v2/design/alt-airk.md) · [Decisions](../../../../../docs/campaigns/workbench-v2/decisions.md)

| Role fixture | Coverage of the CLI regression | Remaining owner work |
| --- | --- | --- |
| Architect | Scoped passage Search for the governing DOCX. | Native reads and interface owners supply citation resolution. Host owner supplies read-only Send. Records owner supplies decision save. The CLI can reopen a saved decision. |
| Developer | Scoped passage Search for settlement date across Exporter and Payments. | Management owner connects folder setup to Workbench. Shared interface and packet owners supply citation open and context curation. Host and records owners supply the patch turn and review note. |
| QA | Scoped passage Search for the saved sentinel worksheet. | Trail and records owner supplies typed activity, assertion comparison, dispositions and reopened witnesses. Host owner supplies the separately confirmed retest turn. |
| Writer | Scoped passage Search for the disputed guide wording. | Host owner supplies the redline turn. Shared interface and records owners supply claim-level citation and a reopenable editorial disposition. |

In the console, `/search` lists numbered passages, their index and publication even when the project has a single read index. Use `/excerpt 1` to inspect the first hit and `/evidence add 1` to attach it. Numbered reads, attachments and continuations recheck the full window observation and the publication of each selected index. If either changes, the console discards the entire ranked page and its continuation. Search again to select a current passage.

Enter runs a typed slash command or previews plain text. F2 runs typed commands and submits explicit confirmations. F5 previews the draft, F6 opens Send confirmation and F8 stops a running turn. Ctrl+C stops a running turn or exits when pressed twice while idle. Ctrl+Q and F10 exit the console. Pasted multiline text stays in the composer for review. On Unix a bracketed paste stages bounded text in the composer. The terminal shows a fresh code to type before keyboard actions resume. Entering that code only unlocks the keyboard. A changed scope clears bound results, evidence and the ready preview. Search keeps each returned passage at its recorded revision. If a later status read times out, its coverage line says “could not verify”. Recorded activity keeps the accepted events for the selected turn and marks any cited source it could not verify. The query remains available to run again with `/search`. Permission, recording and relevant result or attachment disclosures remain above paged content.

The console QA case view opens one witnessed run with `/case open <index> <run>`. Add the indexed fixture to evidence, then use `/case check <evidence number> <build SHA-256> <fixture SHA-256> | <required literal> | <excluded literal>`. Supply the expected digests and literals from the reviewed inputs. The native record owner compares them with the witnessed output. A later fixture change adds “May be out of date” to the case. The recorded build, output and assertions still identify the run. After qualification, press A to enter a decision note. The form shows its local attribution, case and decision ID. F2 confirms the save. The typed alternative `/case accept <decision ID> <author> | <note>` uses the same native qualification. Reopening with `/case reopen <index> <decision ID>` shows its summary. Use `/case note` or `/case receipt` to inspect one linked detail.

Use `/turn-activity` after Send to read the current click's recorded outline. It shows the Workbench process observations, the confirmed attachment count and the attribution of the client's statement. F3 opens the returned rows for that click. A missing recording address, unavailable revision or continuation is displayed in the view.

Use `/review new approval|patch|hold|wording [evidence number]` to draft a recommendation, patch offer, hold or wording decision. The evidence number selects the owning index. Selected indexed sources may come from several indexes in the live project. Enter the subject, first option or observation, second option or observation, basis and author with the matching `/review` field commands. Press S to review the destination and citation count, then F2 to save. Escape returns to the draft. `/review reopen <index> <decision ID>` opens the receipt. `/review note` and `/review citation <number>` open one detail at a time. Each saved citation keeps its selected excerpt and recorded revision. On reopen, a changed source shows “May be out of date”. A source that could not be checked also shows “Could not verify”.

The `/worksheet` command compares expected literals with two selected excerpts from one published output. It reports a found excluded literal as a failed check. A missing match in these excerpts stays unverified. Use the native case witness for qualification and acceptance.

If the owner or service disconnects, keep the console open while it reconnects to the same project. It keeps the query, selected evidence, draft and text in the input line. After reconnection, press F5 to review the draft again. If a turn was interrupted during Send, check its outcome before starting another. After three unsuccessful connection attempts, R tries again and Ctrl+C quits.

### Offline console Stop fixture

Compile the stand-in with the pinned Rust compiler using
`rustc --edition=2024 fixtures/held_claude.rs -o <private-profile>/.local/bin/claude.exe`
from this directory. In a Windows debug `test-support` client, set
`AIRK_TEST_WORKBENCH_KNOWN_FOLDERS` to the private temporary child
`airk-workbench-known-folders-stop`. Its `profile`, `local` and `roaming`
directories are fixture-owned. Set `CLAUDE_CONFIG_DIR` to its `profile`
directory and pass `--adapter claude --edit-mode read-only` in a private
indexed project. Start one reviewed turn, wait for the prompt, then press
Ctrl+C once. The stand-in records the prompt and the matching interrupt in
`held-claude-events.txt`. It opens no network connection.

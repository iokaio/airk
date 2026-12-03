# Workbench CLI

`workbench.rs` maps Workbench commands to the existing native tool and control handlers. It accepts the same scoped read arguments as `tools call` and requests full native responses by default. Text output renders the native result body with indentation. JSON output emits the complete native tool envelope on one line. Results and refusals preserve native coverage, truncation, continuation and retry details. `chat.rs` owns inert Core packet preview and the console entry.

Use `airkctl workbench search --index <index> <query> --json` for a complete result. Use `workbench find` for definitions, references or indexed text through the native Find operation. Use `--args` or `--args-file` when passing a full native argument object. `airkctl workbench preview --scope-id <digest> --destination <candidate>` reads a UTF-8 prompt from stdin and returns a Core preview. The direct one-shot CLI also accepts `--prompt-file`. I2 preview accepts only bounded inline stdin, and refuses a prompt path before reading it. The supplied scope and destination are draft data. Terminal Send requires an authenticated terminal owner and a private, one-use admission claim. [I2 owner contract](../../contract/CONTRACT.md) · [Workbench design and parity map](../../../../../docs/Workbench-v2/cli-parity.md)

Use `airkctl workbench project <project-id> --json` to check the project's index
and source readiness. This calls the same authenticated description as browser
Workbench. Text output shows the same project, catalog revision, member states,
and truncation. An unknown ID returns `workbench_project_not_found`. This
read uses the direct owner so an I2 window cannot reach projects outside its
grant through the browser credential. Use
`workbench find` with the explicit scope and native arguments when reproducing
the built-in editor code search.

`workbench preview --draft` reads one complete native `TurnDraft` JSON value
from stdin. It preserves the edited evidence, pins, history choices, visible
skill and attachment budget when freezing the packet. This preview is inert.
It grants no live owner or Send authority.

## Citation witnesses and subset exports

`workbench citation open <path> --index <id> --revision <token> --known-hash <sha256> --start-line <n> --end-line <n>` opens retained lines through the native `read_file` operation. It keeps the exact indexed path and publication, with moves disabled. `workbench citation verify` takes the same binding without the line range and calls native `file_info`. Both expose the dated saved-source verification, path and line basis returned by the service. Use `verify --require-match` to refuse a mismatch or incomplete saved-byte check. An unavailable or differently bound citation returns a typed refusal. Observations cover saved bytes and retained extraction. VS Code's dirty-buffer and editor-opening observations require that editor.

`workbench result export retained` reads the shared Workbench capture document on stdin. It emits the same JSON or Markdown as browser and VS Code for the same native evidence, record or catalog capture. `workbench result export catalog --filter <text> --format json` also accepts the earlier browser loaded-pages staging document and routes it through the same native formatter. `workbench result export management --select <observation-id>` reads a complete VS Code Management export and keeps the selected observations in their original order, including native failures and continuations. Repeat `--select` for multiple observations. Both commands write to stdout from the retained input without repeating a service call.

## Owner settings

Use `airkctl workbench settings show --json` to read the current settings revision. Pass it as `--expected-revision` to `workbench settings child-limit`, `workbench settings tool` or `workbench records settings set`. Reread the settings after a stale-revision refusal.

For a child limit above four, review the caution and confirm that exact limit with `--accept-caution-for`. The owner applies the limit and acceptance together. Lowering the limit to four or fewer without an acceptance clears the saved caution. `workbench settings tool <session-map|covering-tests|related> <on|off>` changes an on-demand tool flag.

`workbench records settings set <class>` accepts `--retention days_90|until_removed`. Activity and Conversation also support `--capture outline|full_text`. These changes apply to new writes. `workbench records settings disclosure` displays the saved-work loopback policy and warning. Use `--full-text true` to enable full text for local MCP callers or `--full-text false` to return to titles and metadata.

Writes and the dedicated disclosure read require the direct owner channel. The global settings document omits the loopback disclosure value. The existing `airkctl agents settings`, `agents settings-apply` and `agents record-disclosure` entry points retain their native routes.

## Integration at the current baseline

- Find, Related, Help, index status, Pause, Resume, Watch and service status use existing native operations. The native combined-read fixture compares Workbench and legacy I2 requests and compares the Workbench and MCP open-scope bodies. The four role fixtures exercise passage Search through the CLI and I2 against the native response. Public MCP omits passage Search and returns its typed refusal. Find, Related and Help use the actual MCP routes for parity.
- `decision open <id>`, `brief open <id>`, `note open <id>` and `evidence open <id>` reopen an exact saved snapshot through `read_work`. `record show <class> <id>` uses the same read. `record trace <class> <id>` accepts native `--limit` and `--cursor` controls for retained references. A one-shot command must select one index with `--index`, `--set` or `--workspace`. An ordinary service Project binding cannot admit the record read. The I2 session can reuse its admitted scope. The owner CLI and I2 session receive full text and retained locators. Tokenless MCP starts with titles and metadata. Its full text setting is available to the direct owner CLI through `airkctl agents record-disclosure`. The service enforces this distinction. Human output shows saved prose, citations, locators, reference availability and the continuation. `--json` emits the full native tool envelope.
- `record list --project <id>` calls `read_work` for one admitted index and Project. Use `--class` to filter by record class, `--retention` to filter by saved retention, and `--cursor` to continue with the same scope and filters. Lists and details render the admitted native disclosure. Change reports display all six questions, statement bases and typed links. Activity bodies appear only when provided by native disclosure. `trail` and `read-work` also accept the native argument object. Per-class policy and retention use the owner-only routes.

## Interactive terminal Workbench

Use `airkctl workbench` or `airkctl workbench --console` from a foreground terminal on Windows, macOS or Linux. Supply `--project` to select a catalog project directly. Repeat `--index` to narrow its default read scope. The client uses the existing native W4 selection. On Windows it binds the private `terminal_console` host. Use `--adapter` and `--edit-mode` there to choose a route from the configured client roster. `airkctl workbench --web` opens the browser Workbench.

F1 lists actions. Enter previews draft text, Shift+Enter adds a line where supported, and F2 runs a typed action. On macOS and Linux, Ctrl+J also adds a line. F6 requests confirmation for the shown preview. Submit the fresh code with F2. The native claim stays on the private channel. macOS and Linux support scoped reads, evidence, inert previews, records, Help, feedback, and scoring status. Live Send, permissions, sub-agents and adapter selection require the Windows host. F8 stops the turn and F10 closes this console owner. Operating modes are restored when the console exits or opens the existing feedback form.

Use `/draft show` to inspect the draft and `/context list` to inspect evidence IDs. Add an excerpt as the native evidence JSON with `/context add`; retain its original text and qualified origin. Pin or unpin it, remove or restore it, restore the original text, replace the outgoing excerpt or trim by original UTF-8 byte offsets. The native preparation rejects a trim that splits a character or CRLF. `/context budget` sets the attachment cap in bytes.

Use `/history add` with a native role and text JSON object. Keep, exclude or undo a choice against the one-based entry number. `/skill list` reads the release instructions also used by the browser picker. `/skill select <name>`, `/skill base on|off` and `/skill clear` control those fragments. `/skill set` accepts the native name and text for an explicit skill. Each accepted edit assigns a fresh draft revision. An active turn keeps its frozen request and cursor.

Type `/help-chat` followed by a question and press F2 to preview a fresh, read-only Help turn without project evidence or children. Use F6 and the ordinary confirmation to Send. Claude Help chat requires an Anthropic API key and API usage may be billed. Use `/help <topic>` for canonical guide lookup on any supported console.

Type `/feedback` and press F2 to open the same issue review form as `airkctl feedback`. The console keeps its draft and any active turn while the form is open. If the service is stopped, run `airkctl service start`. An empty project needs an indexed scope.

With `--json`, redirect stdout to a separate sink for native results and typed events. Terminal paint and prompts use the diagnostics console. A redirected input gets typed one-shot guidance. Use the existing `workbench preview` command to prepare inert input in a pipe.

The console uses the native catalog, scoped tools, record and scoring operations directly. Decision 32 moves the general one-shots at the rename while keeping these operations available to the console. [Console plan](../../../../../docs/Workbench-v2/design/alt-airk.md) · [Decisions](../../../../../docs/Workbench-v2/decisions.md)

| Role fixture | Coverage of the CLI regression | Remaining owner work |
| --- | --- | --- |
| Architect | Scoped passage Search for the governing DOCX. | Native reads and interface owners supply citation resolution. Host owner supplies read-only Send. Records owner supplies decision save. The CLI can reopen a saved decision. |
| Developer | Scoped passage Search for settlement date across Exporter and Payments. | Management owner connects folder setup to Workbench. Shared interface and packet owners supply citation open and context curation. Host and records owners supply the patch turn and review note. |
| QA | Scoped passage Search for the saved sentinel worksheet. | Trail and records owner supplies typed activity, assertion comparison, dispositions and reopened witnesses. Host owner supplies the separately confirmed retest turn. |
| Writer | Scoped passage Search for the disputed guide wording. | Host owner supplies the redline turn. Shared interface and records owners supply claim-level citation and a reopenable editorial disposition. |

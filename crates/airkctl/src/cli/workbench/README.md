# Workbench CLI

`workbench.rs` maps Workbench commands to the existing native tool and control handlers. It accepts the same scoped read arguments as `tools call` and requests full native responses by default. Text output renders the native result body with indentation. JSON output emits the complete native tool envelope on one line. Results and refusals preserve native coverage, truncation, continuation and retry details. `chat.rs` handles the terminal prompt and local Core packet preview.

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

## Owner settings

Use `airkctl workbench settings show --json` to read the current settings revision. Pass it as `--expected-revision` to `workbench settings child-limit`, `workbench settings tool` or `workbench records settings set`. Reread the settings after a stale-revision refusal.

For a child limit above four, review the caution and confirm that exact limit with `--accept-caution-for`. The owner applies the limit and acceptance together. Lowering the limit to four or fewer without an acceptance clears the saved caution. `workbench settings tool <session-map|covering-tests|related> <on|off>` changes an on-demand tool flag.

`workbench records settings set <class>` accepts `--retention days_90|until_removed`. Activity and Conversation also support `--capture outline|full_text`. These changes apply to new writes. `workbench records settings disclosure` displays the saved-work loopback policy and warning. Use `--full-text true` to enable full text for local MCP callers or `--full-text false` to return to titles and metadata.

Writes and the dedicated disclosure read require the direct owner channel. The global settings document omits the loopback disclosure value. The existing `airkctl agents settings`, `agents settings-apply` and `agents record-disclosure` entry points retain their native routes.

## Integration at the current baseline

- Find, Related, Help, index status, Pause, Resume, Watch and service status use existing native operations. The native combined-read fixture compares Workbench and legacy I2 requests and compares the Workbench and MCP open-scope bodies. The four role fixtures exercise passage Search through the CLI and I2 against the native response. Public MCP omits passage Search and returns its typed refusal. Find, Related and Help use the actual MCP routes for parity.
- `decision open <id>`, `brief open <id>`, `note open <id>` and `evidence open <id>` reopen an exact saved snapshot through `read_work`. `record show <class> <id>` uses the same read. `record trace <class> <id>` accepts native `--limit` and `--cursor` controls for retained references. A one-shot command must select one index with `--index`, `--set` or `--workspace`. An ordinary service Project binding cannot admit the record read. The I2 session can reuse its admitted scope. The owner CLI and I2 session receive full text and retained locators. Tokenless MCP starts with titles and metadata. Its full text setting is available to the direct owner CLI through `airkctl agents record-disclosure`. The service enforces this distinction. Human output shows saved prose, citations, locators, reference availability and the continuation. `--json` emits the full native tool envelope.
- `record list --project <id>` calls `read_work` for one admitted index and Project. Use `--class` to filter by record class, `--retention` to filter by saved retention, and `--cursor` to continue with the same scope and filters. Lists and details render the admitted native disclosure. Change reports display all six questions, statement bases and typed links. Activity bodies appear only when provided by native disclosure. `trail` and `read-work` also accept the native argument object. Per-class policy and retention use the owner-only routes.

## Live terminal chat

Use `airkctl workbench chat --project <project-id> --index <index-id>` from a Windows console. Repeat `--index` for additional admitted indexes. The client opens a native W4 selection and a private `terminal_console` host. Use `--adapter` and `--edit-mode` to select a qualified route from `workbench clients`.

Type a prompt to prepare a native preview. The console displays the exact destination, the adapter, working folder, edit mode, prompt and attachment byte counts. Control characters are escaped in the human display. `--json` also emits the complete native preview and streamed results as NDJSON. A new draft replaces the previous preview. `/send` displays a fresh confirmation code for the shown preview. Only a matching separate confirmation can request the one-use claim and send. Press Enter to cancel. `/stop` requests Stop for the active turn and `/permission` answers one offered permission. An owner loss during Send reports an unknown outcome and never retries it automatically.

Use `/feedback` to review and submit a public issue through the same interactive form as `airkctl feedback`. The chat keeps its draft and any active turn while the form is open.

The native claim stays on the private channel. A redirected input can still prepare a local preview with the one-shot `workbench preview` command. A local preview file grants no Send authority. The one-shot `send` refuses without a live interactive confirmation. Live recording and record discovery use their separately owned service routes.

| Role fixture | Coverage of the CLI regression | Remaining owner work |
| --- | --- | --- |
| Architect | Scoped passage Search for the governing DOCX. | Native reads and interface owners supply citation resolution. Host owner supplies read-only Send. Records owner supplies decision save. The CLI can reopen a saved decision. |
| Developer | Scoped passage Search for settlement date across Exporter and Payments. | Management owner connects folder setup to Workbench. Shared interface and packet owners supply citation open and context curation. Host and records owners supply the patch turn and review note. |
| QA | Scoped passage Search for the saved sentinel worksheet. | Trail and records owner supplies typed activity, assertion comparison, dispositions and reopened witnesses. Host owner supplies the separately confirmed retest turn. |
| Writer | Scoped passage Search for the disputed guide wording. | Host owner supplies the redline turn. Shared interface and records owners supply claim-level citation and a reopenable editorial disposition. |

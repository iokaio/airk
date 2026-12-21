# `airk` contract module (I2)

The private Workbench owner protocol shares `feedback_form` and
`feedback_prepare` with the VS Code owner. A browser helper accepts
`feedback_request_review` and `feedback_status` for a held review. It
returns `feedback_review_pending` or `feedback_review_finished`. Only the
VS Code panel owner accepts `feedback_submit`. See the
[project helper contract](../workbench/CONTRACT.md#project-helper-feedback).

Owner of the I2 contract between `airk` and its callers: the VS Code
extension, scripts and users (split plan §4.2; draft in
[contracts](../../../../docs/split/contracts.md) §3).

## Interface

### Public reads and batches: `airk.cli/1` (Trim T08)

Read contract section 7 ([t06-t11-read-contract.md](../../../../docs/campaigns/trim/t06-t11-read-contract.md#7-the-cli-contract)),
rows 20 and 21. Owners: [`reply.rs`](reply.rs) (envelope),
[`reads.rs`](reads.rs) (every option of the five reads),
[`batch.rs`](batch.rs), [`strict.rs`](strict.rs),
[`markdown.rs`](markdown.rs) and [`retired.rs`](retired.rs). The command
line adds only `--refresh`, `--select`, `--timeout`, `--json` and
`--markdown` in `cli/reads.rs`.

**Envelope.** With `--json`, a read writes exactly one compact
`airk.cli/1` line to stdout and nothing to stderr; `--json` with
`--markdown` exits 2. `batch` always writes JSON: every refusal of a
recognized `batch` command line, by the parser or a later check, is one
document with `command` `"batch"` and no `id`, with or without `--json`.
Explicit `--help` still prints Help. Members, in this order:

| Member | Rule |
|---|---|
| `schema` | `"airk.cli/1"` |
| `ok` | `true` exactly when `error` is absent |
| `command` | The command path: lower-case words of `a-z`, `0-9` and `-`, single spaces, at most 64 bytes |
| `id` | Batch lines only: the request's ID, 1 to 64 bytes |
| `data` | The complete native reply, serialized once. Required when `ok`; on failure only the authorized partial data, when there is any. One projection, `NativeData::project`, builds it from Core's `ReadStatus`, the operation output and the continuation: the status fields, then the output's fields, at one level, with `continuation` beside them when there is a next page. An output that reuses a `ReadStatus` name (`scope`, `members`, `selection`, `coverage`, `coverage_gaps`, and T07's `index_freshness` and `folders`) or `continuation` is refused before merging, even when the status left that optional field out, with `invalid_native_reply` (exit 8). The read context is not an input to the projection and is never printed |
| `error` | Required when not `ok` |

`error` has `code` (lower-case letters, digits and `_`, at most 128 bytes),
`retryable`, `message` (at most 4,096 characters), and when they apply
`hint` (at most 4,096 characters), `retry_after_ms`, `job_id`, `request_id`
(1 to 256 bytes, no control characters) and `reason`. `reason` is present
exactly when `code` is `batch_stopped` and is one of
`read_context_changed`, `scoped_read_unavailable`, `output_limit` or
`deadline` (approved by the coordinator for row 20); the message names it in
parentheses, and decoding refuses a message that does not. A request that was
not started after a changed context or lost access says "Not run"; one
closed by the output limit or the deadline says "No reply was delivered",
because its read may have run.
A `batch_stopped` line has an `id` and no `data`. There is no `class`.
Unknown members are refused when decoding. Exit classes 0 to 8 are
unchanged. Text and Markdown failures write `airk: <message>` and
`Try: <hint>` to stderr.

**Errors are safe to share.** An error names the option and the reason, with
a neutral example. It never repeats a refused path, query, name or other
value, including the errors that the parser writes, in every format and in a
batch. Paths stay in successful evidence.

**Without arguments** `airk` prints the short Help on stdout and exits 0,
before any discovery. The portable launcher prints its own usage line.

**Error codes added by T08.** All exit 2 unless noted.

| Code | When |
|---|---|
| `usage` | The parser refused the arguments, or a public command was given an option that all of them had before 1.10, such as `--output`, `--root` or `--index` |
| `command_removed` | A retired command or a retired form of a command that stays, or bare `map` (hint `airk overview`) |
| `invalid_argument` | A value breaks a rule: blank or oversized text, a bad token, `--lines`, `--range`, `--timeout`, a filter value |
| `incompatible_selectors` | `read` selectors that cannot be combined |
| `invalid_location` | A malformed `--in`, `--path`, `--repo`, `--exclude-path`, document path or `--at` |
| `invalid_select` | A `--select` position that is zero, repeated, malformed or beyond the page |
| `refresh_refused` | `--refresh` with `--continue`, with any location, or without `--in` where the default scope is not one folder or group |
| `batch_empty`, `batch_input_limit`, `batch_duplicate_id`, `batch_invalid`, `batch_input_unreadable` | The whole-batch check |
| `batch_input_deadline` (exit 1, retryable) | The input did not finish arriving before the batch's deadline. One document without `id`; no request ran (approved by the coordinator for row 20) |
| `invalid_native_reply` (exit 8) | A native reply that cannot be projected into `data`, such as an output reusing a status field |
| `strict_unmet` (exit 1) | `--strict` needs were not met; the permitted data is kept |
| `batch_stopped` (closing line) | A request the batch did not run |
| `not_yet_served` (exit 5) | A checked read whose native method has not landed. Never ships |

**Options.** `search <QUERY>`: `--match terms|phrase|exact`, one
`--kind definition|reference|file|text`, the result options, `--refresh`,
`--select`. `map <TARGET>` or `map --change <DESCRIPTION>`: `--focus
callers|callees|tests|contracts|consumers|trace`, the result options,
`--refresh`, `--select`. `read <PATH>` or `read --ref <CITATION>`:
`--lines START:END`, `--outline`, `--section`, `--slide`, `--block`,
`--table`, `--row`, `--sheet`, `--range`, `--column`, `--phrase`,
`--continue` (Decision 182's selectors; `--column` is the worksheet header).
`overview [COMPONENT]`: `--brief`, `--at <PATH>`, `--focus
locations|stack|components|interfaces|dependencies|deployment|tests|guidance|requirements`,
`--continue`. `verify <CITATION>`. Result options: repeatable `--type`,
`--exclude-type` (`code`, `tests`, `configuration`, `documents`, `misc`),
`--language`, `--ext`, `--exclude-ext` (lower-case suffix with a dot),
`--code-only`, `--hide-documents`, `--sort
best|code-first|documents-first|category|path`, `--limit 1..32` (default 8
for search, 4 for map) and `--continue`. Every read takes `--in`, repeatable
`--path`, `--repo` and `--exclude-path`, `--strict`, `--detail`,
`--max-bytes` (16384 to 1048576, for the flag and for a batch line alike), `--timeout`, `--json` and `--markdown`. A location is
`[FOLDER:]PATH`: literal, relative to its folder, `/` between parts, `.` for
the folder and `@alias/…` below an additional root, as S0's
`LocationSelector` decodes it. The last `:` separates the folder.
`--timeout` is a whole number of `ms`, `s` or `m`, at most 120 s.

**Read selectors.** Exactly one of a path or `--ref`. `--ref` takes no other
selector. `--lines` and `--outline` stand alone. At most one of `--section`,
`--slide`, `--block`, `--table` and `--sheet`. `--row` needs `--table` or
`--sheet` and excludes `--range`. `--range` and `--column` need `--sheet`.

**Batch.** `airk batch --input <FILE-OR-DASH>` with `--in`, the location
options and `--timeout`. Each line is
`{"id": <1-64 bytes>, "command": <read>, "args": {...}}`; `args` may be
omitted. Its fields use the option names with `_` for `-` (`type`,
`exclude_type`, `ext`, `code_only`, `match`, `kind`, `continue`, `ref`,
`max_bytes`, …) and Core's own value spellings (`code_first`). A line never
sets `in`, `path` (except `read`'s document path), `repo`, `exclude_path`,
`refresh`, `timeout`, `select`, output or a nested batch. Limits: 64
requests, 64 KiB per line (without its line ending), 1 MiB in total, 8 MiB
of output with room for one closing line per unfinished ID (the longest of
its four closing lines), one 120-second deadline. Every line is checked
(strict JSON with no repeated key, unique ID, one of the five commands,
typed arguments, the same rules as the flags) before any read. Output is
always JSON lines; a whole-batch refusal is one envelope without `id`. The
batch keeps one read context. It adds each folder that a later reply names
for the first time, and it never replaces an entry.

The deadline is one absolute instant, fixed when intake starts. Intake, the
whole-input check, every read and every delivered reply fall inside it; a
reader gets only the time that remains. A file input is opened and read on
its own thread, which is waited for only until the deadline, so neither a
stalled open nor a stalled read holds the batch. An open that fails before
the deadline exits 2 with `batch_input_unreadable`. Input from stdin
(`--input -`) is read in 8 KiB chunks and checked against the deadline
before the first read and each time a read returns. Limit (coordinator
rulings, T08 r1 and r2): a borrowed stdin cannot be abandoned, so standard
input that stays open and stops sending blocks the batch until its next
byte or end of input, before or after the first byte. Stdin intake is not
bounded by the deadline in that case. Intake that ends at or after the
deadline exits 1 with `batch_input_deadline`. A reply that returns at or
after the deadline is not delivered, and neither is a line that becomes
ready to write only then: the last check comes after encoding and the
output reserve, immediately before the write. Its ID closes with
`deadline`, with every later ID. A write that has started is completed
however long it blocks; a reader that never drains stdout holds the batch. A reply of `read_context_changed` or
`scoped_read_unavailable`, the output limit or the deadline closes every
validated ID without a delivered reply with `batch_stopped`. Exit 0 only
when every line succeeded, otherwise 1. `airk batch --help` states these
limits.

**Markdown.** Each item is a bold `Position N.` label with its title and
reference, then an unindented fenced block longer than any backtick run in
the text. A subset keeps the selected source positions, such as 4 and 12.
Every name, header, formula and copied option of a page stands in a code span,
and a hidden character in it is a visible escape.

**Overview.** `overview` sends one native `overview` with 8 claims for each
section on a page; the command line has no other page size. A component has at
most 1,024 bytes. `--detail` changes nothing, because each claim always has its
rule and citations. JSON is the native output at one level. Text and Markdown
come from one renderer, `cli/reads/overview.rs`, for the detail and for
`--brief`:

- Claims stand below the section that each one names, with their position in
  the reply. A `requirement_location` that is `uninspected` stands below
  "Office files to check" and has no citation.
- A total is printed as `exactly N`, `at least N` or an unknown total. A page
  with fewer candidates than the request has says both numbers.
- `Next`, `Back` and `More` are commands that repeat this request with its
  scope, time limit, controls and explicit service. Each is parsed again before
  it is printed. A request that no command can repeat is printed whole, with
  the reason.
- Every value from the reply is printed literally. Hidden characters are
  written as visible escapes.
- The freshness line is the one of `search` and `read`: the least certain
  state, the number of changed files when it was measured, and whether a state
  describes only the selected part. With several folders it names each one,
  unless all are current as a whole. Only the JSON has, for each folder, the
  reason, the time of the check, the time of the last full comparison, the job
  and the failure.

**Printed commands.** Every command with a value of the user that AIRK prints
to run again comes from `cli/printed.rs`: the next page of `search`, `read` and
`folder tree`, the follow-ups of `overview`, `--confirm` after a preview and the
`--sheet` choices of a read. It quotes for PowerShell on Windows and for a POSIX
shell elsewhere. PowerShell can change an argument that is empty, holds a double
quote, or has whitespace and ends with a backslash. Such a command is not
printed: the reason and the complete request stand in its place. An argument
that is not Unicode, such as a service folder, stays exact: a POSIX command
writes its bytes as `$'…\xHH…'`, and on Windows the request shows each unpaired
UTF-16 unit as `\uXXXX` and a literal backslash as `\\`. The hint of
`scope_required` shows the command that was used, for a batch line `airk batch`.

**Strict.** Search, map and overview need complete coverage, current index
freshness and every returned citation verified. `read` and `verify` need
their own source to match. A further page is not a failure.

**Refresh.** Only `search` and `map` take `--refresh`. It is refused with
`--continue` and with any location, and batches and MCP have no refresh. The
command runs the jobs of `index refresh --wait` on the installed service and
then sends one read:

1. It checks the complete native request here, as the service will.
2. It resolves the base. Without `--in`, that is the scope the read itself
   would use in the working directory. A saved default of several folders or
   groups is `refresh_refused`. A group must hold whole folders only
   (`partial_group`) and must not be under review.
3. It reads the folder tree once, before the first job, and keeps each
   folder's publication and coverage for the reply of a failed refresh. For
   the default of the working directory this is the tree that step 2 used. A
   tree that cannot be read stops nothing. Then it saves one keyed request
   for each folder and submits the first job only when all of them are saved.
4. It waits for every job. `--timeout` limits this wait, and then the read
   again. Without it, the command waits as long as the jobs run. A session
   call never waits longer than its own deadline.
5. It reads the first page. `refresh` in that request names each folder's
   job, attempt and publication from the finished job records, in ascending
   `index_id` order. The service refuses with `invalid_arguments` a list that
   does not match the base, and an entry that is not a succeeded index job of
   its folder with that attempt and publication. The check dates only a read
   that the service admits within 60 seconds after the last of the jobs
   ended. A later read, or an end in the future, is not refused; its
   freshness is derived as for any read. The request carries no proof: the
   folder's worker looks that up, and without a matching one it derives
   freshness in the same way. Before the read is admitted, the worker waits
   until its sample of the source is from after that job: at most 3 seconds
   and half of the time that is left. The wait holds nothing and ends when
   the caller leaves. `--strict` then judges that result.

When a job fails, is canceled or outlasts the wait, nothing is searched. The
command exits 1 with the job's code and `error.job_id`. `data` then has no
search field: `refresh.folders` holds every job, and `earlier`, when step 3
could read it, is the status of the index from before the first job: its
folders, their publications and its coverage. A folder whose job succeeded
meanwhile still shows its old publication there and its new one in
`refresh.folders`. `earlier` comes from the folder tree, so it states no
freshness. When the read is refused after the jobs succeeded, `data.refresh`
keeps them too.

**Retired commands.** [`retired.rs`](retired.rs) lists every public command
that AIRK 1.10 removed, with the command that replaces it, and each removed
option of a command, such as `open --page` or `library list --kind projects`.
A removed name or form exits 2 with `command_removed`, from the raw
arguments, before parsing, before `--help` and before any service contact.
`--help` or `-h` before, between or after its words changes nothing.
The longest path that matches decides, then the option with the exact value,
then the option. Text after `--` and the value of an option are never taken
for a command or an option. The replacement is the `hint`. The message says
"Nothing replaces it." when there is none, and the hint is then `airk help`.
`command` in the document is the retired path from the table, never the
caller's text. An option that every command had is refused with `usage` in
the same place. A request for `--output json` is answered in JSON.
Bare `map` gives the overview hint. An unknown command exits 2 with `usage`.
No adapter accepts an old name or `--output`, with the exception of the
[private interfaces](#private-interfaces).

### Management commands: `airk.cli/1` (Trim T08)

The commands below `folder`, `group`, `index`, `job`, `service`, `mcp`,
`skills` and `open`, and `doctor`, `version`, `help` and `completion`, use
the envelope above with the same exit classes. `data` holds the native
documents unchanged, below named members. Text is the default, and only
`--json` selects JSON. Owners: `cli/manage.rs` (native client, names,
scopes) and one module for each family below `cli/manage/`. The campaign's
[mapping table](../../../../docs/campaigns/trim/t06-t11-read-contract.md#7-the-cli-contract)
and the removal inventory own which command replaces an old one.

**Names.** A folder or group argument is a name or a stable ID.
`folder:NAME` and `group:NAME` say which one is meant. A name that means both
is refused with `scope_name_ambiguous`. The whole catalog is read at one
revision. A page of another revision is refused.

**Reviewed changes.** `folder add`, `edit` (with the exception of `--watch`)
and `remove`, and `group create`, `edit` and `remove`, are reviewed:

| Step | Form | Result |
|---|---|---|
| Preview | `--preview` | The native preview and a `request_id`. Nothing changes |
| Apply | the same command and arguments with `--apply <request_id>` | The service reviews the change again. It is applied only if the review digest is unchanged |
| Confirm | `--confirm <current name>` with `--apply` | Required when the preview's `confirm` is not null: a removal, or an exclusion from a folder |
| Terminal | the command alone | Shows the change and asks. Only `y` or `yes` applies it. A removal asks for the name: the question shows a hidden character as an escape, and the answer must be the exact name, with only its line ending removed |
| No terminal | the command alone | `review_required` (exit 1), before any service contact |

`request_id` is `req_` and lower-case hexadecimal digits: the kind of
review, the request key (namespace, epoch, nonce), the caller, the catalog
revision, the digest of the command's own change, and the first half of the
native request digest and of the native review digest. It is no secret and no
approval: whoever holds it has the owner's rights and could make the change
directly. The CLI stores nothing. The bindings are:

- **Change.** Apply computes the change digest from its own arguments. A
  difference is `request_mismatch`, before the service is asked.
- **Library.** The namespace of the key is compared with the library before
  any receipt is looked up. Another library is `review_changed`.
- **Caller.** The caller and the request key go back to the service as they
  were. The service keys its receipt by both.
- **Receipt.** A receipt whose request digest differs from the one in the ID
  belongs to another change. It is `request_mismatch` and is not shown.
- **State.** Apply asks for a new review at the recorded revision. Another
  revision or another review digest is `review_changed`, and nothing is
  applied.
- **Expiry.** The key belongs to one request epoch of the service. After
  that epoch, and without a readable receipt, the answer is
  `request_epoch_expired`. The message says that the change may have been
  applied before, because the service prunes old receipts, and names
  `airk folder list`.

A repeated apply with the same ID returns the whole first answer, including
`fenced_receipt`. So does `airk doctor --request`. A lost reply
exits 6, keeps `error.request_id` and names
`airk doctor --request <request_id>`, which reads the receipt and never
resubmits. `folder edit` takes one kind of change in each call.

At a terminal, the proposal of an exclusion shows its source root, the
relative path, and whether it is one file or a directory with everything
below it. The proposal of `folder remove` says that the folder leaves the
library, that its files stay, and that the index data stays until a separate
cleanup. An answer of more than 4,096 bytes, or one without a line end, is
declined.

**Index work and jobs.** `index status`, `refresh`, `pause` and `resume` need
`--in`. A group must hold whole folders only. Otherwise the command is refused
with `partial_group` and names the folders, before the first job. A group that
is being reviewed is refused as well. `index status` reads as the owner, so it
also answers for a folder that agents may not read. `index refresh` saves one keyed request
for each folder before it submits the first one. `index rebuild` and `index
watch` take one folder. `index rebuild --preview` creates the service's plan,
answers with `plan` and `items` (with the disk space in
`items[].inspection.snapshot.storage`), executes nothing and cancels the
plan. It is not a reviewed change and has no `request_id`. A plan that is not
ready in time, or that the service refuses to execute, is canceled too: the
service keeps four plans and only drops finished ones. `job wait` ends with `job_failed`, `job_canceled` or
`job_wait_timeout`. Each has `error.job_id` and keeps the job in `data`. The
job itself is never stopped by a wait that ends.

**While a change is applied.** A reviewed exclusion is saved first and then
applied by the folder's worker. A read or `index status` of that folder during
this time waits a little by itself. If the policy is still being applied after
that, the refusal is `retryable` and has `retry_after_ms`. An agent gets the
fixed scope refusal instead, which says nothing about the folder.

**Service.** `service status` and `doctor` never start the service. `service
settings` reads or changes login startup of the running service and does not
start it. `service logs --in <folder>` reads one folder's native log.
`--export` copies the retained log.

**Skills.** `skills list`, `show` and `guide` read the catalog that is built
into this `airk`. They need no service. Only `list --client`, `install`,
`update` and `remove` look into a client's personal folder, through
`airk_ipc::personal_skills`; the rules of a change are in the section
"Personal skills" of the [`airk-ipc` contract](../../../airk-ipc/CONTRACT.md).
`guide` names the folder and does not look into it. No option takes a path.
`data` is the native catalog, inventory, review or result. `show` answers with
`{release, skill}`, `--guide` with `{release, name, requirements, guide}` and
`--files` with `{release, name, files}`, where each file has its exact `text`.
`guide` answers with `{release, client, shared, path, chosen_by, name,
instructions}`; `path` and `chosen_by` are null for the client `other`.

The review options are those of the other reviewed changes, and its identity
is a different one: `skl_…`, not `req_…`. No service keeps a receipt for it.
After a lost reply, the same line with the same identity is safe: it changes
nothing that is already done. At a terminal a removal asks for the client's
name, and a request with nothing to change asks nothing. An editor session can
relay these commands; it never gets the question, so it needs `--apply`.

A result in which a selected skill does not have the requested state is
`skills_incomplete`, exit 1, with the complete result in `data`. Text output
shows the outcomes on stdout as well. It has a line for each selected skill
with its outcome and error, below the exact folder, and each folder that the
run left behind. Paths, names and messages follow `contract/literal.rs`, and a
Windows path keeps its separators. JSON keeps the exact values and writes
hidden characters as `\u` escapes. The other codes are those of the
operation: exit 2 for `skill_name_invalid`, `skill_name_unknown`,
`skill_selection_invalid` (a name given twice), `skill_shared_unsupported` and
`invalid_request_id`, otherwise exit 1. The parser refuses an unknown client
and anything but one form of selection. `list`, `install`, `update` and
`remove` refuse `--service-runtime-dir` before they open anything: only the
records of the installed AIRK prove which copies are its own.

**Browser.** `airk open` and its page names open the Admin and Workbench
pages with a sign-in proof in the address, which only the operating system's
URL handler receives. `data` holds the page and its path, never the proof.
`--url` prints the plain address, starts nothing and takes no other option.
A page that this command opens starts a stopped service.

| Command | Path |
|---|---|
| `open` | `/admin` |
| `open admin` | `/admin/manage/folders` |
| `open diagnostics` | `/admin/manage/diagnostics` |
| `open workbench` | `/admin/workbench` |
| `open help`, `help --web` | `/admin/help` |
| `help <topic> --web` | `/admin/help/<topic>` |
| `help <command> --web` | `/admin/help/command.<words joined by dots>` |

**Help.** `airk help <words>` needs no service. It takes, in this order: a
guide whose own words match, a public command, a guide found by its ID, and
then the best guide for a question with up to four others. Nothing found is
`help_topic_unknown`.

**Codes added by the management commands.** Exit 1 unless noted.

| Code | When |
|---|---|
| `review_required`, `review_declined`, `review_changed`, `confirmation_mismatch`, `request_mismatch`, `invalid_request_id` (exit 2) | A reviewed change was not applied, as above |
| `request_epoch_expired` | The ID is too old and no receipt can be read. The change may have been applied before |
| `change_pending` (exit 6, retryable) | The service accepted the change and has not finished it. `--apply` with the same `request_id` finishes it |
| `partial_group`, `selection_empty`, `folder_required` | `--in` does not name the whole folders that the command needs |
| `scope_name_unknown`, `scope_name_ambiguous`, `location_not_found`, `rule_not_found`, `invalid_name` | A name, path or rule that does not match one thing |
| `job_failed`, `job_canceled`, `job_wait_timeout` (retryable), `job_already_finished`, `unknown_job` | Job results |
| `login_startup_unchanged` | The operating system kept its login setting |
| `native_owner_required` | The command needs a process that the caller started itself. A session cannot relay it |
| `help_topic_unknown` | No guide or command matches |

### Private interfaces

These stay out of Help, completion and the CLI reference. Their arguments and
output can change with their one consumer.

| Interface | Form | Consumer |
|---|---|---|
| `airk editor agents list`, `connect`, `repair`, `remove`, `manual`, `endpoint` | `--json`, `airk.cli/1` | The VS Code extension, until T16 |
| `airk agents hooks remove-all --output json` | Own documents, `airkctl_error:1` | The installers; see [Installer hook removal](#installer-hook-removal) |
| `airk session` | Protocol 2 | The VS Code extension |
| `airk hook <client> [event]` | Silent, exit 0 | Client files that still name it |
| `airk workbench owner-stdio`, `child-mcp`, `evidence-mcp` | Framed | Processes that AIRK starts itself |
| `service setup-receipt`, `uninstall`, `record-error`, `abandon-lifecycle` | Own documents, `airkctl_error:1` | Setup, uninstall and recovery |
| `service health`, `shutdown`, `register`, `prepare-…`, `requests …`, `rpc` | Own documents, `airkctl_error:1` | Containers, upgrade and qualification. Each needs `--runtime-dir` or `--service-runtime-dir` and exits 2 without one |

### Session relay of evidence reads (Trim T08, for T13)

A `control` frame may carry `evidence_read` or `location_tree` with the
native request of the read contract, without `usage_client` and
`read_attempt`. The session process is a direct connection of the same
account on the protected pipe, so a relayed read names its own base and reads
as the owner, like the public CLI. No request member names an audience or a
grant, and none is added.

- A frame that supplies `usage_client` or `read_attempt` is malformed and is
  answered with `session_invalid_request`. So is one that names an object
  member twice. Nothing reaches the service.
- The session sets `usage_client` to `vscode` on `EvidenceRead` only, because
  a tree request has no such member. It sets the attempt of both from its own
  clock, the frame's request ID and the operation's native allowance, counted
  from the receipt of the frame. Time in the queue counts.
- Closing the request or the session cancels the native read.
- One admission path holds the request IDs of relayed reads and of every
  other request, so an ID in use is refused for both.
- When the service is replaced, every relayed read that has no answer yet
  fails at once with the retryable `service_restarted`, before the session
  resynchronizes. Its native read is canceled, and a late reply is dropped.
  A read that the client canceled stays canceled.
- Only the reply of the same operation (search, read or tree),
  `evidence_read_failed`, or the service's failure
  and retry forms are passed on. Any other reply is `unexpected_response`.
- A reply that the service cut off, or that cannot be decoded, arrives as a
  failure and never as a shorter reply.
- Every other method follows the operation table as before. The service
  decides access again for each read and continuation.

Sizes are unchanged. The native request limits (128 KiB for a read, 64 KiB
for a tree) fit in the 192 KiB request frame. The native reply limits (4 MiB
and 2 MiB) fit in the 16 MiB reply frame.
[Tests](../cli/session/tests/read.rs)

### Trim turn caller retirement

Native editor and terminal owner callers refuse agent Prepare, admission,
Send, turn reads, permission decisions and Stop before obtaining turn or
recording authority. The editor retains the owner channel for feedback and
project record disposition, with the existing protocol and close behavior.
The browser helper remains a separate caller. Legacy hook event callbacks
exit silently without reading stdin or contacting the service. Connect and
repair edit MCP entries only. The installer can still remove hooks.

The Windows integration client built with both debug assertions and
`test-support` accepts `--test-browser-entry` before `open` or
`open workbench`, with stdout attached to a pipe. The Workbench form may add
`--service-runtime-dir <absolute-state-path>`. The explicit directory selects
the target through the normal native control path when the test client runs
outside the installed pair. Consumers keep the one-time launch URL in memory
and exclude it from diagnostics and receipts.

### Service start and status

Service start probes native Health once before launch. A read timeout during
that probe fails the start. After one detached launch, readiness shares a
90-second monotonic deadline and re-probes Health after a frame read timeout
only while the launch is alive and time remains. Each Health response has at
most 60 seconds within the original deadline. Incompatible identity, native
refusals and other transport failures retain their existing handling.

Service status carries the native Health observation unchanged. When Health
includes `previous_exit`, text status also reports the previous instance, last
retained log time, and any recorded PID and verified exit status. The
owner-wide service logs carry the same diagnostic.

`doctor` observes the selected service without starting it. With an explicit
runtime directory, it probes only that directory and reports the installation
as unavailable. Its storage and folder members say that they are unavailable
when the service does not answer.

### Session and Admin transport

`contract::agent_entry` owns the I2 Entry, Agent, Scope, Class and Transport
data and their unchanged strict decode/schema rules. Agent configuration keeps
classification, finding/label behavior and editing, reexporting those same
types for existing callers. Schema generation depends on contract data alone.

Session ingress has sixteen queued messages (twice the existing eight running
requests), plus at most one decoded reader frame awaiting admission. Queueing
backpressures the input reader; the actor never waits on output or a full queue.
Clock wakes are coalesced when the message lane is full. Reply buffering has
eight frames and `8 * (16MiB + 4)` bytes, plus one active OS write, separately
from the existing bounded event buffer. A saturated reply lane closes this
session's authority and retains its queued replies; it cannot promise delivery
of further results or undo accepted native effects. No request is automatically
replayed. Timers, cancellation and worker completions remain actor events;
workers recheck cancellation and original deadline before first dispatch.

The native Admin client adds `admin-management/1` without changing protocol2 or
the old frame limits. Core owns the reviewed
[native Admin contract](../../../airk-core/src/native_admin/CONTRACT.md).
AdminCall carries operation, raw JSON body and original bounded deadline_ms;
AdminRead and AdminCancel name that original outer request ID; AdminClose ends
only this client's cached native session. AdminChunk uses the Core-generated
typed chunk; AdminClosed confirms its captured close. Cookie/CSRF never enter
I2 fields, native values, stdout/stderr or debug output.

RawValue is retained from the framed input before any Value conversion so its
64KiB body budget/depth is not changed by intermediate canonicalization. The
same-host deadline starts at complete frame receipt, before the bounded input
queue, and is preserved through actor/worker admission and subsequent reads.
Cancellation is shared with workers and propagated via the dedicated native
cancel call. Failure after native dispatch is nonretryable
`admin_outcome_unknown`; it never authorizes reopen-and-replay. An actual native
`admin_session_invalid` reply instead produces nonretryable
`admin_session_ended_outcome_unknown`, including after earlier chunks. This
ends the captured cached context, preserves uncertainty about effects and
cannot automatically open another session. Other native errors retain the
ordinary unknown outcome; no HTTP status or I3 body is fabricated. Close/rebind
fences pending opens and stale deliveries; unknown close keeps the cache closed
until a verified new context. Recovery handles remain limited to the current
native cookie: process death/expiry cannot pretend to resume that authority.

`service repair [--installer <file>] [--sha256 <digest>] [--yes]` reads the
recorded installation and compares each payload file with the inventory. That review changes nothing. Setup owns every repair:
`repair::start` authenticates the installer that the user named, copies it once
into a private folder, and starts that copy. The checks for each platform are in
[Review, approval and result](../../../../installers/CONTRACT.md#review-approval-and-result).
A refusal before the start is `repair_not_started`, or
`installer_digest_required` on Linux without `--sha256`; its `native` member
holds the review. A failure after the start is `repair_failed` and keeps the
private folder. When the installer exits 0 or 13 without a fresh result of this
format and release, the outcome class is unknown and no text of it is shown. On
Windows a later repair removes the private copies of finished ones.

Without `--installer`, `data` is the review: `version`, `program`, `damage` (one
line for each problem, empty when every file is as installed) and `installer`,
the name of the released file. With it, `data` is `{started, finished, …}`. On
Windows the installer replaces this program, so the reply comes at once with
`finished: false`, `process_id` and the path of the `result`. Elsewhere the
command waits, and `result` is the installer's own report. The installer's text
goes to standard error, also with `--json`. `--sha256` and `--yes` need
`--installer`. Without `--yes` the installer's own review asks. A portable copy
refuses with `repair_not_started`. So does an explicit service directory: it
names no installation, and the installed AIRK is then neither read nor
repaired. A session does not relay this command.

`service uninstall --yes --output json` keeps local data for Windows Inno
and portable installations. Add `--purge-indexes` to confirm the owned
local-data purge. The command returns a pending launch observation with `started`, original `operation_id`/`kind`/`delete_indexes`,
`process_id`, native `receipt`, plus `operation` (the exact retained private
request) and `recovery_program` (the verified runtime retained outside tracked
program files). The caller preserves those paths after failure and resumes
that original operation; it never reconstructs a new request to hide failure.
Native admission first binds the exact original canonical I4 snapshots before
the detached handoff. Windows Installer::Inno selects one signed uninstaller
whose actual EXE and finalized DAT match Core's private original-operation
handoff receipt. Missing legacy evidence or ambiguity refuses automation.
Portable ownership always uses native removal and owns no Inno/PATH/login
integration. After a native removal handoff, AIRK starts the retained CLI to
remove agent hooks from outside the installation and does not wait for it.
If that launch fails, the pending response includes `hooks.skipped`. For Inno,
the uninstaller owns hook removal after native completion. Native receipt
closure alone does not prove wrapper removal;
the wrapper owns its separate completion observation.

Help pilot projections are retained in the Rust-emitted
[semantic cases](../../../../fixtures/split/ui_pilot/README.md). I2 preserves the
complete native document or MCP result and its failure streams; the fixture
contract distinguishes those bytes from the I3 envelope. The live command and
the cases use the same private output formatters.

### Installation checks by command

A command finds the installed service in one of two ways. Both check the install
pointer and the install record in full. Both also refuse an executable that is a
link or has a second name, and a program folder, or a folder inside it, that is a
link or a Windows junction. A folder above the program folder may be a link, as a
home or profile folder sometimes is. Both checks resolve that part of the path
once and follow no link after it.

- **Full check** (`install::discover`, type `Verified`). Reads both executables,
  compares their SHA-256 digests with the record, and checks their signatures.
- **Recorded check** (`install::recorded`, type `Recorded`). Confirms that both
  executables are regular files of the recorded size, without reading them. It
  then sends `Health` and nothing else. The answer must give the recorded
  version and service digest, or the command refuses with `pair_mismatch`
  (exit 4). The endpoint's own checks come first. A service of another version,
  protocol or user is refused with `service_rebind_required` or
  `service_protocol_incompatible` (exit 4) before the digests are compared.

A command binds one service instance, whichever check it made. Every request
after the first `Health` names it in `expected_instance`. If the service is
replaced, the command ends with `service_instance_changed`. It never binds a
second instance.

These commands differ, each for its own reason:

- `service start` waits for a new instance, and `service restart` replaces one.
  The stop request of a restart names the old instance.
- `open` asks once for the service's loopback HTTP address. The rest goes over
  HTTP, which `expected_instance` does not cover.
- `session` outlives one instance.

The compiler keeps the two checks apart. `Recorded` can send only `Health` and
converts to no `Verified`. Functions that start, change or remove an installation
take a `Verified` or a path from one. A `Verified` can become a `Recorded`: a
command that made the full check then binds the service in the same way. A
failure to read or match the record is a refusal, never a lighter check.

The service reports its own digest. The comparison is a consistency check beside
the endpoint's user check. It is not proof against another program running as the
same user. An ordinary read does not notice that a file on disk was changed to
other content of the same size while the service runs. The next start, doctor,
status or setup still refuses it.

The table covers commands that use the installed service. "Started" means a full
check and then an automatic start. "Refused" means `service_unavailable`. "This
client" means that this `airk` must be the client that the record names.

| Command | Check | If the service is stopped |
|---|---|---|
| `search`, `read`, `batch`, `folder tree` | Recorded | Started |
| `folder list`, `show`, `edit`, `remove`; `group …`; `index …`; `job …`; `mcp access list` | Recorded, this client | Started |
| `folder add --storage` | Recorded, this client | Started |
| `folder add` without `--storage` | Full. One check supplies both the default storage and the service | Started |
| `service logs`, `service settings` | Recorded, this client | Refused |
| `open`, `open <page>`, `help … --web` | Full. Then recorded, this client, to start a stopped service | Started |
| `open … --url` | Full | Refused |
| `mcp status`, `mcp config`, `mcp connect`, `mcp disconnect`, `editor agents …` | Recorded, this client, then full. They read or write client files that name the installed `airk` | As each command defines. None starts it |
| `skills list --client`, `skills install`, `skills update`, `skills remove` | Recorded, this client, then full. The receipts are in the state folder of the installation | Not asked |
| `service start`, `service stop`, `service restart` | Full | As each command defines |
| `service status`, `doctor`, `version` | Full | Reported |
| `service repair` | None before the review. A damaged installation does not pass one, and the review names what is wrong | Not asked. With `--installer`, setup stops and starts the service |
| `session`, `workbench owner-stdio` | Full | As each command defines |
| `service uninstall`, `setup-receipt`, `record-error`, `abandon-lifecycle` | Full | As each command defines |
| `service health`, `shutdown`, `register`, `prepare-…`, `requests …`, `rpc` | None. They need an explicit endpoint | Refused |
| `help` without `--web`, `completion`, `skills list` without `--client`, `skills show`, `skills guide`, `agents hooks remove-all`, `hook`, `--version`, parser help | None | Not applicable |

A damaged installation gives `installation_unverified` (exit 7), or the failed
check's own code. A command that resolves only a control folder, such as a read,
reports it as `installation_not_found`. No request is sent in either case.

The full check that precedes an automatic start must find the same pointer and
record that the recorded check read, and this `airk` must be the recorded
client. The started service must then match the record as a running one does. A
saved explicit Stop is not the same as an absent service. The start path
refuses the automatic start, and the command reports that refusal with the
advice to run `airk service start`.

**Gap between the check and the launch.** A start, automatic or explicit, gives
the launcher the path of the image that was just checked, not the checked file.
Another program running as the same user could replace that file between the
check and the launch. The service takes the installation's startup gate only
after it runs. A replaced image is found afterwards by the next full check. An
automatic start also finds it when the started service reports another digest.
This gap is older than the recorded check, which does not change it.

The same limit applies inside the full check. It reads the record, opens both
images and checks their signatures by path, one after another. Only the same user
can change a link above the program folder or swap a file between two of these
steps, and that user can also swap the image after the last one. The check
narrows this but does not close it. Both images stay open until their signatures
are checked. On Windows they are open with read sharing only, so until then
another program can read them but cannot write, rename, delete or replace them. On
macOS and Linux an open file does not stop a replacement.

**Explicit endpoints.** With `--service-runtime-dir` or `--runtime-dir` no
install record describes the service. The endpoint's user, version and protocol
checks apply, and the command does not bind an instance at the start. `service
stop`, `service restart` and `service shutdown` still name the instance that
answered their own first `Health`. Starting a service needs the full check.
`folder add` needs `--storage` with an explicit endpoint.

Online commands share one admission gate: probe native health. Only a missing
service can start automatically, using the verified matching installation and
`StartMode::Automatic`. Saved Stop, pair mismatch, native refusal and uncertain
transport errors are preserved. Admission does not renew a window lease, change
a selection, replay a mutation or reset a request deadline.

**Default scope.** Without `--in`, a one-shot read sends the caller's canonical
folder, and the service chooses the saved workspace default or the one indexed
folder that covers it. Otherwise the read is refused with `scope_required`,
exit 1. The CLI does not resolve a scope itself, and it keeps none between
commands. A session does not send its process folder: a read invoked in a
session needs `--in`.

The `test-support` feature exposes only a Rust-scoped installation-discovery
fixture. Its factory is thread-local and restored by RAII, including nested
panic unwinds; normal discovery remains unchanged and there is no environment,
command-line or wire override. In-process CLI fixtures explicitly capture a
NoInstallation witness into their worker when testing missing-service refusal,
so a user's real installed pair cannot change those fixture preconditions.

The `online_admission` unit regressions cover running/exited/stopped/mismatch
outcomes and an independent parser-accepted command-family roster. These
injected controls do not establish a real installed-process startup journey;
that qualification uses the matched pair.

- **Exit classes** (`ExitClass`): codes 0–8 — success, refused, usage,
  service_missing, incompatible_pair, unsupported_capability, outcome_unknown,
  installation_unverified, internal. The numeric codes are part of the contract.
- **Error line** (`ErrorLine`): the last stderr line of a private interface under `--output json`,
  `{"airkctl_error":1,"class","code","retryable","retry_after_ms"?,"message","native"?}`;
  message ≤ 4,096 characters; `deny_unknown_fields`; `validate()` rejects
  another line version, non-snake-case codes and the success class.
- A registry list, status or draft read that meets contention reports
  `registry_busy` as `refused` with `retryable: true` and 100 ms retry guidance.
  Retry with the original read inputs.
- An accepted registry mutation whose reply is unavailable reports
  `registry_response_unknown_retry_with_key` as `outcome_unknown` (exit 6).
  The error retains the complete native reply and sets `retryable: false`.
  A private `service requests` command names the original saved nonce and
  `service requests retry`. A public command is `airk.cli/1`: exit 6 with the
  read that settles the outcome as `hint`, such as `airk index status`,
  `airk job show <id>`, `airk service status` or
  `airk doctor --request <request_id>`. The client runs that read only when
  the user does.
- **Version document** (`VersionDocument`, schema `airkctl-version/1`): local
  only, never contacts the service. Readers ignore unknown fields.
  `capabilities` lists only served operations of this exact pair.
- **Exact agent-entry removal input:** the existing
  native agent-config `Entry` is the I2 schema root for a repeatable
  `editor agents remove --entry <JSON>` argument. Its camel-case report representation
  stays unchanged. Unknown fields, missing identity fields/status, unknown enums
  and noncanonical connection IDs are refused. The explicit `status: null`
  observation remains valid. Native custom keys and container paths are carried
  unchanged, including custom keys recognized through a legacy AIRK credential
  marker (U110) or a verified launcher.
  The contract landed before the handler. The served handler advertises
  `agents-entry-remove/1`; consumers require it from the verified CLI.
- **Agent connect (U110):** `mcp connect <client>` and
  `editor agents connect --client <claude|codex|vscode>
  [--project-folder <folder> | --user] [--server-key <airk…>]` write an entry naming
  only the live loopback endpoint URL and `X-AIRK-Response-Mode: terse`, and
  print `{"schema":1,"client","scope","file","serverKey","url","changed"}`.
  as `data`. Neither enrolls a connection. `mcp connect` uses the user file
  unless `--project-folder` is given, and binds the entry to `--in`.
  `editor agents repair` rewrites entries that name another endpoint or carry
  legacy credential fields to the URL-only form. Its actions and those of
  `editor agents remove` keep their existing fields, `connectionId` included
  (the id a legacy credential field names, else null).
- **Workspace defaults:** `group default --workspace <folder>… [--in <scope>]`
  stores the default scope of each folder in the service. `--clear` without
  `--in` removes it, and `mcp status` lists all of them. `data` is
  `{"schema":1,"entries":[{"folder","index_ids","index_set_ids",
  "applied_unix_ms"}]}` with every stored default. The document is not a
  schema root of the generated I2 schema.
- **Session protocol 2** (`SessionRequest`/`SessionResponse`/`SessionEventFrame`):
  4-byte big-endian length then JSON (the shared codec). Replies keep the
  protocol 1 `{id, outcome}` shape; events are `{event:{kind,…}}`. Budgets are
  the `MAX_*` constants. Cursors are scoped to one service incarnation and one
  window. No frame carries a token, grant, lease or launch code. Decision 20
  retired A1. The former `admin_launch_code` method receives
  `session_invalid_request` on a frame with a valid request ID, before the
  session forwards any request on the pipe.

## Workbench lifecycle

`workbench-lifecycle/1` is an additive I2 capability served by `airk
workbench open`. Its private owner channel reuses the four-byte big-endian
length and JSON codec, canonical AIRK frame IDs, and the I2 request, reply and
event bounds. Existing `session` protocol 2, W4 and Admin authority keep their
own framing. No Workbench control passes through generic Invoke, Control or MCP.
Advertise only the implemented capabilities.
[Lifecycle and process ownership](../workbench/CONTRACT.md)

The browser bridge checks the existing same-user and Admin session proof, then
authenticates a separate per-page session. One page session binds one-to-one
to one host owner generation before `hello`. It cannot be claimed by a sibling
tab sharing the browser process or Admin cookie. The VS Code bridge binds
its live panel generation. On Windows both stdio pipe servers must identify
the same live, same-user launcher captured by the host's owner observer.
Owner and coordinator authority is local to the
authenticated channels. The host discloses no lease secret, page credential,
or native handle in I2 payloads.

Prompts, frozen packet bytes, streamed output text and permission decisions
never enter the public trail, `trail_query`, `/mcp` or unredacted logs.
Owner-authorized I2 delivery and the private recording policy are their
authorized AIRK destinations. Project public metadata separately using an
allowlist. Raw I2 frames, vendor diagnostics, rejected input, and complete
permission payloads stay out of unredacted application and transport logs.

### Owner frames

The native I2 session schedules Window W2 independently of reads and event
polling. A panel's bound host can accept one outstanding
`RenewOwner` while another Workbench request awaits its reply. It uses the
original bound channel and scope generation. Closing, regranting and
disposal still invalidate the corresponding authority. The original request
and the renewal retain their own response IDs.
[Workbench owner contract](../workbench/CONTRACT.md)


The connection negotiates version 1 in `hello`. Requests are
`{"id":...,"request":{method:{...}}}`. Replies are
`{"id":...,"outcome":{"status":...}}`. Events are `{"event":{"kind":...}}`.
AIRK frame, owner, conversation, click, process owner, permission and child
identities are canonical Incarnation strings. Vendor identifiers are opaque
nonempty strings of up to 4,096 UTF-8 bytes, scoped to the adapter and
vendor session. Reject unknown or missing fields, invalid discriminants,
noncanonical IDs and oversized input before effects. In the shapes below,
`?` means the field may be omitted. Fields called nullable are present with
a JSON null when no value is known.

| Request method and fields | Outcome and authority |
| --- | --- |
| `hello {protocol,owner_kind}` | First frame only. Version 1 binds `vscode_panel` or `terminal_console` to the verified I2 launcher and returns `hello {protocol,owner_id,lease_ms}`. `terminal_console` requires the live console proof below. The native stdio channel refuses `browser_page`. `lease_ms` is 30,000. |
| `renew_owner {}` | `owner_renewed {lease_ms}` for the original live panel or terminal owner before expiry. Browser page renewal uses the versioned I3 page route. Invalid native or per-view binding, expiry and explicit closure have separate refusals below. |
| `capabilities {}` | `capabilities {clients}`. Read the native client picker roster with current route availability, edit modes and billing disclosure. This read starts no adapter. |
| `prepare_turn {conversation_id,draft,viewed_revision,captured_scope,adapter_id,working_directory,history,turn_kind,edit_mode,preview_binding?}` | `turn_prepared {result,binding,preview_binding?,billing}`. Bind Core preparation to a native observation of the entire selection and resolve the approved adapter binding. The issuing native relay supplies `preview_binding` on the private host request. This operation starts no adapter and grants no Send authority. |
| `workbench_admission_claim {prepared:{conversation_id,click_id,packet_id,current_scope,preview_binding?,current_binding?}}` | `workbench_admission_held {}`. Confirm the exact retained ready preview against a fresh observation of the entire selection. The issuing native relay supplies `current_binding` on the private host request. The host uses the same one-use admission ledger as native transfer. |
| `workbench_admission_claim {transfer:{claim,expires_at_ms}}` | The authenticated native launcher supplies `airk.workbench.admission-claim/1` for this owner. Reply `workbench_admission_held {}`. This private method is outside `SessionMethod`. |
| `workbench_admission_claim {scope_changed:{owner_generation,conversation_id}}` | The native issuer revokes pending claims for the conversation. Reply `workbench_admission_revoked {}`. |
| `send {conversation_id,click_id,packet,adapter_id,history,turn_kind,edit_mode,allow_subagents}` | `turn {turn}`. `packet` is the complete frozen 1B request. `history` is `{kind:"fresh"}` or `{kind:"resume",vendor_session_id}`. `turn_kind` is `work` or `read_only`. `edit_mode` is `automatic`, `ask_before_editing`, or `read_only`. Propose Options and Help use `read_only` with child admission off. |
| `read {conversation_id,click_id,cursor?}` | `turn_read {turn,events,next_cursor,gap}` for this owner. The cursor observes events and cannot authorize a send. |
| `decide_permission {conversation_id,click_id,permission_id,choice_id}` | `permission_relayed {permission_id}` once an offered answer is forwarded to the exact active vendor turn. The human answers a child's request under the parent conversation and click. |
| `stop {conversation_id,click_id,child_id?}` | `turn {turn}` for whole-turn Stop, or `child {child}` for just the exact child when `child_id` is supplied. Repeat observes the same settlement. |
| `close_owner {}` | `owner_closed {}` closes admission for this owner. Existing snapshots retain their observed settlement. |

A turn is `{receipt,phase,vendor_session_id,vendor_turn_id,terminal_kind,
uncertain_reason,stop_status}`. The two vendor IDs and the two reason fields
are nullable. The receipt pins `{owner_id,conversation_id,click_id,
process_owner_id,adapter_id,packet_id,packet_sha256,intended_write_folder,
read_scope_id,executable,adapter_version,destination,effective_edit_mode,
history,turn_kind,allow_subagents,child_limit}`. `packet_sha256` is the
32-byte digest encoded as 64 lowercase hex characters from 1B, without
redigesting a reshaped packet. `read_scope_id` is the canonical 1A
`ScopeSelectionObservation.scope_identity` on the 1B binding, encoded as
64 lowercase hex characters for the 32-byte `Sha256Digest`. `executable`
and a present `intended_write_folder` are resolved
absolute native paths. The latter is nullable when no write folder applies.
`adapter_version` identifies the exact adapter build. `destination` is the
verified configured route disclosed before Send. `history` uses the request
union and pins the bound vendor session on resume. `effective_edit_mode`
records the actual verified mode. `child_limit` is the captured unsigned
settings limit, zero with children disabled. A reserved process owner does
not witness a native spawn.

`phase` is `admitted`, `acknowledged`, `streaming`, `waiting_for_approval`,
`terminal` or `uncertain`. `terminal_kind` is one of `completed`, `failed`,
`cancelled`, `refused` only in `terminal`. `uncertain_reason` is one of
`vendor_ack_missing`, `vendor_completion_missing`, `owner_lost_after_fence`,
`restart_outcome_unknown` only in `uncertain`. Owner loss without a terminal
witness uses `owner_lost_after_fence` when an attempt crossed the fence.
Recovery without sufficient receipt evidence uses `restart_outcome_unknown`.
Other transport loss uses the acknowledgment or completion variant according to
the last verified vendor evidence. `stop_status` is `not_started`, `running`,
`stopping`, `stopped` or `stop_unconfirmed`. These enums apply to children too.

Every event has a turn cursor
`{owner_id,conversation_id,click_id,sequence}`. `sequence` is u32, starting at
one, increasing per turn, and never wrapping. On eviction return `gap:true`
with the retained snapshot. `next_cursor` is the last emitted event cursor
and is explicitly null on an empty read. A scoped continuation must match
every identity field, and may not claim an unobserved future sequence.

| `event.kind` | Other exact fields |
| --- | --- |
| `turn` | `turn`. A failed or uncertain turn can include `agent_failure` with `reason`, `message`, `recovery`, an optional original refusal `code`, and optional `steps` and display-only `command` ([Copilot folder trust steps](../workbench/CONTRACT.md#copilot-folder-trust-steps)). |
| `output` | `text` |
| `permission_request` | `permission_id,child_id,action,options,target_path,target_root,outside_write_root`. Each option is `{choice_id,label}`. `child_id`, `target_path`, `target_root` and `outside_write_root` are nullable. |
| `permission_resolved` | `permission_id,resolution` where `resolution` is `answered`, `expired` or `unresolved`. Optional `choice_id` records the selected presentation value `allow` or `deny` for the bound human owner. |
| `child` | `child` |

`target_root` is the host-bound intended write root. `target_path` is the
adapter's observed target, resolved without granting access to it.
`outside_write_root` is true for a known outside path, false for a verified
inside path, and null when the comparison cannot be made. A missing
comparison does not establish in-root write authority. The private host
retains vendor request IDs and the mapping from presentation option IDs to
offered vendor responses.

### Prepare, claim and send

Use the generated `WorkbenchOwnerRequestFrame` and
`WorkbenchOwnerOutputFrame` roots for the private `workbench open` stream.
The outer frame ID correlates one request and reply. The I2 request
bound is 192 KiB of JSON, including the draft and frame fields. Active output and
permission events are available through `read`. Retain the last non-null
cursor and reuse it when a read is empty. After Stop, read until the
snapshot reports `stopped` or `stop_unconfirmed`. Renew on the bound owner
channel before its lease ends. Treat EOF or replacement as a distinct
owner and never replay an earlier Send.

The Windows terminal client starts `workbench open` in its existing
console with private owner pipes. The host verifies both pipe servers,
the retained same-user launcher and its membership in the host's live
console in the same interactive Windows session. Use the ordinary
inherited console startup path. A detached host refuses
`terminal_console`. The Windows client exposes this owner through `workbench` or
`workbench --console`. The `--web` form uses the existing browser route.
The client checks live terminal input and collects explicit human confirmation.
The console displays on the interactive diagnostics lane. A separate stdout
carries typed JSON events when requested. Non-terminal console entry returns
typed usage with one-shot guidance. After binding, console disconnection
closes that owner even while the pipes remain open. Both terminal and
panel owners use the same W4 preparation and native claim operations.

On `capabilities`, preserve the client rows returned by the native picker.
A row carries `adapter_id`, `adapter_version`, `destination`, nullable
`executable`, `available`, `edit_modes`, nullable `status_label`,
`write_root_enforced`, `children_available` and `billing`. Both this read
and the standalone client picker use the same roster. Billing is
`unknown` until there is a trustworthy account observation. The
configured vendor destination identifies the route, not the billing
terms of the current account. Discovery does not start an account probe.

For `prepare_turn`, send an immutable 1B `TurnDraft`, its visible
`viewed_revision` and the complete window-owned
`SelectedScopeObservation` captured by the native W4 scope owner. Use the
observation emitted by the scoped native read. A scope digest alone cannot
stand in for the complete observation. Supply qualified origins from
the admitted native reads in the draft. The draft's `read_scope_id` must
equal the captured selection's `scope_identity`. The native owner checks
the chosen adapter and mode, canonicalizes its configured executable and
requested working directory, and requires the draft destination to match
that configured route. It assigns a fresh packet ID and calls Core
`freeze_turn`. Its reply carries the complete Core `TurnResult`, the
native `WorkbenchAdmissionBinding`, `preview_binding` and `billing`.
The publication binding includes the complete selected-scope observation and
publication vector, including every selected index and its member publication.
The native owner verifies every included source origin against that vector.
The route binding provides
the resolved executable, working directory, intended write folder and the
route shown before confirmation. Read-only has an explicit null intended
write folder. Core's blocked outcome has no packet. Prepare neither
opens a vendor session nor creates a native job.

The host retains at most one ready preview per conversation, up to 32
conversations per owner. Each decoded Prepare on the bound owner channel
discards the previous preview for that conversation before route, scope
and draft validation. A validation refusal or blocked result therefore
leaves no claimable preview from that refresh.
Scope invalidation, owner close, lease expiry or owner loss discards the
retained preview. Only the live native launcher can assert the captured
and current W4 observations. The observations carry no authority outside
that channel. The authenticated launcher holds the native
selection fence while sampling the current observation and confirming
the preview. On selection replacement, it sends `scope_changed` before
claiming or sending under the new selection. The existing
`scope_changed` operation invalidates both previews and held claims.

After the person confirms the displayed binding and preview, send
`workbench_admission_claim.prepared` with its `packet_id`, the new human
`click_id` and the retained `preview_binding`. The native window broker
reads the current vector through the live W4 grant. The browser service
reads through the admitted project selection. The private host requires the
exact retained preview binding and compares it with the fresh observation.
Scope, selection authority and index identities must match. A scope change
returns `workbench_scope_changed`. A substituted binding or packet returns
`workbench_packet_binding_mismatch`.

Decision 69 compares the member publications at confirmation. When changed
or unobserved members exist, the host returns `snapshot_warning` with
the affected index IDs and their `changed` or `could_not_verify` status.
The preview remains ready and admission has not reserved the click. The
person can confirm the same preview with `send_anyway` or prepare a fresh
preview. The native window broker supplies its retained preview when the
console submits a confirmation without an echo. Observation timestamps
describe the read interval.

The relay checks selection authority through the final handoff.
Publication observations describe the confirmation point. A later publication
during recording authorization or relay leaves the reviewed snapshot intact.

On success the host builds the private 1C claim from the retained packet and
route, reserves the click and consumes the preview. The claim expires at the
earlier of five seconds and the owner lease and can be consumed once by the
original host. Direct native claim transfer uses the existing 1C protocol.

Use the exact `TurnResult.outcome.request` from the ready preview in
`send` with the disclosed adapter, history, turn kind and edit mode.
Set `allow_subagents:false` while child admission is unavailable. Do not
re-run preparation or rebuild the attachment at Send. The host compares
the complete request and binding against the held claim and releases
only the original frozen content. The packet's attachment length,
digest, omissions and included item IDs come from Core.
[Core packet contract](../../../airk-core/src/workbench_packet/CONTRACT.md)

#### VS Code and terminal broker integration

On Windows, the verified per-window session advertises
`workbench-owner-broker/1` in its protocol 2 hello once it has a W1 window.
The session accepts the existing `WorkbenchOwnerRequestFrame` and replies
with `WorkbenchOwnerReply` over that same I2 pipe. Use the existing
4-byte big-endian frame prefix. Keep request IDs unique across the session
and Workbench requests. The session admits one ordinary Workbench exchange
and one feedback Submit concurrently, within the shared in-flight bound.
The broker routes every reply to its request ID. Workbench Stop and
CloseOwner are ordinary Workbench operations and do not wait for Submit.

The VS Code panel sends its protocol 1 Workbench hello and subsequent
owner frames through the session that selected W4 and read scoped evidence.
The native session starts and owns the host. The extension binds each
exchange to the session child and greeting that advertised the capability
and its current service epoch. It decodes the reply by pending request
domain because both hello replies use the same status string. After child
retirement or service replacement, queued and sent Workbench work fails
on the old channel. A replacement never gets the old Send or permission
answer or feedback Submit. The panel renews that owner and sends CloseOwner
on disposal. When a service restart races an ordinary owner request, the
broker closes the old host as soon as that exchange returns.

The feedback form, preparation, delivery and discard use the existing
typed owner replies. The session dispatches Submit on the retained host
pipe and releases its owner and scope locks while the host performs the
10-second sign-in check and 30-second issue-delivery operation. The
50-second feedback observation bound includes transport and cleanup
time. Expired observation reports an unknown outcome. On panel Close,
session EOF or owner loss, the host drains its turn jobs and retains
custody of any feedback delivery it already admitted. Its durable
dispatch record precedes the GitHub CLI start and is preserved for
duplicate-risk refusal after success or uncertainty.
[Native feedback](../workbench/CONTRACT.md#standalone-feedback)

The terminal Chat process retains W1 and W4 and uses the same native broker
to start its pipe-bound host. Its scope observation is verified against
that grant. The console renews its owner while waiting for input and
serializes renewal with exchanges. On console loss or a failed W1 renewal
it requires a fresh native owner and human confirmation. It sends
CloseOwner on exit.

Both paths forward the complete native scope observation to Prepare. After
human confirmation, they send Prepared with the exact packet ID, current
scope and fresh click. The broker stages Prepared and authorizes recording
with its native W4 lease after the host confirms the hold. Send then
forwards the exact frozen request. The broker compares digest, revision,
project IDs and index IDs at Prepare and Prepared. Scope replacement
revokes held authority and invalidates the previous ready preview.
The lease, recording challenge and private claim ID stay in native code.

A typed private I1 recording refusal leaves otherwise valid 1C Send
available. The issuer retains the refusal code for native diagnostics.
Terminal Chat displays that code on its error stream. The VS Code
session adds no I2 recording outcome field. Durable recording gaps
continue to use the existing 1D record projection.
[Private recording handoff](../../../airk-service/src/workbench_records/BINDING_CONTRACT.md#private-host-to-service-handoff)

### Scoped trail read and I3 parity

This additive `workbench-lifecycle/1` amendment uses the existing
authenticated `workbench open` owner framing. Advertise `trail_read`
only when the owner and selected native trail read support it.

- Request method `trail_read {index_id,session_id,cursor?}`. The active
  W4 selection must admit the exact index, selected roots and current 1D
  policy. Recheck the bound owner and scope before a native read or result
  delivery. It does not use generic Invoke or the MCP `trail_query` catalog.
- Outcome `{status:"trail_read",events,next_cursor,gap}`. Each event is
  `{cursor,notice}`. The cursor is
  `{owner_id,index_id,session_id,scope_identity,sequence}` with a canonical
  64-lowercase-hex W4 scope identity and the original 1D sequence. Match
  the live owner generation, exact index, session and current grant. A
  cursor names a previous admitted position and grants no authority. The
  I2 owner checks its retained issuance under the live grant before using
  the projection helper, including when the same scope is reselected.
- The notice is `{event_id,index_id,session_id,turn_id,sequence,status,observation_kind}`.
  Its nullable `turn_id` is present as null for a session-level record.
  Retain the admitted row's status and observation kind. Decision 88 adds
  the kinds `workspace_change` and `workspace_change_coverage`; their
  root and path pass the same canonical root test as a locator. The 1D owner
  supplies detail under its own policy. Private output, prompts and
  permission answers are outside this projection.
- Page to at most 32 notices under the existing I2 frame bound.
  `next_cursor` is the last notice cursor, or explicitly null if the
  page is empty. `gap:true` means the native owner cannot verify the
  requested retained range. A numeric hole in admitted sequences or an
  authorized 1D row with `observation_kind:"gap"` does not set that flag.
  Suppress out-of-root rows and publish no cursor for them.

For parity, compare projections of the same admitted native observations
in order. From I2 remove request IDs, owner reply and event wrappers, and
the projected trail cursors. From I3 remove the NDJSON line and checkpoint
wrappers, opaque delivery cursors and HTTP headers. Drop only transport
timing and compare equivalent gap coverage separately, keeping I3 reason
codes and I2's explicit gap in their respective transport contracts.

The retained trail notice must match in all seven fields listed above.
The owner event keeps its native `kind`, native turn cursor and complete
event-specific fields. The retained turn snapshot keeps its complete
`receipt`, `phase`, vendor session and turn IDs, nullable terminal and
uncertain dispositions and `stop_status`. Keep the owner and process
identities and both receipt digests inside it. Snapshot equivalence
requires the same native turn receipt and observation. Reconnect and
`trail_read` only observe, and replacement authority cannot claim the old
owner's turn buffer.
[Native observation owner](../../../airk-core/src/service_events/CONTRACT.md) ·
[I3 delivery](../../../airk-https/src/admin_plane/CONTRACT.md#workbench-events)

### Coordinator command frames

The exact command prefix is `airk workbench agent`. It opens a private
coordinator-only channel to the original parent process owner. The endpoint
selector has no authority. The broker verifies the OS peer in the live
exclusive coordinator domain. Child runs use separate containment and inherit
neither that endpoint's handles nor its bootstrap data. Neither a foreground
agent nor any other CLI can answer a human permission request through this
channel.

The command emits the exact `workbench-agent/1` reply JSON as one line on
stdout for success and refusal. An exchange refusal exits with the existing
I2 refusal class and writes no duplicate `ErrorLine` to stderr.
One version-1 frame uses
`{"protocol":1,"id":...,"request":{method:{...}}}`. Its reply uses
`{"protocol":1,"id":...,"outcome":{"status":...}}`. Apply the same frame
limits and strict decode as the owner channel. The CLI supplies the
frame ID. Policy refusals use the table below and a nonzero CLI exit. A local
parser error uses the existing I2 usage error without sending a frame.
CLI and I2 shapes are pinned in the
[Rust-emitted vectors](../../../../fixtures/split/i2/workbench_lifecycle/README.md).

| CLI tail after `workbench agent` | Method and exact arguments | Successful outcome |
| --- | --- | --- |
| `start --adapter <id> --child-request-id <id> --prompt-stdin` | `start {adapter_id,child_request_id,prompt}` | `child {child}` |
| `send --child-id <id> --message-id <id> --message-stdin` | `send {child_id,message_id,message}` | `child {child}` |
| `read --child-id <id> [--cursor <json>]` | `read {child_id,cursor?}` | `child_read {child,events,next_cursor,gap}` |
| `wait --child-id <id> --deadline-ms <ms> [--cursor <json>]` | `wait {child_id,deadline_ms,cursor?}` | `child_read {child,events,next_cursor,gap}` |
| `stop --child-id <id>` | `stop {child_id}` | `child {child}` |
| `list` | `list {}` | `children {children}` |

The start prompt and subsequent message are bounded UTF-8 text read
unchanged from stdin and excluded from argv. The host builds the child
packet from the verified parent admission. Start accepts no packet,
destination, read scope or budget from the coordinator. A
cursor argument is a strict JSON child cursor. Wait observes only the
specified child. Its one deadline starts at complete frame receipt and uses
I2's 1–125,000 ms envelope. Expiry
can return an empty read with a snapshot. A child observation contains
`{child_id,child_request_id,parent_click_id,parent_process_owner_id,
process_owner_id,adapter_id,phase,stop_status,vendor_session_id,
vendor_turn_id,terminal_kind,uncertain_reason}`. The four vendor and outcome
fields follow the same nullable and enum rules as a turn. Child events on this
channel use a cursor `{owner_id,conversation_id,click_id,
parent_process_owner_id,child_id,sequence}` scoped to that exact child.
They contain only `child` snapshots and `output` text. The coordinator learns a
child is waiting for approval from its phase. The actual request and answer
remain on the human channel. Child `next_cursor` is explicitly null for an
empty read. Reads and waits cause no launch or message dispatch.

### Refusals

Both channels use `refused {code,retryable}`. No refusal in v1 authorizes an
automatic retry. Where a later explicit human action is available, it follows
ordinary admission. A frame with no trustworthy request ID is closed without
a fabricated reply. Permission authorization is checked before looking up the
turn or its option. A foreign owner, absent, expired or answered permission, or
a coordinator reaching the human endpoint returns `workbench_permission_stale`
intentionally to withhold permission existence and state.

| Code | Retryable | Boundary |
| --- | --- | --- |
| `workbench_invalid_request` | false | Malformed, unknown, oversized or caller-supplied settings data. |
| `workbench_protocol_mismatch` | false | Unsupported, out-of-sequence or repeated handshake. |
| `workbench_owner_unverified` | false | Initial page, panel, launcher or native peer proof failed. |
| `workbench_owner_renew_invalid` | false | Renewal from a foreign view or channel. |
| `workbench_owner_expired` | false | Owner lease expired. No renewal or revived authority. |
| `workbench_owner_closed` | false | Owner admission closed, including an operation after explicit Close. |
| `workbench_turn_not_found` | false | Turn unavailable to the owner for Read or Stop. Permission calls follow the non-disclosure rule above. |
| `workbench_click_conflict` | false | A repeated click supplies a different frozen binding. |
| `workbench_active_turn_conflict` | false | A different click targets a conversation whose previous turn has yet to settle. |
| `workbench_admission_capacity` | false | No bounded owner, receipt, event-owner or native job capacity for new work. |
| `workbench_admission_unavailable` | false | Receipt or send fence cannot be established before dispatch. |
| `workbench_packet_binding_mismatch` | false | Frozen bytes, 1B digest or authorized scope do not match. |
| `workbench_send_claim_expired` | false | The approved click expired before dispatch. Preview and confirm a new click. |
| `workbench_history_binding_mismatch` | false | Resume history cannot use the exact approved vendor/adapter binding. |
| `workbench_edit_mode_unavailable` | false | Effective edit mode or read-only constraint cannot be upheld, or Ask lacks a relay. |
| `workbench_route_unavailable` | false | The adapter, vendor destination, executable or capability is unavailable or unapproved. |
| `workbench_cursor_scope_mismatch` | false | Wrong owner, turn or child, expired cursor, or future sequence. |
| `workbench_permission_stale` | false | Foreign, forbidden, absent, expired or already consumed permission authority. |
| `workbench_permission_choice_refused` | false | A live owner offered an answer outside the allowed options. |
| `workbench_permission_relay_unavailable` | false | The consumed answer could not be confirmed forwarded to the original endpoint. |
| `workbench_subagents_off` | false | Child start with children disabled, including a read-only turn. An enabled turn also refuses while the Phase 2 coordinator and settings owners are unavailable. |
| `workbench_child_authority_refused` | false | Unverified coordinator, child or target outside this parent, or expired parent authority. |
| `workbench_child_not_live` | false | A live, bound parent tries to message a child that cannot accept it. |
| `workbench_child_limit_reached` | false | The parent exhausted its reserved child starts. |
| `workbench_child_request_conflict` | false | Duplicate child request ID with changed binding or payload. |
| `workbench_child_message_conflict` | false | Duplicate message ID with changed child or text. |
| `workbench_settings_unavailable` | false | Owner-verified canonical settings observation absent or invalid. |
| `workbench_child_limit_caution_required` | false | Canonical settings request above four lacks confirmation for that exact limit. |

The owner-verified native settings read is `ControlMethod::AgentSettings
{section:""}` from the verified service instance's owner control channel.
It returns the canonical global values and revision. Proposed global keys
`workbench.childLimit` and `workbench.childLimitCautionAcceptedFor` are owned by
the existing settings store. Read both from one revision. A caller cannot pass
either key in a packet or coordinator frame. Missing verified settings block
enabled child admission. The settings owner must land the keys before enabled
child admission is advertised. The shared generated I2 schema gains these
private roots with the reviewed implementation.

## Editor native consent and browser launch

The editor's User-level native-execution setting controls all AIRK process
starts. A workspace-level value has no authority to enable native execution.
The editor checks consent again after asynchronous image verification and
before spawning a one-shot. A gated discovery invalidates its retained
editor session.

Browser handoff runs through `airk open`. The CLI requests entry on
the verified local listener and passes the resulting short-lived proof URL to
the OS handler. The editor receives no proof or credential. In text mode
`airk open` prints the plain address after opening it and includes it in
desktop refusals. It carries the same page and no credential. The cookie and
clean bookmark redirect follow the
[Admin plane contract](../../../airk-https/src/admin_plane/CONTRACT.md).

## Invariants

- Extension consumers observe every session child retirement/replacement as a
  single `session_lost` boundary. Subscription callbacks are fenced to that
  generation. Late old-child callbacks cannot suppress a replacement subscription.
- Contract values change only with a reviewed fixture change. Expectations in
  the fixtures are written independently of this code.
- Window-plane frames (`scope_select`, `scope_release`) follow
  `fixtures/split/i1/window_plane.json`. A service
  refusal of one is `refused {code, retryable}`, distinct from session-level
  `failed`. The window lease never appears in a session frame.
- Native scope mutations share one session-local gate. Committed scope and
  generation live in shared state and publish immediately after native
  success, before the completion event; failed/cancelled reply delivery never
  rolls back a completed native mutation. A failed selection preserves the
  last successful scope. Completion effects cannot restore an older scope.
  The session never selects a scope again by itself.
- An invoked command learns only that its window has a scope. It never reads
  under that grant: a read names its own base.
- Lock order is mutation gate then short scope-state lock. Reads never hold
  the mutation gate.
- Restart/plane reset advances the epoch and clears shared scope without
  waiting for a native mutation call; an old-plane completion cannot publish
  state into the new plane. Session close advances the scope generation,
  clears scope and closes further scope mutation/commit without changing the
  ordinary invocation drain/exit rules. The scope-state lock never spans
  native calls. A poisoned mutation gate admits no further scope mutation.
- The session `control` relay forwards exactly the operation-table rows
  (`fixtures/split/i3/admin_operations.json`) that list the `session`
  surface (contracts §3.8, U103) and the two
  [evidence reads](#session-relay-of-evidence-reads-trim-t08-for-t13); others are `session_command_refused`.
- `airk` depends only on `airk-core`, `airk-process` and `airk-ipc` (U27).
- Exact-entry removal requires `agents-entry-remove/1` from the
  verified CLI. It refuses missing, duplicate,
  changed or out-of-scope selected rows, and never falls back to all entries.
  Compare the complete observed `Entry` again against live source inside the
  existing config-edit boundary before deletion. Equality covers observed
  identity/classification, not arbitrary declaration bytes. Existing unrelated
  bytes and the actions/blockers result shape remain intact; per-action errors
  must remain visible. Existing invocation argument/frame limits apply to raw
  selectors; a row too large for those limits is refused, never reduced.

## Fixtures

`service setup-receipt` is an offline observation of the receipt named by the
current verified I4 record's `installed_by.operation_id`. It accepts no arbitrary
receipt path and performs no start, setup, retry or mutation. Its generated I2
`SetupReceiptObservation` retains the full Core-decoded receipt. `successful`
requires a matching placing operation, a closed receipt without failure, and
ordered successful record/pointer publication followed by terminal completion.
Health or the presence of installed files cannot substitute for this proof.

Private agent-edit retention records have a separate
[config contract](../agents/config/CONTRACT.md). Existing I2 shapes remain
unchanged. Connect file errors use nonretryable `agent_config_edit_refused`,
`agent_config_edit_conflict_retained`, or `agent_config_edit_outcome_unknown`;
the latter uses the existing outcome-unknown exit class. Conflict explicitly
discloses that proposed bytes may be published. Under U110 connect names no
connection; the private manual-recovery location remains visible on later
failure.

For a refused recording hooks edit during an otherwise successful
`agents connect`, decision 146 retains `hooks.skipped` with its original message.
If the hook editor supplies a typed file refusal, `hooks` also carries the same
`reason`, `detail`, `file` and `manual` fields as the native connection-file
refusal. The hook result may report `conflict_retained` or `outcome_unknown`
even when the connection entry saved successfully. It does not claim a
successful recovery copy for either outcome.

Repair/remove preserve per-action errors and omit `reason` for a general
refusal. The optional `recovery_copy_unavailable` reason identifies a retention
prerequisite that failed before publication. `conflict_retained` and
`outcome_unknown` keep `changed: null` and the native error naming the receipt
to inspect. Neither includes a `recovery` object. No restore/discard capability
is advertised; record
fixtures do not qualify native publication by themselves.

`fixtures/wire/airkctl_session_frames.json`, `fixtures/split/i2/exit_codes.json`,
`fixtures/split/i2/error_lines.json`, `fixtures/split/i2/version.json`.
`fixtures/split/agents/entry_remove_cases.json` pins the new input's exact
shape, strict decoding and existing transport budgets. Actual subprocess,
session and configuration-edit tests cover selector custody and revalidation;
extension composition tests cover reviewed scope and complete action errors.
The compatibility matrix and offline-operation fixtures land with their first
consumer.

## T0

```console
cargo test -p airkctl --lib contract
cargo test -p airkctl --lib cli::session::tests --locked
```


## Extracted portable launcher

The Trim package launcher supports `open`, `doctor` and `service stop`.
`open --url` only observes a running copy. It starts and creates nothing.
On Windows invoke `.\rk.cmd`; on Unix invoke `./rk`. It passes a private
launch marker to the exact packaged CLI. The CLI confirms C7 metadata,
the payload inventory and the local images before acting. The package has
one control root and private data, cache and logs beneath `.airk-portable`.
Open explicitly starts this copy if needed and uses the normal browser
entry, where every folder requires a separate approval. The child verifies
the package before accepting the existing single-use start request. A
running managed service produces stop guidance. The private stop request
uses the verified package image and waits for the resident to exit.

Portable `doctor` observes the package and its control endpoint without
starting it. Managed `doctor` reports the verified alias selection, its
launcher path and any mismatch from the existing ownership receipts.
The existing service status JSON document retains its shape. The shortcut
and portable path details are in the terminal diagnostics.

Trim retires the registered portable setup and resume commands. See the
[predecessor package contract](../../../../installers/CONTRACT.md#19x-predecessor-package-contract)
for the archive layout and setup transaction used by 1.9.x.

## Invoke canonical read lifetime (A6 correction)

The D06 session transport envelope is at most 125000 ms: the unchanged
120000 ms native operation ceiling plus 5000 ms for transport/delivery. Invoke
and AdminCall admission use that same envelope. Their one deadline starts at
complete frame receipt, including actor/worker queueing; delivery overhead is
added once by the caller, never on retry or native dispatch.
The historical `airkctl_session_frames.json` keeps its literal 120000 ms control;
`fixtures/split/i2/transport_budget.json` records the new native-observed
125000 accepted / 125001 refused boundaries for both methods.
Its original request ID, native monotonic expiry and cancellation state survive
actor/worker queues. The internal Io/command seam carries that parent into the
`EvidenceRead` and `LocationTree` requests of an invoked read; it does not
manufacture a new allowance.

The new M3 field follows [Core's owner contract](../../../airk-core/src/read_attempt/CONTRACT.md):
missing/None old bytes remain identical, Some uses old strict refusal without a
fallback or fabricated capability gate. Same-version identity alone does not
prove an older development service supports the field. A sent/lost response
retains existing nonretryable/unknown classification. Ordinary reads share
a 125-second maximum including delivery, and exact document reads keep their
5-second allowance. The I2 envelope bounds waiting and delivery. It does
not extend native work.

Generic Invoke can perform nonread operations too. Do not interpret this read
carrier or session timeout/cancel as proof an admitted mutation did not run,
permission to replay it, or authority to discard foreground custody. Expiry or
cancellation before a new read submission forbids that submission; already
accepted work retains its owning completion/settlement obligations.

The shared SDK floors one sampled remaining duration before sending Invoke or
AdminCall. A zero or negative floor uses the existing not-sent
session_deadline_exceeded path; it never grants a minimum1ms after exhaustion.
A changed compiled SDK requires a new scientific protocol/input freeze. Earlier
calls, samples and unknown failures remain immutable under their old identities.


## Final-plan D04 additive agent setup output

`editor agents endpoint` retains the checked endpoint fields and adds `manual`, three
Rust-owned project-relative `AgentManualEntry` values. This presentation field
is outside the persisted endpoint descriptor, its schema and its digest.
`mcp config <client>` and `editor agents manual --client <claude|codex|vscode>
[--project-folder <folder>] [--user] [--server-key <airk…>]` return one entry naming the exact resolved target.
Both are read-only and valid through the ordinary session command path.
`AgentManualEntry` and `AgentConfigRefusal` are generated I2 schema roots,
shared directly from Core with I3. Connect success adds `manual`; failures keep
the existing error class/code and expose typed recovery details as described in
the agent-config contract. Full original native errors remain available.

The verified CLI advertises `agents-manual/1` only when the read-only manual
command and typed connect recovery projection are served. Older clients can
ignore the additive field; consumers can report unavailable support without
attempting an unrecognized command.

## Invoke deadline

Invoke and AdminCall use the 125,000 ms transport ceiling. The VS Code
session client applies the same limit. The native operation can narrow
the original read deadline.

## Installer hook removal

airk agents hooks remove-all uses the invoking user's normal configuration
locations, the catalog's hook clients and the existing ownership-checked
removal. It works without a running service or a surviving installation.
It attempts every client and reports each result as JSON. An absent
configuration or AIRK hook is a successful no-op. A failed edit retains
its file and full ErrorLine in that client's result. After every client has been
attempted, the native command emits the corresponding stderr ErrorLine and
exit class. An unknown mutation outcome takes precedence over a refusal.
Existing settings must qualify for a retained copy under the
[agent configuration contract](../agents/config/CONTRACT.md). AIRK leaves the
refused file untouched. Edited and foreign hooks follow the existing
preservation rules.

Agent connect, repair, remove and hook edits add a `recovery` object when a
successful edit retains earlier settings. It contains the absolute `path` of
that copy and a `message` that identifies the earlier settings and gives the
full path of the numbered folder the user can delete when the copy is no
longer needed. Delete the folder to free a recovery slot. The 16-copy and
size-limit refusals name the `v1` archive and tell users to leave `owner.json`.
For Windows copy, transaction and archive paths, the result uses ordinary
drive or UNC syntax when that spelling preserves the name within the Win32
path limit. Paths that require extended syntax keep it. Free-space refusal
names the independent disk limit. Repair and remove report
recovery on the affected action. Connect can
also report it in the hook result, and hook remove-all reports it for every
successful affected client even if another client fails. The field is absent
for new files, no-ops, refused edits and uncertain outcomes. In text mode,
stderr also shows one notice per copy. JSON mode keeps the existing error
output and exit semantics. The path belongs to the local command result and
user-requested exports of that result. Support diagnostics, logs and installed
agent inventory do not include it.

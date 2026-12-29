# `airk` contract module (I2)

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
`airk.cli/1` line to stdout. If the command starts the service in a Windows
job that may stop it with its starter, the launch writes one advisory to
stderr. Otherwise a successful read leaves stderr empty. Combining `--json`
with `--markdown` exits 2. `batch` always writes JSON: every refusal of a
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
| `reference_invalid` | A reference that is too long, damaged or of another version. The shared check runs the parser of the service, so it is refused before a service is looked for, and in a batch before the first request runs |
| `reference_not_found`, `reference_changed` (exit 1) | The service has no such place in the selection, or the index holds other content there. The hint names `airk verify` |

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

**Search expressions (preview).** `search --expr <EXPRESSION>` takes one
shell argument. It excludes the query and all match, kind and filter flags,
including `--code-only` and `--hide-documents`. Scope, locations, order, page
and output controls are separate. Core decodes the expression into the
ordinary native search input before any read. It refuses errors with exit 2
and reports a zero-based half-open UTF-8 byte range without repeating the
expression. A batch line keeps the structured search fields.

**Read selectors.** Exactly one of a path or `--ref`. `--ref` takes no other
selector. `--lines` and `--outline` stand alone; `--outline` also takes
`--continue`, and no `--detail`. At most one of `--section`,
`--slide`, `--block`, `--table` and `--sheet`. `--row` needs `--table` or
`--sheet` and excludes `--range`. `--range` and `--column` need `--sheet`.

**References.** A `ref` stands beside each citation in the JSON of `search`, of
a code read, of an outline and at both ends of a relationship. Markdown
prints it with the citation that it copies. Text does not print it and says once
where to get it. `verify` answers `outcome`: `matched`, `moved`, `changed`,
`missing` or `unchecked`. Each is a successful answer; with `--strict` only
`matched` is. AIRK compares the whole file, so a change outside the cited
passage is `changed`. `moved` and `missing` cover the files that the index lists
with the cited content. When the index may be behind, the text says that files
changed since the last index run were not searched.

**Text and Markdown.** A name, path, heading, sheet or region stands on one line
and shows every hidden character as `\u{…}` (`literal`). A finished page, a
management answer and an error pass `printable` once before they are written, so
no line, excerpt, name or message can steer the terminal. Line feeds, tabs,
joiners and variation selectors stay. JSON carries every value unchanged.
A cut passage names the command that reads the rest.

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
shell elsewhere. A search's `More` line carries the original `--expr` argument
and independent controls with the new continuation. PowerShell can change an
argument that is empty, holds a double
quote, or has whitespace and ends with a backslash. Such a command is not
printed: the reason and the complete request stand in its place. An argument
that is not Unicode, such as a service folder, stays exact: a POSIX command
writes its bytes as `$'…\xHH…'`, and on Windows the request shows each unpaired
UTF-16 unit as `\uXXXX` and a literal backslash as `\\`. The hint of
`scope_required` shows the command that was used, for a batch line `airk batch`.

**Strict.** Search, map and overview need complete coverage, current index
freshness and every returned citation verified. `read` and `verify` need
their own source to match. A further page is not a failure. The citations of a
search and of a map are judged by the `verification` list beside the rows; with
`--select` only the files that the chosen rows cite count. A map with a total of
`unknown` has no complete coverage.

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
and `remove`, `index purge`, and `group create`, `edit` and `remove`, are
reviewed. `batch` runs none of them:

| Step | Form | Result |
|---|---|---|
| Preview | `--preview` | The native preview and a `request_id`. Nothing changes |
| Apply | the same command and arguments with `--apply <request_id>` | The service reviews the change again. It is applied only if the review digest is unchanged |
| Confirm | `--confirm <current name>` with `--apply` | Required when the preview's `confirm` is not null: a removal, a purge, or an exclusion from a folder |
| Terminal | the command alone | Shows the change and asks. Only `y` or `yes` applies it. A removal and a purge ask for the name: the question shows a hidden character as an escape, and the answer must be the exact name, with only its line ending removed |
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
library, that its files stay, and that the stored index stays until
`airk index purge`. After the change the text names each storage folder of that
index with its size, and the exact purge command. These sizes come from the
purge preview of the service. If it fails, the text names only the command, and
the exit code stays 0, because the folder is removed. An answer of more than 4,096 bytes, or one without a line end, is
declined.

`folder add --exclude <path>` repeats and takes one relative path each time. A `/`
at the end means a directory with everything below it. A wildcard, an absolute
path and a folder name before the path are refused with `invalid_location`
before the service is asked. The service checks the kind on disk
(`index_setup_exclusion_kind`).

The review of `folder add` measures the folder
([size check](../../../airk-service/src/service_runtime/CONTRACT.md#the-size-of-a-folder-under-review)).
At a terminal the proposal says whether the folder is within the limits on source
size and files. If it is not, it prints the `--exclude` options that are enough.
A name that `--exclude` refuses, for example one with `*`, is printed without the
option and with the advice to leave it out in Admin.
With `--preview --json` the preview has `size_check`. A measurement that
the service refuses or that fails is `unavailable`, and the review stands. `--apply` does not measure.

`folder edit <folder> --replace-size-exclusion <directory> --exclude <path>` takes
back exclusions that AIRK made for size and leaves out something else, in one
change with its refresh. Both options repeat. A directory above several automatic
exclusions stands for all of them, and `.` for every one of the index. A path
without one is `location_not_found`. `--exclude` takes only one path without
`--replace-size-exclusion`.

The review of an exclusion measures the folder with the change
(`catalog.policy_measure`) if the index has exclusions that AIRK made. The
proposal and `size_check` in the preview are those of `folder add`. If AIRK
already leaves out a directory above the path, the proposal says so and prints the
command that replaces it.

`airk index status` lists what AIRK left out, with the size of each directory and
the limit. Directories of one name below one directory share a line. The JSON has
the service's field `left_out_for_size`, at most 16 directories.

`folder add` and `folder edit` choose what AIRK does with
[generated files](../../../airk-service/src/service_runtime/CONTRACT.md#generated-files-in-a-review-and-a-status-decision-201):
`--leave-out-generated on|off`, and `--keep-generated <directory>`, which repeats.
`--stop-keeping-generated <directory>` of `folder edit` takes a kept directory back.
One `*` before the last name stands for every subfolder, as in `runs/*/logs/`.
Another wildcard, the source folder itself and an absolute path are
`invalid_location` before the service is asked. In one `folder edit` these options
are one change, which starts from the present choice. A choice that changes nothing
is refused with `generated_files_unchanged`. `--keep-generated` alone is refused
with `generated_files_not_left_out` where the index only has the suggestion.

The review of such a change is always measured. Its text names the kept
directories, the exclusions for size that it takes back with their sizes, and the
result of the measurement. The reviews of `folder add` and of this change have
`generated_files` beside `size_check` with `--preview --json`, if the measurement
has it. `airk index status` prints what is left out, kept or suggested, with the
command that changes it. Its JSON has the service's field `generated_files`.

`airk index status` and `airk group show` list saved exclusion paths that
AIRK can confirm are gone. If a path was renamed or moved, its files may
now be indexed or appear in searches of the group, respectively. With `--json`, `missing_exclusions` is in each affected
folder's row beside `index_status`, or at the top level of `data` for a
group. When the ordinary rows succeed, `index status` checks at most two
folders at a time and gives all notes and labels one shared deadline of
at most one second. It returns once the checks finish. When ordinary
status ends with an error, the command gives no note, including for any
partial rows. The report carries the total, up to
128 paths with folder and source root IDs, and `truncated` when the total
is a lower bound. The field appears only when a missing path
is confirmed. See the [service contract](../../../airk-service/src/service_runtime/CONTRACT.md#missing-exclusions).

`airk index status` also prints what became of excluded folders that AIRK
follows (Decision 210): each old path with its new one, folders that AIRK
cannot follow, and folders that are missing in a restored source folder. With
`--json` that is `renamed` beside `missing_exclusions`. The review of an
exclusion of one folder says what a rename means and has `folder_tracking`
with `--preview --json`. `folder add` with `--exclude`, and `folder edit` that
excludes several folders, print the warning below each folder that AIRK cannot
follow and have these folders in `untracked_folders` beside the draft or the
preview, as the service gave them. The field is missing when there is none, and it
does not change the `request_id`. The `request_id` of these reviews belongs to one run of the service,
and so does that of `folder add` with `--exclude`: after a restart the apply is
refused with `change_review_expired`. A changed folder is refused with
`excluded_folder_changed`.

`folder edit --storage <path>` gives the index of a folder other storage. It is a
setup review (`CatalogIndexMoveDraft`, then the apply and the receipt of a new
folder), so its `request_id` has the setup kind and no name is asked for. The
proposal says that reads of the folder stop until the first build has ended, that
the old index is deleted after it, and that limits set only for this folder return
to the default. The folder keeps its usage counts. Its refusals include
`index_move_same_storage`, `index_move_busy` and
`index_setup_too_many_exclusions`. `index_move_busy` also holds until the files of
the last move are deleted, and its text says so.

`index purge --in <removed folder>` deletes what a removed folder left: the index
in every storage folder that `preview.retained_index` names, and this folder's
usage counts, which the service keeps beside its registry. `--in` takes the stable ID, or a name that exactly
one removed folder has. Two are `scope_name_ambiguous` with their IDs in the
message, and a folder that is still in the library is `index_not_removed`. The
deletion runs in the service after the change is applied. A second purge is
`index_purge_pending` or `index_already_purged`.

**Index work and jobs.** `index status`, `refresh`, `pause` and `resume` need
`--in`. A group must hold whole folders only. Otherwise the command is refused
with `partial_group` and names the folders, before the first job. A group that
is being reviewed is refused as well. `index status` reads as the owner, so it
also answers for a folder that agents may not read. An index that another
program holds is waited for a short time; if it stays busy, the refusal is
`retryable` and has `retry_after_ms`. The text gives the freshness of the folder
in the words of the reads, with the number of changed files when known. A
whole folder without continuous watch proof can show the age of its last
completed check. A report about part of a folder omits the date. `folder show`
marks a directory that is not there with `(not found)`. The JSON of both keeps its
shape. `index refresh` saves one keyed request
for each folder before it submits the first one. A successful waited refresh
says `refresh finished.` in text. Its file count comes from the existing
post-wait uncached status only when the publication token matches the job
outcome. Other text replies and all JSON job records retain the job ID.
`index rebuild` and `index
watch` take one folder. `index rebuild --preview` creates the service's plan,
answers with `plan` and `items` (with the disk space in
`items[].inspection.snapshot.storage`), executes nothing and cancels the
plan. It is not a reviewed change and has no `request_id`. A plan that is not
ready in time, or that the service refuses to execute, is canceled too: the
service keeps four plans and only drops finished ones. `job wait` ends with `job_failed`, `job_canceled` or
`job_wait_timeout`. Each has `error.job_id` and keeps the job in `data`. The
job itself is never stopped by a wait that ends. `job cancel` refuses a waiting
or running exclusion job (`ApplySourcePolicy`) with
`exclusion_job_not_cancelable` (Decision 197), explaining that stopping it
would leave the folder unsearchable and to wait for it to finish.

**While a change is applied.** A reviewed exclusion is saved first and then
applied by the folder's worker. A read or `index status` of that folder during
this time waits a little by itself. If the policy is still being applied after
that, the refusal is `retryable` and has `retry_after_ms`. An agent gets the
fixed scope refusal instead, which says nothing about the folder.

**Service.** `service status` and `doctor` never start the service. `service
settings` reads or changes two separate choices of the running service and does
not start it: `--login on|off` (start at sign-in) or `--keep-running on|off`
(stay when nothing needs AIRK). `data` is `{login, keep_running, needed_by}`
in every case. `needed_by` lists what keeps AIRK running now:
`watched_folders`, `work`, `connection` or `browser_session`. The text says it too, because a
watched folder makes `off` have no effect. `service logs --in <folder>` reads one folder's native log.
`--export` copies the retained log.

**Skills.** `skills list`, `show` and `guide` read the catalog that is built
into this `airk`. They need no service. Only `list --client`, `compare`,
`install`, `update` and `remove` look into a client's personal folder, through
`airk_ipc::personal_skills`; the rules of a change are in the section
"Personal skills" of the [`airk-ipc` contract](../../../airk-ipc/CONTRACT.md).
`guide` names the folder and does not look into it. No option takes a path.
`data` is the native catalog, inventory, comparison, review or result.
`compare` changes nothing: its `data` has the released and the local text of
each file, and its text output has only the state of each file. `show` answers with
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
and anything but one form of selection. `list`, `compare`, `install`,
`update` and `remove` refuse `--service-runtime-dir` before they open anything: only the
records of the installed AIRK prove which copies are its own.

**Browser.** `airk open` and its page names open the Admin and Workbench
pages with a sign-in proof in the address, which only the operating system's
URL handler receives. `data` holds the page and its path, never the proof.
`--url` prints the plain address and starts nothing.
A page that this command opens starts a stopped service.

`airk open workbench` also takes `--in`, the location options of a read and the
words of a query. They become the `opening` of the
[launch request](../../../airk-https/src/admin_plane/CONTRACT.md#pages-and-the-opening) and are given only to the browser
session that this sign-in creates. They are not in the address, and not in `data`.
A query without `--in` uses the working directory, as a read does. `--url` and the
other pages refuse them (`invalid_argument`) before the service is asked.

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
| `login_startup_in_use` | The sign-in entry started the running service, so that service cannot remove the entry. `airk service settings --login off` restarts AIRK once and removes the entry; a reviewed change (`--setup`) and AIRK Management answer with this code |
| `login_startup_unsupported` | A change of sign-in startup was asked for where AIRK has none to change: Linux after the installation, or a portable copy. Nothing changed. Without `--login`, the same place answers `login.supported: false` and exit 0 |
| `settings_changed` | Another program changed keep running at the same time |
| `native_owner_required` | The command needs a process that the caller started itself. A session cannot relay it |
| `help_topic_unknown` | No guide or command matches |

### Private interfaces

These stay out of Help, completion and the CLI reference. Their arguments and
output can change with their one consumer.

A session refuses installer hook removal and every private service command before it reads an input or contacts the service: `service uninstall`
and `service rpc` with `session_command_refused`, the others with
`native_owner_required`. The extension starts `service setup-receipt` as its own
process and calls no other private `service` command. The match in
`cli/private.rs` is exhaustive, so a new private command needs a decision.
Test: `private_commands_are_refused_in_a_session_and_still_run_directly`.

| Interface | Form | Consumer |
|---|---|---|
| `airk agents hooks remove-all --output json` | Own documents, `airkctl_error:1` | The installers; see [Installer hook removal](#installer-hook-removal) |
| `airk session` | Protocol 2 | The VS Code extension |
| `airk hook <client> [event]` | Silent, exit 0 | Client files that still name it |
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
The same control frame can carry `"airk.search-expression/1": {"request": …}`.
It requires a greeted session with an open native window. The session uses
the existing frame size, in-flight limit and cancellation. It parses or
formats through Core in the session process with no scope or index access.
It answers `search_expression` with Core's `reply`. Neither the expression
nor Core's error text goes to diagnostics.

[Tests](../cli/session/tests/read.rs)

### The VS Code extension (Trim T13)

**The extension and `airk`.** The extension starts one `airk session` for
each window and one-shot commands with `--json`. It accepts a one-shot reply
only as `airk.cli/1`. It reads the error line of 1.9 only on the private setup
and session interfaces.

**Pages.** Each view may send only the messages, questions, actions and Admin
operations that one table gives it, and gets only the prepared actions that it
can run. The host checks the fields that it uses, also the cited place of an
original, and passes an evidence or tree request on unread, because the
service checks it. [Table](../../../../packages/vscode/src/views/allowed.ts)

**Evidence.** The extension passes `evidence_read` and `location_tree` on
unchanged, in both directions. A refusal keeps its code, message, details,
context and waiting time. A connection that closes after the request is "cut
off" and never an empty answer.

**Access.** Evidence on a page belongs to one access: the same account, window
and service process. Another process, a gate, or a refusal by which the service
withdraws access ends it at once. The host ends its own pending reads and
originals before the page hears of it. `service_restarted` ends it in each of
its three forms, before discovery finds the new process. A session that ends on
the same process does not. A late reply for an ended access does nothing,
except the receipt of a change. A reply about the folder list, a saved group or
a refresh can also withdraw access, and then ends the evidence on the page in
the same way.

**Refresh.** After a refresh of every folder of a whole base, the first page of
the next search names the finished jobs. The page calls the index current only
when the service says so. The host passes the list on unchanged.

**Originals.** The page names a cited place, not a path. The host finds the
file through the folder list of the service, refuses a path that leaves its
root, and reads the cited place once. The reply has to name the same folder,
root, path and publication. The host then resolves the file again and opens it
only if it is still the same one. A file that differs from the index opens
without a selection. When the service refuses or cannot finish the check,
nothing opens.

**Admin.** The window has one Admin host. `evidence.read` and
`evidence.locations` and `airk.search-expression/1` are withheld there, because the Workbench has its own
relay. A reviewed operation needs the token of its review. Whether a read is
current is decided when its reply is delivered. What a person typed into a form
of Admin stays when the service stops or starts again, because nobody signs in
to an editor.

**Setup.** The extension runs only the installer of its own package, after a
review that the user accepted on the page. It offers setup only after it found
that installer. An approval names its review, and the gates are checked
directly before the start. Setup is finished only when the discovered pair is
the one that the result and its receipt name. A result that is not known leads
to a new check, never to a repeat. The extension never downloads, never
downgrades, and never registers or adopts a ZIP copy.

**Agents.** The extension writes no agent configuration and has no recognizer
of its own.

### The retired agent host (Trim T03c)

AIRK starts no agent. `airk workbench` and everything under it is a removed
command: the reply is `command_removed` and points to `airk open workbench`.
A session offers no `workbench-owner-broker/1` capability, and an owner frame is
an unknown frame. `airk hook <client> [event]`, which client files of an older
AIRK can still name, exits with 0 without reading stdin or contacting the
service. Connect and repair edit MCP entries only. The installer can still
remove hooks.

### Browser launch for tests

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

`airk_core::agent_clients` owns the I2 Entry, Agent, Scope, Class and Transport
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

The native Admin client advertises `admin-management/1`. It serves rows with
the Admin surface. Evidence uses the typed I2 evidence frames and event
observation uses the native event source. Core owns the reviewed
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
repaired. Repair checks active-setup.json before current.json. An unverifiable
journal refuses with setup_owner_refused and names the journal. An unfinished
historical portable journal or a historical portable current.json refuses with
portable_registration_retired before inventory lookup and names the file to
back up. A session does not relay this command.

`service uninstall --yes --output json` keeps local data for Windows Inno
installations. Add `--purge-indexes` to confirm the owned
local-data purge. The command returns a pending launch observation with `started`, original `operation_id`/`kind`/`delete_indexes`,
`process_id`, native `receipt`, plus `operation` (the exact retained private
request) and `recovery_program` (the verified runtime retained outside tracked
program files). The caller preserves those paths after failure and resumes
that original operation; it never reconstructs a new request to hide failure.
Native admission first binds the exact original canonical I4 snapshots before
the detached handoff. Windows Installer::Inno selects one signed uninstaller
whose actual EXE and finalized DAT match Core's private original-operation
handoff receipt. Missing legacy evidence or ambiguity refuses automation.
An unfinished historical portable journal or a historical portable current.json
refuses with portable_registration_retired (exit 7) before image verification
and names the file to back up.
Before `service uninstall` makes a folder, it checks every file of the approved
payload inventory and, for Inno, the uninstaller pair. A missing, changed or
unreadable file refuses with `uninstall_not_started`. If it stops the
installation check, the refusal has the class `installation_unverified` (exit
7) and keeps the code of the failed check, such as `installation_unverified`,
`signature_unverified` or `install_file_malformed`. The message names
the file, says that nothing was removed and gives all repair steps for the
platform at once. When a file cannot be read, the message instead asks to close
programs that use it, check that it can be read and try again. It still names
missing and changed files, and gives no repair or move steps.
The command then creates the private `airk-setup-<operation id>`
folder and holds it open. If the copy fails before the admission program
starts, or if that program answers `removal_not_started`, the command deletes
what it wrote there. It deletes a file only when its identity, size and SHA-256
are those of the file that it wrote, a folder only when its identity matches,
and the outer folder only when it is the held one and is empty. The answer of
the admission program counts only when `error.txt` was absent before that
program started. No folder listing selects a file to delete. Anything else, such
as an unknown, changed or replaced entry or a link, stays with the folder. On
Windows, so does a file or folder that has a data stream which AIRK did not
write, or whose streams cannot be read. Unix
deletes by name right after it checks the identity, so another process of the
same user has a moment to replace the file. The refusal and exit code stay the
same. A sentence after the refusal names a folder that stays and never says that
it can be deleted. Any other end of the admission program, and
everything after admission or on a continued removal, keeps the folder.
After a native managed removal handoff, AIRK starts
the retained CLI to
remove agent hooks from outside the installation and does not wait for it.
If that launch fails, the pending response includes `hooks.skipped`. For Inno,
the uninstaller owns hook removal after native completion. Native receipt
closure alone does not prove wrapper removal;
the wrapper owns its separate completion observation. On Linux and macOS, airkctl waits for the native removal and confirms its exact successful receipt. It writes and flushes the result before calling private setup cleanup with the durable original `operation-request.json`. The response names the request, runtime and receipt used for the operation. Their paths can be gone by the time airkctl returns after a successful purge. The purge message directs the user to cleanup notices. Cleanup can add a diagnostic to stderr and is allowed 30 seconds before airkctl returns the completed uninstall status. The cleanup process can finish separately if it needs more time.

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
- `service settings --login off` restarts AIRK once if the running instance
  refuses with `login_startup_in_use`. The restart stops only that instance
  and starts the program that passed the full check. The command then selects
  the instance that the start reports, compares it with the same record, and
  names it in every later request. A further replacement still ends the
  command with `service_instance_changed`.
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
| `mcp config`, `mcp connect` | Recorded, this client | Started. They need its address |
| `mcp status`, `mcp test` | Recorded, this client, then full | Reported. None starts it |
| `mcp disconnect` | None. It edits one client file | Not asked |
| `skills list --client`, `skills compare`, `skills install`, `skills update`, `skills remove` | Recorded, this client, then full. The receipts are in the state folder of the installation | Not asked |
| `service start`, `service stop`, `service restart` | Full | As each command defines |
| `service status`, `doctor`, `version` | Full | Reported |
| `service repair` | None before the review. A damaged installation does not pass one, and the review names what is wrong | Not asked. With `--installer`, setup stops and starts the service |
| `session` | Full | As each command defines |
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
answered their own first `Health`. An explicit endpoint selects only the
named service. If that service is absent, the command returns
`service_unavailable` (exit 3). `folder add` needs `--storage` with an
explicit endpoint.

Commands that can start the installed service first probe native health.
Only a missing service can start automatically, using the verified matching installation and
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
- A registry write that returns contention is `registry_busy`, exit 1
  (`refused`), with `retryable: true`. The reply has no read retry delay.
  `folder add` and `index refresh` report a busy request epoch and stop
  before preparing or submitting a change. The caller can try again.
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
- **Agent connection:** `mcp connect <client> --in <folder or group>` and
  `mcp disconnect <client>` change AIRK's own entry in one settings file of the
  client, after a review: `--preview` answers with the change and its
  `request_id`, and `--apply <request_id>` makes it. At a terminal without
  either, the command shows the change and asks. Otherwise it answers
  `review_required`. `mcp config <client>` prints the exact text and its place
  and changes nothing. The documents are `ClientReview`, `ClientResult` and
  `ClientConfig` of `airk_core::agent_clients::setup`; the codes are in the
  [settings contract](../../../airk-ipc/src/agent_clients/CONTRACT.md#reviewed-change-setup).
  `connect` and `config` start the service to learn its address. `disconnect`
  asks no service. An uncertain outcome has exit class 6, a malformed request
  2, and every other refusal 1.
- **Connection test:** `mcp test <client> [--project-folder <path>]` answers with
  the `ConnectionReport` of
  [the settings contract](../../../airk-ipc/src/agent_clients/CONTRACT.md#connection-test-check).
  It is a success only when all five stages passed. Otherwise the error has the
  code and the next step of the stage that ended the test, and `data` still has
  the complete report. The exit class is 3 when AIRK does not run, 4 for
  `service_incompatible` and 1 for every other stage. As text the report goes to
  stdout in every case. The command never starts the service. Why it is down
  comes from the unfinished setup of this user, the saved Stop and the last
  `service_started`, `service_stopped` or `service_failed` record of the log, in
  that order. Only `airksvc` reads the saved Stop: its private role
  `saved-service-state` opens the registry read-only.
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

## Fixtures

`service setup-receipt` is an offline observation of the receipt named by the
current verified I4 record's `installed_by.operation_id`. It accepts no arbitrary
receipt path and performs no start, setup, retry or mutation. Its generated I2
`SetupReceiptObservation` retains the full Core-decoded receipt. `successful`
requires a matching placing operation, a closed receipt without failure, and
ordered successful record/pointer publication followed by terminal completion.
Health or the presence of installed files cannot substitute for this proof.

The [native settings contract](../../../airk-ipc/src/agent_clients/CONTRACT.md) describes review, publication and refusal.

`fixtures/wire/airkctl_session_frames.json`, `fixtures/split/i2/exit_codes.json`,
`fixtures/split/i2/error_lines.json`, `fixtures/split/i2/version.json`.
The file `fixtures/split/agents/entry_remove_cases.json` pins the retained
`Entry` shape used by `mcp status`. The native settings tests cover approval,
the target file and concurrent edits.

The compatibility matrix and offline-operation fixtures land with their first
consumer.

## T0

```console
cargo test -p airkctl --lib contract
cargo test -p airkctl --lib cli::session::tests --locked
```


## Extracted portable launcher

The Trim package launcher supports `open`, `doctor` and `service stop`, and
the forms of `skills` that read only the catalog inside this `airk`: `list`
without `--client`, `show` and `guide`. `list --client`, `compare`, `install`,
`update` and `remove` are refused, because their records are in the state folder of an
installation.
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


## Agent setup output

The native AgentEndpoint reply carries Rust-owned project-relative manual
entries beside the runtime descriptor. They are outside the persisted
endpoint schema and its digest. The generated I2 and I3 contracts share
the Core types. `mcp config <client>` prints the exact configuration and
its target. `mcp status` still reports the native descriptor and findings.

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
The [settings contract](../../../airk-ipc/src/agent_clients/CONTRACT.md) governs
the edit. AIRK leaves a refused file untouched. Edited and foreign hooks follow the existing
preservation rules.

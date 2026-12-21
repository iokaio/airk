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

### Trim turn caller retirement

Native editor and terminal owner callers refuse agent Prepare, admission,
Send, turn reads, permission decisions and Stop before obtaining turn or
recording authority. The editor retains the owner channel for feedback and
project record disposition, with the existing protocol and close behavior.
The browser helper remains a separate caller. Legacy hook event callbacks
exit silently without reading stdin or contacting the service. Connect and
repair edit MCP entries. Hook installation and hook repair are refused.
The installer can still invoke hook removal using its existing command.

The Windows integration client built with both debug assertions and
`test-support` accepts `--test-browser-entry` before `open --page overview` or
`workbench --web`, with stdout attached to a pipe. A Workbench fixture may
pass `--project <id>` followed by `--service-runtime-dir <absolute-state-path>`.

Service start probes native Health once before launch. A read timeout during
that probe fails the start. After one detached launch, readiness shares a
90-second monotonic deadline and re-probes Health after a frame read timeout
only while the launch is alive and time remains. Each Health response has at
most 60 seconds within the original deadline. Incompatible identity, native
refusals and other transport failures retain their existing handling.

Service status carries the native Health observation unchanged. When Health includes `previous_exit`, text status also reports the previous instance, last retained log time, and any recorded PID and verified exit status. The owner-wide service logs carry the same diagnostic.
The explicit directory selects the target through the normal native control
path when the test client runs outside the installed pair. The helper retains
its normal registration and lifetime. Consumers keep the one-time launch URL
in memory and exclude it from diagnostics and receipts.

### Trim folder setup and diagnostics

`folder add PATH --name NAME` prints the native catalog setup draft. Watching
defaults to off. An explicit `--service-runtime-dir` requires `--storage`
or `--data-dir` for the preview. With an explicit runtime directory, preview
and approval request only that service, with no installation discovery or
automatic start. Implicit targets retain the installed admission policy.

`folder approve --draft-file FILE` applies the exact review from a bounded
regular file. If approval returns an unknown outcome, use `folder receipt
--draft-file FILE` with that review and runtime directory. Receipt observation
uses the draft's caller and request key without starting the service or
resubmitting. An absent receipt is an explicit null observation. A returned
receipt must match the reviewed request and its native digest. A mismatch
returns the existing error envelope with the native receipt for diagnosis.

`doctor` observes the selected service without starting it. With an explicit
runtime directory, it probes only that directory and reports installation
verification as unavailable. `doctor --index NAME` checks the lexical
publication and coverage of one selected index on the observed instance, or
reports why the observation is unavailable. Text presents service status and
the requested index status together. JSON uses the existing service status
document for `doctor` and the native scoped read envelope for `doctor --index
NAME`.

`index refresh --index NAME` submits the existing journaled indexing job
for one whole index. Initial admission uses the selected catalog namespace
and service instance. Recover uncertain submission using its original
journaled nonce. Use `jobs get ID` and `jobs cancel ID` with the returned
job ID. `search` and both `index status` formats use the scoped native read.
Text status preserves publication, freshness, coverage and omissions.

### Compound catalog CLI JSON

The compound catalog commands below changed their public stdout wire format
from multiple JSON lines to one JSON object. Each nested service reply keeps
its native status, schema and fields, including any continuation, receipt
or failure details. Text mode continues to emit replies as they arrive.

- `library setup --apply` emits `{"status":"catalog_index_setup","draft":…,"outcome":…}`
  when a draft reaches the apply step. `draft` is the full
  `catalog_index_setup_draft` response, including `request_digest`. `outcome`
  is the full apply response or `null` when no apply reply arrives. Failures
  before a draft is available keep the existing single-response or stderr
  error behavior. `library setup` without `--apply` and `library setup-apply`
  keep their standalone responses. `setup-apply --draft-file` accepts the
  combined object, the standalone review response or the bare draft.
- `library change`, `set-create`, `set-rename`, `set-delete`, `rename`,
  `retire` and `describe` with `--yes` emit
  `{"status":"catalog_change","steps":[…]}`. The array keeps the replies in
  order, including previews and apply replies. `set-create` takes at least one
  `--index` and sends one `create_group` with a whole-folder rule for every
  enabled source root of each index, so a refusal leaves no set behind.
  Preview-only output keeps its standalone shape.
- `library list --all` emits `{"status":"catalog_list","pages":[…]}`.
  The array keeps each full response in order, including any final native
  refusal. Listing one page without `--all` keeps its standalone shape.

These commands continue to report errors on stderr with the same exit
classes. If no reply was observed, stdout can be empty.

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

The one-shot CLI prints successful usage documents in their requested format.
A failed usage document keeps the original stdout behavior and includes the
complete `UsageReadFailed` response in the JSON error line's native field.
The CLI's process error code and the Admin HTTP envelope may differ. Both
retain the service result and its details.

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

`repair` reads the recorded installation and compares each payload file with the
inventory. That review changes nothing. Setup owns every repair:
`repair::start` authenticates the installer that the user named, copies it once
into a private folder, and starts that copy. The checks for each platform are in
[Review, approval and result](../../../../installers/CONTRACT.md#review-approval-and-result).
A refusal before the start is `repair_not_started`, or
`installer_digest_required` on Linux without `--sha256`; its `native` member
holds the review. A failure after the start is `repair_failed` and keeps the
private folder. When the installer exits 0 or 13 without a fresh result of this
format and release, the outcome class is unknown and no text of it is shown. On
Windows a later repair removes the private copies of finished ones. A portable copy has no repair.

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

Usage/Help pilot projections are retained in the Rust-emitted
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
after the first `Health` names it in `expected_instance`. A command that falls
back to a second route keeps the instance it bound first. `init` and `service
requests …` bind it before their first step. `doctor --index` reads the index
from the instance that its status report describes. If the service is replaced,
the command ends with `service_instance_changed`. It never binds a second
instance.

These full-check commands differ, each for its own reason:

- `service login`, `service record-error`, `service logs`, `service
  abandon-lifecycle`, `service prepare-registration` and `agents …` send at most
  one request, so they name no instance. `agents repair` and `agents remove` use
  one endpoint answer for the whole command.
- `service start` waits for a new instance, and `service restart` replaces one.
  The stop request of a restart names the old instance.
- `open`, `rotate` and `project` ask once for the service's loopback HTTP
  address. The rest goes over HTTP, which `expected_instance` does not cover.
- `workbench`, `case run`, `tools shell` and `session` outlive one instance. The
  browser form of `workbench` opens a page at the same HTTP address instead.

The compiler keeps the two checks apart. `Recorded` can send only `Health` and
converts to no `Verified`. Functions that start, change or remove an installation
take a `Verified` or a path from one. A `Verified` can become a `Recorded`: a
command that made the full check then binds the service in the same way. A
failure to read or match the record is a refusal, never a lighter check.

The service reports its own digest. The comparison is a consistency check beside
the endpoint's user check. It is not proof against another program running as the
same user. An ordinary read no longer notices that a file on disk was changed to
other content of the same size while the service runs. The next start, doctor,
status or setup still refuses it.

The table covers commands that use the installed service. "Started" means a full
check and then an automatic start. "Refused" means `service_unavailable`. "Not
sent" means that the command refuses its selectors first, so it makes no check
and sends nothing.

In the rows for evidence reads, the **scoped reads** are `search`, `find`,
`read-document`, `related`, `index status` and `trail`. The **other evidence
commands** are the rest of them, such as `code-facts`, `files` and `read`. They
take no `--index`, `--set` or `--workspace`.

| Command | Check | If the service is stopped |
|---|---|---|
| Scoped reads, other evidence commands and `help TOPIC` without a selector | Recorded | Started |
| Scoped reads, `help TOPIC`, `records read`, `records show` and `records trace` with `--index`, `--set` or `--workspace` | Recorded | Started |
| `citation open`, `citation verify`. They always name one index | Recorded | Started |
| Scoped reads, other evidence commands, `help TOPIC`, `records read`, `records show` and `records trace` with `--project`, alone or with `--index` | Recorded | Refused |
| `help TOPIC` with `--root` | Recorded | Refused |
| `search`, `find`, `read-document`, `related`, `index status`, other evidence commands and `help TOPIC` with `--service-project` | Recorded | Started |
| Scoped reads with only `--data-dir` or `--collection` | Recorded | Refused |
| Other evidence commands and `help TOPIC` with only `--data-dir` or `--collection` | Recorded | Started |
| `records read`, `records show` and `records trace` without `--index`, `--set`, `--workspace` or `--project`; `trail` with `--service-project` | None | Not sent |
| `--project` with `--set` or `--workspace`; `--service-project` with `--index`, `--set` or `--workspace`; `citation open` or `citation verify` with a project | None | Not sent |
| `records list` | Recorded | Refused |
| `records settings set`, `records settings disclosure`, `records owner` | Full. They control what AIRK records or discloses | Started |
| `settings apply` | Full. Its request can name a recording key | Refused |
| `settings show`, `settings permission`, `settings child-limit`, `settings tool`, `case show` | Recorded | Started |
| `settings project` | Recorded | Started. Refused with `--project` |
| `tools list`, `tools help` | Recorded | Started |
| `tools call` with `--index`, `--set` or `--workspace`, and of `list_scopes` | Recorded | Started. Not sent with a project |
| `tools call` of `read_work` or `trail_query` with `--project` | Recorded | Refused |
| `tools call` of `read_work` or `trail_query` without `--project` or with `--service-project`, when no index, set or workspace is named | None | Not sent |
| `tools call` of any other tool | Recorded | Started. The running service can still refuse the folder or project |
| `index`, `inspect`, `progress`, `jobs …`, `configure`, `usage …`, `scope resolve` | Recorded | Started |
| `index refresh` | Recorded | Refused |
| `index pause`, `index resume`, `index watch` | Recorded | Refused. Started with `--service-project` |
| `projects`, `folders`, `service inventory`, `service purge-plan`, `service purge` | Recorded, and this `airk` must be the recorded client | Started |
| `library setup`, `folder add` that use the installation's default storage | Full. One check supplies both the data folder and the service | Started |
| `library setup --data-dir`, `folder add` with `--storage` or `--data-dir`, `folder approve`, the other `library …` commands | Recorded, and this `airk` must be the recorded client | Started |
| `folder receipt`, `admin url`, `scope select`, `scope default`, `scope defaults` | Recorded, and this `airk` must be the recorded client | Refused |
| `service health` | Recorded | Refused |
| `service rpc` | Full, for every method. A raw request can stop the service or register a project | Reported as `service_unavailable` on standard output |
| `service start`, `service stop`, `service restart`, `service shutdown`, `service uninstall`, `service abandon-lifecycle`, `service login`, `service record-error`, `service setup-receipt` | Full | As each command defines |
| `service status`, `service logs`, `doctor`, `version` | Full | Reported |
| `init` | Full | Started |
| `service requests …`, `service prepare-registration` | Full | Refused |
| `service register`, `service prepare-configuration`, `service prepare-storage` | None. They require `--runtime-dir`, an explicit endpoint | Refused |
| `open`, `rotate`, `project` | Full | Refused |
| `workbench`, `case run`, `tools shell`, `session` | Full | As each command defines |
| `agents …` | Full. These commands write or check client configuration that names the installed `airk` | As each command defines |
| `citation snapshot` | None. It reads one local source file and compares its hash | Not applicable |
| `feedback`, `hook`, `result export`, `agents hooks remove-all`, parser help, `--version` | None. They do not look for the installed service | Not applicable |

A damaged installation gives `installation_unverified` (exit 7), or the failed
check's own code. Commands that resolve only a control folder report it as
`installation_not_found`. They include the evidence reads, `settings …`,
`records …`, `service health` and `service shutdown`. No request is sent in
either case.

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
checks apply, and the command does not bind an instance at the start. Commands
keep the fences they already had. `service rpc`, `service shutdown`, `service
stop`, `service restart`, `doctor`, catalog reads and `index refresh` name the
instance that answered their own first `Health`. `service register` and `service
requests …` send their steps to the named endpoint without one. Starting a service still needs the full
check. So does borrowing the installation's data folder when the command names
neither a project nor a data folder. If that check fails, the command asks for
`--data-dir` and sends nothing.

Online commands share one admission gate after their existing target/input
resolution: probe native health; only a missing service can start automatically,
using the verified matching installation and `StartMode::Automatic`. Saved Stop,
pair mismatch, native refusal and uncertain transport errors are preserved.
Tools/catalog/open/window reads, library, folders, projects and storage reads
use this gate, as do the existing project evidence/control paths. Admission
does not renew a window lease, change a selection, replay a mutation or reset a
request deadline.

`version`, parser help, `service status`, `service health`, `service shutdown`,
explicit lifecycle actions, login-startup operations, setup-receipt observation
and offline diagnostics remain outside automatic admission. Explicit Start or
Restart keeps its existing intentional lifecycle owner. Root selected-index
`status` remains an online evidence read. Pure target resolution remains usable
by nonstarting observations; online helpers never replace its ownership or
explicit runtime-directory rules.

Implicit CLI, standalone Workbench and editor evidence reads first check the
most specific stored workspace default that covers the canonical folder.
A matching stored default uses the native Open admission, as an explicit
`--workspace` does. Open admission may select indexes outside the folder
and applies even when several indexes cover the folder.

Without a stored default the read counts live indexes with an enabled
source root containing the canonical folder. For a unique index, the folder
selects that index and the memberships whose scope covers the folder. The
revision-fenced window reads the configured scope of those memberships. A
read from `api/feature` under an `api` subtree membership can return other
files under `api`. The inferred read returns the canonical combined window
body, with the selected index as its only member.

`airk --root <folder> scope resolve --output json` serves the default route
to the editor session. A stored default returns `workspace` and `default`.
The editor passes `workspace` to the native Open admission. An inferred
route returns `selection` at the observed catalog revision, `index_name`
and `index_root`. The editor submits that selection through its existing
`scope_select` frame. Resolution writes no default and grants no lease.
The combined Session Map retains the original member map document and
records its exact publication in the vector.

With no stored default, zero or several covering indexes or a unique index
without a covering membership returns `scoped_read_unavailable`. For ambiguity, the CLI error
line's `native.covering_indexes` diagnostic holds every covering index in
catalog order as an object with `id` and `name`. If the names and IDs exceed
the message budget, the message points to `--output json` for the complete list.

MCP workspace reads require a stored default or another explicit scope under
the native open-read contract. Requiring that selection prevents a client's
current folder from automatically authorizing agent reads.

Under an existing multi-index window grant, `files` without a cursor lists
the first page of each admitted member through the combined handler. The
CLI omits the cursor for this first page. An explicit null cursor is
invalid, and an origin-bound command such as `info <path>` still requires
one originating index from a multi-index grant.

The implicit route applies to the native evidence tools listed in
`airk_core::tool_names::allows_implicit_cli_catalog` and standalone Workbench
evidence commands. Project-specific controls and record lists require a
project. Explicit selectors and existing window grants retain their own
admission rules. Services without a catalog retain legacy registration
resolution for the evidence shorthands. Registration-specific reads such as
Usage identify a missing registration and name the explicit selector. Release
Help and the service's browser bookmark are available without a project.

The `test-support` feature exposes only a Rust-scoped installation-discovery
fixture. Its factory is thread-local and restored by RAII, including nested
panic unwinds; normal discovery remains unchanged and there is no environment,
command-line or wire override. In-process CLI fixtures explicitly capture a
NoInstallation witness into their worker when testing missing-service refusal,
so a user's real installed pair cannot change those fixture preconditions.

The `online_admission` unit regressions cover running/exited/stopped/mismatch
outcomes, an independent parser-accepted command-family/override roster and
window authority preservation. These injected controls do not establish a real
installed-process startup journey; that qualification uses the matched pair.

- **Exit classes** (`ExitClass`): codes 0–8 — success, refused, usage,
  service_missing, incompatible_pair, unsupported_capability, outcome_unknown,
  installation_unverified, internal. The numeric codes are part of the contract.
- **Error line** (`ErrorLine`): the last stderr line under `--output json`,
  `{"airkctl_error":1,"class","code","retryable","retry_after_ms"?,"message","native"?}`;
  message ≤ 4,096 characters; `deny_unknown_fields`; `validate()` rejects
  another line version, non-snake-case codes and the success class.
- A registry list, status or draft read that meets contention reports
  `registry_busy` as `refused` with `retryable: true` and 100 ms retry guidance.
  Retry with the original read inputs.
- An accepted registry mutation whose reply is unavailable reports
  `registry_response_unknown_retry_with_key` as `outcome_unknown` (exit 6).
  The error retains the complete native reply and sets `retryable: false`.
  For journaled jobs, the message gives the original saved nonce and the
  explicit `service requests retry` command, including when the pending job
  is the inspection that precedes configuration. After the inspection is
  accepted, configuration commands wait on that exact Job when a typed
  `registry_busy` reply supplies a delay, under the original 90-second
  inspection deadline. If it does not settle in time, the command reports
  `service_request_outcome_unknown` (exit 6) and names the inspection and
  `airk jobs get` command. It has yet to submit the setting change. After the
  inspection finishes, the operator can run the original command again.
  For unjournaled native
  changes, the message points to an observation on the original target.
  Watch, pause and resume use `index watch status` or `index status` with
  the same scope. Job retry and cancellation use `jobs get` with the
  original job ID. Registration uses `projects`, and service lifecycle
  actions use `service status` with the same control directory. The client
  runs these checks only when explicitly invoked.
- **Version document** (`VersionDocument`, schema `airkctl-version/1`): local
  only, never contacts the service. Readers ignore unknown fields.
  `capabilities` lists only served operations of this exact pair.
- **Exact agent-entry removal input:** the existing
  native agent-config `Entry` is the I2 schema root for a repeatable
  `agents remove --entry <JSON>` argument. Its camel-case report representation
  stays unchanged. Unknown fields, missing identity fields/status, unknown enums
  and noncanonical connection IDs are refused. The explicit `status: null`
  observation remains valid. Native custom keys and container paths are carried
  unchanged, including custom keys recognized through a legacy AIRK credential
  marker (U110) or a verified launcher.
  The contract landed before the handler. The served handler advertises
  `agents-entry-remove/1`; consumers require it from the verified CLI.
- **Agent connect (U110):** `agents connect --client <claude|codex|vscode>
  [--project <folder> | --user] [--server-key <airk…>]` writes an entry naming
  only the live loopback endpoint URL and `X-AIRK-Response-Mode: terse`, and
  prints `{"schema":1,"client","scope","file","serverKey","url","changed"}`.
  It enrolls no connection: `--connection-id` and `--selection-file` are
  refused, `--open` is accepted and is the default. `agents repair` rewrites
  entries that name another endpoint or carry legacy credential fields to the
  URL-only form and ignores `--connection-id`. Its actions and `agents remove`
  actions keep their existing fields, `connectionId` included (the id a legacy
  credential field names, else null).
- **Exact Workbench scope:** `scope select --namespace <id> --revision <n>
  --set <prj_id>… [--index <idx_id>…]` opens a one-shot W4 window, grants
  the exact index roster and reports the native scope identity, revision
  and expiry. With no `--index`, it reads the selected sets' readable
  memberships at the supplied catalog revision and sends their union to W4.
  A stale catalog observation returns `catalog_revision_changed`. Refresh
  the library and review the scope again. With `--tool <name>` and optional
  `--args` or `--args-file`,
  the same invocation reads through M3 under that grant. JSON carries
  the complete native tool envelope. The invocation closes its window
  after success or refusal and retains no default. A framed session
  remains the entry point for successive reads under a held window.
- **Records list:** `airk records list --set <id|name>` resolves one set and
  its current members at the same catalog revision. The equivalent
  `--project <id>` can accompany `--set` when both name the same project.
  Explicit `--index` values can narrow that project's membership. The
  one-shot command uses the canonical project Records list and its cursor
  can continue under an equal scope. I2 uses the live Window grant. The editor
  sends the saved `read_work` argument object unchanged and uses the native
  response mode set by the session. A refusal displays its code and recovery
  guidance as soon as the response arrives. The command completes while the
  notification remains open.
- **Workspace defaults (U110):** `scope default --workspace <absolute folder>…
  [--index <id|name>]… [--set <id|name>]…` stores the default scope of each
  folder in the service (no selector clears it); `scope defaults` lists them.
  In the editor, explicit Search scope Apply and Clear own these writes.
  Applying a search draft or recommendation uses a transient Window grant.
  The next independent search resumes the regular window scope.
  Both print `{"schema":1,"entries":[{"folder","index_ids","index_set_ids",
  "applied_unix_ms"}]}` with every stored default. The documents are not
  schema roots of the generated I2 schema.
- **Session protocol 2** (`SessionRequest`/`SessionResponse`/`SessionEventFrame`):
  4-byte big-endian length then JSON (the shared codec). Replies keep the
  protocol 1 `{id, outcome}` shape; events are `{event:{kind,…}}`. Budgets are
  the `MAX_*` constants. Cursors are scoped to one service incarnation and one
  window. No frame carries a token, grant, lease or launch code. Decision 20
  retired A1. The former `admin_launch_code` method receives
  `session_invalid_request` on a frame with a valid request ID, before the
  session forwards any request on the pipe.

### Combined agent-code results

A window-scoped Invoke carries the complete canonical combined Find or
Related envelope in its ordinary stdout. The I2 schema exports Core's
`AgentEvidence` result type for consumers. The session does not rebind its
read authority when an editor changes its active file.
[Combined agent evidence](../../../airk-core/src/combined_reads/CONTRACT.md#workbench-agent-code-evidence)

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

### Client picker read

`airk workbench clients` returns
`{schema:"airk.workbench.clients/1",clients:[...]}` as one JSON line.
Each row has `adapter_id`, `adapter_version`, `destination`, nullable
`executable`, `available`, `edit_modes`, nullable `status_label`,
`write_root_enforced`, `children_available` and `billing`. The mode values use the
existing edit-mode enum. The read launches no adapter. Availability refers
to the installed route and qualifying modes. Send still verifies the
participant and effective mode. Unavailable clients have an empty edit mode
list and their status label gives the reason or an alternative. An intended
write folder stays advisory when enforcement is unverified.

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
the OS handler. The editor receives no proof or credential. An installation-wide
open without a page goes to Overview. An explicit page takes precedence. In text mode
`airk open` prints the clean bookmark after opening it and includes it in
desktop refusals. The clean bookmark carries the same page and optional
prefill or selected index as `airk admin url`. The cookie and
clean bookmark redirect follow the
[Admin plane contract](../../../airk-https/src/admin_plane/CONTRACT.md).

## Invariants

- Extension consumers observe every session child retirement/replacement as a
  single `session_lost` boundary. Subscription callbacks are fenced to that
  generation. Late old-child callbacks cannot suppress a replacement subscription.
- Ordinary Workbench project reads use the active W4 window authority before
  the project fallback. Explicit named and reviewed session selections retain
  precedence. The legacy sidebar displays the effective read scope beside the
  composer. Legacy reads send the original W4 identity via the private
  --require-window-grant argument. A Q4 reselect preserves that identity
  for the same indexes and sets. An explicit replacement, release or new
  window ends the old binding. Reviewed operations can still require an
  exact selector and revision through --require-window-scope. The history
  project selects saved sessions. The sidebar labels an out-of-date grant
  and checks active-file coverage against the canonical source roots and
  membership paths at the grant's observed revision. An inconclusive
  file check stays eligible for a later observation. Client and status
  identity include the workspace path and its default's identity.
- Contract values change only with a reviewed fixture change. Expectations in
  the fixtures are written independently of this code.
- Window-plane frames (`scope_select`, `scope_release`) follow
  `fixtures/split/i1/window_plane.json`. A service
  refusal of one is `refused {code, retryable}`, distinct from session-level
  `failed`. The window lease never appears in a session frame.
- Native scope mutations share one session-local gate: explicit W4/W4b and
  the one automatic W4 reselection cannot pass one another. Committed scope
  and generation live in shared state and publish immediately after native
  success, before the completion event; failed/cancelled reply delivery never
  rolls back a completed native mutation. A failed selection preserves the
  last successful scope. Completion effects cannot restore an older scope.
- Lock order is mutation gate then short scope-state lock. Catalog lookup,
  ordinary reads and automatic retry never hold the mutation gate. Automatic
  reselection observes the catalog outside that gate, then checks its captured
  plane epoch and committed generation under the gate before sending W4.
  A retry checks its committed generation before execution and before accepting
  its output; if superseded it returns the original refusal. This does not
  change the initial read's live-window routing contract.
- Restart/plane reset advances the epoch and clears shared scope without
  waiting for a native mutation call; an old-plane completion cannot publish
  state into the new plane. Session close advances the scope generation,
  clears scope and closes further scope mutation/commit without changing the
  ordinary invocation drain/exit rules. The scope-state lock never spans
  native calls. A poisoned mutation gate admits no further scope mutation.
- The session `control` relay forwards exactly the operation-table rows
  (`fixtures/split/i3/admin_operations.json`) that list the `session`
  surface (contracts §3.8, U103); others are `session_command_refused`.
- `airk` depends only on `airk-core`, `airk-process` and `airk-ipc` (U27).
- Exact-entry removal requires `agents-entry-remove/1` from the
  verified CLI. It conflicts with `--connection-id`, refuses missing, duplicate,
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
added once by the caller, never on retry, scope reselection or native dispatch.
The historical `airkctl_session_frames.json` keeps its literal 120000 ms control;
`fixtures/split/i2/transport_budget.json` records the new native-observed
125000 accepted / 125001 refused boundaries for both methods.
Its original request ID, native monotonic expiry and cancellation state survive
actor/worker queues and the one already permitted predispatch scope reselection.
The internal Io/command seam carries that parent only into actual canonical
ToolsCall reads through Core's optional ReadAttemptBudget; it does not rewrite
caller argument JSON or manufacture a new allowance after selection.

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

`agents endpoint` retains the checked endpoint fields and adds `manual`, three
Rust-owned project-relative `AgentManualEntry` values. This presentation field
is outside the persisted endpoint descriptor, its schema and its digest.
`agents manual --client <claude|codex|vscode> [--project <folder>] [--user]
[--server-key <airk…>]` returns one entry naming the exact resolved target;
it is read-only and valid through the ordinary session command path.
`AgentManualEntry` and `AgentConfigRefusal` are generated I2 schema roots,
shared directly from Core with I3. Connect success adds `manual`; failures keep
the existing error class/code and expose typed recovery details as described in
the agent-config contract. Full original native errors remain available.

The verified CLI advertises `agents-manual/1` only when the read-only manual
command and typed connect recovery projection are served. Older clients can
ignore the additive field; consumers can report unavailable support without
attempting an unrecognized command.

`library list` takes `--limit`, `--max-bytes` and `--revision` for a pinned catalog page. An explicit `--after` defaults to the revision in the supplied native cursor. `--all` preserves the original filters and budgets and pins later pages to the first accepted revision. Each line contains the full native response.

`library set-create --index` parses every supplied index identity and refuses
duplicates before automatic service admission. Invalid local selectors never
probe or start a service; valid selectors keep the original admission and
reviewed catalog mutation path. The command reads the enabled source roots of
each index, then previews and applies one `create_group`. The set and its rules
are written in one transaction, or nothing is written. CLI parser/output fixtures
use thread-local missing-installation discovery; separate installation/admission
regressions retain exact pair/signature and refused-start checks.

U110 `agents connect --selection-file` without a connection identity is also a
retired-source refusal. It is checked before installation discovery, target
resolution or service admission, and never falls through to URL-only editing.
Existing connection/selection combinations keep their explicit retired-source
refusal; modern `connect` omits both flags.


## Native device management

`arbiter status` dispatches Core StatusDevice and returns Status/3 with
configuration/5, the actual selected execution and device selection facts.
Configure files carry the complete ConfigureDevice request with explicit stage,
revision, device policy, precision and index enrollments. The CLI refuses
unknown values before dispatch.

Provision, Cancel, Remove and Recover use the current device operations. The
shared Core schema and semantic cases define the full native responses. The CLI
preserves their fields and original failure and deadline semantics.

## Workbench search and find-code streams

Text output writes the evidence body as JSON on stdout. JSON output writes the
full response envelope on stdout. Passage Search and Find Code preserve the
native result order.

## Invoke deadline

Invoke and AdminCall use the 125,000 ms transport ceiling. The VS Code
session client applies the same limit. The native operation can narrow
the original read deadline.

## Connection commands removed (23 November 2026, local trust plan B, change-log entry 68)

`agents info`, `credential`, `revoke`, `verify`, `launch` and `default`,
`agents list --connection-id`, and `tools list|help|call --connection` are
removed. A removed subcommand answers the typed `not_yet_served` refusal
(exit 5) as any unknown command does; a removed argument of a served command
is a usage error (exit 2). Neither reaches the service
(`cli::tests::open_agent_arguments_are_checked_before_the_service`).
`docs/cli-reference.md` and `airk-mcp`'s `help/cli_commands.json` are
regenerated from the parser.

## Proposal: Workbench CLI parity and terminal owner (decision 18)

**Proposed for review.** This section describes additions for
`airk workbench` and its browser/VS Code counterparts. Decision 19 names the
two shipped executables. The only public CLI is `airk`, and `airksvc` owns
the resident service and short-lived native roles. The first renamed
release drops the installed `airk` name. [Binary decision](../../../../docs/campaigns/workbench-v2/cli-parity.md#binary-names-and-executables-decision-19)

Capability strings, route selectors and frame sketches below are proposed. The Workbench host,
1E events, service handlers and generated consumer types must agree before
advertisement. [CLI action map and journeys](../../../../docs/campaigns/workbench-v2/cli-parity.md)

### Terminal owner and preview

The Windows `terminal_console` binding and preview flow use the
implemented [owner frames](#owner-frames) and
[prepare and claim sequence](#prepare-claim-and-send). The remaining
terminal client and service operations below describe proposed behavior.

Candidate owner-channel additions are below. They use the existing
`{id,request:{method:{...}}}` / `{id,outcome:{status:...}}` envelope and
inherit strict decoding and exact active-owner verification.

| Proposed request | Proposed outcome and authority |
| --- | --- |
| `capabilities {conversation_id?}` | `capabilities {clients,scope?}` reports host-verified routes and actual mode/relay/confinement, executable, adapter build, destination, billing or unknown, child destination availability, and capability gaps. A supplied conversation ID needs admitted scope. Observation does not acquire or extend authority. |
| `children {conversation_id,click_id}` | `children {children}` for the exact live owner, using existing child snapshots. |
| `child_read {conversation_id,click_id,child_id,cursor?,deadline_ms?}` | `child_read {child,events,next_cursor,gap}` for the exact live owner. An absent deadline reads immediately. A present deadline gives one bounded observation wait under the existing 1–125,000 ms envelope. Cursor scope includes owner, parent and child and remains readable only through this owner route. Deliver only owner-authorized child output and observations. |

The CLI uses existing `send`, `read`, `decide_permission`, `stop`,
`renew_owner` and `close_owner`. Use the 1E stream for scoped live delivery
and the existing owner read for replay and gaps. The human host channel
uses existing child Stop. Direct child start and messages retain
`workbench-agent/1`, with exclusive coordinator peer admission. A human
can draft a parent instruction to send on a separately approved turn.
The child control ABI, refusal output, and lack of permission-answer
authority stay as specified above.

Browser, VS Code and terminal run one Core transition for each draft edit.
Each composer keeps only its current draft snapshot in local memory,
including the state needed for Undo. Preview calls Core `freeze_turn`.
Preserve its immutable `airk.workbench.turn-result/1` with private local
omissions for review. Explicit Save calls the owning 1D record operation.

At Send, the native issuer consumes one private
`airk.workbench.admission-claim/1` before releasing it to the host.
`owner_generation` equals the submitting `hello.owner_id`. The private
handoff binds the human-confirmed conversation, click, complete preview,
current native scope and verified route. The existing framed `send`
submits the matching turn. The host checks the full binding before the
admission receipt and fence. A changed request or route requires a new
preview and human confirmation. The attachment digest retains its 1B
inputs. A missing, spent or mismatched claim refuses with
`workbench_packet_binding_mismatch`.

A preview file and redirected stdin are data inputs. A PID, same-user SID,
W1 lease or W4 lease cannot substitute for the claim. Keep the claim and its
locator off stdout, NDJSON, CLI arguments, logs, vendor input and public
projections. If the host is lost after consumption, the issuer never
reissues the consumed claim. Report outcome unknown when there is no
receipt. A replacement owner may reopen recorded state under 1D. A new
dispatch needs a newly confirmed click and its own claim after settlement.
Reconnect cannot replay Send or acquire a different owner's permission or
process handles.

### Project diagnostic logs

`airk service logs --project-binding <binding>` uses the live native
project log read. It requires the one-shot local owner, returns its full JSON
page, and has no local-ring fallback. Existing unscoped and retained exports
have their previous routes. Decision 32 moves the command to the top level
when the binary rename lands. Its native operation and request are unchanged.

An I2 AdminCall for `logs.project_recent` uses the native Admin slot's grant.
Relay and Invoke do not substitute for that grant. A native Retry refusal
retains its positive delay in the existing ErrorLine and retains the exact
native response. The I2 Admin bridge preserves the same success or refusal
envelope as HTTP.

### Workbench service operations and CLI output

Reuse existing `Invoke` scope reads and `AdminCall` registered operations.
For Workbench-specific canonical service operations needing a typed I2
projection, propose `workbench-service/1` in session protocol 2. The
browser invokes equivalent authenticated I3 operations. Private
owner-channel control and the tokenless MCP projection retain their
separate authority. A one-shot CLI follows the same admission and
canonical service operation as an I2 client. It carries no browser
credential and creates no implicit owner bind.

| Proposed protocol-2 shape | Admission and outcome |
| --- | --- |
| `WorkCall {operation,body,deadline_ms}` | Closed Rust operation enum with body decoded as that operation's owning type. Bind the verified service incarnation and admitted selection or authenticated management scope at receipt. Return the owning typed result or refusal in the protocol-2 outcome. Reject unserved operations before effects. |
| `WorkRead {request_id}`, `WorkCancel {request_id}` | Proposed only for operations needing an existing bounded chunk/recovery procedure. Refer to the original request on this I2 session. Preserve its authority and deadline and use its native continuation or cancellation semantics. A protocol request ID never substitutes for a record ID, scoped service cursor or native mutation key. |

Route families and owners are below. These labels reserve no new schema
or capability on their own.

| Proposed selectors | Canonical owner / dependency |
| --- | --- |
| `turn_preview` | 1B and Phase 2 composer project the result of Core `freeze_turn`. The host binds native origin and delivery scope through 1A and 1C. Draft edits share the Core transition and have no I2 service frame. |
| `conversation_*`, `record_save`, `record_list` | 1D and Phase 2/3 records. Use existing Core record/conversation types and canonical record/disposition operations. The service owns scope, revision, capture and idempotent persistence. |
| `read_work`, `trail_query` | 1D records packet supplies the admitted read operations, complete authorized result, native continuations and witness availability. 1E supplies events through its existing scoped stream plans. Conversation prose is private, even with the MCP full-text setting on. |
| `record_policy_*`, `record_remove_*`, `transfer_*`, `saved_query_*` | Phase 4 owners supply reviewed read/preview/apply contracts, transfer manifest and saved-query ownership. Use existing Admin registration where it serves the exact native operation. |

With `--output json`, a one-shot success emits the full
typed result as UTF-8 JSON on stdout. A foreground streaming command emits
bounded NDJSON with the typed snapshots, events, cursors, gaps and final
outcome in observation order. Prompts, terminal controls and progress
rendering stay out of JSON stdout. Error delivery uses the existing exit
classes and `ErrorLine`, preserving the owning native/host code,
retryability, retry details and available outcome evidence. The existing
`workbench-agent/1` coordinator response is exempt from the human CLI
projection. Private stdout is an authorized local result sink. Shared
diagnostics and public projections exclude private bodies and choices.
Output loss never recreates an effect or proves settlement. Unknown
delivery uses the original observed state, receipt or recovery handle.

Keep protocol-2, existing lifecycle and coordinator shapes for unchanged
callers. Expose implemented capabilities only on verified pairs. Add
strict parser, refusal, Unicode and byte fixtures and transport semantic
cases from the Rust owners. Generate the I2 consumer types from those
owners. Keep sample expectations independent of implementation catalogs.
This proposal leaves 1B digest serialization and 1D persisted formats at
their owning contracts.

### Open questions for the owning packets

- **1C / admission handoff.** Which native launcher/UI proof protects a
  terminal owner on each supported host, including against code running
  within the live agent's user account? Settle how a controlling terminal
  may supply confirmation when stdin is redirected. Use only qualified
  channels and retain an unavailable outcome elsewhere.
- **1C / 1E.** Select the private claim transport and issuer correlation
  for the verified terminal owner. Confirm which event shapes expose
  routes, available child output, scoped replay and bounded waits. Where
  a UI offers a human child request during an active turn, settle its
  shared authority and receipt before exposing it through either entry
  point.
- **1D / 1E / native reads.** Select exact operation IDs and the existing
  Admin/Invoke projections that can be reused. Settle the private
  conversation/snapshot lookup, mutation keys and lost-result discovery,
  large transfer/chunk bounds, and public `read_work`/trail allowlists.
  Define applicable typed refusal codes at their canonical operations.

Linux and macOS broker the same Workbench owner frames over an inherited
private Unix socket. The host verifies that both streams identify its
live native launcher before reading owner frames.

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

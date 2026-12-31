# Native service control runtime

Owner: `airk-service::service_runtime`. The runtime admits same-user I1 control
connections and dispatches them to their native owning components. The I1
request/response formats remain owned by `airk-ipc` and Core; this contract
records the service lifetime obligations at the connection delivery boundary.

## Native startup diagnostics

Debug runs with `AIRK_PROCESS_DIAGNOSTICS` record elapsed time from the
service-start record through catalog attachment, metadata Ready and listener
bind. Ready still follows the exact predecessor drain and the restoration
of durable fences. The native administrative read diagnostic identifies
admission or the producer boundary before the client receives its existing
rebind response. It reports fixed reason codes without request payloads.

Ordinary foreground startup returns the retired catalog admission refusal
before opening a service endpoint. The user must perform fresh setup and
rebuild every index.

## Native administrative read refusal

If administrative admission determines that the requested binding has no
current service registration, the first native read returns
`scoped_read_unavailable`. The registry owner makes that determination before
requesting a worker grant. A client treats this scoped refusal as final for
the request. Recoverable admission and channel failures use
`native_administrative_connection_rebind`. The wait for a resident place
uses at most half of the control reply budget, leaving time to attach to
the worker, read and answer. Closing the control pipe during setup ends the
wait and releases the request for a place. A read already sent to a worker
settles through the normal delivery path.

## Exact set selection

W4 validates a nonempty roster of exact index IDs at the requested
namespace and catalog revision. Set-only pickers gather the readable
members from revision-bound catalog pages before submitting the grant.
A page or detail for a stale revision returns retryable
`catalog_revision_changed`. A new lookup can be tried again. A page holding the old selection asks its
reader to reload the folder list before trying again. The client keeps the
reviewed revision through grant admission. A group member lists its rules, each
with its review reason. A set with a rule that needs review refuses with
`group_review_required`. Repository and exclusion rules apply in every read:
the member's session holds the group's compiled arms and saved exclusions. A
paginated scope walk retains its namespace and revision and advances its continuation. Public MCP and Open CLI reads
resolve named sets at native read admission under Decision 89.

## Reviews of an older catalog

A review or an apply names the revision of the whole catalog. When the catalog
has moved on, `catalog.preview`, `catalog.source_draft`,
`catalog.index_setup_draft` and `catalog.apply` all refuse with
`catalog_revision_changed`, and nothing changes. `catalog_preparation_rejected`
stays for a review that the current catalog refuses. A first apply of an older
revision is refused before any native work, so it never reports an unknown
outcome. A saved receipt or fence, or a close that the service still holds,
keeps its own replay and recovery. The Management pages read the item of the
review again after this code only (decision 155).

`fixtures/split/i3/stale_review_answers.json` holds the answers.
`catalog_management/stale_reviews.rs` in the `airk-cli` tests compares it with a
running service, and `managementOtherProject.dom.test.mjs` refuses with it.

## Window read lifetime

A read admitted under W4 holds its original Window through response delivery.
The service tracks concurrent requests separately on the Window clock. Each
hold ends at completion, cancellation or the original deadline. The last
completion starts the next 30-second idle interval. A worker that settles
late cannot extend it. The owner checks the original lease and grant generation
at delivery. Close, release, regrant, restart and source-policy fences can
refuse the original evidence while the Window is held. Client W2 renewal runs
independently of outstanding calls. [Window contract](../../../../docs/split/contracts.md#25-window-plane-session-identity-and-scope-grants-c3)

## Open Help reads

Loopback Help with no explicit index, index-set or workspace selector reads
the release catalog without resolving connection defaults. Explicit Help scopes
use the same catalog resolution and revision-bound admission as CLI open reads.
The reply remains release guidance after admission.

## Scoped watch discovery

The scoped index discovery owner handles opt-in watch reads for a single index
as well as a multi-index selection. On the indexes view, an absent or false
flag keeps the original single-index route. A malformed flag or a flag on
another view reaches the same closed decoder on each transport and returns
`invalid_input` before query submission.

## Project node search

The existing search request carries optional `exact_path` and `source_root_id`
selectors through the CLI, editor I2 and native dispatch. The
five public MCP tools continue to refuse passage search with `UNKNOWN_TOOL`.
A node identifies one originating index in the current selection. A present
selector must be a nonblank string. Malformed selectors return `invalid_input`
before query submission, including on a multi-index selection. The service
retains its admission and delivery fences for the selection. The kernel
binds both selectors to the same authorized publication. A foreign selector
returns `scoped_read_unavailable`. Coverage and truncation keep the ordinary
search contract. [Decision 61](../../../../docs/campaigns/workbench-v2/decisions.md)

## Retired agent methods

The control methods `AgentHook`, `AgentHookReceipt`, `AgentHookCapabilities`,
`AgentHookPromptContext`, `AgentSessions`, `WorkbenchPermissionApply` and
`WorkbenchRecordDisclosure` are deleted (Trim T03c). A frame that names one is an
unknown variant and is refused at decoding, before dispatch. The protocol version
stays 3. The service has no recording listener and stores no observation of an
agent.

## Setup exclusion at startup

Every foreground, detached, login and OS-manager entry converges on the same
startup gate before opening control state. For an installed or active setup
control root, normal startup holds the native installation lock through the
ready control listener. An admitted/prepared owner refuses startup regardless
of expiry. The exact fully published candidate may start under its completing
setup owner's lock only when the bound operation requested start, the live
I4 pair/root IDs and native image/signatures match. Other development control
roots retain their independent lifecycle. This adds no lifecycle record fields.

## Extracted service startup

The package launcher selects the exact CLI and service beneath its archive
root. The detached portable role verifies the same C7 metadata, payload
inventory, images, and platform signature or integrity policy before it
consumes a single-use start request in the package's private control directory.
It checks the verified managed endpoint for another running AIRK and reports
where to stop it. The probe reads installation metadata and requests Health.
The extracted resident uses its own control, data, cache and logs and enters
the native catalog Genesis and lifecycle path. The package control directory's
normal single-instance lease serializes competing starts of that copy.

Folder browsing, storage inventory and both phases of a storage purge resolve
the same resident locations. An extracted service uses the verified package's
locations and requires its own control folder. Other residents use the managed
install record only when its state folder matches the resident's control folder.
A storage purge requires the current plan digest. Only closed logs in the
resident's log ring and cache contents can be purged. Cache purge refuses overlap
with a protected location except when the program folder contains the verified
portable resident's own unredirected cache. This exception does not permit the
cache to contain another location. Managed locations remain fully disjoint for
cache purge. Portable index setup and moves remain scoped to that copy's private
data folder.

## Windows I4 process tests

An explicit `--fixture-i4-root` argument on a Windows debug
`test-i4-fixture` build selects a fresh owner-private fixture before the
normal setup gate runs. Admission canonicalizes the candidate and native I4
roots and refuses overlap before reading the fixture records. It refuses
redirected fixture roots and checks the control directory and executable
paths against the disposable layout before publishing the process-wide root.
The I4 resolver uses that root, and native LocalAppData discovery fails
closed after selection. The service pins the validated canonical pointer and
record for its lifetime. Startup, recording and subsequent storage reads
use the same I4 metadata and normal control transports. With `test-support`,
the foreground role can activate the frozen agent-code clock for this
process after full fixture admission, if the launch opts in.
`AIRK_TEST_FROZEN_AGENT_CODE_CLOCK=1` alone leaves the wall clock in use.

The recording reader verifies the two fixture image hashes and recognizes
the admitted synthetic signer only in this mode. The test selector, path
selection and synthetic signer are compiled out of release builds and
builds without the feature. Production discovery uses the fixed native
pointer and the Windows signature verifier.
For standalone runtime fixtures, detached startup and stopped error recording
require a verified private runtime root in the child environment before
reading installation metadata. The same runtime guard checks the disposable
`state/control` layout and selects its private pointer. Missing or invalid
binding refuses either role. The client scopes child environment changes
to the launch. These checks compile only for Windows debug builds with
`test-i4-fixture`.

[Fixture usage](../../../airk-cli/tests/common/README.md)

## Resident exit diagnostics

After admission, the service holds the single-instance lease while it records the start, runs, and writes its terminal outcome. The startup and terminal rows use the existing owner-wide diagnostic ring's synchronous, flushed append. A normal drain, including a matching Stop, Restart, or upgrade Shutdown, ends with `service_stopped` after cleanup and lifecycle settlement. Failed initialization, listener, HTTP, signal, or drain operations write `service_failed` with the service instance, PID, time, stable code, and bounded path-free message. The returned error retains the original cause if logging also fails. Refused launches before runtime admission do not claim a resident instance.

After the control and executable identity checks, a launch holding the instance lease reads the preceding instance's latest retained summary row. This runs before recording registry ownership, catalog Genesis or lifecycle admission. If the preceding instance has no retained terminal record, the launch appends `previous_instance_ended_without_record`. When admission succeeds, Health carries that same diagnostic as `Health.observation.previous_exit` for the lifetime of the new instance. A refused launch can leave the recovery row without creating its own `service_started` row. A later launch reuses that recovery row. The diagnostic carries the preceding instance and last retained log time. The PID is optional because older logs omitted it. On Windows the exit status is available only while the exited process object is still available and its creation time matches. Recovery and startup marker errors are reported independently, so a startup marker failure preserves a recovery already visible in the ring. Project-scoped reads omit the owner-wide diagnostic and process identity.

## Keep running

The service ends without a Stop in one case: the user has turned keep running
off, and for 180 seconds no client was connected and nothing needed it
(`service_runtime/keep_running.rs`). A watched folder, a watcher that is still
starting, work, an open connection of an agent or a browser, or a signed-in
browser needs it. A health or settings request does not.

Once a second the service looks at these needs. Each one starts the 180 seconds
again. Sometimes a look has no answer: the registry owner is just looking for
work in a maintenance turn, the registry cannot be read, the last report of a
supervisor is two seconds old, or a health or settings request is open. Such a
look only holds the end back until the next one. It starts nothing again, and
`needed_by` does not name it. Work that was known before a look without an
answer stays work (`airk_supervisor::activity`). Without this rule the service
never ended: its own maintenance turn comes back about once a second and met
one of the looks several times in 180 seconds.

One lock (`checkpoint::Coordinator::ended`) covers the decision to end and the
admission of every HTTP connection and every request. Whatever was admitted
before the decision prevents it, so it is never cut, and nothing is admitted
after it. Native connections are accepted by the loop that decides. A connection
that the operating system holds and AIRK has not accepted yet can be lost at that
moment. It has sent nothing that AIRK has read, and the client connects again.

Legacy runtime activation has 315 seconds of configured native waits across
candidate startup, the recovery probes, the intervening drain and admission
release. OS registration commands and local file operations run separately.
A service started to recover an installer fence or a predecessor's fence
has 600 seconds from its own startup. It then exits with the fence intact.
Starting again under the same fence gives the next process its own 600
seconds. Validated commit or rollback settles the exact operation and clears
the deadline. The predecessor that prepared a running-service fence has a
300-second limit from preparation. On expiry it can release that fence,
drain and reopen with fresh supervisors. Trim Setup uses its own placement
and recovery transaction.

Every way to start the service has the same rule; only the private
foreground role can shorten the time. The choice is saved in the registry, is
`on` in a new or updated installation and holds as soon as it is saved. It
never starts the service and neither reads nor changes a saved Stop. A clean
idle exit has exit code 0, so no operating system entry restarts it.

Tests: `keep_running::tests::the_idle_time_starts_again_whenever_the_service_is_needed`,
`checkpoint::tests::the_decision_to_end_and_an_admission_exclude_each_other`,
`http_gateway::tests::a_connection_is_admitted_once_and_held_until_it_closes`
and, on the real service, `the_service_ends_when_idle_only_after_keep_running_is_off`
and `enabled_background_watch_retains_idle_service_until_explicitly_disabled`.

## Accepted stop and restart

- A matching `Lifecycle` request is durably accepted through the existing
  `ServiceRegistry` lifecycle ledger before the instance remembers its original
  receipt. A replay keeps that receipt and never creates another request.
- Only a `Draining` record naming this instance requests its drain. A stale
  record replay, incompatible request or refused lifecycle does not request
  shutdown. The existing matching `Shutdown` control request also drains.
- The final delivery boundary signals the service's shutdown notification
  before polling its response writer. Failed, cancelled or blocked delivery
  cannot withdraw an accepted shutdown. Response errors remain observable as
  connection failures; no success response is manufactured.
- When the accept loop observes notification, it stops admitting connections. Existing
  handlers still get their response attempt under their own finite deadlines;
  the existing bounded connection drain waits for them before ending scopes
  and workers. The notification does not abort its own reply immediately.
- Once owners have drained, the same original lifecycle receipt advances:
  Stop to `Complete`, Restart to `Starting`. The admitted next start completes
  a pending predecessor through the existing lifecycle rules. Delivery loss
  does not require a second lifecycle request or a manufactured restart.
- Lifecycle ledger bytes, request keys, phase identities and locks are
  unchanged. No lock is held across response delivery.

## Stop and upgrade wait

The native drain has these stages
(`stop_budget.rs`):

1. Stop ingress and give open connections up to 10 s to drain.
2. Save the last counts of agent calls, for up to 3 s.
3. Wait up to 5 s for the selection owner to revoke ended grants.
4. Drop the supervisor. Its actor notices within 250 ms and asks in-process
   owners to stop together. It polls them every 100 ms, with a 10 s grace
   and a 20 s drain before quarantine.

The drain model takes about 48.25 s at these limits. Service stop, restart
and setup drain each wait 90 s for process exit. The stop budget test
checks the modeled native drain and both waiters.

## Project diagnostics and retry delay

The coordinator approved the additive row 57 contract on 3 December 2026
(Orca question msg_6fe2f278f5ff, approval msg_385fb35aee89). The owner pipe
accepts ScopedLogs with an explicit registered service project binding and a
limit from 1 to 32. `ScopedLogs` is owner-pipe only. Its request contains
`project` and `limit`. Before and after reading the ring the service checks
`registry.is_registered(request.project)`.

Filter retained records by exact project binding before counting the response
limit. The bounded scan excludes unbound records, other projects and aggregate
ring counters. The result reports its binding, complete matching records and
whether the inspected tail was limited. No credentials or private grant
identities enter the operation body or the result.

A registry lock that prevents the read produces the additive Retry response.
The lock refusal carries the existing first registry-busy backoff of 100 ms.
Existing Failure responses and their callers keep their contract. The read
performs no mutation and a retry uses the original read inputs.

## Registry observations and maintenance

Management observations such as catalog list, detail, setup draft and Job
status return their observed result or a typed `registry_busy` refusal with
100 ms retry guidance when admission, SQLite contention or reply delivery
prevents an answer. A retry keeps the original read inputs. A receipt read
can still report uncertainty about the earlier operation it observes.
SQLite Busy or Locked that prevents a registry write from committing uses
the existing `registry_busy` failure response. Native clients with a busy
retry retain the exact request and original deadline. Observations keep
their 100 ms retry guidance. If Register, Pause or ConfigureWatch commits
and SQLite contention prevents the reply read, use the existing unavailable
reply response `registry_response_unknown_retry_with_key`. The client must
observe the result before trying another write. An uncertain outcome retains
its original recovery path and reply budget.

Decision 89 gives the maintenance worker exclusive turns with the original
writable registry and catalog coordinator. Plan advancement, catalog
continuation, missing-source recovery and clean-break cleanup return the
owner between turns. The actor offers the oldest queued request a turn
before giving maintenance the owner again. The 32-entry mailbox keeps its
separate completion slot. A metadata maintenance turn caps SQLite lock
waits at 100 ms and retains unsettled work for a later turn. Recovery and
checkpoint freezes fence admission. The service holds the ownership lease
and pending-work charge until accepted work settles, including at shutdown.

Catalog startup authenticates the initialized registry and records the new
instance before starting the supervisors. The registry actor inherits that
open connection after catalog Attach. The native listener waits for Attach
and the actor's saved-fence restoration before accepting requests. Startup
SQLite waits share the existing 30-second readiness deadline. An early
startup failure retains its underlying stage and error. Policy completion
bookkeeping starts on the first maintenance cycle.

A registry observation has six seconds from admission. Independent saved
observations get up to 500 ms at dispatch. An owner-backed review can use
up to two seconds for its SQLite wait and native validation. Both reserve
250 ms for response delivery. A request dispatched after four seconds can
use the full saved-observation allowance. Independent registry observations
check the original namespace and service instance in a fresh committed
snapshot. Its revision checks and payload use the same view. A later
overlapping commit and a lagging live catalog gate cannot send metadata
reads back to the mutable owner. The live grant and delivery paths still
check the gate at their own security boundaries. The diagnostic log ring
can also be read while maintenance holds the registry.

A catalog receipt read can report its durable proof immediately. An applied
receipt proves the metadata commit. The live gate can still retain its
reservation while the owner is busy. The owner’s scheduled catalog turn
resumes the exact saved fence, reopens the gate when it reconciles the
terminal proof, and finishes worker and policy cleanup. This
settlement keeps the existing live admission checks and needs no second
receipt request or replay. A missing receipt for a retained intent still
goes through serialized reconciliation to prove its outcome. Requests
requiring that owner keep their original
place and budget. Source mutation drafts and catalog previews use the
writable owner to validate the change inside a rolled-back transaction.
A refused native source mutation draft records the bounded cause chain in
the owner-private raw log. Generic failures in the preceding catalog detail,
catalog page and request epoch reads record their failing operation there.
Private busy diagnostics record queue time and dispatch budget.

## Catalog source change observation

The reviewed-source qualification reads the accepted begin and its exact
completion through `CatalogSourceChangeObservation`. The saved registry
read can observe the configure job and validated completion while the live
owner reconciles the source change.

## Likely omissions in a setup draft

The draft of a move (`catalog.index_move_draft`) has no such counts.
A successful `catalog.index_setup_draft` reply gains `likely_omitted` after the
catalog has produced the draft, in `setup_preview::attach`. Only a caller who may
create the draft receives it. It counts the files of the draft's own folders that
indexing will probably leave out, judged from their names with the scan's own
admission rules, as well as the symbolic links and Windows junctions that
indexing will skip without following (`skipped_links`), so that nothing the
folders' rules exclude is walked, counted or named. The exclusions of the draft and
its choice about generated files apply too, as they will in the first scan. It holds counts per
extension, no path, most files first and then by extension, and omits
`skipped_links` when zero. `review_digest` does not cover it.

Each folder is walked only under the canonical path that the draft reviewed
(`repository_discovery::preview_exact`). A path that now resolves elsewhere,
under the spelling rule of registered roots, is refused, and so is a folder
whose native identity differs after the walk from before it. A refused folder
contributes nothing: the count is `partial` if another folder contributed and
`unavailable` if none did.

The walk never fails or delays the draft beyond its limits: an entry-loop budget
of 2.5 seconds for all folders together, counted from the start of the first,
100,000 entries per folder, 8 MiB of names per folder that only the end of the walk
decides (files that could be generated, and what lies in a `site-packages`), and a wait of at most 3 seconds for the reply, which
bounds the walk, folder resolution included. At most two walks run at once; a
third draft reports `unavailable` at once. A walk that nobody waits for any
longer stops at its next entry or name. A limit gives `partial`, which counts only
files that no judgment of generated files can leave out, so the folders hold at
least as many. A walk that cannot run gives `unavailable`.
The value is optional and additive. Every other reply is unchanged. Tests:
`service_runtime::setup_preview::tests` and `airk_kernel::setup_preview::tests`.

## The size of a folder under review

`catalog.index_setup_measure` (`CatalogIndexSetupMeasure`) takes the draft of a
setup review and answers `catalog_index_setup_measured` with the draft's
`request_digest`, a `size_check` (`airk_core::size_exclusions::SizeCheck`) and
[`generated_files`](#generated-files-in-a-review-and-a-status-decision-201). It
stores nothing, changes no digest and does not use the review up. The catalog
accepts it only from the caller of the draft, at the current catalog revision and
key epoch, for a draft that a setup could still apply. It refuses the draft of a
move. A portable service also applies its rule for storage folders.

`setup_preview::measure` then walks the draft's own folders
(`airk_ingest::folder_size`) with the admission rules of a scan, under the same
identity checks as the counts above. It reads file names and sizes first. It opens
files, at most their first 64 KiB, only while the sizes are over a limit, to find
those that a scan would not index. The limits are the automatic source size of
this machine and the automatic number of files, never more than
`airk_ingest::MAX_FILES`.

| `state` | Meaning |
|---|---|
| `fits` | `measured` is the most that the folder can hold, and it is within `limits` |
| `over` | `measured` is over a limit after every candidate file was opened. A file that stops being text after its start still counts. `suggested` names subfolders, at any level and none in another, without which the rest is within `limits` (Decision 194). It is empty, and `fits_after` is false, when no choice is enough within the 64 paths that a setup can exclude, less those that the draft already excludes |
| `incomplete` | The time ended. `measured` and `largest` are upper bounds, and absent if not every name was read. Nothing is suggested |
| `unavailable` | The folder could not be measured, or two measurements already run |

`largest` holds at most eight first-level subfolders. No state covers the limit on
extracted text. Measuring has 25 seconds and the reply waits at most 27. The walk
ends when its caller goes away, also when a browser closes the request. Closing a
review in VS Code does not end it, so it ends at its own limit. Tests:
`service_runtime::setup_preview::tests`, `airk_kernel::setup_preview::tests`,
`airk_ingest::folder_size::tests` and `airk_core::size_exclusions::tests`.

`catalog.policy_measure` (`CatalogPolicyMeasure`) does the same for a reviewed
change of the exclusions of an index. It takes the `request` and the
`preview_digest` of a source draft and answers `catalog_policy_measured` with the
request digest, a `size_check` and `generated_files`. The registry first repeats the review, and
refuses another digest, another caller and every operation other than
`change_index_policy`. The index is then measured with the exclusions and the choice about generated files that the
change would leave, under the limits that this index has. A change stands also
when its measurement is refused or `unavailable`. Tests:
`a_change_is_measured_only_after_the_registry_accepted_it`,
`airk_kernel::oversized::tests` and, with a real service,
`a_reviewed_exclusion_is_measured` in `airk-cli`.

## Generated files in a review and a status (Decision 201)

`airk_core::generated_files::GeneratedFilesStatus` is the one form in which an owner
sees them, in the index status and in both measurements:

| Field | Meaning |
|---|---|
| `rule`, `state` | Number of the rule, and `on`, `off` or `suggested` |
| `left_out` | With `on`: what the last complete scan left out, or what the measurement found that the first scan will leave out |
| `suggested` | With `suggested`: what the rule would leave out |
| `kept` | The places that the user keeps: `root`, `alias` if the source folder has one, and `place` |
| `pending` | In the status only: no complete scan has run with the present choice |

`left_out` and `suggested` have the totals `files`, `source_bytes` and
`total_folders`, and at most 16 `places`, those with most files first. A place is a
folder `{path}` or a class `{parent, name}` with its own numbers, in the form in
which it can be kept. `truncated` says that the list does not name every folder, so
the numbers of a place can be too low. The totals are always complete.

A measurement has `generated_files` only if it looked through every folder of the
draft. Without the field nothing is known, which is not the same as none. Files in
`left_out` are not in `size_check`, and files in `suggested` are.

The client sends a choice in two places:

- `generated_files` `{on, kept}` in the selection of `catalog.index_setup_draft`.
  Without it a new index has the rule on. A draft of a move never has it.
- `choose_generated_files` `{on, kept}` as a mutation of `catalog.source_draft`. It
  is the whole choice, not a difference. The registry stores it with a refresh
  ([stored form](../../../airk-store/src/service/registry/CONTRACT.md#folders-that-airk-leaves-out-for-their-size-decision-194)).

More than 64 places, and a list that does not fit the stored form, are refused with
`generated_files_too_many_places`. So is a list with a new place that would leave
the receipt of a later move too small for a storage path of 1,024 more bytes
(`kept_places_can_move`), unless the exclusions alone already do that. A move that
does not fit names the places as the cause if it fits without them, and otherwise
the exclusions. A place that is no path inside its source folder
is refused with `generated_files_place_invalid`. Nothing is ever stored in part.

Tests: `service_runtime::setup_preview::tests`, `airk_kernel::setup_preview::tests`,
`airk_core::generated_files::tests` and, in `airk-catalog-control`,
`catalog_index_setup::tests` and `catalog_source_change_control`.

## A folder over a size limit (Decision 194)

When a scan fails because the index is over its limit on source size, extracted
text or files, the worker of that job measures the index and chooses what to
leave out (`Kernel::folders_over_size_limits`). It reports the choice with the
failed job, the source revision and the policy digest that it saw. The owner of
the registry then leaves the folders out in one step with the refresh
([stored form](../../../airk-store/src/service/registry/CONTRACT.md#folders-that-airk-leaves-out-for-their-size-decision-194)).

- **Nothing changes** if the folder fits by now, no choice is enough, the choice
  does not fit the stored form, or the sizes are not complete. The job reports
  `source_limit_exceeded` as before.
- **Generated files go first** (Decision 201). For an index that only has the
  suggestion, the sizes are counted as if the rule were on. The change then turns
  the rule on and excludes the folders that are still needed, or none. If the index
  fits by now with its generated files, nothing changes. For the limit on extracted
  text they count with three times their size, which is the most that they can
  have. A rule that the user turned off stays off.
- **What the user keeps** is never excluded for its size, and neither is a folder
  in it or around it.
- **A change by the user wins.** Another policy, other source folders, a newer
  scan, a removed index or an open adjustment makes the measurement obsolete.
- **Accepted work goes first.** While other work of the index is accepted, the
  service tries again. Another error, such as a busy registry, is tried again each
  second and ends the attempt after ten minutes. The next failed scan measures again.
- **A measurement is lost when the service ends.** After each start the service
  looks once at every folder that is not paused. It scans a folder again if its last
  scan failed because of a size limit and AIRK has not adjusted it since, also while
  the next scan of a watched folder is put off for hours. That scan
  fails too and measures the folder. If no choice helps, this costs one failed scan
  for each start.
- **The measurement belongs to the job.** A pause, a cancellation and the end of
  the service stop it, and it advances the watchdog of the job only while it gets
  on. For extracted text it extracts every file once and keeps only sizes.
- **It counts what the scan counts.** A file that is not text and a link count
  nothing. For the limits on source size and files, a file that another program
  holds counts by its present size, unless its name says that it is never text.
  For the limit on extracted text it counts with what the index still has of it,
  and with nothing if it was never indexed. For source size and files, only the
  first 64 KiB of a file are judged, so the result can be too high.
- **The choice** is a pure function (`size_exclusions::choose`), so equal sizes
  give equal choices. Its weights and their reasons are at the top of
  `size_exclusions/choice.rs`.

Index status has the optional field `left_out_for_size` `{total, truncated,
folders}`, the largest first and at most 16. It follows the rules of `omissions`:
only a caller who may read the whole folder gets it. An evidence read has the
coverage gap `left_out_for_size` where such a folder lies in or around the
selection, so coverage is never `complete`. It counts the folders and names up to
four. An agent from which something in the index is withheld gets the gap without
number and names. An agent that only narrows its own request gets them for that
request. A reply that is too long loses the names first, then the number, then
the gap. A request for a place in such a folder is refused with
`left_out_for_size`. An agent from which something is withheld, and one that asks
for a place outside of its selection, get the refusal of a place that is not
there. For the first, a withheld place, a left-out one and a missing one have the
same reply.

The coverage gap `generated_files` `{index_id, files}` stands for files that the last
complete scan left out as generated, inside or around the selection. A suggestion
gives no gap, because its files are in the index. The rule judges whole folders and
its list can be cut, so what it says of a readable part also depends on files that
an agent may not read. For an agent from which something in the index is withheld,
or that may not read every selected source folder completely, the list is therefore
not opened. It gets the gap without a number whenever the rule is on, and no gap
while the rule is off or only suggested. Such a file is not in the index,
so reading it answers as for any other path that is not there. The status field
`generated_files` follows the rules of `omissions`.

Tests: `service_management::oversized::tests` (real supervisor and worker),
`airk_kernel::oversized::tests`, `evidence_member` in `airk-kernel` and
`service_runtime::evidence_read::tests`.

## Focused checks

```console
cargo nextest run --profile ci -p airk-service --no-default-features --lib --locked --timings -E 'test(service_runtime::response_delivery_tests::) | test(service_runtime::lifecycle::tests::)'
```

The response-delivery tests use the actual acceptance and settlement ledger
with an injected failing writer and notification observation. They establish
the delivery boundary without starting or stopping an installed service.
Installed process/transport qualification remains a separate required boundary.
Each filtered run must select nonzero tests and report its selected count.


## Upgrade checkpoints

The service writes immutable schema-2 checkpoint packets and returns
schema-2 observations. A Ready observation follows the existing source,
metadata and worker seals, with zero unfinished work and a verified state
and packet digest. Current packets omit the retired provider witness. The
packet reader still verifies a schema-1 provider witness against the
original execution and sealed worker roster. Installer recovery binds
either valid packet to the original predecessor and approved candidate
images before consuming it.

## Native Search delivery

Search uses the canonical indexed results under the original granted scope.
The native source-delivery guard checks the selection and its catalog issue
at each write. Revocation, cancellation or expiry can stop delivery, including
a partially written frame. Grant and worker authorization remain in force
through the actual handoff.

Passage Search and Find Code deliver the canonical native ordering and
complete evidence envelope. Both retain their read-attempt cancellation,
deadline and source custody through delivery. The execution receipt carries
version 2, the requested mode and the lexical served mode. Removed mode
arguments receive a typed refusal before a worker query is submitted.

Index status uses `airk.index.status/3`, whose `freshness` is the
[per-folder answer](../../../../docs/architecture/service/service-freshness.md).
`IndexStatus` reads a saved registration directly when the service has no
catalog gate and admits legacy connections. A refusal from an active catalog
does not authorize use of that registration path. Inspection uses
`airk.index.inspection/2`. Progress replies use `airk.service.progress/2`.
The worker's live vector-count projection and the embedding control methods
have retired. Ordinary resource observations use `airk.service.resources/3`.

## Setup fences are typed (23 November 2026, change-log entry 67)

- `connection_failure_code` maps catalog-control `CatalogAdmissionPending`
  (a catalog fence or mutation in flight at the begin side) to the existing
  retryable `catalog_admission_pending`. Queue and resident-turn contention
  use `catalog_connection_busy`.
- `tools_call.rs` `setup_refusal`: a selection or open backend that could
  not be set up (`selection_backing`, `resolve_selection`, `resolve_open`)
  keeps a typed pre-query transient's own code through
  `connection_failure_code`; everything else is `scoped_read_unavailable`,
  with no error text. An open-read catalog listing, backing lookup, combined
  catalog snapshot or window recheck that is busy before query submission
  keeps the existing `registry_busy` retry. Neither the service nor the CLI
  repeats the query automatically. A caller can repeat the same read within
  its own deadline. The open MCP reply includes the delay and
  `query_submitted: false`. Wrong or expired scope and post-query failures
  do not gain retry authority from this setup rule.
- Catalog admission, begin side only (`begin_issue`,
  `capture_current_issue`, `require_worker_start`): another namespace still
  refuses; another revision is `CatalogRevisionChanged`, a clock behind the
  selection is `CatalogClockPending`, and a fence in flight is
  `CatalogAdmissionPending`. `check_issue`, `with_issue`,
  `with_scope_issue` and delivery keep refusing while a fence is in flight
  or after revocation.

Tests: `connection_setup_contract_tests::begin_side_catalog_admission_pending_is_the_busy_code`,
`tools_call::tests::selection_setup_keeps_typed_transients_and_refuses_the_rest`,
catalog-control `catalog_admission::tests::begin_side_transients_are_typed_and_delivery_still_refuses`
and `worker_start_during_a_census_fence_is_admission_pending`.

## Native Workbench calls until T03c stage 2

The browser has no turn, record, recipe, permission or feedback route, and no
project event stream. Project dispositions are dispatched only from the records
request of the owner pipe. Dropping a scope revokes the selection through the
native catalog control owner. A user-started helper can still register for one
group. The service holds the registration until the helper leaves and sends it no
request after the greeting. No private recording listener exists. Shutdown closes
the helper registry and drains the ordinary service paths.

## Folder saves during a read

A verified general catalog fence can return `catalog_admission_pending` with
the existing retry delay. Agent reads check the general fence before looking
up folders and check it again before answering a lookup. The advisory gives
the same reply for an allowed, hidden or missing folder. The local HTTP
endpoint answers with this advisory before dispatch and keeps its MCP session.
A browser or window grant that already names indexes receives a save or
stale-revision advisory only if its grant is still live and its folders and
memberships still resolve.
Queue, resident-turn and clock lag retain general busy guidance.

A folder whose accepted policy is still being applied can return
`policy_applying` to its owner. A combined owner reply with evidence from
other members uses `member_unavailable` with cause `policy_applying` for the
waiting folder. Its total, freshness, coverage bounds and cursor rules stay
those of a partial reply. Agent gaps omit this cause entirely. A reader that
does not recognize a cause shows the generic unavailable-member wording.

A lost delivery gate can report an interrupted read without identifying the
cause. The gate still cuts a reply whose delivery has begun, and the client
discards the evidence. None of these advisories grants access or allows
automatic replay of a completed or interrupted request.

## A folder that did not start

`project_restart_backoff` tells the owner that the last start of a folder's
worker gave no answer: in the read that met it, while its owner is leaving, and
before the next start. Its message is
`service_resources::PROJECT_RESTART_BACKOFF_MESSAGE`. The only evidence is the
supervisor's `ProjectStartUnanswered`. `admission_failure` turns it into
`FolderNotStarted` for `ReadAudience::Owner` alone. For an agent, and for a
session without an audience, the reply is the one without the mark. The service
cannot see why the worker waited, so no reply says that a system asks for
access. The code is not new, and it is no `UnavailableCause`.

- One folder: evidence reads refuse with the code, its message, the existing
  `retryable` and wait, and no `context`. The folder tree answers with `Retry`
  while the earlier start is leaving and with `Failure` otherwise. The folder
  status carries the code in its error body. A saved reason for a rebuild still
  wins over a final refusal there.
- Several folders: such a folder is a `member_unavailable` gap without a cause,
  the others keep their rows, the total is `at_least` and there is no page token.
  When no folder answers, the reply has the gaps and no rows. The folder is not
  asked a second time in the same read. An exhausted start keeps its priority.
- When the last allowed start gave no answer and its worker has not left, the
  supervisor sends `LastStartUnanswered`. `admission_failure` turns it into
  `FolderStartsUsedUp` for the owner alone. After the usual wait for that worker
  the owner gets `worker_start_exhausted` or the gap of such a folder, as after
  the worker has left. An agent is refused as during any such wait.
- When a place or a page token of several folders cannot be decided without such
  a folder, the refusal is the one from before: `scoped_connection_unavailable`
  while the earlier start is leaving, and `scoped_read_unavailable` otherwise.
- An agent that reads several folders is refused as before.
- Each folder uses the existing setup attempts and the time left of the read. No
  deadline is longer. A document read has less time than one start, so it can
  still end as `read_attempt_expired`, and so can a group with many such folders.
- A start that waits holds up new connections to every folder for its 10 seconds.
  A read that asks for another folder meanwhile can be refused with
  `registry_busy`, as before. The folders of one group are asked in turn, so a
  group read alone does not meet this.

## Corpus status and diagnostics (Workbench decision 38)

For Status and Diagnostics, the admitted project and index selection must
cover every enabled source root in full. Use the narrowed selection to
check catalog coverage before member admission or fan-out. A partial
selection returns one native `scoped_read_unavailable` refusal with
`query_submitted: false` on I1, CLI, I2 and I3. A supported selection can
report `member_deadline_exhausted` if member work exceeds its actual deadline.

## The local agent session only (23 November 2026, local trust plan B, change-log entry 68)

- Startup never opens or creates the credential ledger
  (`http-1/credentials.json`). Workbench decision 25 adds the separate
  `http-1/access-token.json` record before the browser listener is published.
  The HTTP Admin adapter reopens that private file for admission so explicit
  rotation revokes cookies and grants during the next request. MCP uses same-account
  native TCP peer proof and retains its tokenless agent session.
  On upgrade, before the folder is prepared, it deletes a retired ledger and
  its `credential-<id>.token` files, exact names inside `http-1` only, never
  following links, and the folder itself if it is then empty
  (`airk_endpoint::http_endpoint::retired_credentials::remove`, entry 68
  part 4; tests `retired_credentials::tests`).
- For a failed TCP ownership check the gateway submits at most one local
  diagnostic per connection. The service limits each reason to one per
  second per listener and uses the bounded owner-private error writer.
  The operation is `tcp_peer`. Its only details are a closed reason
  (`no_row`, `ambiguous`, `unreadable`, `malformed`, `foreign`, `changed`,
  `unavailable`, `task` or `deadline`) and elapsed milliseconds capped at
  500. No endpoint, account, process or request data is included.
  A dropped diagnostic cannot affect the decision or the public response.
- The `/mcp` and JSON API requests use the built-in local agent session.
  The gateway validates catalog readiness in the endpoint namespace and
  dispatches through the service's loopback hook. See
  [Agent tools](#agent-tools-t15) for the available operations.
- Removed control methods: `HttpEnroll`, `HttpRevoke`,
  `AgentConnectionInfo`, `AgentConnectionOwnership`,
  `AgentConnectionVerify`, `AgentConnectionDefaults`. M2 `ToolsCatalog` is
  removed with T15. M3 `ToolSelection::Open` takes no `connection_id`; it names
  its scope or a workspace whose stored default applies. Agent choice
  (U105/U109) is gone; every open read uses the U110 local catalog.
- Kept: per-call scope (`index_ids`, `index_set_ids`, `workspace`),
  Agent-plane leases keyed by the native caller, `lease_generation`, catalog
  fences, window and Admin selections, loopback and the Host and `Origin`
  checks.

## Agent tools (T15)

`airk_core::agent_tools` holds the one catalog: `project_overview`, `search`,
`read_source`, `map_change`, `related_code` and `airk_help`. `ControlMethod::AgentTool` carries one call, and
`evidence_read/agent.rs` is its only entry. `/mcp`, `/api/v1/tools/{name}` and
`airk mcp call` all go through it, so equal input gives an equal reply.

1. The name and every argument’s form, including the continuation, are
   validated before resolving the selection. These refusals say nothing about
   folders. A search expression is decoded here by Core into the same
   native input as a field-based search, before scope admission or paging.
   Equal inputs have the same request and state bindings. The expression
   and its error text stay out of logs, diagnostic files and usage counts.
2. `airk_help` answers from the release. It needs no folder and no index.
3. For evidence, the client's configured scope selects one folder or group by
   name or ID among those that agents may use. A configured scope that is
   empty, repeated, unknown or ambiguous refuses and never falls back. Without
   one, the stored defaults of the client’s workspaces are considered. A
   default that is unavailable to agents is ignored. Zero eligible defaults
   or several distinct eligible defaults refuse.
4. The entry only builds an `EvidenceRead` for the agent audience. The executor
   below owns admission, fitting, pages and delivery. The catalog issue, the
   lease and the availability revision are checked before the first byte and at
   each write.

A header, session ID, client name or argument grants nothing. Withheld, missing
and out-of-scope places return the same `scoped_read_unavailable` result.
An unanswered member that could hold a typed place gives
`scoped_read_unavailable` before a cursor binding or the member’s state can
affect the reply. A read without a typed place can still report partial
coverage. A well-formed continuation is stale when its place still resolves
and its request or publication binding has changed. The request binding is
checked even when another member cannot supply its publication. A zero
passage allowance refuses once the worker has proved the file, before live
verification or content loading. Withheld and absent places can
take different amounts of time to answer. Sharing applies to the agent routes
and offers no protection against same-account programs that can read the
files directly. Expired or invalid `AgentTool` attempts return `ToolResult`.
`read_source` has the same five-second admission and read allowance as native
`EvidenceRead` for documents.
A map target can name a root file, even without a directory or line suffix,
so it needs an answer from every member that could hold it. A map that mixes
publications refuses before comparing an agent's page token. `related_code`
uses the same map with a required relationship focus.
`read_source` accepts an issued `ref` instead of `path` and passage selectors.
The reference grants no access. An agent opens the cited passage only when
the source can be confirmed. Withheld, removed and unknown citations return
the same `scoped_read_unavailable` reply. A citation to a file that the agent
may read, whose content changed after the reference was issued, returns
`reference_changed`. That holds when the index holds the new content and when
a code file on disk differs from its indexed copy. The text tells the agent to
read the file by `path` or to search again. The worker compares content only
after the agent's access to the path, so a withheld file answers the same
whether it changed or not.
The reply leaves out `context`, also in an error, and `max_bytes` bounds the
reply without it. The session relay and the remote console refuse `AgentTool`.

## Counts of agent calls (Decision 191)

`agent::answer` is the one place that knows a whole call, and it counts the call
when its reply is ready. [What is stored, and for how
long](../../../airk-store/src/service/agent_usage/CONTRACT.md) belongs to the
store. `agent_usage.rs` has the rest.

- **What counts.** A call whose arguments were accepted, once, also when it was
  refused after that. A refusal is a failed call. Unknown tools and invalid
  arguments are not counted. A caller who left before the reply gets none, and
  its call is not counted. `EvidenceRead`, the session relay and the
  browser are the owner's reads and are not counted. `airk mcp call` is an agent
  call, with the client `cli`.
- **Folders.** The call counts once for the agent and once in each folder that it
  used: the folder of the file for `read_source`, and otherwise every folder of
  the resolved selection. A call that was refused before it had a selection
  counts in the folders that it asked for the place, or in none.
- **Client.** A name of the closed list `ClientFamily`. Over MCP it comes from
  `clientInfo`, over the pipe from `usage_client`. `/api/v1` has no client name,
  so it is `unknown`. It is what the program calls itself and proves nothing.
  AIRK's own connection test has its own name, `connection_test`. A program that
  uses the name of an AIRK surface which has no agent call is `unknown`.
- **No effect on a call.** Counting locks a map in memory, opens no file and has no
  error. A save runs on its own thread, every 10 s when something waits and once
  when the service stops, for at most 3 s. A crash loses the calls since the last
  save.
- **A save that fails.** The batch stays in memory and the next save has it. One
  log line is written until saving works again, and the reply says `not_saved`.
  At most 20,000 count keys wait, including the batch in the writer. A call
  without room is given up, and its day stays `not_saved` in the file. A failed
  save discards expired or far-future counts and loss markers.
- **Purge.** The service deletes the counts of a folder when `CatalogApply` has
  applied `PurgeIndex` or retired a folder whose source was confirmed missing,
  before it answers. When the file is busy, the folder leaves every reply at
  once and the next save deletes its rows. The service also compares its counts
  with the catalog on every read and once a day.
- **Read.** `read` gives `airk_core::agent_usage::AgentUsage`: two periods of 7 and
  30 days at one moment, with counts that no save has seen yet. A period lists at
  most 2,000 agents with a folder. `folders_left_out` has the number of the
  others, which have the fewest calls. The totals of the agents are never left
  out. Only the Admin plane calls it, as `usage.read`. There is no
  `ControlMethod`. A file that cannot be read now is `usage_counts_unavailable`.

Tests: `service_runtime/agent_usage/tests.rs` and
`agent_calls_are_counted_for_the_owner_until_the_index_is_purged` in
`crates/airk-cli/tests/combined_reads/agent_usage.rs`.

## Open reads through index sets

An Open selector for an index set uses its reviewed group rules at the
admitted revision. CLI and MCP share this resolution through the same native
membership reader used by I3 and W4. An explicitly named index reads its
enabled sources whole and takes precedence for that index in a mixed
selection. A set can still contribute other scoped members.

The delivery observation identifies the Open lease and retains each real
membership revision and source root. An Open lease with scoped members binds
the contributing project IDs and directly named index IDs along with the
resolved index IDs and catalog revision. Set-bound and direct reads of the
same index therefore have separate lease identities and continuations.

## Reads of groups larger than the resident limit

Each member read releases its worker connection before starting the next
member. The group keeps its catalog scope until the reply is delivered.
A worker with only an installed scope may leave under foreground resident
demand. If a later member call revisits that folder, it installs the live
scope on the new generation and obtains a fresh grant under the same read
deadline. Owner, Admin, Workbench and agent reads use this admission path.
The terminal resident-cap refusal keeps its retry delay and the common
capacity guidance in evidence and status replies.

## One evidence read (`EvidenceRead`, T07)

`ControlMethod::EvidenceRead` is protocol 3 on the protected pipe (read contract,
section 5). `evidence_read.rs` is its only executor. Each read follows one order:

1. The attempt's clock fields, then the read's own time limit, which narrows the
   deadline of every later step. One sample of the host clock judges the
   attempt and builds its deadline. Malformed clock fields refuse with
   `invalid_arguments`; a clock that this service cannot read is
   `scoped_read_unavailable`.
2. The request checks and the catalog listing.
3. The lease and the hold on that catalog revision. They come before any name
   resolves, so no refusal about a name outlives the catalog that it describes.
   For fresh agent leases and protected-pipe owner custody (evidence, location
   tree and project index status), the metadata owner reconciles a live gate
   that trails the listing. If the gate is already ahead or reconciliation
   advances it further than the listing, the read lists once more under its
   original deadline before taking custody. Existing adapter grants remain
   bound to the revision at which they were admitted.
   The worker lease of a resolved owner read uses the 32-slot agent selection
   budget. When that budget is full, an otherwise valid lease request returns
   `selection_busy`, with `retryable: true` and `retry_after_ms: 25`. This reply
   carries neither evidence nor context, folder, index or grant details. An
   invalid, revoked or out-of-scope grant remains `scoped_read_unavailable`
   with `retryable: false`. The MCP, JSON HTTP and native `AgentTool` paths all
   use the shared budget when opening an authorized agent lease. An already
   live agent lease does not consume a second slot. Admission removes idle and
   superseded nonces before registering a new one. A live per-connection lease
   is displaced only after registration succeeds; worker acknowledgements
   happen outside the lease plane lock.
4. The base, the agent availability snapshot, the resolver
   (`airk_kernel::location_resolution`) with the folders an adapter already
   holds, the scope digest, the caller's `context`, and the refresh rule. What
   only a publication can say, such as which folder holds a bare path, the
   resolver asks the folders' workers for, under the reader that then reads the
   members. A search rests on each of those answers: `context` names the folder
   and a page token binds it. A folder that answers from two publications within
   one read leaves only `scoped_read_unavailable`, or the refusal of an earlier
   page or context that it changed.
5. For a request that names an earlier page: the token's version and request.
6. The members, which search or read. All of them answer first. What each one
   answered from, pages and refusals alike, is compared with the caller's
   `context` and with the token's state, and only then is a member's refusal
   chosen. A publication that moved is `read_context_changed` or the token's own
   refusal, and nothing decided from the newer publication is sent. A folder that
   had no publication and has one now is a change. A member whose worker failed,
   and so did not answer, is not. The protected owner pipe requests settlement
   of a failed native exchange from the supervisor and observes reap of that
   exact worker through the catalog gate. Once the failed channel closes, it
   contributes that member's failure and the read can query the remaining
   members within its original deadline. The native exchange owner retains
   custody until exact reap. The failed exchange is never resubmitted. A resumed page
   with an answering member is partial, with no rows or token. A resumed search
   reports an `AtLeast` total, `Unknown` freshness and a `member_unavailable` gap
   with no cause for the failed member. The reply leaves the failed member's
   token state and position unresolved. When the folder that failed was asked to resolve
   the selection of a resumed read, and the selection stays unresolved, the read
   is `scoped_read_unavailable`. The pages are then merged
   by `1 / (61 + rank)` and ordered by the requested order key, then score, then
   the tie key.
7. The state and then the position of the page token, against the publications
   that the members did read. A position at or after the end of a settled order
   is `continuation_invalid`. A resumed page whose order is not settled carries
   no rows and no token.
8. The byte limit, and what the agent may read again. The fence and the denials
   of every folder in the read's base must be those that the read was admitted
   under. A reviewed directory that was renamed withholds its folder before the
   fence moves, so the fence alone is not enough. Any difference leaves only
   `scoped_read_unavailable`. Between two writes the catalog gate is checked and
   this is not repeated: the rows were read while they were permitted.

- Delivery is bound to access and not to a publication staying the newest one.
  A reply describes the committed publication that each member answered from,
  and names it. A batch that is published while the reply waits or is written
  changes nothing of it, and no read takes a lock that keeps a scan, an
  automatic check or another read waiting. Until the last byte the read holds
  its catalog issue, its live selection with the policy authority of its reader,
  its deadline and its cancellation, for a page and for a refusal alike.
- `publication_busy` answers only real contention with the replacement of an
  index slot or an exclusive gate, with its short handoff. An ordinary scan, an
  automatic check or another read never causes it.
- A worker that finds its storage busy before it reads any evidence keeps its
  retry on every route: `publication_busy` or `selection_busy`, retryable, with
  the worker's delay. It is never the scope refusal.
- A read of a group looks at the reviewed places before it answers
  (`open_reads::review_places`). A folder that is gone gets no scan that could
  store a reason, so without this look the read would answer from its last
  publication as if nothing had happened. The refusal is `group_review_required`
  with the rules and their reasons. An agent learns only that the selection is
  not available. The read stores nothing.
- That look uses only the rules that the read uses
  (`ReadSelection::rules_in_use`): of its groups, inside the grant and the folders
  that the caller named, visible to an agent, and inside the typed locations and
  the target. A folder that the caller may not read or did not select is never
  opened, so it changes neither the answer nor its time. A saved exclusion of a
  visible place counts, because it shapes what is read.
- The look holds no registry connection and no transaction. What it needs is in
  the catalog listing of the read. A catalog that changes meanwhile ends the issue
  and the selection that the read holds since that listing, and the check before
  delivery refuses.
- A call on a drive that does not answer cannot be stopped. Each root has at most
  one (`root_probes`), on a thread of its own. The service has at most 32 of them
  at once, and at most 8 on one drive or one server of shares, which the path
  names. A call keeps its place until its thread has ended, also when its read is
  over or its folder has left the library. A read that finds no place waits for
  one within its own time, and nothing is kept for it.
- The deadline and the cancellation of the read end the wait: the answer is
  `read_attempt_expired`, retryable, and never a reason for a review, because
  nothing was proved. A read that has ended opens nothing more. That is asked
  before a thread is started, on the thread before the first call and before each
  later one, and before an answer is used.
  It is also asked again directly after a read has got its place, so no thread
  starts for a read that ends in the moment in which the place comes free.
- What remains: four drives that hang at once, with eight folders each, take all
  32 places. Every read that needs a look then expires until one of them answers.
  A path without a drive letter or a server is counted by its first two
  directories (`/mnt/share`), so a drive that is mounted deeper shares its number
  with its neighbours. A share that is mounted directly below `/`, such as
  `/storage`, gives each of its child directories a number of its own, so 32
  folders on it take all places when it hangs. A free place goes to whichever
  waiting read asks first, not to the one that has waited longest.
- Tests: `root_probes::tests::a_hanging_root_holds_one_probe_and_no_other_root`,
  `a_thread_that_starts_after_its_read_ended_opens_nothing`,
  `a_read_that_ends_as_its_place_comes_free_starts_no_thread`,
  `calls_that_hang_fill_a_fixed_number_of_places` and
  `one_drive_that_hangs_leaves_room_for_the_others`, and
  `open_reads::tests::a_member_that_a_read_does_not_use_is_never_looked_at`,
  `an_answer_that_comes_as_the_read_ends_opens_no_further_folder` and
  `a_folder_that_left_the_library_keeps_the_place_of_its_call`.
- What an agent may read depends on every registered root, because a withheld
  folder also withholds what another folder shows of it. No thread that serves
  others asks for that, and no registry transaction is open meanwhile
  (`catalog::look` of `airk-store`):
  - The rows are read in a short transaction. What they need to know about
    directories is looked at outside of it, within the time of the read, by the
    `root_probes`. The call is then made again and takes its answers from that
    look. Its rows are always read anew, so a look proves nothing for rows that
    have moved meanwhile: what is missing then is looked at, at most four times.
    A root with no known identity needs all its required answers in one look.
  - This holds for each availability snapshot of a read, the one before the
    lookup and the one before delivery. Each has a look that begins after it asks.
  - The connection of an agent is looked at before it is requested
    (`service_management::Management::look_ahead`). The supervisor builds the
    authority under that look and opens nothing. A connection whose rows have
    moved since its look is refused and can be repeated.
  - The review and the change of an agent's availability are looked at before the
    registry thread gets them, when the change lets agents read the folder. The
    look has two thirds of the reply budget. Without an answer both are
    `registry_busy`, and nothing was changed. An apply with a saved receipt
    reuses its outcome or the look of the pending change. A preview always checks
    the places needed by the proposed operation. Turning a folder off asks no
    directory at all.
- Readers that wait for the same root share its next look (`RootProbes::look`). A
  look that begins after a reader has asked proves as much for it as a look of its
  own, and the look that had begun before proves nothing for it. So a reader waits
  for at most two looks at a root, however many readers there are. The questions
  are put as one, and each reader gets the findings only for what it asked itself.
  The look goes on while at least one of them waits. A reader that expires or
  leaves changes nothing for the others, and a look that panics or cannot start
  answers none of them. The look of a group read at its reviewed places
  (`open_reads::review_places`) is not shared and waits for its place.
  `airk group show` checks the same live rule reasons on its group-filtered
  membership pages. The directory checks run before the registry reply
  transaction, count against the command's observation deadline and write no
  rule changes. An unfinished check returns `registry_busy`. `group list`
  reads the stored reasons.
- A look that did not come in time says nothing about the scope. It is
  `registry_busy` or `read_attempt_expired`, retryable, and never
  `scoped_read_unavailable` or `scoped_connection_unavailable`. The same holds for
  a supervisor or a registry thread that does not answer the setup of a connection
  within its 15 seconds. A setup retry keeps its last retryable cause if the setup
  budget ends. The read deadline and cancellation also end connection setup and
  release its channel before any query is submitted. A combined read whose snapshot finds the registry busy or
  a drive silent answers `registry_busy` with `retryable: true`, `retry_after_ms`
  and `query_submitted: false`. Map, cited passage and reference verification
  use the native evidence executor's checks before member work and before
  delivery. Related code may shorten its read deadline. An agent Impact review
  also checks availability before gathering its constituent reads and after
  releasing its backend, before delivering any of the retained replies.
- What remains: while the drive of a registered folder does not answer, the reads
  of agents can expire, whichever folder they name, because AIRK cannot prove that
  the silent folder contains nothing of the others. The owner can withhold that
  folder at once, and then remove it or connect the drive. Withholding it does not
  end the wait, because a withheld folder can withhold what may contain it.
  An edit of a group, the setup of a folder, a change of its sources and the
  reviews recorded after its scan still ask the directories of that folder or
  group on the registry thread, so a drive that hangs at that moment holds up the
  other commands of the owner until the system gives up.
- Tests: `service_management::look_tests::a_drive_that_hangs_during_a_connection_holds_up_nobody_else`
  and `only_a_change_that_lets_agents_read_waits_for_a_drive`;
  `root_probes::tests::one_look_probes_its_roots_side_by_side`,
  `readers_that_wait_for_a_root_share_its_next_look`,
  `a_reader_that_ends_leaves_the_look_to_the_others`,
  `no_look_begins_for_readers_that_have_ended` and
  `a_look_that_fails_answers_nobody_and_frees_its_place`;
  and `connection_setup_contract_tests::a_look_that_did_not_come_in_time_may_be_repeated`.
- The caller's `context` binds the scope and the publications that it names. A
  search or an overview is compared with every folder that the context names: one
  that moved, or that the read does not use, is `read_context_changed`. A document
  read is compared with the folder that it reads, names only that folder in its own
  context, and ignores the entries of others. That holds as well when its path
  does not resolve: the folder is then the one that the request names, or the
  only one that can hold the path, and without such a folder the missing path is
  reported and no change. A folder that the context does not name yet is no
  difference for either.
- The reader is an argument, never a request field. The pipe reads as the owner.
  The agent audience applies the shared availability snapshot and the
  service-wide fence before any lookup, total, rank or page, so hidden matches
  never change a total or the order. An agent gets the agent form of each
  refusal and no details.
- The page token binds the scope digest, which includes the fence, and the
  request digest. A document's token binds the same two through
  `document_binding`, so another selector or limit restarts the document with the
  reader's own guidance. Removing a boundary, revoking a location or editing a group
  between pages refuses the token as stale. A later page of an owner's search
  whose selection no longer resolves, or whose typed location a member no longer
  holds, also refuses as stale, or as `read_context_changed` when it named its
  context. The version and the request of its token are judged before that. An
  agent that lost access gets only the scope refusal. `MAX_DEPTH`
  (512) limits how far a search is read, over the selected members together. The
  total is exact and a token is issued only when every member settled its order
  within it.
- A refusal that a member decided names in its `context` what the members
  answered from, and is delivered only while the reader's access holds, as a page
  is. `scoped_read_unavailable`, `read_attempt_expired` and a busy reply say nothing
  about evidence and carry no context.
- One deadline covers an adapter's call from its admission to the last byte: the
  time limit of its operation, 120 s for `find_code` and 5 s for
  `read_document`, or the attempt's own when that is earlier. It is fixed where
  the call enters (pipe, Open HTTP or Admin) and is never renewed. A call that
  spends it before its first byte is `read_attempt_expired` in the caller's form.
  Native Admin keeps the operation with the saved reply, so its preparation, the
  collection of its bytes and the delivery of each chunk use that deadline. Its
  first chunk is replaced by the expiry; a later chunk stops the reply and
  nothing replaces it.
- The reply never exceeds `max_bytes`. Coverage gaps that name a folder or path
  give way to one `size_budget` gap before a row does; those that still fit stay,
  in order. When rows are cut from a
  settled order, the page ends early with a token; otherwise the total becomes
  `at_least` and the cut is a `size_budget` gap. `restricted` always stays.
- A folder that gave no evidence is a `member_unavailable` gap. The summary
  freshness is then `unknown` and the coverage partial, also when no member could
  be read. The byte limit never removes the last such gap.
- For the owner, the gap of a folder that was never indexed has
  `"cause": "not_indexed"`. It describes the moment the folder answered, so a
  first publication before delivery does not invalidate the reply. A search of
  such a folder succeeds with that status and no rows, and a read of a document
  in it is the retryable `index_unavailable`. An agent never sees the cause: it
  gets the plain gap, and `scoped_read_unavailable` for the document. A worker
  that failed or did not start has no cause.
- `hid_every_match` is said only of a finished search, with a complete count and a
  settled order in every member. The hidden categories are named either way.
- A folder whose worker used up its starts is such a gap while another folder
  answers. When no folder does, or when nothing else is known about the place
  that the request names, the refusal is `worker_start_exhausted` with its
  guidance and without a `context`, for an owner and an agent alike: the folder
  is already admitted, and the code says nothing about its contents. The tool
  shape adds `query_submitted: false`. When another folder holds the place, the
  refusal is `location_folder_required` with both names for an owner, and the
  fixed refusal for an agent. For a resumed read `worker_start_exhausted` comes
  first, because a silent folder decides nothing about its token.
- `location_not_found` describes the published tree that was examined, which its
  `context` names. The location may have been published since. Where a folder
  without a publication was asked for the location, its first publication may
  bring it, so there the refusal is `scoped_read_unavailable`.
- Losing the catalog issue before the first byte leaves the retryable, cause-free
  `read_interrupted`. Proven loss of the live selection or service authority
  leaves only `scoped_read_unavailable` and wins over interruption. Once a byte
  has left, the delivery fence can still stop the rest of the response.
  After the first byte the transmission stops at the boundary where the loss was
  seen, and nothing else is written.
- The open, window, Admin and Project adapters of `find_code` and
  `read_document` only translate their arguments into an `EvidenceRead` and
  call the executor with a `Held` base: the folders and groups of the Open
  lease, the folders of a window grant (its groups narrowed to those folders
  when it names groups), or the one registered folder of a Project selection,
  under the owner's custody. Find replies `airk.agent.find/2`. Read replies
  `airk.agent.document/2` with its token sealed to the caller's `index`, and
  names a code file `use_file_tools`. Every other refusal is the executor's
  typed error. The recording channel, a combined session and a worker asked
  directly for either tool refuse with `scoped_read_unavailable`.
- The Open lease holds every folder and group that the call named. A group stays
  when its folder is named too, so its saved exclusions apply. The Open entry
  can refuse only a name, and does so in the executor's agent form, in which an
  unknown name and a folder that the owner withholds look alike. A lease plane
  that is full refuses in that same form, because the name is not yet proved
  eligible.
- `find_code` has one reply, the full one. `response_mode`, `reply_detail` and
  `include_status` are accepted only with a value that this reply satisfies. Any
  other value refuses with `invalid_arguments`.
- An Admin continuation is bound to its own delivery identity. The removed
  `airk/scoped-cursor/admin-selection/1` cursor has no replacement, so a token
  from another grant refuses with the existing stale-continuation refusal.

### The `overview` operation (`airk.profile/1`, T09a)

`evidence_read/overview.rs` answers `overview` inside the same executor. It adds
no second scope, custody, token or delivery path. The rules and the page are in
`airk_kernel::project_profile`; `rules.rs` states what each rule accepts, its
bounds and when it abstains.

- Each member's worker runs the rules over its own publication, inside the
  selection, and returns its claims in order with a count for each section. The
  service merges the parts. A member is never shown a claim of another.
- The members run one after another in inventory order. They share one budget of
  4,096 file reads, 64 MiB of text and 65,536 claims, so an early member can
  leave a later one short. Every section that a budget, the deadline or a
  missing member cut has an `at_least` total, and `coverage_gaps` names the
  cause.
- Custody, the `context`, the order in which a change, a missing place and a
  silent folder are reported, and delivery are those of a search. A publication
  that follows a member's answer changes nothing of the reply, which names the
  one it read. Losing access before the first byte leaves only
  `scoped_read_unavailable`.
- `sequence_state` is the one place that says which versions a token binds. A
  token is issued and judged against it: for an overview the version of every
  rule and the compact briefing selection (`rule_versions()`), so a changed
  rule or briefing selection ends old pages with `stale_continuation`, also
  when the caller's context still holds.
- Files that indexing left out are reported as for a search, by the same
  function (row 16, `unsupported_format`). Such a gap makes the Requirements
  total a lower bound, also when it is of a member that the active path does not
  concern. Where something is withheld from an agent, the gap is always there and
  has no count.
- One rule (`ProfileParts::whole`) says whether something is known of the whole
  selection. A total is exact, and one component with the requested name is the
  answer, only when every member read all of it, no folder beside the read is
  missing and the state of the read is decided.
- A folder that gave no evidence makes the freshness `unknown` on every page
  that names it, also when it has no record on that page or none at all. Its
  gap has the cause `not_indexed` for the owner only. A folder that is no
  member of the read, and whose typed location nobody could prove, keeps its gap
  on every page and makes every total `at_least`.
- `active_path` (`Target::Center`) must lie in exactly one selected member that
  publishes it, as a file or as a directory. Every member is read all the same.
  When the folder that could hold it did not answer, the refusal is
  `scoped_read_unavailable`, or `worker_start_exhausted` when its worker used up
  its starts. Any other path gets the reader's ordinary location refusal. A
  request with the `context` of an earlier read gets it only when nothing that
  the context binds has changed: the scope, and the publication of every selected
  folder, also of one that cannot hold the path. A typed row of the selection
  that no longer resolves is a changed scope, whatever the path does; the
  resolver says which of them refused. The file that proves the path is inside
  this read's selection too, so a directory whose files are all excluded is
  refused like one that is not there. A location whose spelling names another
  source root is no place of this read.
- A component is the answer only when every component that could be meant was
  looked at. A member that did not answer, a cut listing, or a manifest that
  was not read or not named leaves one match as a candidate with an `at_least`
  Components total and no claim. A name that several components share returns
  those candidates and no claim. A member sends as many of its first 32 as its
  payload holds; the total still counts them all, and `size_budget` says that
  the list was cut there. A name that nothing has gives a zero total.
  An active path means the component whose manifest it is, otherwise the only
  component of the nearest directory around it, otherwise each candidate there.
- Everything outside the selection stays unnamed. An edge needs the written
  place and the component there inside the selection; any other says only
  `outside_selection`, cited at the lines that declare it, without the version
  written beside it.
- A claim cites every source it needs: the statement, the header that gives it
  its table, group or entry, and the declaration at the other end of an edge.
  A status is cited with its label. A test project is marked only by a
  statement its project reader recognized.
- A Go requirement joins a local `replace` only when that is the one that
  applies. When another replacement applies, or a line was not understood, the
  requirement stays as written and Dependencies is a lower bound.
- A solution file is a component, named by its file name, that `contains` the
  projects its top-level blocks list.
- An Office document is a lead, not a requirement: a claim whose property is
  `requirement_location` with the value `uninspected`, about the file at its
  path. Only a requirement that a document states has `requirement_id`. PDF is
  not named. Either kind makes the Requirements total, a count of claims, a
  lower bound.
- `brief` keeps the flat `data` of `airk.cli/1` within 4,096 bytes, counting a
  token only on a page that has one. When not every member fits, the page holds
  the members that do and its token names the rest. A subject is named only on
  the page that carries its member's record. A claim that does not fit with all
  its sources is left out and counted, and `next` names the detail read. Gaps
  that name a folder, a place or a count use at most a quarter of the budget:
  several members share a page only when that holds all their gaps, and a member
  with more has a page of its own, where `size_budget` stands for the ones cut.
  When one member alone does not fit without its named gaps, the read refuses
  with `brief_scope_too_large`. The refusal names no member.
- A detail page gives up its named gaps before a claim, as every reply does. The
  first `member_unavailable` stays, because the `unknown` freshness rests on it.
- What fits a page is measured with the longest freshness and source check
  states. The states this read found are the ones checked and delivered, and
  never change its claims, totals or token.
- `refresh` is refused with `invalid_arguments`.
- A page resumed over a section that is cut on this read shows no claim and
  issues no token, because positions in it are not stable. A position past the
  end of a complete section refuses with `continuation_invalid`.
- A `Tests` section whose total is a lower bound (including one left incomplete
  by the 8-per-owner loose test file cap or by excluded fixture, testdata,
  example or sample folders under Decision 195) is not settled and issues no
  continuation token. Narrowing by component or folder helps when several
  components or folders share the section, not when one owner already has more
  than 8 loose test files.
- While a folder is silent, nobody can compare the state of a resumed page. A
  detail page then shows no claim, candidate or token, whatever its position is
  and whatever the request centers on, and its totals are lower bounds. A briefing
  starts at that folder, with its gap and the totals and without a claim, a
  candidate or a token. A token that was issued while the same folder was already
  without an answer binds exactly that state, so its briefing continues.
- `verification` holds the live check of each cited file. It is outside the
  claims, so equal inputs give equal claims.

### `map`, `verify`, references and the outline (T11)

These answer inside the same executor and share its scope, custody, token,
byte limit and delivery. The shapes, the reference token and the rules are in
`crates/airk-core/src/change_map/CONTRACT.md`.

**Map** (`evidence_read/map.rs`)

- The rules run in the service over the whole selection. They ask for a lookup
  when they need it. Each folder's worker answers its part of a round from one
  publication, and the rules run again until nothing is open. A part longer than
  32 KiB of encoded questions goes in several calls, so a call stays below the
  limit of the worker's frame, which also holds the selection and the access. One
  question of that length is never sent and counts as cut.
  There are at most 16 rounds. One fifth of the time, at most 10 seconds, is kept
  for the checks and the reply.
- A folder that answers from two publications within one map ends the read with
  `scoped_read_unavailable`, or with the refusal of the page or context that it
  changed. No map describes two publications of one folder.
- A lookup that the time, the bytes or the rounds cut is an open lookup. The map
  then has a lower bound, no token and a `time_budget` or `size_budget` gap. It
  never states a unique, a missing or an outside definition from it. For a
  plain name, each definition that a folder did name stays.
- A folder without an answer is a gap, as for a search, and no total is exact
  beside it. Finished answers stay when the time for lookups ends, and lookups
  that are open or did not start are cuts. A folder that was asked and never said
  anything counts as one without an answer, so what another folder proved keeps
  its rows. A map without any answer is `read_attempt_expired`.
- A selected location that cannot be proved makes the map incomplete before
  anything is called unique, exact or continued.
- A page token binds the version of every rule that ran and
  `airk.map.evidence/3`. A map whose order is not settled issues none.
- After the page is cut, each folder looks at the live files that the page
  cites. `verification` holds the result beside the relationships, as it does
  for `search` and `overview`. The page is cut under the longest check, so its
  rows do not depend on what a check says. The publications are compared after
  the last check too.
- A folder that was not `current` in one answer of a reply is not `current` in
  that reply.
- A path target is a published path, with the alias of an additional root.

**Verify** (`evidence_read/verify.rs`)

- The folder of the reference looks at the cited file as it is now, through the
  guarded source read. The index alone never answers. The whole file is compared,
  so a change outside the cited passage is `changed`.
- The cited path decides first: with the cited content it is `matched`, with other
  content `changed`, also when a copy with the old content lies elsewhere.
- Only when the file is proved gone does every selected folder look for its
  content among the files that its index lists with it, and checks each of them
  live. It is `moved` when a complete lookup finds exactly one that still has the
  content, and `missing` when it finds none or several. The number of several
  copies is told to the owner only. No other file is read, so a file that got the
  content after the last index run is not found.
- A listed file that was changed or removed, the cited one included, lowers the
  freshness of its folder in this reply.
- `cause` says why a reference is `unchecked`. `unreadable`: the file cannot be
  read, a link or an unfinished walk stands in the way, or the source root has no
  complete scan record or is another directory now. `search_incomplete`: the file
  is gone, and the lookup was cut or a folder did not answer. `not_indexed`: see
  the next point.
- No byte of a file that the index does not hold is ever read. For a place that
  the index does not hold, an agent whose access covers the whole folder gets
  `unchecked` with `not_indexed`, and AIRK does not look at the disk for it. That
  is the same for an invented, a removed, a new and an ignored file. In any other
  folder an agent gets `scoped_read_unavailable`. For an owner AIRK looks whether
  something stands there: then `not_indexed`, otherwise the lookup for its content
  decides between `moved` and `missing`.
- Copies are looked for in pages with a fixed budget. Every gap of a folder keeps
  the lookup incomplete.

**Cited reads and outlines** (`evidence_read/passage.rs`)

- `read` takes exactly one of a path and a reference. A reference is read only
  while the index holds the cited content at the cited place. Otherwise the
  refusal is `reference_changed`.
- A read whose first line lies after the last line of the indexed file is
  `invalid_arguments`. Its text gives the number of indexed lines and the
  lines to choose from, for the owner and for an agent. The worker counts the
  lines after the reader's access to the file, and sends the count only with
  this refusal.
- An outline lists the definitions of a code file or the headings of a document
  in file order, up to 100 entries on a page, with common page tokens. A file without
  either gives an exact total of zero.

**References**

| Code | When |
|---|---|
| `reference_invalid` | The token is too long, damaged, of another version or not in its one spelling. No folder is asked. An agent gets the same code |
| `reference_changed` | The index holds other content at the cited place. The guidance names `airk verify` |
| `reference_not_found` | The owner's selection has no such place |

An agent gets `scoped_read_unavailable` for a reference outside its access, for
one to a file that was removed and for one that names no indexed place. For a
file that it may read and whose content changed, it gets `reference_changed`
with text that names a read by `path` and a new search, because an agent has no
tool that verifies a reference. Access is checked before anything is looked up
and again at delivery, as for every read.

`crates/airk-core/src/evidence_read/schema.rs` emits the schema of the evidence
request, reply and error and of the folder tree's request and reply, as they
serialize. `packages/contracts-gen/evidence.schema.json` pins it, and
`python scripts/dev/contract_types.py evidence --write` renders `evidence.ts`.

### Evidence for the browser

`browser_evidence.rs` is the hook behind `evidence.read` and
`evidence.locations`. The Admin plane admits the session and holds it through
delivery. The hook narrows the call to the time of the operation and calls the
same executor with `ReadAudience::Owner`. No other loopback route reaches it.
[Admin plane](../../../airk-https/src/admin_plane/CONTRACT.md#evidence)

`indexes.status` resolves the whole folder for its owner in the same way
(`tools_call::owner_folder`). It does not follow the folder's sharing with
agents, so a folder that agents may not read still shows its state in Admin.

### Missing exclusions

`CatalogMissingExclusions` is a separate owner read. The request names the
index ID, catalog namespace and expected revision. The result includes the
checked policy digest and can carry `missing_exclusions` for saved user and
size exclusions. The read proves all enabled source roots against the last
complete scan in the current index incarnation and registration. It checks
only the named components, without following links or reading file contents.
A definite miss needs a readable parent and the policy's native case rules.
The live names must still reach the same root and parent. A changed catalog
revision or policy discards the observation. A folder lookup has at most
500 ms. The initial policy read, the index proof and the disk look share
the first 400 ms. The last 100 ms are reserved for rechecking the policy.
A completed lookup returns right away. The ordinary index and policy
replies stay independent of the check.

A first membership page filtered to one group can carry the same report.
Its required lookup settles first. The optional check uses the reviewed root
and the spelling from that lookup, then proves the miss or changed spelling
under the same root. It has one allowance of at most 100 ms across the
reply. A group without exclusions waits for no optional lookup, including
when its first page has a continuation.

Both checks share a separate pool of four probes, two on a drive and one on
each source folder. A native call that hangs holds its own slot until the
system returns. The probe starts no further calls after its deadline. The
report gives `total`, `truncated` and up to 128 paths, each with folder and
source root IDs. It fits the existing reply bounds. An uncertain or incomplete
observation never counts as missing, and a shortened report gives a lower
bound. With no confirmed miss the field is absent. The check writes no state.
Search, refresh, group admission and MCP replies keep their existing rules.

The owner's folder read, and only this one, may also carry `renamed`
([Decision 210](../../../../docs/campaigns/workbench-v2/decisions.md)). It is beside
`missing_exclusions`, so a group page cannot carry it.

- `folders` has the old and the new path of excluded folders that lie elsewhere in
  their source folder. A pair is there only if the disk shows the folder at the new
  path and not at the old one now. A folder that moved with an excluded folder
  around it is not listed.
- `untracked` has folders that AIRK could not find again after a rename.
- `unplaced` has folders that are missing in a restored or replaced source folder.
  The index is not updated while there is one.
- `renamed_total`, `untracked_total` and `unplaced_total` count each kind by itself.
  Together with `missing_exclusions` the lists have at most 128 rows. `unplaced` gets
  its rows and its bytes first, then the missing paths, `untracked` and `folders`, so
  missing paths never hide why the updates are paused. `truncated` says that a list
  is shorter than its total or that a total can be too small.
- A path in one of these lists is not in `missing_exclusions`. Between a rename and
  the end of the next complete scan, AIRK does not know the new place yet, so the
  path can be in `missing_exclusions` for that time.

It shares the 500 ms, the probe pool and the frame bound of the read. Nothing of it
is stored or logged, and a refusal never names a new path.
Tests: `missing_exclusions::renamed::tests` and, in `airk-cli`,
`combined_reads::renamed_exclusion`.

### Personal skills for the browser

The service never writes agent settings. For a signed-in Admin session it
installs, updates and removes the released skills in the known personal folders.
`run_resident` gives the Admin plane the account's profile and the canonical
state folder of this installation, where the receipts are. No index, source or
catalog takes part. The service reads `CLAUDE_CONFIG_DIR`, `COPILOT_HOME` and
`CODEX_HOME` in its own environment. If a terminal has other values, the
folder on the page can differ from the one of `airk skills`. Both show it before
a change. [Admin plane](../../../airk-https/src/admin_plane/CONTRACT.md#personal-skills)

## Folder tree (`LocationTree`)

`ControlMethod::LocationTree` is an owner read on the protected pipe. The
browser session of the owner reaches it as `evidence.locations`. The editor
session and agents cannot call it. The request
holds a base, the locations inside it, the tree input, limits, an optional page
token and the deadline of the call. Defaults are 100 rows, one level, 120 s and
256 KiB; the ceilings are 500 rows, 16 levels, 120 s and 1 MiB. A value above its
ceiling refuses with `invalid_arguments`.

- The base, its locations and the custody are those of the evidence executor (`evidence_read`), so a folder, a group, or a stored
  default that combines several resolves as it does for Find and Read. Every
  rule of a group applies, and a group in review refuses with
  `group_review_required`. The reviewed places that the tree uses are looked at
  when the read starts, as for Find and Read, and a look without an answer ends as
  an expired tree read ends. The refusal `selection_unavailable` no longer
  answers this method.
- The rows come from the published files of one publication for each
  selected folder. No source directory is opened. Deleted, excluded and never
  indexed directories do not appear.
- The folders are read one after another in the order of their index IDs, each
  within its share of the time left. The page continues from one folder into
  the next, its total covers the whole selection, and its token binds the
  publication of every folder that was read. With a `parent`, only the folder
  that holds it is read.
- A folder without a publication, or one whose worker could not answer, is a
  `member_unavailable` gap: the others still show their rows, the total is
  `at_least` and there is no page token. The gap of a folder that was never
  indexed has `"cause": "not_indexed"`, as in a search. When no folder has a
  publication, a tree that names no location or parent succeeds with these gaps
  and no rows. One that names a location or a parent refuses with
  `scoped_read_unavailable`, because the first publication may bring the place.
  When a fault stopped every folder, the read fails, and with
  `worker_start_exhausted` when a worker used up its starts. Folders that only
  [did not start](#a-folder-that-did-not-start) are gaps for the owner of a group.
- While a folder did not answer, nothing is decided about a page token: the
  resumed page is partial, with no rows and no token. A folder that answers
  without a publication after it proved the selection from one has changed, so
  the token is stale, before its position is judged.
- A refusal that the folders decided describes the published tree that was
  examined, as a page does, and stands when a newer publication follows. A
  catalog change that ends custody interrupts the reply. Proven withdrawal of
  its folder or group scope leaves only `scoped_read_unavailable`.
- Repository facts come from the stored source boundaries. A source root without
  an entry was never examined: it has no repository rows, each of its rows has
  `repository_uncertain`, and a repository location in it refuses with
  `repository_unresolved`.
- A count that stops early, at the time limit or at 262,144 directories, reports
  `at_least` and issues no page token.
- Coverage comes from the same parent-narrowed authorized view as the rows. A
  gap is clipped to that view, dropped inside an exclusion, and a root without a
  trusted roster is reported at the view itself, so no path outside the view is
  disclosed. A gap below a nested repository that an arm stops at is outside
  that arm and is dropped. A gap whose directory the folder's permanent read
  policy does not accept is not named; the reply carries one anonymous
  `restricted` gap instead, so the coverage still says that something is
  incomplete.
- The whole serialized reply stays within `max_bytes`. Rows are admitted only
  while they fit with the envelope, its token and its coverage. When named gaps
  leave no room for a row, they give way to a `size_budget` gap and the rows are
  tried again. When still no row fits, the reply carries a `size_budget` gap and
  no page token, so a page never repeats its own position; when even the
  envelope cannot fit, the read refuses with the limits refusal. A token is
  issued only when at least one row advanced the position.
- A resumed request is checked against its token before anything about the
  base is resolved. A removed base or alias, an unknown location, a group that
  now needs review, or a selection that lost its publication answers a
  resumed request with the token's own refusal:
  `continuation_invalid`, then `continuation_mismatch`, otherwise
  `stale_continuation`. Without a token those cases keep their own refusals.
- The time limit narrows the deadline once, at the start of the read. The same
  narrowed deadline bounds listing, opening and releasing the folder session,
  preparing the page and every write; a step that outlives it ends the read. No step of a write reads storage.
- The read is the owner's: its custody is an Admin selection with the owner's
  policy authority, held by the delivery guard until the last byte is written,
  including for a resumed page. The worker reads under an agent lease that the
  catalog gate records as backed by that custody (`register_owner_read`). An
  edit of agent availability alone neither revokes that lease nor ends the
  owner's kept issue (`check_owner_issue` compares an owner basis that only
  other catalog changes advance), so once the worker's session is open it
  interrupts neither the worker read nor delivery. Opening that session still
  checks the exact catalog revision, so an availability edit before or during
  the worker's connection can refuse the read; that transition is a phase-pair
  case. Any other catalog change, a change of the folder's sources or of its
  permanent policy, or a lost owner selection, revokes both: before the first
  byte it refuses with `scoped_read_unavailable`, and after writing has begun
  it ends the reply.
- No publication is held. Delivery follows the rule of the evidence executor: a
  batch that is published before the first byte or between two writes changes
  nothing of the page, and the reply names the publication of each folder that it
  shows. Each write checks the read deadline and, under the gate, the owner's
  issue and selection. Tests:
  `catalog_admission::tests::an_owner_read_survives_an_availability_edit_and_nothing_else`,
  `source_delivery::tests::lost_access_ends_the_reply_at_the_write_that_was_waiting`,
  `source_delivery::tests::the_configured_deadline_ends_the_reply_through_the_real_writer`,
  and, in `airk-cli/tests/combined_reads/evidence_delivery.rs` with a real store,
  `reads_answer_from_the_publication_while_a_writer_holds_the_index`,
  `a_waiting_answer_survives_a_new_publication_and_not_the_loss_of_access`,
  `browser_evidence_preserves_the_complete_native_reply` and
  `a_folder_trees_refusal_describes_the_tree_that_it_examined`.
  The full journey through a running service, a real worker and the protected
  pipe is a phase-pair case, listed in the T06c r3 receipt.

## Plain-HTTP loopback (23 November 2026, local trust plan C, change-log entry 71)

- The HTTP owner (`service_runtime/http.rs`) binds the retained loopback
  socket and publishes the endpoint descriptor with no TLS identity: no CA,
  leaf, renewal or `ca_sha256`/`certificate_sha256`. `refresh` republishes only
  a changed state. The admin trust inspection and M18 `HttpIssuerRotation` are
  removed, and startup no longer refuses a pending issuer rotation.
- The owner tries the saved port, or the preferred port if there is no record.
  If the bind reports address in use, or Windows reports Winsock `WSAEACCES`
  (10013), it tries once for an OS-assigned IPv4 loopback port. Other errors
  and any failure of that second bind end startup with the bind error.
- The published URL and the gateway's Host and browser Origin checks use
  the port of the retained socket. Clients discover that URL from the current
  publication. The service leaves agent settings to their owners. If the port
  changes, users can regenerate the affected MCP entries with the current URL.
- Upgrade: `http_endpoint::load_saved` reads an HTTPS build's endpoint record
  as `SavedEndpoint::Legacy`. The same port selection applies. The owner
  uses the next generation and chains `predecessor_digest` to the legacy
  record's digest (`publish_descriptor` accepts that predecessor). Setup's
  `retire_legacy_trust` step owns the old CA and TLS files in the user's session.

### Authenticated window renewal diagnostics

Decision 70 permits a terminal to report a closed connection class on W2. The window plane validates the existing window and lease first. The service writer records `ConnectionFailed` with only the enum's wire name. The three classes have independent service-wide rate limits of one report per window TTL. The advisory field has no effect on opening, renewal, grants, authorization or deadlines. The ordinary renewal omits it. The generated schema and wire examples live in [the I1 fixture](../../../../fixtures/split/i1/window_connection.json). Regenerate with the `window_renew_contract` Rust test and `AIRK_WINDOW_RENEW_VECTOR_OUTPUT` pointing to that fixture.

## Registry journal and startup

[Decision 91](../../../../docs/campaigns/workbench-v2/decisions.md) puts the
live service registry in WAL mode on a fixed local volume. The native lease
owner settles an existing WAL before lifecycle and catalog admission.
Startup reads the saved explicit Stop through the read-only registry after
recovery and any lifecycle admission. A new or DELETE-mode registry switches
after any first-start Genesis and before
catalog supervision or worker admission. Startup surfaces typed filesystem
refusals and records the error chain in owner-private diagnostics. Read
deadlines and request retry rules continue to apply to recovery contention.

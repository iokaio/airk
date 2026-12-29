# Canonical project connection reads

`Connection::exchange` carries the original bounded read attempt. The Host
owns scope admission and the native worker checks the selected authority.
The closed Query envelope refuses unrecognized fields.

## Combined member deadlines

The original request bounds readiness and delivery for the whole selection.
An ordinary member starts its execution share after admission to its scoped
worker channel. The earlier of that share and the original parent deadline
bounds execution. A combined Find or Related read starts the share inside
the worker after acquiring its publication reader. Count and byte limits,
admission capacity, cancellation, settlement and source-policy fences still
apply at their respective boundaries. [Decision 89](../../../../docs/campaigns/workbench-v2/combined-read-rework.md)

A failed combined status observation can retain bounded phase timestamps in
the owner-private diagnostic ring. The timeline covers snapshot queueing and
execution, each member's channel wait, grant and attachment, the request
and reply flushes, worker broker admission, and the status handler's
source-policy, publication reader, and rebuild observations. In-process
worker phases match the exact private channel, scoped authority and read
attempt. The trace uses the original observation cutoff and keeps
phase details outside the reply. After the full HTTP or native reply flushes,
the transport submits the trace to the bounded diagnostic writer without
waiting. A full or unavailable queue drops the trace.

## Failed protected evidence member exchange

When the protected owner pipe enables member exchange-loss reporting, a closed
failed channel immediately reports member failure to the read composer. The
native exchange owner keeps the context and its custody while the supervisor
settles accepted work by exact worker reap. The failed channel is unusable and
its query is never resubmitted. The original deadline and delivery fences
govern the answer.

## D06 accepted read and connection admission are separate clocks

The existing55-second client reuse cutoff and60-second native broker/worker
connection admission expiry remain unchanged. They decide whether a NEW query
may be submitted/admitted; neither rewrites the original accepted read budget.
An admitted read keeps its original monotonic parent, request ID, cancellation
and immutable source binding through native completion and delivery. The
caller-provided deadline and the operation's hard-reap boundary apply to the
accepted read.

Connection reuse remains fresh/healthy and source-ticket checked before the
first frame. A cached connection is not replaced merely because its admission
expiry precedes the parent read deadline: the broker owns actual acceptance.
After acceptance, expiration of the admission window prohibits further queries
on that connection, while the existing owner awaits the accepted native result.
Delivery still refuses caller expiry/cancellation and actual nonce, catalog,
installed source scope, configuration or publication changes. The connection
admission clock never grants source authority or permits expired scope delivery.

Injected-clock regressions distinguish accepted completion at70s under the same
120s parent from refused new submission after55s; parent expiry/cancellation
still refuse. An actual local IPC case preserves the captured120s absolute wire
expiry/request/arguments exactly rather than narrowing it to55s. No model runs.

## Concurrent reads before the first worker is known

Several reads can start before the frontend knows which worker will serve them.
When one read authenticates a worker, other reads that started without a known
worker may join that first binding. They cannot join a replacement.

After a read gets a channel, `after_evidence_wait` checks its ticket. Before
each Health request, Connect request or in-process selection grant,
`admit_setup` decides whether that step may start. Both use `setup_authority`
while holding the scope lock and then the authority lock. Both release the
locks before awaiting I/O.

The owner must be open, the ticket live and the scope unchanged. The authority
generation must match the ticket unless the ticket started without a known
worker and the first worker has since advanced the generation by exactly one.

Joining during setup permits no query. `authenticated_worker` returns a ticket
for the actual worker. Before submission, `ticket_current` and `admit_ticket`
require that exact authority. A retired evidence request returns
`direct_query_setup` with `query_submitted: false` without retrying setup.
Exhausted setup retries can produce the same reply.

The tests cover joining and replacement in
`unbound_waiters_join_only_the_first_matching_authority`,
`a_cold_ticket_joins_only_the_first_worker_at_setup_admission`,
`cold_setup_connects_to_the_first_worker_and_stops_at_its_replacement` and
`cold_selection_setup_asks_for_a_grant_only_under_the_first_worker`.
`configured_parallel_channels_submit_all_requests_before_any_reply` checks
that all configured channels can submit before the first reply.

## Typed setup transients (23 November 2026, change-log entry 67)

`setup_retryable` also recognizes the typed pre-query transients that the
in-process selection and open admissions return: Supervisor
`ConnectionSetupPending`, catalog-control `CatalogRevisionChanged`,
`CatalogClockPending` and `CatalogAdmissionPending`. They are retried within
the existing setup budget and, when it runs out, reported with
`retryable: true`. A `ScopeReadRefused` and any untyped text stay final.
Test: `typed_in_process_setup_transients_are_retryable`.

A folder save, an applying policy or a change to the captured catalog
revision ends selection setup immediately with its own retryable result.
The caller can start a fresh read after the change settles.

Gap closed 6 December 2026 (1.8.220 gate, G3 rerun): the window selection
connect made one attempt and returned the first transient to the caller.
An installed `airk search` failed with `scoped_connection_unavailable`
right after the munarium worker stopped while idle
(`scoped_connect_previous_workers_draining`). The selection connect now
uses the same `retry_setup` budget as the brokered path. Each attempt takes
a fresh in-process grant and submits no query. Test:
`selection_setup_retries_a_draining_worker_with_a_fresh_grant`.

Change-log entry 68 part 5: `ConnectionSetupPending::RestartBackoff` is the
exception. The supervisor holds a restart backoff only after the project's
last start failed, and the read that met that failure is refused with
`retryable: false` (`project startup failed or timed out`). A read during the
backoff reports the same failed start, so it is final too; the answer no
longer depends on which read came first. The supervisor's three-attempt
automatic restart budget is unchanged. Test:
`a_restart_backoff_after_a_failed_start_is_final_like_the_failed_start`;
integration: `combined_reads` `deleted_source_recovery`.

A selection setup that carries the service's `FolderNotStarted` mark is refused
with `project_restart_backoff` instead of the general
`scoped_connection_unavailable`. The mark is attached for the owner only, so an
agent and a session without an audience keep the general code. The mark is judged
last: an exhausted start, a folder save, an applying policy and a busy registry
keep their own codes. `retryable`, the wait, the number of attempts, their
sleeps and the log code are those of the error below the mark. A read that is
retried until its deadline still ends as `read_attempt_expired`. The service's
`FolderStartsUsedUp` mark is judged after it by the same rules and gives the
refusal of an exhausted circuit, which is final. Test:
`a_folder_that_did_not_start_is_named_only_when_marked_for_the_owner`.

A native selection setup owns its resident demand across fresh-grant retries.
When setup ends, its demand ends even if the caller sent no separate cancel
message. An earlier waiting folder can reserve one free place for up to
500 ms after its last admission attempt. Other free places remain available.
A single-folder status call caps setup retry sleeps at 300 ms
within its existing three-second call deadline. That deadline includes the
owner leaving, admission of a replacement and the status read.

A terminal scoped connection setup failure writes a `connection_failed` service
log record. Its code identifies the setup class and includes the numeric OS or
SQLite code when available. Project and job fields are empty. The original
startup and recovery-accounting errors are recorded by the supervisor in
the private ring.

Registry contention during setup uses the existing pre-query retry budget.
An exhausted read returns `registry_busy` with retry guidance. A durably
exhausted worker circuit returns `worker_start_exhausted` and directs the user
to the startup log and project restart. Brokered Connect restores that
terminal refusal to the same typed frontend error. Its direct read includes
the native message, `retryable: false` and `query_submitted: false`.
Scoped reads also retain their unconfirmed selector.

The usage, settings and validation document collector (`usage_client.rs`)
collects a read-only document again from its first page when a newer
publication lands under the same scope during pagination, at most three
collections; a publication still moving is `publication_busy`. A changed
scope is still a failure. Test:
`usage_client::pagination_tests::a_newer_publication_during_pagination_is_the_typed_restart`
(the header comparison; the restart loop itself is not exercised).

## Scoped status while a worker waits for memory (decision 99)

The supervisor distinguishes an open slot without sufficient worker memory
(`memory_budget`) from a full resident cap, memory pressure, or policy.
Single-index scoped status returns that admission reason before a retry or
a worker query. It uses the existing successful status envelope with
`health` and `index_state` set to `unknown` and null publication and counts.
The requested selector stays unconfirmed because no index was observed.
The existing `index_error` carries `code: memory_budget`, `stage: setup`,
`retryable: true` and the message “Waiting for memory”. The browser and
CLI present this state directly. A later status request can observe
readiness once memory admission succeeds. Evidence and combined reads
retain their existing retry and observation rules.

## Service-starting status (6 December 2026, coordinator contract decision)

The 1.9 gate found that a scoped `index status` read during the first
minutes after a service start or upgrade could miss its ten-second setup
or two-second observation deadline. It then returned the retryable
`scoped_status_timeout` refusal. The user chose a typed starting status
instead; the coordinator approved this wire change.

Each scoped status request gets its own `airk_mcp::remote::StatusDispatch`
record, a task-local scoped around that request's native call only. When
`Backend` dispatches an `airk_status` request on a connection, it records
that connection's service incarnation (`WorkerIdentity.service`) in the
current request's record. No backend-wide or latest-wins record exists.
When the request's three-second observation deadline expires, the scoped
handler (`airk_mcp::unified::service_starting`) passes the instance from
that request's own record to `RemoteTools::service_startup`, and wrappers
forward it. A request that reached no connection of its own records
nothing, sends no probe and keeps its refusal. This includes every
ten-second setup timeout.

The probe sends `Health` with that `expected_instance`, so another
incarnation answers `service_instance_changed`. The reply must also name
that instance and the matched version. The probe is bounded to 500 ms.
This is incarnation correlation over the existing same-account control
channel (decision 24), not peer attestation. If the uptime is below the
five-minute startup window, the read returns a successful status:

- `health` and `index_state` are `unknown`.
- `publication`, `files` and `chunks` are null.
- There is no `scope_observation`. `requested_scope` is unconfirmed, as
  in a refusal.
- `index_error` has `code: service_starting`, `stage: observation`,
  `retryable: true`, a message, and
  `warm_up: {uptime_ms, startup_window_ms}`.

An unknown uptime, an uptime at or above the window, every typed native
refusal and every non-deadline failure keep their existing refusals.
On 11 December 2026, the owner raised the scoped observation deadline to
three seconds. Cold setup allows ten seconds. The window measures service
uptime. The status leaves index readiness and model warm-up unobserved.

CLI text and JSON, MCP and the Admin native call all return this one
body. The Admin pages, in the browser and in VS Code, say that AIRK is
starting and that the state of the index follows. Combined (multi-index)
status keeps `combined_status_timeout`.

The independent cases are in `fixtures/wire/service_starting_status.py`
and the JSON it writes. Rust test:
`status_deadlines_during_service_warm_up_report_starting_and_never_an_index`.
After warm-up and refusal test:
`status_after_warm_up_is_the_native_status_and_real_refusals_still_refuse`.
The installed suite's G1
step `10-after-index` first polls this status every 5 s before one
absolute `-StartupDeadlineSeconds` deadline (300 by default). Each
probe's wall limit is the time left, and a probe finishing after the
deadline fails whatever it returns. Any refusal fails without a retry.

## Decision 89 · Combined member delivery

For an in-process index owner, one member exchange can return the published source roots and aliases associated with its evidence. The frontend binds a private return slot to the actual worker, installed scope, tool and emitted read attempt. The worker claims it after broker admission. A new submission gets its own slot. Only metadata from the accepted submission becomes available to composition after the ordinary reply passes its delivery fence. Kernel retains the SQLite reader. Resuming a cursor uses the scoped source-projection operation to check every stored member token.

The combined frontend checks the member token and scope fingerprint before using the metadata. Final delivery checks the admitted catalog revision and namespace, pending mutation fences and applied source policies, including policies observed before a Window narrowed its indexes. The existing issue ticket and live grant cover the receipt. The outer transport fences the actual write.

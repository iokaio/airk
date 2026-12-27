# Project worker diagnostic context

The worker preserves Core job outcomes and Kernel's fixed indexing failure
stages; raw causes remain in Host's private failure-detail ring. Public job and
log summaries contain the same content-free code, without source paths or raw
exception text.

Index and Reconcile call the same native Kernel entry point. Corrupt plain
scope metadata yields `index_current_scope_metadata_incomplete` at the scope
read before publication. The store marks proven damage of an index as
`CorruptIndex` on top of the JSON, SQLite or file system error that shows it, so
the code still comes from that error. The exact private
cause, typed recovery markers, SourceUnavailable recovery and Repair's
approved-source mapping remain with their existing owners.

The focused tests corrupt one metadata input at a time, observe direct source
indexing and both worker execution paths, then restore the original bytes.
They check the exact public code and private cause, preserved source bytes,
and unchanged committed publication.

A post-publication object sweep can fail after the index job has
committed. That job retains its successful outcome and reported revision.
The maintenance observation records the failure and the private diagnostic
ring receives the raw cause under `current_object_cleanup_failed`. The same
holds for the committed index's description: a failure to read it is logged as
`committed_job_description_failed` and changes no outcome.

## A job interrupted around its commit

A complete scan commits its reconciliation record with its final batch, and the
registry settles the job afterwards. A worker that starts with an unsettled full
scan reads that record before any new claim. There are three outcomes:

- The record names this job and attempt: the job is settled as succeeded, with
  the publication of the record.
- The record was read and is absent or names another job or attempt: the job
  gets its ordinary retry.
- The record could not be read: the job stays unsettled and no other job of the
  project starts. The worker reads again after about two and four seconds. Each
  failed read is charged to the project's existing work budget, and the third
  ends the job as failed with the reason of the read. Once the job is settled,
  whatever its outcome, these charges are cleared. Other failed work in that
  budget stays. They are kept as `scan:<project>` beside `work:<project>`.

Before any of this a worker opens the collection, checks its format and reads
the receipt of its last rebuild. If someone else holds the collection then, the
worker leaves without settling or claiming anything. The supervisor starts it
again after the first ordinary delay, two seconds, for as long as the lock is
held, and charges no failed start. Nothing else in that folder could run
without that lock. Every other error at that point keeps its charge.

## A check that waits after the service starts

An automatic check whose kernel call returns `StartupWait` ran nothing and
failed nothing. `defer_startup_wait` returns its job to pending through the
registry's `defer_startup_check` and settles it no other way (Decision 186).
The [registry contract](../../../airk-store/src/service/registry/CONTRACT.md)
defines the wait.

## Project startup and recovery accounting

The supervisor reconciles each project's circuit with the durable recovery
budget before it starts an owner. A zero count clears any cached circuit. A
failed accounting write leaves the last confirmed count in force. The
supervisor records the full error chain privately and never treats a failed
write as a charge. A registry contention error reported by the new owner
during startup is a pre-query transient and carries no worker failure charge.
So is contention on the collection during activation. Its wait leaves the
count as it was and ends when a saved count differs from it.

A catalog control carrier can disconnect as its idle owner closes. When the
supervisor observes that exact owner exit successfully, connection setup reports
the existing draining state until the normal reap path retires the owner and
its scope. A missing reply to a scoped install or grant after a confirmed
successful exit is still pre-query setup. That owner can no longer use the
scope or deliver the grant. Its pending exchange remains owned until reap.
Other accepted commands with missing replies retain their unknown outcomes.
An unknown exit or an invalid reply retains its failure disposition.
A worker already in resource drain receives no new catalog polling or work
grants.

The startup error is communicated on the in-process owner channel before the
reply stream closes. Once the startup receiver has closed, the owner thread
keeps the error for opt-in private exit diagnostics. Public log rows carry a
fixed class or a numeric SQLite or filesystem code. The private failure-detail
ring keeps the cause chain for startup, activation and accounting errors. A committed exhausted
circuit returns `worker_start_exhausted` through both brokered Connect and
selection admission. After inspecting its log, an operator can request a
project worker restart to clear the saved count. A
service restart reloads the durable budget and clears a volatile circuit for
a project whose durable count is zero.

A start that gave no answer within its existing limit carries the in-process
marker `ProjectStartUnanswered`. The only evidence for it is the timeout of that
start's own reply, before the owner said that it is ready or during activation.
An owner that reported an error, a held index, a full disk, a full queue, a
capacity wait, a cleanup owner and an ordinary idle exit never carry it. A
missing worker identity is no evidence either: an owner that was ready can still
fail to answer its activation. The supervisor keeps the project's last outcome in
memory only and adds the marker to that failed start, to
`ConnectionSetupPending::Draining` while its owner is leaving, and to
`ConnectionSetupPending::RestartBackoff` before the next start. A start that
answers, or fails with an error of its own, clears it. The marker says nothing
about why the owner waited. It changes no charge, delay, retry, log code or
brokered reply, and an exhausted circuit never carries it.

When the last allowed start gave no answer, `ConnectionSetupPending::Draining`
carries `LastStartUnanswered` instead until its owner has left, also while that
owner is quarantined. The marker changes as little as the other one. An owner
that leaves in the ordinary way does not carry it, whatever the circuit says.
Tests: `unanswered_start_tests`.

Before acknowledging activation, a project worker tries to seed its fenced
freshness cache. It reads the continuity board first and samples the existing
registry connection without waiting for SQLite locks. An unreadable sample or
cache update failure leaves freshness unavailable until a regular poll supplies
it. The worker skips the initial sample whenever source work is waiting.
Neither grants nor scope installation require a sample. This uses the existing
activation exchange and applies to all project worker grants,
including catalog reads. It neither resets the idle timer nor consumes a
work-status reply.

## Giving up an idle resident place

When a foreground read needs a resident place, the supervisor may ask the least
recently used eligible owner to leave. Real grants, connections and jobs drive
the order. Polling status and renewing a lease do not change it. Background
jobs do not ask owners to leave. The normal 15-second idle timeout still applies
when no foreground read needs the place.

The owner checks its live connections, active queries, issued grants,
uncollected job results, pending and running jobs and maintenance before
agreeing. A job that a departed owner left running counts, because this owner
may still wait to settle it. The supervisor asks no owner with such a job. An
installed selection with no session or pending grant does not keep an owner
resident. The supervisor serializes the offer against the full scope-install
and grant turn. If a new setup arrives before the owner agrees, it cancels the
offer. After the owner agrees, setup for that folder waits for the exact
generation to exit and takes a new grant within its original deadline.

The supervisor retains the resident charge and custody until the native exit
and reap are proved. A clean idle exit does not count as a worker failure.
An offer belongs to a live setup attempt. Cancellation, expiry or abandonment
before agreement removes its authority to retire the owner. Single-call
brokerage holds its offer for up to one second from issue. If another owner
frees a place while an offer is provisional, admission withdraws it. An
accepted exit uses the ordinary stop, drain and quarantine deadlines, and
the supervisor tracks the exact owner until its charge is released.

## Synchronous optional-control callbacks and async IO

Focus application/ranking and Context application/action/next-read callbacks
are synchronous Kernel interfaces over the existing native control client.
They can be invoked from the project owner's async driver as well as a blocking
worker. Direct ambient Handle::block_on inside an entered runtime is forbidden.
Every sibling callback uses one shared driver bridge; callback-specific request,
instance/worker/authority checks, single-attempt transport, original absolute
deadlines and typed source refusals remain unchanged.

The production project owner has a two-worker multithread Tokio runtime. The
bridge yields its async worker through block_in_place and drives the callback on
that same runtime handle. A caller outside Tokio uses a local current-thread IO
driver. An entered current-thread caller uses one joined scoped IO-driver thread;
block_in_place is never attempted there. Factories construct timers/IO futures
inside the selected driver, and no work detaches or outlives the synchronous
callback. No permanent per-session runtime/thread, process, global queue, retry,
new request budget or authority is introduced. Existing admission bounds callers.

The direct embedding-pool connector's Score/load/status/settlement operations
already use their own bounded airk-pool-client communication thread/runtime and
remain unchanged. Runtime bundle/work observations remain async. Native model
execution, lease/reservations and completion/drain stay under their existing
owning service; this transport bridge creates no inference owner.

Native I1 QueryResult embeds the existing closed MCP-shaped tool result
(content, optional structuredContent and isError). The negotiated public SDK
resultType discriminator belongs to the outer MCP transport, not this native
frame. Normal LocalTools dispatch already omits it; worker-level early scoped
and recognized unscoped error serialization must omit it too. Keep every error
body, scope observation, retry flag and native-body distinction unchanged.
Kernel closed-envelope sizing continues to refuse arbitrary extensions; no
frame/allocation increase or unknown-field trimming is authorized.

Cheap proof: response_tests::early_worker_errors_use_closed_native_envelopes
constructs real SDK refusals, demonstrates the SDK discriminator, then checks
actual worker helpers against Kernel context_member_payload_bytes without a
model/worker process. A framing correction does not establish that an underlying
member operation succeeded or authorize replay.

## D06 connection admission does not shorten an accepted read parent

The60-second broker connection authorization and matching worker admission check
are unchanged and continue to refuse every new query after expiry. The already
accepted query retains its original decoded ReadAttemptBudget. A connection admitted
near its end may finish its one accepted bounded operation while remaining
unusable for another query. Broker already retains active expired connections
until actual finish; cancellation/disconnect never fabricates completion.

The worker uses the operation and caller deadlines for accepted reads. Every
native application, source/selection/configuration callback and delivery poll
keeps its actual authority/liveness checks. Revoked or expired installed scope
cannot be delivered. No Window TTL, installed-scope lifetime, grant TTL or
55-second frontend reuse policy changes. The administrative native read sibling
already preserves its accepted120-second read beyond a pre-submit55s check.

Cheap controls preserve the captured wire parent/identity on decode and use
injected broker time to prove an accepted query can settle after admission
expiry while a new one is refused. These establish clock ownership and no-replay
behavior; they do not qualify a model, live service or real R154 outcome.


## Parse reply frame (26 November 2026)

A worker query for `airk_parse`/`parse` writes, and the frontend reads, its
reply under `service::MAX_PARSE_REPLY_FRAME_BYTES` (524,288 plus 16 KiB),
because a Parse reply follows its plan's validated output allowance (at most
524,288; `airk-mcp` `response/CONTRACT.md`). Native reads and every other tool
keep `MAX_FRAME_BYTES`, except the two reads below. Apply the same admission
and closed envelope rules.

One folder's part of an evidence read or of a folder tree has its own frame,
`evidence_read::MEMBER_REPLY_FRAME_BYTES`: a payload of at most 1 MiB and 64 KiB
for the envelope. `service::native_reply_frame` chooses it for the worker that
writes the reply and the client that reads it. The worker ends the payload at
the bytes that the request names, so a full page is a stated cut and never an
oversized frame.

## An index over a size limit

After a scan failed for a size limit, `project_worker::oversized` measures what to
leave out while the job is still claimed, and the supervisor hands the result to
the owner of the registry (`OversizedIndexReporter`). The worker changes nothing.
While the queue of the owner is full, the supervisor keeps the result and offers
it again. The rules are in the
[service contract](../../../airk-service/src/service_runtime/CONTRACT.md#a-folder-over-a-size-limit-decision-194).

## Retired project cleanup

The source supervisor offers one pending project removal to its watcher at
a time. It receives that turn's result before sending another and uses a
separate removal cursor and cadence from the watch registration census. A
SQLite lock leaves the durable guard pending for another turn and keeps
the watcher available. The cleanup worker uses the pinned service registry
for successive turns. Store completes physical cleanup under the project
lease before its final metadata transaction records the removal. The first
failure of a removal sequence records the project and bounded cause chain in
the owner-private raw log. The supervisor emits the existing summary event.

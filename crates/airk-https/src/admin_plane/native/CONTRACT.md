# Native Admin entry

The owner pipe alone calls `AdminPlane::native_*`. These methods share the
existing Admin session owner, operation table, confirmation, native-key custody
and complete I3 result projection. They create no HTTP peer or Origin
proof. Browser HTTP admission remains in `admin_contract`.

The native session serves operations whose rows have the Admin surface.
`indexes.status` gives the same reply as in the browser, from the same handler.
`evidence.read`, `evidence.locations` and `airk.search-expression/1` are served to the page only and
answer `admin_malformed_request` here. A native client uses the owner pipe's
own `EvidenceRead`.

The Core `native_admin` contract owns secrets, chunks and size/deadline limits.
Only the Rust native client receives cookie/CSRF secrets. Neither an I2 frame nor
an editor message receives them. Each call receives the original absolute
same-host monotonic deadline, capped by the existing 120-second I2 ceiling.
Reads, queueing and retries do not renew it. The injected canonical dispatch
runs in process, avoiding recursive owner-pipe admission.
The direct dispatcher receives `NativeDispatchCheck` and calls it again after
canonical checkpoint admission, immediately before entering the operation.
Session permits carry revocation and the original idle/absolute expiry. The
effect check and each buffered delivery recheck them without acquiring the
session lock. Expiry during dispatch or between chunks suppresses delivery
with `admin_session_invalid`; callers treat an ended session after dispatch
as an unknown outcome and never replay it automatically.

A call or a read on a session that has already ended is answered in the same
way. A session ends at its idle or absolute limit, by a close, and when a newer
session takes its place. Nothing of that call runs: admission refuses it with
status 401, and the service replaces the refusal by the failure
`admin_session_invalid` where it finds no live session to deliver it to
(`AdminPlane::native_ended`). Such a call always gets this answer, so the
client ends its session and opens another one (feedback issue 33, 30 December
2026). A reply that fails its delivery check while its session is still
live, and one whose session ends after that check, are withheld as before: the
connection closes without the reply.

Before effects, two service-global response slots reserve bounded capacity.
At most two pending or buffered responses occupy these slots, each bounded by
the existing 32 MiB public response limit. Responses stream in 64 KiB chunks;
status, total and exact increasing offset remain fixed. A read after the final
chunk, a duplicate call, or an incorrect offset refuses. Completed and cancelled
request IDs remain tombstones until the original deadline; at most 1,024 IDs are
retained. Capacity exhaustion refuses before dispatch.
An RAII reservation is shared by the actual producer and buffered reply.
Cancel, expiry and session close cannot release the producer's capacity before
that producer has finished; late replies are discarded before collection.

Cancellation races with the atomic dispatch boundary. Before dispatch it
prevents entry; after dispatch it suppresses delivery and preserves native
mutation recovery under its original identity. It never claims rollback or
replays a mutation under another key. A cancellation that arrives before its
call retains a tombstone for the full I2 deadline ceiling. Session close revokes
only that session, cancels its pending calls and frees its
buffers. Service end cancels all calls and ends every session. Cookie expiry,
restart, or abrupt native-client loss does not imply persistent recovery.

`native/tests.rs` covers bounded assembly, full existing size boundary, Unicode,
strict offsets, duplicate suppression, cancellation before/after dispatch,
session isolation, expiry during dispatch and between chunks, and no-effect
admission refusals. These injected-handler
tests do not establish real I1/I2 transport or installed-editor qualification.

Actual delivery retains the original ReadAttemptContext after body creation and
through the last native chunk's outer I1 write. A chunk builder is not a policy
linearization point. Native delivery-context lookup validates the same session,
request identity, original deadline and dispatch phase; missing custody refuses.
Known Answer results register the Core-owned exact delivery binding roster in
shared context custody before JSON/SSE/chunk projection. The guard captures
immutable native policy facts, the original narrowed deadline and cancellation;
it cannot capture the context/container and create a cycle.

HTTPS and native I1 writers execute the actual synchronous write poll under
Store policy read ownership, then credential/read-context cells and NativeGate
in that order. No lock is held across an await or Poll::Pending. Disable/profile
switch may not commit across an admitted byte cut. Once revoked, a buffered or
partially written response closes; it cannot become a successful fallback.

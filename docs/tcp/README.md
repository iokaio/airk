# How AIRK checks a local TCP connection

AIRK needs to know **which account owns the other end of the connection**.
A loopback address such as `127.0.0.1` tells AIRK that the connection stays on
this computer. Two people signed in to the same computer can both use that
address.

In AIRK 1.10.4, the service, the Admin browser launcher and the built-in
Model Context Protocol (MCP) test use the same code to check ownership.
Each side checks the other independently. The service makes its decision
before it reads an HTTP request and keeps it for that connection alone.

## What changed and why

Imagine the built-in MCP test opening a connection. It needs to check the
service before sending a request. The service needs to check the client
before granting access.

Previously, the MCP test looked up the account separately, then looked up
the socket and checked it again. The launcher checked the socket
first and looked for a foreign account only if that failed. The service
passed its decision through a channel so requests could wait for it.

[![Before. The MCP test, launcher and service each followed a different sequence.](../images/airk-connection-before.png)](../images/airk-connection-before.png)

A successful socket lookup already tells AIRK who owns the socket. AIRK now
uses that answer and checks **the same socket** again. If the operating
system reports a different socket or process under the same account, the check fails.
A later request cannot replace the decision.

[![After. Each side identifies the owner and rechecks the same evidence. The service stores one decision.](../images/airk-connection-after.png)](../images/airk-connection-after.png)

## How much work does this save?

On Linux, the built-in MCP test makes **one-third fewer TCP table reads**
on the client (three down to two). Across both ends that is **20% fewer
reads** (five down to four). The diagrams and table count reads of
`/proc/net/tcp` for one connection when both sides succeed on the first
attempt.

| Who reads the table | Before | Now |
| --- | --- | --- |
| Built-in MCP test checking the service | 3 | 2 |
| Service checking the client | 2 | 2 |
| Total | 5 | 4 |

The client saves one scan of the table by using the account information
it already has. Both sides still recheck ownership. A full MCP session can
open several connections, each with its own checks.

These counts come from the code. We have no timing measurement showing
how much sooner a request finishes. The change affects connection setup.
It leaves indexing and search unchanged.

## Follow a connection through the code

1. **The client connects.** The [MCP test](../../crates/airk-ipc/src/agent_clients/check/transport.rs#L185)
   and the [Admin launcher](../../crates/airkctl/src/admin/launch.rs#L66)
   call [`verify_listener`](../../crates/airk-ipc/src/tcp_peer.rs#L48)
   before writing any request bytes. The client can connect before the
   service accepts. While waiting for evidence, the client keeps the same
   stream open and pauses for up to 10 ms at a time within the original
   deadline. A confirmed foreign account ends the wait immediately.
   Cancelling the MCP test also stops the wait.
2. **The service accepts.** [`ConnectionPeer::resolve`](../../crates/airk-https/src/admin_plane/peer.rs#L23)
   makes one attempt to check the client. Its 500 ms budget includes time
   waiting for a blocking thread. A late result cannot change the decision.
   The [gateway](../../crates/airk-https/src/http_gateway.rs#L142)
   checks the stream for a reset and drops a reset connection before HTTP
   reads it.
3. **Requests use the result.** The [agent routes](../../crates/airk-https/src/http_gateway.rs#L518)
   require a same-account decision. If that proof is missing or fails,
   the caller gets HTTP 403 `peer_refused`. The [Admin routes](../../crates/airk-https/src/admin_plane/CONTRACT.md)
   also enforce their own credential and browser rules. The Admin API calls
   this refusal [`admin_peer_refused`](../../crates/airk-endpoint/src/admin_contract/local.rs#L161).
   A new connection always gets a fresh check.

## What counts as the same socket

[`tcp_peer::verify`](../../crates/airk-ipc/src/tcp_peer.rs#L26) checks
both IPv4 loopback addresses and ports. It asks the operating system about
the other end of this particular connection.

| System | Evidence AIRK checks again |
| --- | --- |
| [Linux](../../crates/airk-ipc/src/tcp_peer.rs#L117) | Each table read must find exactly one matching row. Its user ID must match the effective user, and its nonzero socket identifier (inode) must stay the same. |
| [Windows](../../crates/airk-ipc/src/tcp_peer/windows.rs#L24) | AIRK compares the owning process's user identifier (SID) with its own. It holds the process handle open, looks up the process ID again and checks that the original process is still alive. |
| [macOS](../../crates/airk-ipc/src/tcp_peer/macos.rs#L309) | AIRK checks the same user's process and file descriptor again. The endpoints, socket identity and generation must still match. |

## What the Ubuntu refusal tells us

During an [installation test](../../scripts/check-service-install.py#L324)
on Ubuntu, the first MCP `initialize` received HTTP 403 `peer_refused`
9 ms after the client started connecting and 2 ms after it began the request.
These times come from the client. The request reached AIRK, and
the reply came too soon for the 500 ms service deadline to have expired.
The old service did not record which part of the check failed.

That test used a [Python client](../../scripts/http_fixture.py#L453).
It never made the extra lookup in the Rust MCP test. Removing that lookup
therefore cannot explain the earlier 403. On the older code, the built-in
MCP test (`airk mcp test codex`) also retrieved a citation successfully on
Ubuntu. That success shows why a single passing run cannot establish what
caused the intermittent refusal.

If this happens again, the [private service log](../../crates/airk-service/src/service_runtime/http.rs#L30)
can record `tcp_peer`, a [reason code](../../crates/airk-https/src/admin_plane/peer.rs#L52)
and `elapsed_ms` (capped at 500 ms). These details stay on the machine.

| Reason | What the service observed |
| --- | --- |
| `foreign` | The owner belongs to another account. |
| `no_row`, `ambiguous` | Linux found zero or multiple matching rows, respectively. |
| `unreadable`, `malformed` | AIRK could not read or interpret the operating system data. |
| `changed` | The evidence changed on recheck. |
| `unavailable` | AIRK could not establish ownership. |
| `task`, `deadline` | The lookup task failed or exceeded its time budget. |

The entry omits account, socket and request details. The service can skip
entries and limits each reason to once per second per listener. A quiet log
alone cannot prove every check succeeded.

## Tests to read

The [socket tests](../../crates/airk-ipc/src/tcp_peer.rs#L296) cover
missing, duplicate and changed evidence and the client's wait. The
[service tests](../../crates/airk-https/src/admin_plane/peer.rs#L87)
check that a failed or late lookup cannot grant access. The
[gateway test](../../crates/airk-https/src/http_gateway/tests.rs#L498)
checks that a reset stream is dropped before HTTP starts.

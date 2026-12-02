# Workbench repository admission

The resident service owns the private Workbench data and supplies the
admitted installation control root and index scope. [Store's database
contract](../../../airk-store/src/service/workbench_records/CONTRACT.md)
owns the versioned SQLite database, its schema and transaction rules.
[Core](../../../airk-core/src/workbench_records/CONTRACT.md) owns the
encoded payloads and digest inputs.

The service binds an existing protected control directory with the native
directory pin and calls the Store repository API. The admission adapter
opens the fixed Workbench child without following links, creates an
owner-private child only for writes and passes a pinned directory handle to
Store. It checks the database and journal with the native owner-private
regular-file policy. Native application code supplies the selected index and
admitted roots before using the repository. The service's boundary tests
exercise real private directory admission and the Store API together.

## Read admission

The service runs trail_query and read_work in one Store snapshot against an
admitted catalog index and enabled roots. The native scope and deadline stay
with the request. Public loopback supplies structural trail capture and the
current saved-work disclosure. Verified owner-pipe, window and Admin calls
supply owner authority. For a Project-scoped window, an admitted root needs
a whole-root grant. A prefix-only selection refuses this root-level read.
The service checks the live selection before reading and before handing off
the result. The canonical envelopes are used in both MCP copies
and the native response. [Core read contract](../../../airk-core/src/workbench_records/READ_CONTRACT.md)

The service generates a fresh HMAC-SHA-256 key per instance. Cursor inputs
are the operation domain, the length-framed compact JSON of the typed
current context, and the exact compact JSON position. The token carries a
hex-encoded position and tag. Verification runs against the current scope,
disclosure and selectors, then checks the typed position. The Store
rechecks expiry when it opens each page.

A related lead uses canonical 1A evidence at a recorded edit publication.
The service attempts one edit target with an unambiguous admitted root and
up to eight candidate locations under the original deadline. When it cannot
establish exact provenance, the response discloses partial or unavailable
coverage. An observed open of the same location removes that lead.

The verified owner can inspect and change the saved-work loopback setting
with airkctl agents record-disclosure. Omit flags to read. Pass
--full-text true or --full-text false to change it. Every response includes the
local-program warning. [Persisted setting](READ_POLICY_CONTRACT.md)

The Workbench lifecycle host supplies the live owner, exact index and
session, current W4 scope identity and verified issuance of the incoming
notice cursor. It reads a canonical outline page with the exact session,
since_seq from that cursor and a limit of 32. The internal Core I2 projector
takes the admitted TrailPage, owner ID, W4 identity and verified-range
boolean. The host retains issuance, rechecks scope and owner before delivery,
and carries the projected body in the existing frame. Current agent-host
session registration is needed to distinguish live empty or unsupported
sessions without a sequence head. Historical reads use exact session IDs.

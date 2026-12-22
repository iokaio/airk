# Catalog admission contract

`catalog_admission::NativeCatalogAdmission` owns in-memory catalog issues,
selection leases and their revocation. The gate validates these under its
mutex. It does not resolve source locations, perform I/O or wait for a worker
while holding the gate. The native service owns the durable catalog and the
read executor owns the caller's deadline and delivery checks.

The shared agent selection budget is 32 live leases. It includes direct agent
leases and the worker leases acquired by `register_owner_read` for live owner
grants. Each registration validates the service, grant, owner kind and nonce
and matching reader and owner revisions before checking capacity. A full gate
returns `SelectionLeaseFull` only for a current revision with no pending fence,
without registering a nonce or changing existing leases.
This transient reaches EvidenceRead and the current agent transports as
`selection_busy`, `retryable: true`, `retry_after_ms: 25`, with no context,
folder, index or grant data. Invalid, revoked and out-of-scope grants remain
`scoped_read_unavailable`, `retryable: false`, even when the budget is full.
The caller may repeat the same request after admission becomes available. The
gate never replays it.

The active selection is still checked through delivery. Revoking an owner
revokes the backed worker leases. Losing authority before delivery leaves
only the scope refusal. Read and worker-channel limits remain independent.

[EvidenceRead service contract](../airk-service/src/service_runtime/CONTRACT.md#one-evidence-read-evidenceread-t07)

## Reviewed index setup

Draft and fresh Apply use `index_setup_paths_overlap` for a typed source
boundary refusal, including when the reviewed source changes placement.
Apply returns a definitive refusal only when the failure is classified before
reservation and the original request key has no saved setup receipt. An
unclassifiable failure stays outcome unknown. Exact retries keep their saved
receipt and its request identity.

On Windows the native setup pins directory ancestors without following
reparse points. A symbolic link, junction or folder mount that redirects the
path uses the existing `index_setup_path_redirected` refusal.

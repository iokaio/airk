# Service client adapters and request recovery

**Development checkpoint before the 1.4 default cutover (2026-10-24).** The artifact identities and 1.3.2 development versions below remain historical evidence. The current source/lockfiles are 1.4.0 and the extension/public CLI now use service defaults; see the [current completion checklist](../../history/service-implementation-checklist.md).


This records current adapter behavior for the [1.4 plan](../../history/airkservice-architecture.md). The package activates `serviceExtension.ts`; extension and public CLI defaults use native service ownership at 1.4.0. The dated evidence below predates that cutover. Final artifact and installed-platform qualification remain separate gates.

## Direct native clients

The stable launcher's opaque project context supports `mcp`, `tools call`, `tools shell`, `status` and ordinary `index`. Read-only tools use the same direct project client as MCP, including finite admission, connection renewal, per-client status receipts and cancellation handling. Tool schemas/help remain available without opening a collection. CLI tools honor the Terse default, the response-mode environment setting and an explicit per-call override.

Frontend resolution first verifies the approved selected runtime and elected service. Root/data/collection lookup selects an existing registry registration. It never creates a local Kernel or adopts a different root merely because collection names match. An explicit saved opaque binding can resolve retained evidence without canonicalizing unavailable sources. Shell labels use the native saved registration, independently of display arguments supplied to the launcher.

Ordinary service indexing uses the registered source and durable native queue. Legacy window-scheduler options, path overrides and unreviewed full rebuilds are refused on this path. A full rebuild instead creates a native guarded maintenance preview; the console still requires separate approval before execution.

## Durable CLI requests

The default 1.4 adapter also supports [direct usage/settings pages and guarded configuration](service-native-management.md). Configuration intents use the same bounded journal and exact-key recovery as enqueue intents. Their inspection and input selectors remain native; report bodies do not pass through the broker.

The native CLI saves an immutable request before submitting it. Each record binds its control location, registry namespace, caller, nonce, request epoch, project and job kind. The same-version/engine metadata adapter checks health and sends to the observed service instance. A changed instance or uncertain response preserves the record. There is no automatic fresh-key replay.

Before creating that record, index and configuration preparation acquire the current request epoch within a fifteen-second total deadline. Only explicit `registry_busy` and `registry_response_unknown_retry_with_key` responses permit another epoch acquisition. This operation can prune terminal receipts and is not a general read-only retry. No job or configuration mutation is submitted by this loop; transport, identity and permanent registry failures remain immediate errors. Failure reports retain the response code, including the last observed code on deadline expiry. Derived-cleanup authority uses the same verified acquisition path.

The private control directory contains a `client-requests` journal with at most 64 records, each at most 64 KiB: an additional bounded 4 MiB of client metadata, separate from the registry database. A short file lock serializes admission and file changes; it is released before network waits. Writes sync the prepared file and, on Unix, the containing directory before submission. Existing control/state source isolation protects this journal. Unknown/unfinished files, changed record bytes or scope, and exhausted capacity are explicit errors; they are preserved for inspection. No sample or source content is copied into these enqueue records.

```console
airk service requests --runtime-dir <control> list
airk service requests --runtime-dir <control> prepare --service-project <binding> --kind index
airk service requests --runtime-dir <control> retry <saved-nonce>
airk service requests --runtime-dir <control> forget <saved-nonce>
```

`prepare` writes a durable request and reports `submitted: false`. `retry` submits those exact saved bytes/key. A complete matching native job receipt is printed before its local record is retired. Lost acknowledgment therefore leaves an explicit recovery path; native acceptance and job completion remain separate. Forgetting a local key never cancels native work or asserts its outcome. After a key expires natively, the CLI preserves that explicit failure instead of manufacturing another request.

## Native extension activation

The service-backed activation registers no editor source watcher or indexing scheduler. It advertises only reviewed native workspace bindings. Resolution honors explicit Stop and selects the installed stable launcher, with the launcher directory as the working directory so unavailable sources can retain read-only MCP access. The panel's response-mode setting controls generated definitions and the tools terminal.

Registration explains the fresh namespace, rebuild/disk cost, preserved legacy records and independent native lifecycle before installation. It asks for the trusted source and manual versus automatic watching; automatic watching explicitly continues after windows close. Native preparation/review reserves storage before creation. Reviewed model setup preserves an existing/custom selection. Initial job requests use the same durable extension journal as console work. Known old agent entries are not silently replaced.

Each opened root has one separately saved active project selection. Reviewing new storage selects the new binding while retaining the preceding registration and native state. Closed native registrations remain in the service console. Open-workspace highlighting uses those opaque bindings. Status/tools calls remain direct; repair commands capture a bounded native preview without approving it. PATH setup points to the verified stable launcher directory and preserves existing entries instead of copying a versioned extension helper over service executables.

## Historical development evidence before default cutover

Windows and Linux pass 113 native library tests and three CLI tests. Extension checks pass 197 tests with six skips, including actual activation against a VS Code API fixture that refuses any editor-owned source watcher, verifies no indexing during definition advertisement, and checks explicit Stop. Python passes 129 tests with four skips. Workspace Clippy, separately run documentation tests, formatting, repository and whitespace checks pass. The Linux image is `7a58dc20eaa2c5579eee02abd8935f7b5af5b5f4190b631c95c800a17590d90b`.

The installed pair-45 workload passes direct CLI tools and interactive shell calls. It prepares a saved request, accepts that exact request natively while retaining the client's record (the state after losing an acknowledgment), then retries through a separate CLI process and verifies the original job ID. Stable-launcher MCP reads pass with sources present and unavailable. The fixture exits successfully after uninstalling its owned runtime and removing its private files. Its frozen source receipt is `e3eff8b6e01ce602e20fd6819b90046a54e60aed7f9a0cad0c82d899309a9fe3` (634 inputs), main `014a47c58daef154ddc6ac0175182ba27f1ec29b4af5941dfc1e4e0c90af89ca`, helper `f9dcfbcc9c6250e4e352a383ee1a3e5c8e3b9eeba659b22253a6b79e2fa26f4e`.

The complete default CLI/extension/container cutover, all supported management surfaces, explicit legacy configuration review/removal, schema-2 default packaging, synchronized 1.4.0 versions, full frozen qualification and final VSIX remain open. Native Mac and installed-editor qualification are not claimed. No VSIX has been built.


For 1.5.2, SQLite busy/locked failures in read-only registry observations use the existing `registry_busy` response. The CLI maintains an explicit read-only method whitelist, and the store classifies storage errors. Job/configuration/plan receipts and cached project observations can be read again within the caller's existing deadline. RequestEpoch, which prunes receipts, and all mutations retain their existing response/recovery semantics. Corruption, missing records, malformed receipts, I/O and validation failures are not contention. No mutation is replayed to recover a failed read.

The 1.8.14 working source moves `registry_busy` recovery to the shared native
control-request boundary used by CLI, MCP and Workbench. It retains the identical
method, request key, scope/revision fences, expected service instance and version:
at most six additional submissions within one original three-second monotonic
window, waiting 100, 200, 400, 600, 700 and 800 ms. An attempt can exhaust the
window before all six retries; an already dispatched transport retains its own
existing timeout. The extension does not add another retry window.

The exact code has two native origins: recognized storage contention on a
read-only observation, or queue admission rejected before accepting any request.
Only those explicit responses permit retry, including a mutation rejected at
admission. Generic refusals, permission failures, `source_change_busy` and
uncertain outcomes retain their separate contracts and are never replayed by
this policy. Exhaustion preserves the complete final response. The correction
passed 22 scoped native regressions and scoped Clippy; debug r23 and complete
enabled-native extension r14 also passed. Final optimized-package qualification
remains required; earlier r21 results retain their original compiled-source
identity.

Automatic HTTP enrollment also binds its saved connection identity to the exact
Assistance window attachment. A recreated host receives a new attachment-bound
credential while retaining the original reviewed grant and index scope; an
unchanged attachment reuses its ID across catalog-clock and endpoint changes.
Setup captures one attachment for both its key and native request and rejects
superseded ownership. Fresh enrollment waits for local Assistance publication;
it does not wait for model work or indexing. Optional Assistance failure retains
headless operation, and headless keys keep their existing identity bytes.
Legacy ownership lookup retains existing manually configured credential IDs and
original migration provenance instead of silently rewriting those declarations.

The 1.8.14 working source retains at most **128 active records / 1 MiB** and
implements reclamation after durable revocation and gateway delivery fencing.
It replaces the original token with an installation/ID-bound, secret-free
retirement proof before compacting its full active record. Proven owned Explorer
attachment retirement can release capacity; unavailable or malformed ownership
evidence cannot. Active manual credentials retain their authority, old IDs cannot
be reused, and historical proof storage grows with issuance. The
[local HTTP API](../../product/interfaces/local-http-api.md) describes these bounds and fences.
Scoped regressions cover compaction; final installed capacity and resource
acceptance remain required. This implemented correction does not qualify every
client or platform.

The resumed 8 November source also preserves an existing MCP session when the
same credential's catalog clock advances under unchanged native authority.
The gateway compares immutable authority before reusing its canonical context;
a delayed older authentication cannot replace a newer cached context. Actual
TLS/MCP regression coverage exercises the saved session on the existing TCP
connection and a fresh connection. This does not replay an uncertain request.

Historical standalone adoption can recover its original base connection ID only
from a positive native retirement proof matching installation, authority, client
and unexpired original issuance, plus a different live Explorer attachment.
Native issuance rechecks the old ID while holding the mutation owner; a prior
read-only lookup cannot authorize a replacement after explicit revocation races
it. Explicit revocation takes precedence over automatic attachment retirement,
including recovery after a compaction crash. Schema-2 secret-free tombstones
retain this reason/provenance within **2 KiB**. Historical schema-1 proofs lacking
those facts remain review-required. This metadata is private CLI/native control
authority, not a new evidence-MCP management operation. Old IDs remain permanently
retired; replacement retains the original reviewed scope and requires a new ID.
See the [native proof contract](../../product/interfaces/local-http-api.md) and the resumed implementation
checkpoint for validation and remaining installed-platform acceptance.

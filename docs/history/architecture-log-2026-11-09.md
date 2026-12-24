> **Dated record.** This is the former `docs/architecture/architecture.md` phase log, moved
> unchanged apart from link updates on 9 November 2026 (simplification step D6c).
> It is not current guidance; see the [current architecture](../architecture/architecture.md).

# Architecture

**9 November 2026 checkpoint:** repair and qualification are stopped at the
user's request. The [installer handoff](../research/installer-stop-2026-11-09.md)
records implemented changes, failures and an unresolved extension binding cancellation.
The current VSIX has not passed installed acceptance.

The unpublished **1.8.16 source**, building on the **1.8.14 implementation**, retains the existing crate and native
service owners while replacing per-client launchers with service-owned local
HTTPS ingress and moving bundled MiniLM inference into that service. The
[implementation ledger](../research/one-airk-implementation.md) and
[working record](../releases/release-1.8.14.md) distinguish implemented source from
completed qualification. The [1.8.12 record](../releases/release-1.8.12.md) and older
records remain historical evidence, not qualification of the current source.

The CLI crate owns the retained loopback socket, installation-local TLS identity,
protected credential ledger and native scope validation. The MCP crate owns the
Streamable HTTP adapter and canonical read handlers; Core owns transport-neutral
contracts. The [local HTTPS API](../product/interfaces/local-http-api.md) exposes those same read
handlers to ordinary local programs. CLI, Workbench and MCP preserve their full
results and exact selected authority. HTTP does not expose private lifecycle or
index-management commands.

Asynchronous connections share bounded native query admission. Disconnecting a
caller suppresses delivery but does not release capacity for accepted native work
until completion or proven worker retirement. TLS writes retain credential and
catalog delivery fences, including bytes buffered below TLS. A typed refusal
before native acceptance may receive one 50 ms retry within its original budget;
uncertain executions and management mutations are not replayed.

Bootstrap and management remain on owner-checked named pipes on Windows and Unix
sockets on macOS/Linux. Platform managers launch the sealed main executable
directly. macOS uses its registered login-item service; the HTTPS CA is separate
from Developer ID code signing. Upgrades close new admission, retain durable
continuations and source intents, and replace the service only after the native
checkpoint barriers complete. Recovery validates the checkpoint before reopening
admission. See [One AIRK](campaigns/one-airk/one-airk.md) for the migration and acceptance requirements.

The approved 1.8.16 compatibility boundary replaces index migration for every
earlier installation with a native clean reset and fresh indexing. CLI owns
version/state-contract admission, reviewed source/preference capture, shutdown,
reset recovery and cleanup of ownership-proven legacy artifacts. Store retains
fresh namespace/catalog initialization and ordinary index-job ownership. Original
sources are read-only; old index IDs, grants, credentials and accepted operations
are not translated into successor authority. The 1.8.16+ state contract governs
later ordinary upgrades independently of application version. Native fresh
Genesis atomically qualifies `airk-state-contract.json` under the selected
control root (schema 1, `airk-state/1`, baseline 1.8.16), bound to the exact
installation/control/namespace. Complete saved-source capture is metadata-only
and bounded; unsupported include/exclude/alias reconstruction refuses before
mutation. Native cleanup guards all primary/additional source roots, including
inactive registrations. Host-owned client-declaration/uninstall-receipt cleanup
remains a separate compare-and-swap plan and completion observation. The prior narrow
reconciliation continuation adapter is superseded. This changes no crate
dependency direction and adds no orchestration owner. Implementation and installed
qualification of this revised policy are in progress; public 1.9.0 is a future
release target.

The in-progress disposal correction keeps historical HTTP cleanup DTOs in Core,
native snapshot capture and lookup in CLI, and durable client metadata/CAS in
the extension. Purpose-bound predecessor proof grants disposal eligibility only,
never live reads or credential renewal. The complete bounded original HTTP
snapshot survives retirement; current-namespace collisions or unknown ownership
block cleanup. Only the owning fresh HTTP service initializes its first empty
ledger before endpoint publication; read paths never repair missing authority.
Saved registry reads retain schema 2..13 support. The separate existing-state
lifecycle writer validates only known schema 11..13 layouts; this narrow write
path does not broaden ordinary maintenance or saved-read authority.

Persistent in-process inference history and embedded-default model publications
require registry contract 13. The first such write raises the existing SQLite
version requirement; unchanged predecessor state can remain at contract 12.
The installer checks the selected payload's capabilities before stopping the
service or attempting rollback. It must not relabel new state as old helper
history. An older binary launched manually may remain alive for diagnostics,
but its canonical registry reader rejects the newer contract and cannot open
that state for source/index work. This is a data-access fence, not a promise
that every historical main process immediately exits.

Explorer notice dismissal is a host-owned workspace presentation preference.
Validated exact notice keys are persisted before the webview hides a notice;
serialized writes preserve rapid dismissals and storage failures remain visible.
The preference does not alter native state, evidence or authorization. The
extension's loader owns replacement of AIRK's JavaScript modules after an
installed-payload change and restores the single Explorer panel if it was open.
Native service/index ownership remains independent of extension disposal. Older
already loaded code cannot acquire the loader until VS Code activates it.
Terminal startup or upgrade failure is published to Explorer immediately even
when early discovery remains pending; the header stops showing connecting.
Progress text describes native preparation without claiming predecessor shutdown
before preflight passes.

The Indexing UI separates **Search scope**, **Index library** and **Index sets**.
The extension host turns the user's explicit checkbox selection into existing
native catalog membership, scope and access operations. Direct-index selections
can use an internally managed set; users do not create grants or maintain access
records. Native `Project` and grant wire contracts remain compatible. Selection
does not widen a coding agent's separately configured scope or bypass native
revision, namespace, source/root or worker fences.

**Delete index** prepares and confirms the existing native index-retirement
request. Catalog/worker/storage owners cancel maintenance, remove current
references and dispose of proven owned derived data. Logical retirement and
physical cleanup remain separate observations. Sources, shared models and other
indexes are preserved; a new independent index requires a distinct backing.
No new crate, database, scheduler or source writer is introduced.

Authenticated capability discovery stays with the native administrative
host-context read. Explorer renders actual runtime upgrade stages and complete
metadata responses, including bounded pages and continuations. Reading metadata
or opening a tab creates no index or indexing job. Complete JSON/Markdown copies
and exports preserve native response fields. CLI/MCP/Workbench evidence reads
continue through their canonical scoped native handlers.

## Retained P14 checkpoint (6 November 2026)

P14's earlier **1.8.8 candidate**, `237f8969...` / 960 inputs, keeps the
existing owners. A claimed DestinationBuild job that explicitly requires semantic
readiness selects the paired bundled default through its model owner before Current
initialization and indexing. The collection writer, prepaid funding, source policy
and bounded continuation remain authoritative; metadata-only reads do not provision.
Kernel's canonical read hint also classifies genuine typed quota-ledger contention
as existing `selection_busy` admission. Raw lookalike text and permission failures
stay terminal; ledger operations and mutations are not replayed. CLI/MCP and the
existing read clients retain the same complete hint contract.

**Prior source `5d8912b1...` evidence (6 November 2026):** Windows full Nextest passed **2,626 tests** with **50 selection exclusions**; its fresh producer took **764.1665 s**, and all **15 final R4 stages / 84 unchanged gates** passed, including **459 Python tests / 9 expected skips**. All **10 selected broader stages** passed by exact evidence adoption; the original failed queue stays failed. The real-corpus campaign remains a deadline failure with partial coverage. Its native/extension/VSIX package stages, `same`, `different`, `multi` and `untrusted` editor scenarios passed on their original native/package identities. Failed usage Stop and initial legacy attempts are retained. These observations do not become current-source qualification by relabeling.

Checkpoint native source `237f8969...` / **960 inputs** adds bounded native installation-lock admission before accepting lifecycle work. Only typed installation-lock contention can wait within the **60-second admission budget** before Stop/Restart mutation acceptance. After acquiring the lock, native code rechecks the same instance/runtime and retains the lock through authority checks and completion. Submitted actions are never replayed; generic text and other failures do not become retryable. Scoped CLI Clippy passed in **32.292 s**, the unaccepted-state timeout regression passed in **36.053 s**, a fresh matched debug pair built in **90.262 s**, and the actual held-lock Stop integration passed in **29.522 s**. The current optimized producer passed in **734.0468 s**; native packaging passed in **15.255 s** and VSIX packaging in **17.183 s**. The fresh current-source legacy fixture passed in **68.399 s** and its whole installed-editor scenario in **33.561 s**, including native Stop and canonical cleanup. The subsequent whole usage scenario passed in **97.960 s**, including its native Stop and cleanup. A preceding **259.85 s** quick-pick failure remains unresolved and intermittent; the successful rerun used observational diagnostics, with no product picker correction or cause claim. All six selected editor scenarios are covered using four retained old-source scenarios and fresh current-source usage/legacy. Current-source Windows qualification passed formatting (**6.244 s**), strict workspace Clippy (**24.3543 s**) and full Nextest: **2,627 passed / 0 failed / 51 skipped**, with no retries. All four restored long campaigns passed: compact reads (**246.170 s**), retention plateau (**146.632 s**), sparse catalog edits (**29.658 s**) and manual backlog (**108.021 s**). Nextest ran for **1,542.644 s**; its wrapper took **1,617.6504 s**. Serial doctests passed across **8 crate targets** in **18.6745 s**; there were **0 eligible examples**, not eight executed examples. Immutable JUnit and Cargo timing reports retain this current-source run. These are selected local qualification results; manual acceptance and release promotion remain separate.

Prior source `5d8912b1...` passed 2,626 Windows tests (50 selection exclusions),
focused checks and five Neo tests, the fresh ARM release, Developer ID and
copied-launcher checks, isolated installed lifecycle and Cargo cleanup. Ten selected broader stages passed; the corpus deadline failure and partial editor results retain their scope. Selected local observations retain their documented scope. Earlier D4e evidence
retains its source identity. No new crate, database,
scheduler, source write or release/promotion is introduced.

P12's accepted local **1.8.8 working build** adds explicitly reviewed reference refresh
through the existing native Configure job and collection publication owners.
Core owns bounded intent, exact selection identity and typed review-required
outcomes. CLI authenticates the native host, current Project/grant/catalog scope
and backing, binds the existing shared-model metadata context, and saves complete
job/results. Store rejects generic enqueue/retry of this special work and retains
exact receipts. Kernel rechecks publication, settings and controls under the
actual writer before recovery, source capture or publication. Held-writer
validation uses the owning saved-settings digest; it does not recursively inspect
or reacquire that writer.

Ingest records the actual protected matcher inputs and qualified absence.
The optional Current control resource binds its configuration and input ledger
to the exact incarnation/publication sequence, avoiding a self-referential resource
hash. Trusted source publication and qualified semantic-only successors rebind
it; an older writer that preserves the unknown resource cannot keep it qualified
across another publication. Explicit full requalification publishes a new binding
even when an old unbound witness has identical captured bytes.

First-wave admission targets one existing index, at most 64 source locators
within wire budgets, and requires complete frozen/configured-source metadata
authority even for selected work. It grants no partial-scope bypass. Workbench
uses live native reference handles, a separately reviewed mutation, exact receipt
reads and a separately confirmed requery; Stop, trust and selection fences stay
in the extension host. Evidence MCP remains read-only. No new crate, database or
scheduler is introduced. The [guide](../archives/product/interfaces/source-verification.md#explicit-reference-refresh)
and [ledger](../research/implementation-v190.md) record 39 passing focused Windows
tests, all 12 final release qualification stages, 19 scoped Neo tests with
successful cleanup and primary local phase acceptance. Installed-editor and
P14 platform qualification remain separate.

P11a's unpublished **1.8.8 working build** adds opt-in
[per-file family reporting](../archives/product/indexing/profile-family-reporting.md). Core owns the fixed
18-family contract and independent support, retention and reply observations.
Ingest qualifies the saved producer/profile metadata through its existing pure
adapter registry; it does not execute a producer for this read. Kernel binds the
report to one authenticated current file/publication and keeps configured and
published collection policy separate from that file's applied profile. Scoped
callers receive explicit unavailable policy observations. Existing canonical
FileInfo handlers carry the complete report through CLI, MCP and Workbench;
reporting adds no source scan or profile migration. Existing source verification
is independent. Focused and final qualification checks passed; P11a has passed its local phase checks and is accepted for unpublished local development.

P10's **1.8.8 working build** adds reviewed index splitting (removed by decision 85).
Its frozen Windows qualification passed all 22 gates, including actual process,
CLI/MCP and full workspace checks. Focused Mac ARM batches passed with Cargo
cleanup. [Exact evidence and limits](../research/implementation-v190.md#p10--local-phase-checkpoint-5-november-2026)
remain separate from accepted P9 history. P10 has passed its local phase checks;
the working build remains unpublished.

Core owns the partition algebra, explicit source/Project/capacity choices, native
request and receipt lineage, and terminal finalization envelope. Store owns the
durable Accepted operation, independent collection identities, required staged
seals, lease-bound worker permits, exact result admission and quota allocations.
A child writer adopts its operation's paid context; ordinary collection opens do
not acquire a permit or funding merely from a backing path. Current metadata and
funded writer reconciliation remain with their existing Store owners.

CLI owns the canonical administrative controls, metadata advancement, child-worker
dispatch and native revoke/drain fence. Kernel executes the exact claimed build,
source-policy removal, cleanup or read-only remainder-witness job. A worker verifies
the saved source hash; the fence owner rechecks the retained publication/hash after
drainage. The metadata actor does not scan or hash source documents. Ingest owns
bounded positive-selection discovery and qualified ancestor control dependencies;
permanent denies remain authoritative without widening document/model eligibility.

The destination is sealed during build; the original preserves its prior admission
until the exact restrictive fence. Membership activation changes no saved defaults
and issues no grant. Physical cleanup, terminal owner publication and per-root
funding acknowledgments are separate from logical completion. The active write
barrier remains during finalization `acknowledging`; an explicit Resume binds its
current envelope revision and cannot erase a later attention latch through replay
of an earlier acknowledgment. Workbench preserves complete native drafts, snapshots
and historical receipts in review, bounded journaling and JSON/Markdown exports.
Evidence MCP stays read-only and grant-scoped; these administrative native RPCs do
not broaden its public evidence tool catalog.

P9's working build keeps reviewed source-policy contracts in Core,
durable admission and policy capsules in Store, discovery/name checks in Ingest,
and enforcement/removal publication in Kernel. CLI owns native worker/watch
drainage and guarded delivery; the extension reviews and renders complete native
observations. Evidence MCP remains read-only. See [permanent exclusions](../product/indexing/source-policy.md)
and the [qualification ledger](../research/implementation-v190.md).

Store also binds the policy capability to the stable managed owner, excluding
the mutable reference from the original ownership digest. Retirement preserves
that owner, the enforcement capsule and its bounded inactive registration/current
job while purging derived incarnations. Missing required policy fails closed;
retirement can persist an admitted but unapplied deny without inventing a removal
publication. Kernel checks the stable requirement independently of the retained
publication's attestation.

Coverage refresh uses Ingest's same qualified discovery predicate before source
capture, with Kernel policy-epoch and service cancellation checkpoints. Its private
cache binds the policy digest; cached delivery and persistence revalidate the
epoch. Managed replacement validation uses that adapter too. Public coverage
fields retain their existing contract; excluded-file totals are not obtained by
scanning permanently pruned sources.

Ingest also owns protected ignore-control snapshots for active source restrictions.
Its existing no-follow reader captures bounded configuration; the dependency only
compiles/matches supplied patterns. Discovery, coverage and the source-scope
adapters used by Kernel watch/verification share that implementation. Failed
verification configuration is cached per selected root for that observation,
without retrying its input reads for every reference. This changes no public
result schema and adds no scheduler or source mutation.

Administrative source capture also belongs to Ingest: authorize the original and
resolved paths once, then traverse that exact spelling without following links.
Kernel owns policy checks and protected model-asset adapters; Core's asset-source
interface keeps Retrieval independent of Ingest. Store's existing installation
and calibration owners consume bounded captures and verify retained hashes.
Native exact cleanup-resume receipts remain read-only registry observations,
separate from current policy state and mutation replay admission.

P8 adds a pure bounded Recommendations projection in Core over the existing
authorized combined snapshot. CLI retains catalog/delivery fencing and obtains
recipes from MCP's actual served catalog. Workbench plans and native aliases use
the same read; the extension renders complete results, revalidates Copy/Use and
prefills a temporary form or opens existing native defaults review. It adds no
scheduler, evidence query, worker probe or source scan. Missing dated observations
stay unknown. See [Recommendations](../archives/product/interfaces/recommendations.md).

P7 adds transport-independent combined-read selection/result contracts in Core
and canonical scope/budget/rank composition in Kernel. CLI resolves the frozen
reviewed grant and reuses protected scoped native connections for each unique
selected index; MCP and Workbench preserve complete member responses. Composite
publication observations remain vectors, and source verification stays with each
originating native owner. [Combined-read contracts](../product/interfaces/combined-reads.md) and the
[phase ledger](../research/implementation-v190.md) distinguish implementation from
completed qualification. No new scheduler, external service or database is added.

P6f keeps typed catalog/grant/setup contracts in Core and bounded durable catalog,
setup, source-change and fencing journals in Store. CLI owns the native installer,
provider containment, authenticated admission and receipt reconciliation; the
existing Supervisor owns worker/resource drainage. MCP and canonical native read
handlers preserve complete scoped results. The extension renders reviewed forms
and explicitly selects a grant for one index; preferences grant no authority.
The in-progress host correction moves request tracking from Memento to one
lazy private per-request journal shared by the console and extension at
`globalStorageUri/service-intents`. Preferences remain in Memento. Immutable
request preparation precedes dispatch; separate observations retain complete
native replies. Local tracking failure cannot authorize replay. Bounded one-way
legacy import excludes fully validated predecessor-namespace Memento rows only
after an authenticated fresh-Genesis retirement fence binds the exact operation,
store, root, control and namespace. Late rows then neither consume active quota
nor block a new Stop, and are never imported or replayed. This does not drain
other windows' queued Memento writers. Exact-observed cleanup separately reports
late removals and remaining rows; uncaptured physical journal files stay blocked
and untouched. Before that fence, or for foreign/malformed/wrong-namespace state,
uncertainty remains preserved and blocking. Compatible upgrades retain unknowns.
This host journal supplements native receipt authority; it is not a second
native catalog or a qualified crash-proof backend.
Fresh managed reservations settle Genesis under actual native exclusion before
service admission. External policies still cannot elect a service from health
checks. No new scheduler, database service or source mutation is introduced. The
[ledger](../research/implementation-v190.md#p6f--catalog-management-and-scoped-native-activation)
separates current native execution from installed/platform qualification.

The 1.8.8 working build adds [evidence guidance](../archives/product/interfaces/evidence-guidance.md) as a pure Core
projection of returned metadata. Native rendering and Kernel Workbench fallback
share it; the extension only presents/preserves the result. It introduces no
registry, source, model or indexing work. The [working-build record](../releases/release-1.8.8.md)
separates accepted phases from planned hierarchy changes and verification qualification.

The P4 saved-source verifier adds typed controls, bounded reference inventory and
receipt contracts in Core. Ingest owns read-only no-follow streaming capture;
Kernel owns source policy, publication fencing, deduplication and plan budgets;
MCP owns canonical rendering and admitted cancellation; CLI and editor adapters
preserve that result. Inspector/Checker reuse native receipts and observe unsaved
buffers separately. No source refresh, inference, registry migration or writer
operation is introduced by verification. [Controls and qualification](../archives/product/interfaces/source-verification.md)
remain separate from later Project/index implementation.

P6b keeps helper recovery inside the existing CLI supervisor. Store owns exact
helper recovery snapshots and compare-and-swap transitions in the existing
registry schema; CLI translates their deadlines to monotonic time and uses
existing acknowledged control exchanges for healthy reset. The shared Pool
adapter fences uncertain control replies, and the inference owner fences
connection cleanup to the exact capability owner. Core adds a content-free
recovery log category; existing native and editor readers preserve its complete
records. No query-triggered startup, health probe or additional scheduler is
introduced. See [helper recovery](https://github.com/iokaio/airk/blob/239da52e9def5407b79b49013605315c5365441a/docs/architecture/service/service-embedding.md#helper-recovery).

P6c places the typed helper-availability marker at Retrieval's embedding boundary
and the search execution/failure receipt in Core. Kernel applies the saved search
policy to the already-admitted reader and lexical candidates; CLI, MCP and
Workbench preserve the canonical result. Core guidance projects returned metadata
without I/O. Semantic incompleteness, indexed readiness, truncation and source
verification remain separate contracts. See [search execution](../product/interfaces/search-execution.md).

P5 prepares an inactive normalized catalog behind an explicit upgrade fence.
Core owns typed index/Project/source identities, scope and policy formats; Store
owns the exact SQLite shape, bounded snapshots, imports, migration and recovery
barriers. Kernel constructs persisted backfill identities from saved private
configuration. The CLI installer owns process drain and verified payload choice;
an internal candidate-process command owns an already admitted Store migration
and returns the complete receipt, leaving readiness admission fenced. Pending
resume verifies the payload before journal recovery and retains service ownership
across that transition. P6f adds qualified authority-1 activation; ordinary reads
and unfenced service startup cannot initiate migration. Bounded native overlap and
repository-marker observations remain internal until their authorized routes and
consumer parity are implemented. See the [ledger](../research/implementation-v190.md)
and [storage boundary](../product/indexing/storage-formats.md#development-catalog-boundary).

P6a's macOS installer uses an independently signed duplicate main image for
standalone launchers; service/worker processes retain the sealed bundle main.
The owning CLI adapters verify the complete inventory, serialize universal
publication/retirement and preserve lifecycle policy during client-only repair.
Build/sign/package adapters bind the additional image and its executable mode.
Marketplace consumes the canonical signed GitHub assembly rather than producing
another native build. These changes add no retrieval work, grant authority or
catalog activation; actual platform/signing results remain in the ledger.

**1.8.7 release candidate:** MCP `status` and `diagnostics` return `query_concurrency`, the configured evidence request limit observed at admission. It reuses the existing policy read, including for cached status; it is a capacity limit, not a count of free slots. This release includes the preceding unpublished MCP, Workbench and concurrent-request improvements. See the [1.8.7 release record](../releases/release-1.8.7.md) for behavior and validation.

The unreleased CI diagnostic adapter stays in `airk-cli`: an explicitly enabled worker-stderr collector drains bounded tails under the existing child owner and records observed exit after native containment drains. The MCP transport can emit a bounded underlying connection failure on stderr; public read results and retry authority remain unchanged. CI tooling owns source-bound build handoffs and numeric runner reports; no scheduler or dependency enters Core, Store or Kernel. See [the CI follow-up](../development/ci-and-builds.md#native-build-reuse-and-darwin-failure-diagnostics).

In 1.8.5, Core defines the validated 4/8/16/32/64 concurrency contract (default 16); the existing CLI service resource adapter persists it. Management → Service edits that policy. MCP admission observes it before each request, and the CLI leases independent authenticated channels from a bounded pool. The supervisor grants the same evidence concurrency plus one status/control slot to each worker and acknowledges live updates before saving them. Worker-local broker admission bounds actual requests across clients. The shared materialization lifetime gate retains accepted blocking work through rendering/accounting and cancellation under a finite 65-slot ceiling; the broker supplies the configured limit. Shrinking capacity drains accepted charges. Read-only manifest selection shares a validated ownership-file lock, allowing concurrent readers while retaining exclusive manifest replacement and original request-held object leases. Collection scope, native authority and publication contracts are preserved.

CLI owns the 1.8.4 distinction between scalar status invalidation and authenticated scope/worker retirement. A completed same-authority status snapshot survives scalar invalidation with an explicit supersession note; its original evidence and age remain attached, and it neither refreshes the current cache nor advances its receipt. Scope, worker authority, authorization expiry and EOF remain separate fences. No kernel/store evidence revision contract or concurrency limit changes.

The 1.8.0 candidate gives Store ownership of sealed native query authority, dated component audits, bounded physical continuation and exceptional crash recovery. Kernel attaches that authority to exact request readers; CLI's existing supervisor schedules low-priority audit turns and the project worker arms supported private roots after observing a retained index. Normal policy-2 Clean/Active settlement follows accepted work and actual LocalTools shutdown; exceptional recovery requires its separate fixed physical proof before fresh admission. Unsupported native boundaries retain strict readers. Store keeps the exceptional recovery receipt separately bounded and preserves original component dates, sticky damage and quota/lifecycle fencing. Posting completeness, graph, vector and occurrence verification remain strict; eligible queries may reuse the lexical baseline and select authenticated projection/source pages. This extends the existing scheduler, with no new scheduler or external authority. Integrated and positive untouched-root platform qualification are recorded separately in the optimization ledger.

In the 1.8.0 candidate, Store owns the shared job-receipt pressure predicate and bounded transactional retirement. CLI's existing project supervisor invokes maintenance independently of editor polling, with a read-only no-pressure precheck. The extension uses authenticated Events for routine registry namespace observation; mutation-key acquisition and uncertain receipt reconciliation remain explicit native contracts. No evidence access or new scheduler enters this metadata maintenance path.

The 1.8.0 candidate's extension controller publishes authenticated service health before optional management observations finish. An internal observation identity fences detailed status across service, registry and runtime-binding replacement; prior registry rows are hidden until continuity is confirmed. This does not authorize native evidence reads or claim index/helper readiness. Explorer Search retains the full result in the host and sends it once through its session notification; the correlated successful request returns only a completion acknowledgment. Native and MCP evidence contracts remain unchanged. See the [optimization ledger](optimizations.md).

The [1.6.4 release](../releases/release-1.6.4.md) consolidates the 1.6.1–1.6.3 candidate changes described here. CLI owns runtime drain, upgrade/uninstall and index-root migration coordination. Store owns resumable collection purge, ownership checks, removal barriers and registry/path updates. Source supervision confirms a missing folder through metadata probes before requesting removal. Extension adapters render observations, reconcile receipts and maintain guarded source-bound agent configuration; no index access or background indexing scheduler moves into the editor.

The CLI's unified MCP adapter shares one installation-verification attempt per session across source-bound and pinned frontends. The 1.8.0 F04 candidate moves full verification and synchronous setup work to an owned blocking worker, retaining its installer File until completion. Request deadlines cancel only the waiter; successful verification is reused and failures remain observable. A generic MCP input-lifecycle callback closes CLI-owned setup admission at actual EOF/read failure, before the SDK drains replies; the CLI then joins its driver and worker. This preserves dependency direction: MCP owns bounded transport observation, while installation identity, cancellation and lifecycle effects stay in CLI. An already accepted exact operation may settle after close, but cannot authorize a later election. Filesystem calls already blocked have no hard exit bound. Frontend construction authenticates bounded selection/provider metadata; full payload/control/health checks remain before native evidence. Project transports still discard cancelled exchanges and retain only fully received status receipts; no submitted evidence query is replayed. The MCP layer retains its two-second quick-status deadline and null evidence on unknown readiness. F04's implementation, qualification evidence and limits are recorded in the [optimization ledger](optimizations.md).

The 1.8.0 F05 candidate gives source-scoped requests one owned registry observation. Store reads the exact native root and optional collection from one bounded SQLite snapshot; CLI may reuse that result for less than five seconds after a fresh saved-registry open and namespace/revision check. A hit decodes no project rows, while a miss still validates the bounded registration scan. The original observation age is retained, including missing/removed/ambiguous results. Clearing root-removal history advances the registry revision in the same registration transaction. This changes no registry schema and opens no source files or collection index.

CLI owns at most one blocking lookup per configured source, retains its handle through caller cancellation and drains it on transport shutdown. Queueing and SQLite admission share one two-second deadline. The backend consumes the same source observation instead of reopening the registry for status, checks it after asynchronous waits, and refuses a retained connection when an observed worker epoch supersedes its authenticated grant. A reply already submitted retains its own evidence/receipt; an older observation cannot repopulate newer status state. These metadata fences are separate from worker evidence admission and do not authorize replay. F05 qualification and remaining limitations are recorded in the [optimization ledger](optimizations.md#f05-exact-source-resolution).

The 1.8.0 F06a candidate gives each frontend a separate owned status observer, so a scalar cache hit does not wait for the evidence connection mutex. Identical waiters share one complete observation, while exact response options, source/namespace/worker fences and original age govern reuse. A serial private status channel retains the existing healthy idle/grant lifetime independently from the scalar cache; uncertain exchanges and incompatible namespace/worker changes discard it. Status and evidence channels share authenticated worker authority within that frontend, so a known replacement retires older transports without coupling ordinary scalar invalidation to connection renewal. Original scope/expiry and EOF fences apply before Health, Connect and Query. Only a live caller receiving the complete result acknowledges its logical status receipt. Cold runtime setup has a ten-second allowance from the original shared attempt start, followed by the existing two-second observation allowance; expiration and EOF close new admission while actual accepted work drains. Public and legacy status aliases share that contract. This per-frontend owner does not implement a shared worker scalar cache. Qualification remains in progress in the optimization ledger.

In 1.6.1, the CLI began resolving agent-configured canonical source scopes against the read-only native registry for each request. Internal binding replacement does not alter the configured source allowlist or relax evidence revision checks. Extension evidence sessions stay pinned. MCP separates a bounded scalar `status` check from detailed `diagnostics`; only diagnostics collects process/work/editor observations. Extension polling has a shared deadline and local log capture bypasses it. Native FIFO diagnostics retain bounded job and extension error chains, while ordinary observations remain metadata-only. See [the 1.6.1 record](../releases/release-1.6.1.md).

The 1.5.10 candidate names [storage compatibility](../product/indexing/storage-formats.md) independently of executable releases. Core owns the reported format identities; native path discovery owns fresh defaults and existing-location compatibility. Store owns bounded object/retired-instance deletion and the reader/writer exclusions; successful deletion progress replenishes the maintenance continuation budget. Current-object deletion uses an authenticated read-only database snapshot without new WAL admission. The native CLI also retains bounded raw job exceptions in a separate local ring exposed by explicit UI/CLI actions; ordinary service/MCP diagnostics remain metadata-only.

The 1.5.9 MCP stdio lifecycle adapter lives in `airk-mcp`. It owns only per-connection handshake state around the pinned Rust SDK dispatcher, so a discovery probe followed by legacy initialization cannot strand tool discovery. It retains native project scope, transport bounds and modern request metadata validation. No client-name routing, editor dependency or indexing policy enters this layer; see [MCP compatibility](../releases/release-1.5.9.md).

In 1.5.8, store housekeeping also settles obsolete pending maintenance requests with no live owning plan item, using bounded metadata-only transactions. Admission checks the member phase. Active/paused plans and running work remain authoritative; no obsolete approval is replayed. Cached console rows expose the owning plan/gate, and host-generated panel copies preserve bounded diagnostic identities and observation times.

In 1.5.8, the extension captures its loaded version and observes its own extension metadata at activation, extension-list changes and window focus. When VS Code exposes a different installed version, the extension fences further runtime installation, withdraws new MCP definitions and renders a persistent reload action. The strict webview reload request accepts no arguments and reloads only after a user click. Accepted native jobs remain durable. Successful matching-version activation does not ask the user to choose between MCP controls and editor reload.

In 1.5.7, Management uses the common Explorer tab navigation with one mounted section at a time. Project selection stays bound across Management tab changes; legacy Projects and Indexing URLs resolve to Indexing and Recovery respectively. Recovery eligibility distinguishes an unfinished runtime recipe from the permanent completed database receipt. Store retains source failure budgets across watcher hints and resumes eligible desired source revisions after successful recovery. Kernel service work adds bounded, cancellation-aware quota-ledger lock admission; known recovery/native causes survive as content-free codes. See the [recovery contract](../archives/product/indexing/index-self-healing.md).

In 1.5.6, store owns format-8 recovery metadata, exact read-only request-receipt lookup and durable scalar indexing preferences. CLI owns canonical-root/capacity condition checks and verified worker/helper supervision; the kernel owns fresh settings validation, publication and real-progress stall detection. Recovery uses existing jobs, leases and continuations rather than a second scheduler. The extension only submits reviewed preferences and renders bounded observations. See [automatic recovery](../archives/product/indexing/index-self-healing.md).

Studio Save is an explicit extension-host write to the selected local workspace's guarded `.airk/strategies` library. Its versioned document stores inert inputs and optional edited prompt, never cached evidence. The built-in strategy is saved under a user identity. Management consumes existing service snapshots for storage accounting and version observations; it does not scan index directories. Embedded Usage shares the escaped native-report renderer and guarded actions with the standalone report, and fences each report session to its selected project/binding. Native service IPC logs keep the 32-record contract; an explicit local CLI export reads the full finite ring. The extension host opens or saves the exact captured diagnostic report, and extension output uses a separate host command. A verified version/payload installation receipt skips redundant activation setup; missing/incomplete receipts and explicit repair retain native activation ownership checks.

Explorer's extension host retains one selected project's latest search arguments, results and page in memory across panel recreation; webview tab lifetimes do not own the result. Binding/project changes clear it, and no result snippets enter workspace Memento. Host request replies are fenced by panel generation so old request IDs cannot answer new-panel requests. Search displays twenty retained hits per page. Review Changes uses fifty-file pages checked against the Git change-list digest and publication. Multi-request Review reports discard a changing attempt and restart once within one 90-second budget; repeated identical reads are shared only inside an attempt. Missing identities and integrity errors remain failures. Tests can still render explicitly separate Git-observed changed test files when indexed analysis is unavailable.

In 1.5.5, ingestion owns a shared ignore-policy builder and a directory-scope adapter used by native watcher planning. The watcher reads ignore configuration through that adapter, including hierarchical `.gitignore`, `.ignore`, `.airkignore`, parent and Git exclude rules; it still opens no source documents or derived indexes. Root/data isolation, no-follow directory checks, traversal/registration budgets and process supervision remain authoritative. Matchers are scoped to one root and one bounded plan, then refreshed with the next plan. Parent directory watches remain, and removing a previously watched scope requests reconciliation just as adding one does. The private watcher/service protocol still carries metadata only.

In 1.5.4, the native installer owns verified predecessor termination on Windows and Linux, including stable-launcher clients. macOS retains authenticated manager/control drain. Store startup transactionally migrates watcher metadata from registry format 6 to 7; installer ownership observations use saved read-only metadata without triggering migration. The extension delegates upgrades and guarded superseded pre-probe recovery to this native adapter. Sources, collection indexes and saved project settings remain outside executable retirement.

In 1.5.3, publication preparation and reclamation use store snapshots authorized by the matching collection writer. Their exact revision and object leases survive long inference and DiskANN builds; writer release invalidates further reads. Ordinary request snapshots retain their 120-second lifetime. Kernel checkpoints and measured preparation advancement preserve service cancellation and stall detection. Explorer exposes the existing native unregister and derived-cleanup contracts directly in Management, including when a registered source folder is missing; the extension still never opens an index or deletes source files.

Watcher directory failures travel as bounded, configuration-scoped metadata from kernel to the private native watcher channel and service ledger. Management reads that cached list without enumerating sources. Fully traversed roots clear prior failures; incomplete scans retain them. Native logs record only project availability transitions, with restart-persistent deduplication and no paths. Explorer's explicit Semantic search option selects the existing native `vector` retrieval mode and preserves observed coverage and publication identity.

The 1.5.1 Explorer presentation and source/file libraries remain extension adapters. Source-file targets are per-project metadata retained across editor focus; choosing another project remains explicit. File libraries enumerate bounded pages under reviewed workspace roots and parse inert plans/strategies/search recipes without executing their instructions. The webview retains UI theme preferences only; native service/index ownership is unchanged.

The 1.7.0 public MCP frontend composes native evidence, bounded parse plans and the optional extension adapter under one 28-tool catalog. The MCP crate owns canonical names, schemas, scoped dispatch and compatibility aliases; the CLI owns verified runtime selection, lazy service connection and the bounded one-shot extension process. Extension-owned UI IPC and drafts do not enter the kernel, store or service protocols. Evidence reads remain direct to project workers. Native catalog/help do not elect the service. UI adapter failure is isolated from native retrieval, and UI selection cannot redirect the configured evidence scope. See [the unified contract](../archives/product/interfaces/unified-mcp.md).

Extension startup updates recognized project-local configurations after native registration supplies the launcher/binding. Both old entries are removed in one guarded editor save; client policies and unrelated settings remain authoritative. A recognized manual VS Code definition suppresses a duplicate provider connection, and the retired Assistance provider withdraws its definitions. No user-wide/private configuration is rewritten.

Explorer help compiles one offline catalog from extension Markdown and native topics. Live CLI schemas still come from the selected runtime's native help adapter. Plan loading remains bounded and editor-owned. Webview deadlines distinguish timed-out reads from unknown action outcomes and never replay actions.


The native CLI captures path-free process/build observations for `airk_status.runtime`. Core owns the serialized metadata contracts; MCP adds the native host's bundle before rendering/accounting without taking a dependency on CLI or opening service state itself. The worker observes exact-instance broker health independently of index readiness and labels frontend metadata as client-reported. Kernel status remains collection evidence.

Extension CLI installation removes obsolete terminal executable copies at its own fixed global-storage locations. Native CLI ownership remains responsible for retiring the previous runtime: it fences the active selection, journals inventory-bound cleanup, drains owners, clears rollback and restarts the selected runtime. Sources, indexes and settings remain outside executable retirement. Managed provider payloads are excluded. See [console installation](../archives/architecture/service/service-console.md).

Trusted extension activation installs or reconnects the approved runtime and terminal forwarding command, then reconciles metadata for existing native registrations. Opening workspace folders does not create an index, scan sources or grant access. Missing indexes require explicit native setup through Indexing > Index library; source/storage/watching choices and accepted setup work are reviewed. In 1.8.12 **Search scope → Apply selection** handles native memberships and access records internally after the user chooses local indexes or index sets. Existing storage, pause, Stop and watching preferences remain native. Runtime activation and schema migrations stay in CLI/Store; the dashboard renders metadata and does not open indexes. See [reviewed setup](../product/setup/service-project-setup.md).

Store classifies registry storage contention; the CLI applies the existing registry_busy response only to an explicit whitelist of read-only observations. Mutation and receipt recovery contracts remain unchanged, including RequestEpoch receipt pruning.

Before preparing a durable index/configuration request, the CLI separately bounds request-epoch acquisition and retries only explicit busy/uncertain registry responses. This remains outside the read-only whitelist because epoch acquisition can prune terminal receipts. The loop submits no jobs and never replays a saved mutation; identity/transport failures remain visible.

Retrieval owns the macOS ONNX environment lifetime. After exclusively creating the pinned process-global environment, it registers cleanup ahead of the runtime's C++ destructors. Each native session holds a lease until after its session object drops; exit closes new admission and releases the C environment only with no live leases. The helper still owns worker/connection drain and joins its inference thread before ordinary exit. Other platforms and the pinned model/runtime bytes are unchanged. The existing native-client qualification gate now requires an owned inference worker to return zero after real extraction, open and embedding replies followed by input EOF.

Current service lifecycle: the public CLI and extension are service clients. Only native worker roles open project Kernels/stores; the broker remains metadata-only and retrieval/inference use direct scoped transports. Source and lockfile versions are synchronized. Container/package cutover and Windows/Linux qualification receipts refer to the historical 1.4.0 candidate. The 1.4.1 installer/version evidence remains historical. Version 1.4.2 changes machine-scaled resource admission, protects query headroom, caps shared source pacing and expands bounded watcher traversal; validation is recorded in [its release notes](../releases/release-1.4.2.md). Native Mac and the broader installed-platform/security matrix remain unqualified; see [the qualification record](service-cutover-qualification.md).


AIRK is an independent local indexing/retrieval kernel. Source workspaces are authoritative; all index state is derived. It does not reason, generate answers, manage agents, route model calls or require an external database.

The [October 17 release summary](../releases/releases-2026-10-17.md) covers the 1.1.0–1.1.2 changes and upgrade behavior. This page describes the resulting component boundaries; release publication and workload qualification are recorded separately.

~~~mermaid
flowchart LR
  W[Workspace files] --> I[Native ingestion and format facts]
  I --> K[Collection-scoped kernel]
  K --> S[Collection disk state]
  S --> R[SQLite FTS5 lexical and authenticated fact retrieval]
  V[Default local embeddings and disk-backed DiskANN] --> R
  C[CLI or optional extension] --> N[Native service: registration, grants and durable work]
  A[Coding agent] --> M[Read-only stdio MCP]
  M --> N
  C --> P[Scoped project worker]
  M --> P
  N -. supervises .-> P
  P --> K
  P --> H[Shared inference helper]
  N -. lifecycle and admission .-> H
  R --> K
  K --> E[Bounded evidence and original locations]
~~~

The service brokers connections and schedules metadata-bound work. Evidence and model inputs travel directly between clients, project workers and the shared helper; those payloads do not pass through the broker.

Explicit legacy retirement is an administrative exception to ordinary service-only project access: CLI owns old OS-startup review/removal, while store owns offline deletion of recognized 1.3 derived files under old worker/writer/reader exclusion. This adapter reads ownership/file metadata, never opens the old database or constructs a Kernel, preserves sources/settings/usage, and cannot become a normal query/index fallback. See [the legacy transition contract](../archives/architecture/service/service-legacy-transition.md).

Core owns the shared watcher directory bounds; kernel planning and native CLI heartbeat validation consume the same constants. Native CLI retains process supervision, kernel owns admission and traversal, and the extension renders their observations.

Version 1.4.3 derives bounded WAL/shared-memory capacity from the admitted database image and reserves the matching lifetime quota before writer opening or recovery. Store owns that policy and compatibility reads; growth estimation uses logical SQLite pages. See [storage reliability](storage-reliability.md) and the [release record](../releases/release-1.4.3.md).

Installation-time default index-root migration is coordinated by CLI after owned processes drain. Store owns the resumable filesystem/registry adapter, preserves collection/publication identity across the rename, and updates path-derived project bindings and service references in one metadata transaction. A namespace-bound completion receipt selects the new physical root; custom data roots are preserved.


The MCP adapter owns Workbench response parity. Its 17 read operations invoke the canonical MCP handlers through an in-process read callback supplied to the kernel's bounded plan runner. Inner reads execute inside the outer admitted blocking lifetime and share its single usage record; they do not open recursive transports or acquire another execution permit. Kernel still owns scope/revision checks, finite fan-out and budgets. The frontend adds its admission capacity observation to completed status/diagnostics steps and reapplies output bounds. The extension retains the complete response in structured details and JSON/Markdown exports. This keeps dependencies from `airk-mcp` to `airk-kernel`; the kernel has no MCP/editor dependency.

## Dependency boundaries

| Crate | Responsibility | AIRK dependencies |
|---|---|---|
| airk-core | Artifact/query/fact/citation contracts; storage and embedding traits | None |
| airk-process | Native owned-process containment and confirmed descendant cleanup; no indexing or service policy | None |
| airk-ingest | Ignore-aware discovery, hashing, native grammars, document extraction/chunking | core, process |
| airk-store | Content-addressed sources/extractions, authenticated SQLite catalogs/FTS5/postings/graph records, usage ledgers, durable intents, locks, quotas, relocation and current-object cleanup | core |
| airk-retrieval | Local word-vector/ONNX inference, mutable DiskANN algorithms and retrieval primitives | core |
| airk-kernel | Collection-scoped publication, retrieval/rank fusion, response budgets, coverage, scheduling, usage and maintenance services | core, ingest, store, retrieval |
| airk-mcp | Schemas, official SDK transport and result conversion | core, kernel |
| airk-cli | Commands, native client setup, lifecycle and process/IPC adapters | core, process, kernel, mcp, store, retrieval contracts |

Core must remain free of parser, filesystem, inference and transport implementations. Adapters call kernel services rather than bypassing validation or collection scope. MemoryStore is an available in-memory snapshot adapter; the CLI kernel uses FileStore with current SQLite FTS5/DiskANN storage.

The unreleased Workbench branch adds inert plan contracts in core, a fixed hashed linear intent scorer in retrieval and deterministic request parsing, bounded name resolution and finite read composition in kernel. MCP/CLI adapt the shared `parse` prepare/execute entrypoint; they do not recursively call MCP or introduce a task scheduler. Learned predictions remain suggestions until the independent training gates are met. The extension owns the sidebar, source-opening checks and bounded local sessions. Project scope, exact publication, source read-only behavior and native admission remain authoritative. See the [implementation record](campaigns/workbench-1.7/implementation.md).

The CLI also owns the [bounded process diagnostic ring](../archives/architecture/service/service-logging.md). Core supplies content-free record contracts; logging never opens indexes, and diagnostic write failure cannot block health or shutdown.

The [service implementation plan](airkservice-architecture.md) includes core service identity/grant contracts, a kernel in-process broker/admission reference policy, CLI native control transport and a store-owned registry/ownership adapter. `serve` and explicit `service health/shutdown` commands operate without opening collection stores. The CLI owns OS startup-manager adapters and the opt-in [offline installer and stable launcher](../product/setup/service-installation.md); kernel contains no Task Scheduler/systemd/launchd adapter. Native endpoints authenticate same-user peers through Windows user-only ACLs/token checks or Unix private directories/peer UIDs; process-lifetime locks elect one owner. The separate bounded SQLite service registry retains registration, pagination revisions, pause and monotonic worker epochs, with an owned bootstrap receipt for interrupted initialization. The [native service protocol](../archives/architecture/service/service-protocol.md) connects supervised lock-bearing project workers, bounded direct query endpoints and a read-only stdio bridge. The service exchanges lifecycle/connection grants only; worker-local policy admits queries without a service payload hop. The [durable service job ledger](../archives/architecture/service/service-jobs.md) adds atomic request receipts, bounded queue retention, pending-work joins, pause and fencing-checked recovery/completion. A 32-slot metadata actor connects registration, project pages, enqueue/inspect, pause and queued cancellation to the native control endpoint, keeping SQLite contention off health handlers. Kernel canonical-path checks and store destination-conflict checks protect registrations. Supervised workers now execute accepted index/reconcile/vector/verification jobs, hold ownership through process exit and stop admission on parent loss. The extension and public CLI use these native defaults; the editor-owned scheduler and direct public store writers are retired. A [shared embedding child](../archives/architecture/service/service-embedding.md) now provides compatible loaded-session reuse through direct worker IPC, with a separate process lease and bounded initial queue/thread/working-memory policy. [Ordinary/replacement publication and request-held object leases](../archives/architecture/service/service-publication.md) are implemented. Captured recovery and bounded retirement now run as service-granted jobs with durable backoff and cached maintenance observations. A separate supervised [source-watcher child](../architecture/service/service-source-watching.md) owns directory notifications; fenced metadata-only notices admit durable reconciliation independently of editor windows. [Fenced work observations](../archives/architecture/service/service-progress.md) report real advancement and phase timing independently of health, with a pause-aware worker watchdog. Durable recovery receipts and resource observations are integrated; the complete workload and installed-platform qualification remain open.

The service registry now owns transactional source/data isolation, including fenced additional-root metadata and verified installer-private paths. Kernel/native adapters resolve canonical source identity; the store compares bounded metadata and installer ownership receipts without opening source bytes or collection databases. Project workers recheck current source configuration against this ledger before capture. Missing registered roots can open only existing ownership-matched retained state; scans fail explicitly while retained queries remain available. The supervised source child also probes active registrations without source-content reads. Two confirmed missing-leaf observations at least ten seconds apart, with an accessible canonical immediate parent, allow the registry to retire the exact project under registration/configuration fencing. The unregistration transaction cancels work, disables monitoring and persists a full-removal barrier; the project supervisor drains its owned worker. The supervised source child then removes ownership-matched index/configuration files under the OS project lease and exclusive request gates, and deletes detailed registry metadata, retaining only an opaque identifier/time record. Registry schema 10 migrates earlier inactive registrations into this resumable cleanup. Other availability failures do not authorize retirement. See [source isolation and jobs](../archives/architecture/service/service-jobs.md) and [retained worker reads](../archives/architecture/service/service-protocol.md).

The shipped inference helper embeds the two pinned INT8 MiniLM exports after explicit build preparation and catalog/digest verification. The public `setup-model` command requests a durable native setup job; neither reads nor MCP tools install models. Global model provisioning serializes atomic publication, preserves explicit custom inputs and rejects incomplete inputs. Project workers retain exact lazy references to shared immutable files, without collection-local model weights or network fallback. The 1.6 pipeline replaces prior semantic vectors and caches; per-text inference keeps cache output independent of batch companions.

Before 1.8.14, the service runtime pair built `airk-embed` with the `embedding-worker` feature and `airk` with no default features in separate Cargo invocations, and `scripts/build-service-runtime.py` staged that pair in a fresh directory after checking that the main dependency graph excluded `ort`, `ort-sys`, `tract-*` and `tokenizers`. This tree no longer contains that feature or the helper target. The runtime builders refuse pair versions, and historical pairs are built from their tagged sources. The rest of this paragraph describes the pair architecture; [One AIRK](campaigns/one-airk/one-airk.md) describes its single-image successor. CLI process adapters verify both installed executable hashes, platform and version from `airk-runtime.json`, negotiate bounded anonymous-pipe messages, enforce a finite request deadline and terminate failed helpers. Retrieval uses a host-injected embedding connector; kernel usage calibration delegates transformer tokenization through the same helper while retaining local byte-BPE. The service helper provisions bounded verified global model sets from embedded bytes or explicitly selected local inputs. Collections capture runtime-scoped exact references; metadata-only source setup uses a lazy direct helper session even when Cargo feature unification also enables local inference. A separate durable `model_setup` job installs the bundled default; scans and reads never provision. Installed model inputs persist independently of loaded sessions and collection retirement. Transformer calibration definitions and tokenizer assets use a separately bounded shared cache under the same model owner and disk allowance. Exact definition identity is preserved and checked across direct setup; sample text and per-collection usage ledgers are excluded from global asset storage. The helper does not publish project revisions. Only the helper includes MiniLM weights and native inference; the main also embeds Workbench's separate 852,116-byte fixed linear intent asset without inference-library dependencies. The default extension, CLI and packaging adapters use this pair and the shared embedding pool; final installed-artifact qualification remains open. Installed-payload authenticity remains the trusted installer's responsibility; digest checks alone are not publisher authentication.

The retrieval crate owns native CPU feature observations and the embedded qualified model catalog. Kernel exposes this read-only service to `airk model-catalog` before any collection is opened. Extension setup uses its selected profile's pinned manifest/assets; the Python provisioning script reads the same source catalog. Capability observations do not open model plans, alter embedding identity or establish that a particular backend kernel is selected. Automatic selection uses unsigned INT8 on x64 without VNNI, signed INT8 on VNNI x64 and ARM64. Both files ship offline with the CPU runtime. Native platform performance qualification remains separate.

The [single-current-index foundation](current-index-foundation.md) provides neutral authenticated graph contracts in core, a mutable DiskANN provider in retrieval and owner-scoped journal, gate and quota support in store. S8 integrates it into normal indexing and request routing at the 1.2 rebuild-only boundary. Production routes use current publication and recovery, with no old-format reader or migration.

The 1.3.0 lexical replacement rationale and tradeoffs are recorded in the [FTS5 decision](index-sharding-review.md#decision-replace-tantivy-with-sqlite-fts5). Database format 126 requires a full rebuild of older Tantivy indexes. Extension indexing detects recognized older formats and requests that rebuild automatically; CLI users request `index --full`. The rebuild keeps the collection ID and saved settings, discards only owned derived state under the writer/request gates, and resumes interrupted deletion from a durable marker.

The [1.2 current-index contract](../archives/architecture/current-index-runtime.md) is authoritative for production storage, publication and request lifetimes. The v2 publication/history documents describe retired 1.1 implementations; store-level tests retain those primitive contracts, but the kernel does not use them as compatibility readers.

The 1.8.0 integrity foundation keeps collection observations, platform file evidence, writer invalidation and owning cleanup in `airk-store`; `airk-kernel` supplies the checked writer at native publication and retained-object producers. Observation authority borrows the registry, project lease and bound data root. Optional integrity metadata records an exact retained head and dated detections without granting relaxed reads. Ordinary query verification remains unchanged; see [service storage ownership](../archives/architecture/service/service-storage-ownership.md#18-integrity-foundation).

F11a adds persisted physical Verify continuation in that same store owner. Kernel supplies cancellation and counted progress; the CLI project worker runs the accepted job and returns its sealed completion evidence through the existing registry transaction. Direct Verify and physical Repair admission arm the guard in their actual claim transaction. Generic job success cannot clear it. Automatic audit scheduling, cooperative grant handoff and projected fast-query recovery remain later phases; no audit is added to MCP query preparation.

F13a keeps scalar/native-fact projection ownership in the existing store metadata/resource adapters. Kernel binds producer materialization and continuity, while the owning current journal secures mandatory capacity before optional page admission and atomically selects the resulting references. Store replay, cleanup and physical Verify understand declared pages. Baseline recovery and whole-Verify projection coverage remain distinct sealed contracts. Ordinary retrieval is still strict; no saved receipt grants fast-query authority.

F13b extends those same store adapters with canonical native relationship and imported assertion pages. Immutable keyed resource trees select records without decoding a whole assertion roster; the existing current map selects each component. The owning journal validates complete imported source inventory, publishes the references atomically and invalidates derived imports on artifact changes. Replay and reclamation walk every declared child. Verify combines source-bound logical certification with resumed physical page checks, preserving separate component dates. Ordinary query consumers remain on their strict paths until F14.

## Current indexing and retrieval

Opt-in native service workers now open the fresh format-140 `collections-1.4` namespace with [WAL publication, durable sidecar admission and request-held object leases](../archives/architecture/service/service-publication.md). Ordinary updates permit committed reads during preparation/replay; physical FTS verification follows the request's SQL snapshot. The default 1.3.x collection path described below remains separate until client cutover. Owned sibling replacement, incarnation manifests, request handoff and bounded retirement are implemented; installed-platform qualification and console maintenance integration remain pending.

Each canonical owner root and collection selects an isolated current store. Explicit additional roots retain their citation aliases in authenticated applied configuration. Scanning uses shared discovery/source/extraction budgets, hashes saved sources and selects a complete extraction profile before reuse. Bounded workers perform pure extraction on captured inputs. The coordinator binds path-free payloads and retains source/extraction objects. Full reindexing bypasses extraction reuse.

The 1.3.0 scoped-update path hashes only admitted hinted files and retains other committed bindings. It applies ordinary ignores, protected reads, extraction policy and merged-corpus budgets. Missing exact hinted paths can be retired after reconciliation; directory/global-policy hints, changed applied configuration and incomplete discovery require a complete scan. Durable queue hint revisions preserve concurrent events and overflow promotes to full reconciliation. Complete periodic reconciliation remains authoritative for unhinted changes. Discovery prioritizes documentation/instructions and manifests; semantic selection also favors recent durable hints, without excluding lower-priority evidence.

Search Only (`essential`), Agent Lean (`agent_lean`), Rich Structure (`balanced`) and Detailed extraction remain separate from semantic vector inputs. New collections default to Agent Lean from 1.2.3; existing collections retain saved or published detail. Native structured queries disclose deliberate omissions. Imported producer assertions keep explicit source/build/provenance binding and conservative invalidation. Original document locations, mapped source coordinates, partial extraction and read byte limits remain part of every evidence contract.

The current SQLite map authenticates scoped artifact, continuity, posting, model/resource and graph bindings. DiskANN remains the selected disk-backed vector engine. Indexing applies only changed artifact/posting/lexical/graph records unless a policy or model rebuild requires broader replacement. FTS5 changes affected path documents inside the current SQLite database. Preparation applies captured changes in an admitted transaction, flushes and seals the FTS5 shadow rows, then rolls back. Prepared retains only bounded captured metadata. Applying repeats the captured updates and verifies the sealed digest before committing lexical, map, graph and head rows atomically. This does incremental work twice to preserve an exact predeclared target without copying the complete index; performance remains to be measured. Empty-policy transactions and no-op scans have explicit semantics. Scheduled indexing first commits lexical and fact evidence with incompatible vectors retired, then commits bounded semantic batches with a source-bound pending manifest. Each batch uses the same current publication journal and advances the exact revision.

The store owns a bounded process cache of physically verified lexical snapshots keyed by database path and lexical commit, guarded by file identity/change witnesses and a SQLite change counter (plus local-volume directory notifications on Windows and inode notifications on supported local Linux filesystems). It retains no request gates or read transactions, expires after thirty seconds and releases observers before destructive storage operations. Committed replay seeds the next publication base; diagnostics bypass the cache. This changes the previous per-request physical hashing contract and has [explicit silent-corruption and platform limits](indexing-follow-up-2026-10-21.md#lexical-cache-integrity-contract).

From 1.3.0, progressive source batches do not run semantic inference inline; the existing scheduler drains the durable semantic queue after source discovery. The first source batch targets 32 changed files or two seconds of scan time. Later count targets double up to 4,096 files, with the existing 64 MiB source-byte trigger; the scan interval adapts to four times the preceding publication duration, bounded to 2-30 seconds. Publication time itself is additional. The scheduler owns automatic retries, pause and failure blocking; reads disclose committed semantic coverage without launching work.

From 1.3.2, initialized empty indexes also use progressive source batches, including empty full rebuilds and first-use model/detail changes. Already published batches retain their graph bindings at final publication instead of being rewritten. Empty scans close discovery explicitly and repeated complete empty scans remain no-ops. Populated full or configuration-changing rebuilds retain their atomic replacement boundary; recovery still uses captured journal inputs. See the [1.3.2 validation and limits](../releases/release-1.3.2.md).

A durable Prepared/Applying journal and multiprocess request gate coordinate all components. Each read holds a shared gate through materialization; Applying and cleanup require exclusion. Prepared keeps the base readable. Interrupted Applying is unavailable until captured replay finishes. Startup recovery uses retained inputs, never changed live sources. Exact tokens and cursors expire when the current head changes; idle kernels do not retain old generations.

Search verifies current candidates against authenticated source/extraction identities and graph records. Lexical, vector and hybrid search share one request head. Scoped semantic search ranks a bounded authenticated graph subset. Conditional reads bind representations and original locations; current file/unit handles support conservative continuity. Historical search, change history, checkpoints and rollback are unsupported. Native syntax targets remain candidates, and imported resolution remains a producer assertion.

During a scan, the collection writer also owns captured objects that are not yet in the current head, and prior objects still needed for reuse. From 1.2.3, an in-process capture guard defers object reclamation across intermediate base and semantic publications. The guard is released after scan reconciliation, before the final publication performs normal bounded cleanup. The exclusive collection writer prevents another process from reclaiming these inputs. On failure or process exit, committed/journal ownership remains authoritative; unused captures can be reclaimed on a later maintenance pass. Quota admission remains in force throughout the scan.

From 1.2.4, missing retained inputs encountered during reuse cause re-extraction from the scanner's newly captured, hashed source bytes. A typed missing-object failure during indexing can trigger one fresh scan only after the failed attempt releases its writer and the current store proves Ready without a pending journal. Corruption, permission failures and interrupted-journal inputs do not use this repair path. Read-only retained-input diagnostics hold the current read gate, authenticate bounded catalog pages and expire continuation when the publication changes; they never consult live source files or initiate recovery.

When a changed or deleted file's prior extraction is missing, publication can retire its old posting memberships through a complete, bounded traversal of the authenticated committed map. The writer verifies posting encoding and collection-scoped identity, then removes only that path from the staged afterimages. A changed file receives freshly captured evidence under its new hash; a deleted file's missing payload is not recreated. Traversal exhaustion, corrupt proofs and permission failures remain explicit errors. Prepared/Applying journals still require their captured inputs and never substitute changed live sources.

All missing prior paths in one publication share that traversal. Healthy changes retain their normal incremental path; deferred memberships are applied only after the complete base traversal and required memberships verify. The authenticated key must match the scoped Posting domain before a value is decoded as a posting. Other domains may reuse JSON field names without being interpreted as postings. Deferred paths and memberships have separate count and byte ceilings.

## Scheduling, cleanup and scale

The 1.3.0 extension drives bounded native semantic drains for active trusted collections after indexing and on reopen. A call reuses one model for up to eight 32-file batches with a 60 s soft budget checked between commits. These calls share the selected collection’s scheduler worker lock and native pause/failure policy without selecting another collection's jobs. New source work or pause for that collection causes a yield between batches. Foreign source work does not interrupt its semantic drain. Capture guards defer ownership sweeps until the drain boundary; quota grants and byte authentication still apply per publication. The editor rotates ready collections without a fixed successful-drain sleep and uses returned readiness and timings; no service installation is required. The root-wide scheduler retains one semantic batch per worker turn.

From 1.3.1, the native scheduler uses one OS worker lock per collection, allowing distinct projects in the same data root to run concurrently within the existing four execution slots and CPU/memory budgets. Editor source joins advance only the selected collection; root-wide CLI workers skip held collections. Source scans, semantic batches and periodic reconciliation share the collection worker. Crash recovery clears only that locked collection’s running claim. Execution admission precedes retained model parsing, and loading and inference share one lease; synchronous source indexing reuses its original lease through semantic completion. Queue transitions and quota reservations remain short shared transactions; collection deletion locks its own worker, while relocation retains root-wide lifecycle exclusion. A shared lease on the former global worker lock excludes older helpers, which require exclusive ownership; an active older worker produces a restart instruction. Revisions, pause, explicit requests and blocked failures remain in the 1.2 queue namespace. Coverage remains an independent observation of saved source files. A bounded scheduler join returns a typed pending revision; adapters resume that same request without enqueueing or clearing state. The extension manages collection-scoped controls and coalesced requests; it neither implements indexing nor claims live editor buffers are indexed.

The extension rechecks pending work and deadlines when its timer fires. An early callback reschedules rather than dispatching unrequested semantic work. This preserves source requests, semantic retry intervals, pause and storage-selection holds independently of wall-clock timing.

Quota-admitted database growth reserves the larger SQLite bound and rollback allowance before publication. Postcommit cleanup proves current ownership before removing bounded unreferenced objects. `collections maintain` repeats cleanup without publishing. Active requests block destructive collection operations; idle connections do not. Fresh 1.2 collection/settings ownership isolates old indexes rather than migrating them. See [collections](../product/indexing/collections.md), [recovery](../operations.md#recovery) and [quota limits](../product/indexing/storage-quotas.md).

Failed preparation retains its durable allowance until rollback/recovery is proven. Ready recovery and component preparation retire orphan allowances only under the writer and exclusive request gates with no pending journal; all candidate incarnations must validate before release. Windows writer admission separately checks for SQLite's silent read-only fallback and permits bounded reopening only for verified sharing denial. These paths preserve pending-journal capacity and never change source or filesystem permissions.

Changed-component counters measure localized publication work. Scanning, manifest verification and complete ownership checks still grow with corpus size. Large batches have explicit admission limits; no constant total update latency, complete language understanding, power-loss durability or cross-platform qualification is implied.

The 1.4.0 development MCP adapter now defaults to [terse responses](../product/interfaces/mcp-response-modes.md), with explicit Full overrides and a trusted panel preference. It keeps response observation memory per client, including across direct-worker connection renewal, while sharing native work admission. Evidence retains exact revision identity, read validators and original citations; display policy does not add agent reasoning to the kernel.

## Local usage and reporting boundary

[Local usage reporting](../product/usage/usage-reporting.md) uses core contracts, a bounded transactional store ledger and kernel estimation/report services. CLI/MCP serialization hooks record one observation per outer request. Aggregate counters are the default, scoped by collection/root binding without query/source content or external telemetry; diagnostic events require opt-in. The CLI exports JSON/CSV/Markdown and the extension displays the selected collection's report. Signed context estimates identify their baseline and response framing. Historical recording loss, provider consumption and billed savings remain unobserved; nonempty reports are labeled partial.

Version 1.1.3 adds one bounded cumulative native aggregate in the usage ledger, atomically updated with daily recording and cleared under the same lifecycle lock. Explicit session imports can associate bounded retained request IDs without retaining session names or query content. The extension renders those native reports and supplies guarded report controls. Content-free client-counter conversion and matched-task evaluation live in contributor scripts outside the kernel; no agent execution or external service is introduced. See [usage evaluation](../product/usage/usage-evaluation.md).

Version 1.1.4 stores per-source full-context JSON byte counts in each new immutable catalog. The `source-context-1` retrieval specification binds the additional rows to a distinct publication identity. Counts include nested MCP escaping and are reused only for unchanged sources from an authenticated previous catalog. Usage comparisons lease the exact response revision and read bounded size rows, retaining the existing component-integrity checks. Obsolete catalogs require rebuilding; absent or mismatched sources/revisions and limit failures become fixed reason counters, never live-source substitutions or fabricated savings. Conditional replies without an evidence payload are excluded from comparison.


## Historical service implementation stages

The following stages retain their original development gates. Current clients use the service-owned lifecycle described above; references to pending default cutover here describe those earlier stages.

The opt-in native 1.4 worker binds its data root to the canonical control directory and durable service registry namespace before collection access. Store owns bounded receipt validation, serialized first claims and quota-admitted persistence. The global registry performs metadata-only conflict checks; it does not open project evidence. CLI workers retain that authority and recheck it before queries/jobs. The legacy quota ignores the exact new service receipt/partial/lock names. Final extension/CLI/container cutover remains pending.

The Unix service worker installs a CLI-owned provider guardian adapter through neutral process traits. The existing main executable supplies the actual provider parent; source/result pipes remain direct to the worker. Store owns bounded durable drain metadata, kernel owns retained resource admission, and CLI owns socket descriptor transfer, native boot/process-scope evidence and recovery observations. No service dependency enters the process or ingestion crates. See [provider lifetime](../archives/architecture/service/service-provider-lifetime.md).

The development [service console](../archives/architecture/service/service-console.md) keeps lifecycle request/phase contracts in core and bounded receipts/explicit-stop policy in the service store. CLI owns approved selection, native instance/OS-manager verification and drain/start effects. The trusted extension host persists exact prepared intents, validates fixed view actions and renders observations/guarded repair previews; it does not open indexes or schedule work itself. Read-only MCP retains direct worker evidence and bounded pre-query brokerage retry. Default adapter cutover remains a separate implementation gate.

Guarded project configuration now supports trusted vectors/detail/selection, source-root, offline-model and usage/calibration choices. Exact settings guards, complete persisted requests and bounded reserved results preserve request identity across recovery; unknown effects require reinspection. See [the configuration contract](../archives/architecture/service/service-configuration.md). Default adapters and final platform/editor qualification remain open.

Approved vector repair now regenerates completed retained evidence through bounded service turns, with forced inference, durable per-job progress, atomic citation/node replacement and explicit semantic coverage. See [vector regeneration](../archives/architecture/service/service-vector-regeneration.md). Default adapter cutover and final platform/editor qualification remain open.

The trusted console now [reviews runtime upgrades and rollback](../archives/architecture/service/service-runtime-transitions.md), fences the captured selection natively and resumes exact saved activations. Different-version pins remain installed with read-only diagnostics; reconnect does not silently replace them. Installer/lifecycle inspection no longer migrates the registry. Default adapters and final platform/editor qualification remain open.

The CLI/native adapter owns [reviewed project registration](../product/setup/service-project-setup.md), canonical planned paths and reserved storage creation; the registry owns serialized source/private-state isolation. Extension bindings select the installed launcher and direct brokered MCP frontend without opening a local Kernel.

The extension-owned JavaScript Assistance adapter supplies help and inert drafts without retrieving evidence or running management actions. The CLI composes it with native evidence tools into the [unified MCP endpoint](../archives/product/interfaces/unified-mcp.md); kernel and store never depend on the editor. A missing editor adapter does not prevent native tool discovery or retrieval. The hidden [descriptor-checked stdio forwarder](../product/setup/service-installation.md) (`explorer-assistance --descriptor`) remains for compatibility; current agent configurations use the single `mcp` endpoint. Native `airk tools` retains its evidence aliases and the development branch adds `airk_parse` for terminal scripts.

The CLI owns the bounded [client request journal and direct frontend adapter](../archives/architecture/service/service-client-adapters.md). Metadata is saved under the already source-isolated control root, while retrieval uses the shared direct-project client. The extension activation delegates watching/indexing to native ownership and retains reviewed opaque workspace selections.

Native startup gates source coordination on completion of the metadata owner’s first registry bootstrap attempt. CLI owns this sequencing and its cached failure observations; no new dependency or source access enters core/store. A failed bootstrap still permits independent service health, and dropping an unreleased source coordinator does not initialize registry state.

The 1.5.4 CLI installer owns forced predecessor termination after durable activation admission: verified native Windows handles and Linux pidfds target only the installed approved executable paths and receipt-verified launcher. Store owns the transactional registry-format-7 watcher diagnostics migration. Installer quiescence reads saved metadata without schema mutation. This adds no dependency from store or kernel to platform process control. macOS forced predecessor termination remains unimplemented.

## Project setup and Management (introduced in 1.5.6)

The extension presents one project page and prepares guarded native requests. The registry owns accepted work and retained outcomes; UI navigation never owns a running index job. Reviewed reserve_project can include setup_watch. For a new or reactivated binding, registration, watch preference, model-setup intent and source continuation commit together. Repeating registration for an active binding preserves preferences and does not restart setup. The bounded background continuation mechanism admits model setup before its source continuation. Worker startup creates only exact reserved storage for pending setup and applies the existing bounded startup retry policy. Removal clears setup and source/semantic continuations.

Semantic enablement verifies or provisions the selected offline model before saving the enabled policy; a provisioning failure does not turn a saved disabled policy on. The configuration-result transaction requests source work, and successful source publication schedules eligible semantic work. An existing custom model and explicit vector opt-out survive re-registration. Model-setup failure leaves initial text indexing scheduled. This adds no extension-owned indexing scheduler, provider fallback, source mutation or external state service.

Management distinguishes saved policy, queued/applied requests, exact worker/job progress, and published coverage. Samples from another worker/service/fencing generation remain retained observations. Shared project health supplies Management and the selected-project Overview; the header uses it while those observations are active. Successful source/model/semantic jobs refresh the cached inspection while they still hold their exact running job and worker lease. Native inspections expose saved evidence detail separately from published readiness.

In 1.5.12 the native installer creates digest-verified process-role copies outside the signed app bundle without adding duplicate engines to downloads. Native adapters select those names for broker/project/source processes; MCP launcher lifetime follows its client, separately from service lifetime. Runtime verification and retirement recognize only the fixed role names with the approved main-image digest. See [installation and process ownership](../product/setup/service-installation.md#process-lifetime-and-recognizable-names).

Workbench first-open state and visibility remain extension-owned. Successful trusted setup reveals the view once; WebviewView visibility events update the pressed state of Explorer’s Workbench toolbar button. Project selection is presented inside Overview and Management and retains the same host-owned evidence binding. Composer menus are webview presentation only and retain the existing bounded host message boundary.

Native line indexes belong to `airk-store::current::native_range`, under the existing file metadata/resource journal and quota owner. They describe original retained UTF-8 source blocks and preserve source/profile/payload binding. Source/scalar certification checks their complete physical/logical content in the same dated pass; retention includes the optional root. They grant no relaxed read authority. Extracted-document coordinates and range producers remain distinct from native source byte offsets.

`airk-store::current::text_range` owns optional retained display-text pages and ordered original locations. It uses existing resource/journal/retention/quota ownership and the same file projection audit cursor. Its logical certificate derives exact page digests from authoritative retained extraction; separate bounded physical turns read those pages without reparsing source/payload. This representation does not map raw PDF/DOCX offsets into extracted text or confer query authority.

Retained-data audit evidence remains owned by `airk-store::service::collection::integrity::verify`. Only that verifier constructs its opaque physical proof; the existing registry/background owner can persist a bounded dated observation under the same job/lease fence. Serialization produces history, never physical authority. Whole optional Verify, retained declared-data coverage and the later stronger private-consumer profile remain separate contracts. The registry schema-11 row prepares the existing background owner; no additional scheduler or database is introduced and automatic execution is not yet wired.

## P11b retention ownership

The locally accepted P11b implementation keeps the existing crate direction. Core owns the
versioned retained-profile identities and pure review contract. Ingest selects
qualified file-family retention from the actual saved producer identity and
preserves semantic input/provenance before fact filtering; unsupported producers
retain explicit legacy fallback. Kernel and Store retain source/profile cache
identity, configured/applied separation and guarded publication. Native Configure
owns exact reviewed migration admission and the dual-owner compatibility barrier;
CLI dispatches its existing job/receipt flow. Workbench displays and confirms the
full native review. Consumer tests alone do not qualify publication, predecessor
readers, split inheritance or native recovery. Those boundaries now have the
separate scoped native/release and focused Mac evidence in the ledger. Selected
local P14 results are recorded there; broader platform and publication qualification
remain separate. P11b is accepted for unpublished local development.

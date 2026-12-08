# Storage formats and release versions

## Current baseline and independent format identity

The user approved **1.8.16** as the clean-break baseline on 8 November 2026.
Every earlier installation creates fresh AIRK state and rebuilt indexes,
preserving only reviewed source selections and supported preferences. Original
sources remain untouched. The [reset contract](../setup/upgrade-rebuild-fallback.md)
supersedes the older directory/index migration guidance below.

Supported ordinary upgrades require both an approved runtime version/digest and
the supported persisted state-contract identity. Registry, index/publication,
source-policy and transport formats retain their independent validation; an
application version or copied binary cannot relabel old state as compatible.
Use native location/status/diagnostic observations for actual installed paths,
formats and cleanup state. Modern connections use the verified HTTPS endpoint,
not a stable launcher. Implementation and installed qualification of the new
baseline are in progress; public 1.9.0 remains a future qualified release.

The r36 storage-disposal correction is in progress. A private-control retirement
marker binds the complete retained registration roster, exact data-root identity
and inventoried file identities/hashes for bounded crash replay. Metadata
preflight does not create or migrate state. The marker is limited to 512 KiB,
with 1,024 retained registrations and 4,096 entries; retirement processes at most
64 files per root turn and one root per metadata tick. Storage ownership and
strict IPC/control privacy remain distinct checks. This source correction is
not installed-qualified; see the [current release record](../../releases/release-1.8.16.md).

## Historical pre-baseline format naming and migration

The material below records earlier supported naming and directory migration.
It is retained historical context, not permission to reuse pre-1.8.16 indexes or
keep legacy launchers under the current baseline policy.


Storage compatibility has its own identifiers. AIRK release versions such as 1.5.9 describe the executable and extension; they do not name an index format, authorize deletion, or require a new index directory.

| Component | Compatibility identifier | Fresh native default leaf |
| --- | --- | --- |
| Runtime installation | Selected executable version and verified payload digest | `runtime` |
| Index data | `index-v1` — Index format 1 | `data/index-v1` on Windows/macOS; `index-v1` under the Linux data base |
| Service metadata | `service-v1` — Service-state format 1 | `state/service-v1` on Windows/macOS; `service-v1` under the Linux state base |
| Cache | `cache-v1` | `cache/cache-v1` on Windows |
| Log records | Log format 1 | The service state's `logs` directory, or the native macOS Logs base |
| User configuration | No executable version in its location | `settings` under the native configuration base |

The preview channel appends `-preview` to each default leaf and keeps its separate launcher. Agent definitions continue to use the stable, unversioned launcher. `runtime location` and service health report the numeric format identities separately from the runtime version. Management displays the index format in Storage and the service details; diagnostic exports retain both identities.

Format identifiers advance only for an incompatible storage contract. Internal SQLite schema migrations, JSON record schemas and executable versions remain separately checked. Existing format-140 service indexes are **index-v1**; this naming change does not change their bytes or require rebuilding them.

## Existing installations

From 1.6.4, native installation renames a registered historical default index root from `data/service-1.4` to `data/index-v1` (with the corresponding Linux and preview paths). It drains native owners, journals the exact metadata changes, renames the directory without merging an existing destination, updates project bindings and their service references transactionally, and resumes interrupted migration before service startup. Collection ownership retains its original identity input so published revisions, cleanup guards, settings and index bytes remain valid. Custom data roots stay in place. The extension also updates a saved storage preference that exactly names the missing historical default, so later project registration follows the renamed directory; other custom locations and existing roots are preserved. Historical runtime-install and service-state locations retain their saved absolute locations and ownership records. That pathname is a compatibility alias, not a claim that AIRK 1.4 is running. The historical `collections-1.4`, registry and quota filenames are also compatibility filenames, not public format identifiers. A filename alone never establishes whether data is obsolete.

Fresh installations use the version-independent defaults. Existing default index roots migrate during activation; a completed namespace-bound receipt selects the renamed root on later discovery. Migration refuses occupied destinations, redirects and live workers, and never opens source contents. A durable barrier prevents partial migration from being treated as a ready index. Runtime-install and service-state relocation remain separate from this index-root migration. Internal compatibility filenames such as `collections-1.4` remain unchanged.

## Development catalog boundary

The 1.8.8 working build implements the planned 1.9.0 changes. P5 prepares registry
schema 12 in isolated upgrade fixtures. The P6f working candidate activates
qualified authority-1 catalogs through the native installer and exact fresh
managed reservations. Raw legacy registry initialization still uses schema 11;
it does not implicitly activate the catalog. Schema 12 adds independent index/Project/source
identities, memberships, context preferences, grants and upgrade metadata without
changing index-v1, collection filenames or source bytes. A prepared table does
not enable grant or trim enforcement; authority and source-policy contract
versions are checked separately from the executable version.

P9 adds source-policy contract **1** through reviewed permanent-exclusion
admission. The schema-12 extension records the exact admitted policy and job;
`source-policy.json` and the stable `service-owner.json` policy reference survive
incarnation replacement and index retirement. The mutable reference is outside
the original ownership digest. Missing required enforcement metadata refuses;
ordinary retired-backing registration cannot clear it. Older owners/readers and
same-version runtimes without the required capability refuse. This does not
change index-v1 or lexical formats. See
[permanent source exclusions](source-policy.md) for enforcement and cleanup limits.

Policy contract 1 is the highest supported. Index split (decision 85, 6 December
2026) was removed: policy contracts 2 to 4 and their `index_split_*` tables were
written only by an accepted split and are no longer produced. A catalog that
records policy contract 2 or higher, or a split table, is refused with the typed
code `index_catalog_split_retired` (`SplitCatalogRetired`). The marker is read
as a bare integer first, before any schema, shape, migration or record
processing, so no catalog with contract 2 or higher reaches schema processing.
Catalog opens have no separate typed newer-format refusal, so contracts above 4
get the same code. The installer's runtime-contract check classifies the
marker first too: 2 to 4 get `index_catalog_split_retired`, and above 4 keep
that check's existing typed `runtime_state_contract_unsupported`. Nothing is
written, and the service returns the code on every management reply and on
catalog bootstrap, so the CLI, MCP, Admin and VS Code show it unchanged.

An admitted upgrade records an owner fence, exact candidate identity and durable
intent before using SQLite's bounded backup/migration path. Ordinary readers and
service startup refuse that pending state. Only the matching installer resume can
recover its interrupted journal. The internal candidate migration command leaves
the fence in place for imports and readiness; it cannot activate the catalog.
Restoration validates its owned snapshot and is allowed only before accepted new
writes; later recovery requires forward repair. Finish historical default-index
directory relocation before catalog admission: the old generic registry rewriter
refuses schema 12 before moving directories, while completed relocation receipts
remain valid. See the [upgrade plan](../../research/plan-v190.md#upgrade-execution-and-version-line-policy)
and [dated implementation evidence](../../research/implementation-v190.md).

## Cleanup and downgrade policy

Superseded executable payloads and obsolete derived index objects need not be retained for a future downgrade. Older software can rebuild its own compatible index from sources. Cleanup still needs proof that the target belongs to AIRK and is no longer selected or referenced by current work or readers. Source files and saved user settings are separate from rebuildable data.

Within index-v1, the complete current-head reference proof protects retained objects. Cleanup removes unreferenced objects and receipt-bound retired index instances in batches of at most 4,096 files. It continues while deletion makes progress; consecutive failures or passes without progress remain bounded. Current-object cleanup requires no additional database/WAL reservation, so a full quota need not prevent deletion. Open readers and capture leases defer deletion. Paused projects remain paused.

Different-format legacy indexes retain their existing offline ownership and retirement checks. This change does not treat arbitrary old-looking folders as disposable or implement blind cleanup of every historical namespace. Unknown ownership or unsupported metadata is reported and preserved for diagnosis.

## Diagnosing excessive file counts

A targeted offline evidence set is preferable to copying millions of objects: retained logs, service registry with its sidecars, collection ownership/active manifests, selected current database with its sidecars, and counts/bytes by directory. A few representative objects can then be requested from the large directories. A random sample without reference metadata cannot prove that files are unused. Keep the original tree intact until the diagnosis is complete.

Local October 28 investigation: the shipped 1.5.9 runtime indexed the local BigDotNetProject source into an isolated fresh store: 8,122 files, 65,364 chunks and ten publications in roughly 15 minutes. This does not reproduce the other machine's retained state, establish its failure cause, or qualify semantic indexing. The old remote storage tree has not yet been analyzed. See [raw diagnostic access](../../architecture/service/service-logging.md).


## 1.6.4 project removal

Registry schema 10 adds minimal completed-removal history and schedules full cleanup for existing inactive registrations. A removal barrier persists until the collection and its saved settings are deleted. Detailed project metadata is then deleted. Index-v1 and service-v1 locations remain unchanged; earlier native executables reject the newer registry schema. Ordinary obsolete-object cleanup continues to preserve active project settings; explicit project removal deletes them.

## Candidate query projection capability

The unpublished 1.8.0 writer admits `query_projection_version: 4` to the existing current owner header before publishing optional metadata. Ordinary SQLite schema 126, service schema 140 and index-v1 stay unchanged. Compatible legacy and capability-1/2/3 headers remain readable; writers upgrade the owner marker before new projected writes. Missing projections use existing strict evidence. Older readers that reject unknown owner fields refuse the new capability rather than silently ignoring retained page ownership. `StorageFormats.query_projection_records` reports binary support, not selected-publication coverage.

Current file metadata binds indexed-line scalars and optional native fact/relationship pages to the exact retained source, extraction profile and inventory metadata. Verified zero-edge files carry an explicit empty declaration instead of another resource file. Imported pages bind the exact authoritative analysis, manifest and complete source inventory. Global imported ordinals and per-path cursor ranks are separate stored values. Pages retain original fact ordinals and canonical discovery order. Preparation/budget omissions are explicit. Existing reference/replay/cleanup walks retain every declared page; the capability does not enable relaxed ordinary reads.

Projection preparation can use internal current-quota grant record version 2: its stable allocation filename is retained while the exact final transaction scope is atomically rebound. Version-1 grants remain readable. Old deny-unknown-field/version readers refuse these records. Recovery searches only the existing bounded current-grant directory when the final transaction differs from the allocation name. No public index-format or SQLite schema number changes.

Capability 2 also defines an optional version-1 projection summary on root resource references. It declares bounded metadata bytes/object counts for admission, which the reader checks against the authenticated header and actual metadata walk. It is not audit or query authority. Keyed selectors live in immutable bounded resource nodes selected by the existing authenticated component reference. Their data pages, selector nodes, path blocks and rosters share the existing replay/retention owner; no separate database or mutable registry is introduced.

Projection continuation receipt version 2 supports native-edge/import components. Compatible version-1 receipts trigger the required new projection checks while retaining original component dates and start time. The independent ordinary baseline continuation is unchanged. New pending certificates contain bounded hashes/counts and page positions, with no second path cursor; the 16-KiB ceiling remains.

Capability 3 adds optional native contract-2 UTF-8 line indexes under existing file metadata/resources. One bounded record contains per-64-KiB source block newline counts and SHA-256 digests, source/payload/profile identity and exact final-newline/line totals. It adds no per-line array or parallel store. The writer, replay and source/scalar audit derive and compare the complete index; its physical bytes are charged in that same certification pass. It needs no extra leaf continuation. Missing indexes preserve strict fallback. Public selection is not fast-read authority. Compressed current-resource reads enforce the exact declared logical byte bound before decoding.

Capability 4 adds optional retained-text range references under file metadata for document/display chunks. Headers preserve ordered chunk boundaries, line coordinates and exact original locations; 64-KiB raw-text resource pages preserve overlaps and Unicode. Native contract-2 UTF-8 uses its original-source line index instead. Reference summaries admit at most an 8-MiB header and 64-MiB total logical representation, with explicit optional fallback. Accepting publication/replay verifies every declared page; logical audit certification checks expected page digests and complete metadata against the authoritative extraction, while physical pages resume separately.

Projection receipt version 3 adds read-range coverage and a bounded text certificate/page cursor beneath the existing single pending file path. Compatible v1/v2 campaigns recheck required file coverage behind older cursors while retaining original component dates. The unchanged imported component proof/continuation survives a v2 upgrade. Ordinary baseline/recovery receipts and the 16-KiB per-receipt bound remain unchanged; no private fast-read authority is conferred.

Registry schema 11 reserves bounded integrity-maintenance cohort state and stores dated retained-data audit observations in the existing control database. Native and saved readers explicitly recognize 11; earlier binaries capped at 10 refuse it. Existing unknown/missing initialized audit schema is refused before writable migration. Saved reads of older registries report no observation without creating tables. Removal migration preserves a recognized newer schema, unregister disables future audit intent, and complete project removal deletes its row. Index schemas 126/140 and index-v1/service-v1 compatibility identities are unchanged. Automatic audit scheduling uses this existing registry owner; query authority remains a separate nonserializable native capability.

## Candidate audit receipt and native owner policy

Projection receipt 4 adds a path-bound source-stage certificate and full recent-metadata physical coverage. Source/payload stages reuse the single pending path and preserve their actual earlier dates; compatible versions 1/2/3 recheck newly required coverage while retaining compatible prior component evidence. Each receipt keeps its separate 16-KiB ceiling, including exceptional recovery and unchanged ordinary damage history. The fixed Verify API ceiling remains 512 MiB. Production turns normally use 64 MiB; after an actual oversized refusal, a worker with the existing 768-MiB work grant can admit one exceptional 512-MiB turn. Smaller grants retain the smaller allowance and matching blocked-input identity. No source, extraction, resource or global resource limit increases.

The recent component authenticates all stored groups, including expired groups, before selected query materialization may omit them. Its aggregate data bound is 16 MiB plus a 64-KiB manifest, at most 191 map chunks plus the manifest. This indivisible bounded map-metadata pass shares byte admission with the other components; the separate 128-page limit continues to cover projection resource leaves. Reported charged bytes cover admitted retained/projection/recent work, excluding the existing indivisible lexical stream and fixed map observations; they are not a total physical-I/O measurement.

Native session policy 2 seals eligible reads to the live worker, root/selection handles, exact request publication, registry namespace and damage state. Policy-1 sessions remain recognizable only for explicit recovery; saved observations cannot mint query authority. Unsupported native privacy evidence, paused projects and stopped automatic maintenance retain strict reads. Existing attached private requests refuse a subsequently disabled maintenance cohort. Typed authentication failures attempt independent local and control damage records; other uncertain failures leave Active and prevent clean settlement. The required recovery/maintenance profile covers retained inputs, lexical physical integrity, declared projections and recent metadata. Posting completeness, graph/vector and occurrence reads continue their strict checks.

An uncertain read failure without a shared known-damage veto can recover through an explicitly accepted fresh physical Verify in the same worker. Its matching recovery proof retires the failed capability; new admission creates a fresh capability, while old readers remain revoked.

An explicitly accepted Rebuild/Repair that commits a new incarnation can retire a failed in-memory capability and restore strict reads in the same worker. It preserves the failed Active marker, damage records and live veto. Re-enabling private reads after recorded damage requires a fresh worker boundary and explicit physical verification of the replacement; rebuilding does not silently clear integrity state.

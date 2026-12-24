# Collections and current storage

## Retention and removal

A managed folder has its own index. Removing the folder leaves the original sources and derived index in place. Reclaim the derived storage through the separate reviewed [index purge](../setup/service-project-retirement.md#remove-a-folder-or-purge-its-index-in-airk-110). Current published evidence and durable pending work protect referenced objects. This is not a secure-erasure guarantee.

## Moving an index to other storage

AIRK moves the index of one folder by building it again in the new storage. Nothing is copied. The folder keeps its name, sources, groups, exclusions, sharing with AI agents and watching. In AIRK Admin, open the folder and choose **Move index**. The review names the old and the new storage.

After the approval, searches of the folder report that it is still building until the first index is ready in the new storage. AIRK deletes the old index only then. If the build fails, the old files stay, and a retry or a move back needs no copy. Limits that were set only for this folder return to the defaults.

## Earlier collection layouts and retention

**AIRK 1.2 through 1.9.** The following layout, commands and qualification refer to those releases.

For service-managed P9 indexes, [permanent exclusions](source-policy.md) also bind
the stable owner under `collections-1.4`, outside replaceable incarnations. Index
retirement preserves that owner, enforcement capsule and policy receipt while
removing derived incarnations; ordinary re-registration of retired backing
refuses. This retained metadata is separate from ordinary object reclamation and
is not a secure-erasure guarantee. The standalone layout below does not authorize
enabling reviewed service policy through a direct file edit.

A collection binds a canonical owner root and explicit source aliases to one independent current index. See the [1.2 runtime contract](../../archives/architecture/current-index-runtime.md) for exact bounds, recovery and token semantics.

## Identity and isolation

The layout is `<data-dir>/collections-1.2/<id>`. Collection identifiers remain stable lowercase local names; tools cannot switch their launch-time root or collection. Old `<data-dir>/collections/` state is left untouched. Per-collection settings start fresh in 1.2.

## Published components

`current-owner.json` bounds ownership and capacity; `current.sqlite3` stores the authenticated map, graph records/proofs, head and transaction journal. The head selects `lexical-<sequence>`. Content-addressed objects hold exact source/extraction bytes, owned model assets and embedding packs. Authenticated current metadata/resources retain file identities, analysis and cache ownership. No generation inventory or old receipt is a production read authority.

## Retrieval and memory

Requests hold one shared gate through candidate selection and evidence rendering. Exact source reads decode only the selected retained artifact. Fact/relationship postings and graph records are authenticated with bounded reads; cursors bind the current token and filters. Scan preparation uses a bounded compact projection, not a persisted historical snapshot. FTS5 integrity verification and ownership scans still have corpus-dependent work.

## Multiple agents sharing one collection

Use the same source root, data directory and collection for all agents. Writers serialize; active requests can defer publication. Applying returns busy/unavailable until completion or recovery. Idle connections do not pin old evidence. Reissue expired exact-token/cursor requests against the current head after checking the reported state.

### Earlier retention and removal

Only current evidence and durable pending work own retained objects. Publication attempts bounded cleanup; a `maintain` job (`airk service requests prepare --service-project <binding> --kind maintain`, then `airk service requests retry <nonce>`) repeats it and reports removed files/bytes and pending work. Historical retention, generation pruning, checkpoints and rollback are unsupported. Removal acquires writer, lifecycle, usage and current-request exclusion and deletes only the selected managed collection. Sources remain untouched.

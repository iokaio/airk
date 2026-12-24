# An AIRK Remote Server

This file proposes a server that keeps AIRK indexes for a team's git repositories and branches, serves them to each developer's local AIRK, and offers a web interface for management, search and AI chat. It is proposed for after the 1.9 release. None of it is done for 1.9, and the owner must approve it before any work starts.

The file separates two kinds of statement:

- **Observed:** from the repository at commit `d09549c3e` on `onnx/integrate`, with the owning document named. Nothing was built, run or measured for this proposal.
- **Proposed:** everything else. Names of routes, schemas, crates, fields and commands are illustrative until a contract fixes them. Every size, latency and cost figure is an estimate to be replaced by measurement.

## Summary

- **Problem.** AIRK indexes what is on one person's machine, for that person. A team has no shared index of the branches everyone depends on, a developer cannot search a repository they have not cloned, and people who do not run AIRK cannot use its evidence at all.
- **Proposal.** A Rust server that tracks designated branches of any number of repositories, indexes each with the existing kernel, and serves read-only evidence three ways: to the local AIRK service as remote members of a combined read, to a browser for search, and to a chat that calls a model through a provider API with a small set of read-only retrieval tools.
- **Main recommendation.** Build one server process with three internal roles (sync and index, query, control), keep the retrieval engine AIRK already has, and put only the control data (users, grants, jobs, audit, conversations) in Postgres. Split the process and change the engine only when measurements name the limit that was reached.
- **Limits.** Every user is read-only. Search and chat cannot change an index or a repository. Management is a separate admin role. The server starts no agent CLI and writes to no repository.
- **First step.** No product code: record the rule changes this needs, and measure index size, indexing time and query load for branch indexes on the three evaluation repositories.

## Goals and scope

### Goals

1. Keep indexes current for any number of repositories and any number of designated branches in each, as branches move.
2. Let a local AIRK service use a remote branch index beside, or instead of, its own indexes, with origin, freshness and coverage stated for every member.
3. Give people a browser interface for search and for chat about indexed content, and give admins one for repositories, branches, schedules, health, users and access.
4. Authenticate with Microsoft Entra ID, with username and password, or with both.
5. Keep the properties the local product already has: sources are read-only, indexes are derived and rebuildable, results carry provenance, and truncation and gaps are disclosed.

### Out of scope

- **Writing through search or chat.** No tool edits a file, opens a pull request, comments on a forge, changes an index or changes a setting.
- **Agent CLIs.** The chat calls a model API. It launches no Claude Code, Codex or other agent, and it has no shell, file-write or network-fetch tool.
- **Hosting git.** The server mirrors repositories to index them. It is not a forge and serves no clone.
- **Hosting several organizations in one deployment.** One deployment serves one organization. See [Tenant isolation](#tenant-isolation).
- **Workbench records.** Trails, saved decisions and change reports stay local. The server holds none.
- **Replacing the local service.** Indexing a developer's working tree, with its uncommitted edits, stays local.

### Decisions this proposal needs before any work

Each of these is the owner's, under `AGENTS.md`. None is assumed.

| Rule today | What the server would need |
| --- | --- |
| "Do not add unapproved cloud providers, external databases or agent orchestration." | Approval of Postgres for control data, and of a model provider API for chat |
| "AIRK runs no planning loop, starts no agent on its own and routes no model." | A recorded exception, like the 1 December 2026 one for Workbench: a chat turn a signed-in person starts may run a bounded retrieve-and-answer loop against one configured model |
| A new crate needs approval | At least one: the server executable. See [Where the code would live](#where-the-code-would-live) |
| Wire shapes and persisted formats need a recorded contract decision | The remote read shapes, the remote index entry in the local catalog, and any shared cache or snapshot format |
| The service is loopback-only, and "AIRK itself sends nothing to a cloud service" ([trust and scope](../../ai/trust-and-scope.md)) | A second trust model, for the server only. A local service that attaches a remote server makes outbound calls to it |

## What exists today

**Observed.** These are the parts the server would reuse, and the assumptions it would have to replace.

| Area | Today | Source | For the server |
| --- | --- | --- | --- |
| Process model | One resident `airksvc` per user and installation. No database server, no model sidecar. | [Architecture guide, section 2](../../architecture/airk-architecture.md#2-processes-and-protocol-planes) | Unchanged locally. The server is a separate product with its own executable. |
| Trust | Loopback only, plain HTTP, same-account peer check, Host and Origin checks. `/mcp` takes no token: any local process running as the user can read every index. | [Trust and scope](../../ai/trust-and-scope.md), decisions 20 and 25 | Cannot be reused. The server needs TLS, authentication and per-repository authorization on every read. |
| Engine crates | `airk-kernel` depends on `airk-core`, `airk-ingest`, `airk-retrieval` and `airk-store`. `airk-mcp` (the canonical read handlers) depends only on `airk-core` and `airk-kernel`. | [Direct production dependencies](../../architecture/airk-architecture.md#direct-production-dependencies) | Reusable as they are. A server can link the kernel and the canonical handlers without the service crates. |
| Combined composition | `airk-frontend` owns it, and depends on 13 AIRK crates, the installer and supervisor among them. | Same table | The local federation adapter belongs here. The server should not link this crate until its edges are narrowed ([architecture.md](../architecture.md), steps 7 and 8). |
| Index store | `airk-index/1`: one `index.sqlite3` (WAL, one transaction per batch, contentless FTS5) and one `vectors-<generation>.f32` file. A reader is a snapshot. One writer, locked by the caller. Crash-safe and checksummed, not tamper-evident. | [Store index contract](../../../crates/airk-store/src/index/CONTRACT.md) | One such index per tracked branch needs no new format. |
| Vector search | Exact: one dot product per row over unit-length 384-dimension vectors. Each index is sized for about a million vectors held in memory, and larger sources use index sets. | Same contract; [performance plan](../../indexing/performance-plan.md), decision D4 | Memory is rows × 1,536 bytes for each open index. The server has many indexes open. |
| Embedding | MiniLM-L6-v2 on Candle, CPU only, FP16 on disk widened to FP32 at load, 256-token inputs. Admission reserves 384 MiB for the first inference lane and 96 MiB for each further lane. | [MiniLM catalog contract](../../../crates/airk-retrieval/src/model_catalog/CONTRACT.md), decision 86 | Initial indexing of many branches is bounded by CPU inference unless work is shared. |
| Embedding reuse | Vectors are reused only for identical prepared input under the same pipeline digest. The cache packs are local to one collection, with at most 64 packs and 65,536 live references. | [Embedding cache packs](../../archives/product/indexing/embedding-cache-packs.md) | The reuse rule is the right one for sharing between branches. Its scope and bounds are not. |
| Scoring | The gte reranker reorders at most the top 10 results within 6 seconds, or 12 seconds when a pair is long, in one lane. | [Embedded models](../../archives/product/indexing/embedded-models.md), decision 86 | A single lane serves one person well. It is the first bottleneck with many. |
| Combined reads | `airk.combined-read/1`: up to 32 unique indexes, each member's complete native result retained, a publication for each member, equal-weight rank fusion, `member_availability` of `report` or `require`, one original deadline. | [Combined reads](../../product/interfaces/combined-reads.md), decision 89 | This is the model for mixing local and remote indexes. A remote index is another member. |
| Agent tools | Six public MCP tools: `find_code`, `related_code`, `airk_help`, `trail_query`, `read_work`, `read_document`. The native catalogue keeps `airk_search` and the other reads for the CLI, Admin and Workbench. | [`tool_names.rs`](../../../crates/airk-core/src/tool_names.rs), [agent tool contract](../../../crates/airk-core/src/agent_assist/CONTRACT.md) | The chat tools start from these and differ where the setting differs. |
| Live confirmation | `find_code`, `related_code` and `read_document` compare the saved file in the source root with the indexed bytes before they return a location or text. | Agent tool contract, decisions A9, A10 and 64 | Needs a different meaning on a server. See [Verification against a commit](#verification-against-a-commit). |
| Contracts | One Rust owner for each shared shape. TypeScript is generated by `packages/contracts-gen`. | `AGENTS.md`; [how it works](../../ai/how-it-works.md) | The remote shapes follow the same rule. |
| Container | A `Dockerfile` and `compose.yaml` that build from a checkout. No published image, and stale documentation. | [deployment.md](../deployment.md) | The server needs the published, signed image that proposal leaves as an open decision. |

## Use cases and personas

| Persona | What they do | What they need from the server |
| --- | --- | --- |
| **Developer, through local AIRK** | Works on a feature branch. Their agent asks AIRK about code. They want `main` of this repository and of the three services it calls, which they have not cloned. | Remote branch indexes in their local scope, combined with the local index of the working tree. Clear labels for which evidence is local and which is remote, and at which commit. Useful behaviour on a train. |
| **Team member, in the browser** | A reviewer, tester, architect, technical writer or support engineer who does not run AIRK or an agent. Asks "where is the retry budget enforced?" or "what changed the invoice rounding?" | Search with permalinks to the forge, and a chat that answers with citations. Access only to the repositories they are granted. |
| **Admin** | Registers repositories and credentials, designates branches, sets schedules, grants access, watches health and spend. | A management interface and API that no reader can reach. An audit trail. Backups and upgrades that are routine. |
| **Automation** | A CI job asks which tests relate to changed files. A review bot looks up callers. A forge webhook reports a push. | Non-interactive credentials with read scope only. Typed, bounded responses. Webhook intake that cannot be forged into bad state. |
| **Coding agent, directly** | An agent on a machine with no local AIRK, for example a cloud agent, connects to the server's MCP endpoint. | The same read-only tools as the chat, with a token. A later phase. |

One case shapes the design more than the others: the developer's local index and the remote index of `main` cover mostly the same files. [Combined reads across local and remote](#combined-reads-across-local-and-remote) deals with it.

## Architecture options

### What every option shares

**Vocabulary.**

- A **repository** is one registered git remote.
- A **tracked branch** is a ref an admin designated, by name (`main`) or by pattern (`release/*`).
- A **branch index** is the AIRK index of one tracked branch: an ordinary index with one source root.
- A **publication** is, as today, one observed indexed revision. On the server it also records the commit it was built from, so every citation can name repository, ref, commit, path and blob.

**Data flow from fetch to published index.** The same seven steps apply in every option. The options differ in which process does each step and where the results are kept.

1. **Learn that a branch moved.** A poll (`git ls-remote`) or a webhook. See [Branch tracking](#branch-tracking).
2. **Fetch** into one bare mirror for the repository, with a read-only credential.
3. **Diff** the last indexed commit against the new head, as a tree diff. It works across force-pushes because it does not depend on ancestry.
4. **Materialize** the changed files for the indexer. See [Giving the indexer the files](#giving-the-indexer-the-files).
5. **Index** with the existing ingest and kernel path: extract, chunk, record facts, embed. The changed paths are passed as hints, which the kernel already accepts ([indexing contract](../../../crates/airk-kernel/src/current/indexing/CONTRACT.md)).
6. **Publish.** The store commits the batch. Readers holding the previous snapshot are unaffected. The publication is labelled with the new commit only when the whole diff has been applied.
7. **Record** the branch's indexed commit, the observed head and the time in the catalog, and emit an audit and a metric event.

A publication that mixes two commits must never be labelled with one. Today an unhinted scan publishes progressively, starting at 32 files. The server applies a commit-to-commit diff as one batch where it fits the batch limits. Where it does not, the index reports `updating` with both commits until the last batch lands. Vectors may still trail the text, and that is reported as partial semantic readiness, as it is today.

### Giving the indexer the files

| Way | How | For | Against |
| --- | --- | --- | --- |
| **Checkout for each branch** | One `git worktree` for each tracked branch, registered as the index's source root | No change to ingest. Change detection by size and modification time works after a checkout. | Disk: one working tree for each branch. The files under an index change while readers hold the old snapshot. |
| **Git object source** | A new ingest source that reads trees and blobs from the bare mirror at a named commit | No working trees. Blob identities come free. The source for a publication is immutable. | New ingest code and a contract for a second source kind. Path, alias and ignore policy must be re-proved for it. |

Recommendation: checkouts first, the object source in a later phase. The next subsection gives the reason the object source is worth building.

### Verification against a commit

The canonical read handlers verify against the saved file in the source root. With a checkout for each branch, the sync step moves that file to the new commit while readers still hold the old publication. A read in that window would report `changed`, drop the location, or return `stale`, although nothing is wrong.

On a server the right proof is different: the indexed bytes are the content of a blob at a commit, and that never changes. The proposal is:

- Server reads run with saved-source verification off and return the commit and blob identity instead. Search already has an Off mode. `find_code` and `related_code` have the `tools.liveCheck` setting. `read_document` requires guarded verification today, so a commit-pinned mode for it is a contract decision.
- The store's own check stays: stored payloads carry their SHA-256 and are checked when read.
- With the git object source, verification can be turned back on against the immutable blob, and the window disappears.

### Option A: one server process

One executable holds every role. This is the shape of `airksvc` today, with a network front and git in place of a source watcher.

```text
            forge webhooks ─┐          browsers, local AIRK, CI
                            v                    v
 ┌──────────────────────────────────────────────────────────────┐
 │ airk-server (one process)                                    │
 │  sync: scheduler, git fetch, diff     control: users, grants,│
 │  index: kernel writers, MiniLM lanes           jobs, audit   │
 │  query: canonical reads, scoring, chat loop, web assets      │
 └───────┬──────────────────────┬───────────────────────┬───────┘
         v                      v                       v
   git mirrors and        branch indexes          control database
   checkouts (disk)       (airk-index/1, disk)
```

- **Storage.** One volume: `repos/<repository>/mirror.git`, `repos/<repository>/trees/<branch>/`, `indexes/<index-id>/` and, once work is shared between branches, a derived cache for each repository.
- **Failure and recovery.** A crash loses in-flight jobs only. The store guarantees that a reader sees the previous publication or the whole batch. On restart the scheduler compares every tracked branch's observed head with its indexed commit and queues the difference. A lost volume is rebuilt from the forge, at the cost of full indexing time.
- **Limits.** One node. Indexing and queries share CPU, so admission must keep a bulk reindex from starving search, as the local service already separates control and evidence lanes. No high availability beyond a fast restart.

### Option B: indexer pool and query service

The roles become separate deployments around a shared catalog.

```text
 webhooks, polls ─> control service ──> job queue (Postgres)
                     (API, auth, UI)          │
                                              v
                              indexer workers (N, hold git credentials)
                                  │ fetch, index, publish snapshot
                                  v
                    snapshot store (object storage or shared volume)
                                  │ pull on publication
                                  v
 browsers, local AIRK ─> query replicas (M, read-only, no git credentials)
```

- **Storage.** Each publication is an immutable snapshot: the index files and a manifest with their digests, the commit, and the engine and pipeline identity. Query replicas keep a local cache of the snapshots they serve.
- **Data flow.** A worker claims a job, fetches, indexes on local disk against the previous snapshot, uploads the new snapshot and marks the publication. Query replicas learn of it from the catalog and switch when their copy is complete.
- **Failure and recovery.** A dead worker's job is claimed by another after its lease expires. A dead query replica is replaced and refills its cache. The catalog is the only state that needs backup.
- **Costs.** Snapshot transfer for every publication, unless snapshots are layered. A lag between publishing and serving. More moving parts to operate and to secure. The gain is that the internet-facing replicas hold no git credential and no write path.

### Option C: an `airksvc` for each repository, behind a gateway

Run the existing service unchanged, one container for each repository, with each tracked branch a checkout indexed as one index. A new gateway authenticates, authorizes and routes.

- **For.** The least new engine code. Each repository is isolated in its own process and volume.
- **Against.**
  - `airksvc` answers only loopback, with an exact `Host` and a same-account peer check ([local HTTP API](../../product/interfaces/local-http-api.md)). The gateway would have to run inside each container, or drive the `airk` command line, as the current container documentation does.
  - Every container loads its own MiniLM and scorer: at least 384 MiB of model reservation for each repository before any index.
  - The service is built to watch saved files for one user. Branch tracking, schedules and forge credentials would live in the gateway and reach the service indirectly.
  - Search across repositories becomes a fan-out over processes.
  - Every local-trust assumption in the service would have to be re-examined for a networked setting it was not written for.
- **Use.** A spike at most: it would show quickly how the kernel behaves on checkouts that git moves.

### Option D: no server, snapshots built in CI

A CI job on each push runs AIRK on the checkout and publishes the index as a signed artifact. A local AIRK downloads it.

- **For.** No server to operate. The forge's own permissions govern who can download. It would establish the snapshot format that option B and local download both need.
- **Against.** No web interface, no chat and no query without a local AIRK. CI pays for embedding on every push unless it restores a cache. Freshness is a download.
- **Use.** Not a substitute, but its artifact is the right publication unit for the later snapshot phase.

### Comparison

| | A: one process | B: pool and query service | C: `airksvc` behind a gateway | D: CI snapshots |
| --- | --- | --- | --- | --- |
| New engine code | Little: git source, scheduler | The same, plus snapshot publication and distribution | Least | Least |
| New service code | Auth, API, UI, chat | The same, in three deployments | Gateway, plus workarounds for local trust | Download client only |
| Scale of reads | One node | Replicas | One process for each repository | Local machines |
| Scale of indexing | Shares the node | Worker pool | One process for each repository | CI runners |
| Model memory | Loaded once | Once in each worker and replica | Once for each repository | In CI |
| Credentials exposed to the network-facing part | Git and provider keys in the same process | None in query replicas | Depends on the gateway | None |
| Operating burden | Lowest of the server options | Highest | High: many processes | None |
| Web search and chat | Yes | Yes | Yes, through the gateway | No |
| Path to the next option | Becomes B by moving roles out | — | Throw away | Feeds B's snapshot format |

### Branch tracking

| Method | How | Trade-off |
| --- | --- | --- |
| **Polling** | `git ls-remote` for each repository on a schedule. One request returns every ref. Fetch only when a tracked ref changed. | Simple, works with any git host and behind a firewall. Latency is the interval. Cost grows with the repository count, not the branch count. |
| **Webhooks** | The forge posts a push event. The server verifies its HMAC signature and queues a sync. | Seconds of latency. Needs inbound reachability and setup for each forge. Events can be lost or forged. |
| **Both (recommended)** | A webhook is only a hint to poll now. The poll is the truth, and it also runs on a slow schedule. | A lost webhook costs latency, never correctness. A forged one costs one `ls-remote`. |

Further rules:

- **Designation.** Exact names and patterns for each repository, with a cap on tracked branches that an admin sets. A pattern such as `release/*` picks up new branches without an edit.
- **Coalescing.** If a branch moves five times during one indexing run, the next run indexes only the latest head. "Incremental per commit" means from the last indexed commit to the current head, not one run for each commit.
- **Order.** The default branch first, then by how far behind each branch is. A bulk reindex never blocks a small update of `main`.
- **Deleted and stale branches.** A branch that disappears from the remote is retired after a grace period. A tracked branch with no reads for a set time can be suspended and indexed again on demand.
- **Short-lived branches.** Pull request branches are not tracked by default. Indexing one on request, with an expiry, is a later option.

### Sharing work between branches

Branches of one repository are mostly the same files. Three levels of sharing, in order of cost to build:

| Level | What is shared | Change needed | Effect |
| --- | --- | --- | --- |
| 1. Git objects | One bare mirror, a checkout for each branch | None. Git does it. | Fetch and disk for history are paid once. |
| 2. Derived work | Extraction and embedding results, keyed by content hash and pipeline digest, in a cache for the whole repository | A cache owner above the collection, with larger bounds than today's packs. A persisted-format decision. | A new branch cut from `main` re-embeds almost nothing. Indexing it costs reads and writes, not inference. |
| 3. Storage | A full index for the default branch and, for each other branch, an overlay holding only the files that differ, with a mask over the base | A new composition in the kernel, close to a combined read with a path mask. A contract decision, and care with ranking statistics. | Disk and memory for a branch are proportional to its difference from the base. |

Recommendation: level 1 at the start, level 2 as soon as measurement confirms that inference dominates indexing time, level 3 only if branch count makes disk or memory the limit. Level 2 must stay inside one repository. A cache keyed by content alone and shared between repositories would let a reader of one repository learn, from timing, whether another holds the same file.

### Where the code would live

| Part | Owner | Notes |
| --- | --- | --- |
| Server executable and composition | A new crate, for example `airk-server` | Links `airk-core`, `airk-kernel`, `airk-mcp`, `airk-ingest`, `airk-store`, `airk-retrieval`. It must not link `airk-service`, `airk-https` or `airk-ipc`, whose admission is local by design. |
| Git mirror, fetch, diff, scheduler | Modules inside the server crate first | Extracted only once free of cycles, as `AGENTS.md` asks. |
| Authentication, authorization, audit, quotas | Modules inside the server crate | One admission function for every read surface. |
| Remote read shapes and the remote index identity | `airk-core` | One Rust owner. TypeScript generated. |
| Remote member adapter for combined reads | `airk-frontend`, in the local service | The only local-service code that calls the server. |
| Web interface | A package beside `packages/admin`, built on `packages/ui` | Consumes generated types only. |

### Recommended architecture

Build option A, with the three roles as separate modules that share nothing but the catalog and the index files, so that moving sync and index into workers later is a deployment change and not a rewrite. Keep each branch as an ordinary `airk-index/1` index. Adopt option D's signed snapshot as the publication unit when snapshots are built. Do not build option C.

Move to option B when a measurement shows one of these: indexing load degrades query latency despite admission lanes, one node's memory cannot hold the open indexes, or the organization requires that the network-facing process hold no git credential.

## Retrieval engines

### Two separate choices

"Postgres semantic indexing instead of MiniLM" joins two choices that can be made separately:

1. **Where the index is stored and searched.** The embedded store AIRK has, Postgres with pgvector and full-text search, or another engine.
2. **Which model turns text into vectors.** pgvector stores and searches vectors. It does not produce them. Vectors in Postgres still come from MiniLM or from another model. Postgres full-text search alone, with no model, is lexical search only.

The comparisons below take the two choices in turn.

### Where the index is stored and searched

| Option | What it is | Quality | Concurrency and scaling | Operating cost and backups | Fit with the kernel and stores |
| --- | --- | --- | --- | --- | --- |
| **1. Embedded store (today)** | For each branch index, SQLite FTS5 and a flat vector file searched exactly. Fusion and scoring in the kernel. | Identical to the local product. Exact vector search has no recall loss. Lexical terms are ANDed and ranked by BM25. | Snapshot readers, one writer for each index. Reads scale with cores. A query costs one scan for each index in scope, and combined reads cap at 32 indexes. | No database to run for retrieval. Indexes are derived, so a backup is optional and a rebuild is always possible. | No change. Snapshots stay readable by a local AIRK. Each branch is its own file set, so authorization is a decision about which files to open. |
| **2. Postgres: pgvector and full-text search** | Chunks, `tsvector` columns and `vector(384)` columns in tables. GIN and HNSW indexes. | A second ranking. Built-in `ts_rank` is not BM25, and tokenization differs from AIRK's normalized terms. HNSW is approximate, and a filter for one branch can underfill results unless iterative scans are used. | MVCC, many writers, read replicas. One SQL query can span every repository. HNSW wants its index in memory and is slow to build. | One system to back up, with point-in-time recovery and managed offerings. Sized for vectors, it is the largest cost in the deployment. | A second retrieval implementation beside the kernel. It breaks the rule of one canonical read implementation unless the kernel itself is ported. Snapshots are no longer downloadable. Authorization becomes row filters, where one mistake leaks across repositories. |
| **3. Hybrid (recommended)** | Option 1 for retrieval. Postgres for control data only: users, grants, sessions, tokens, jobs, audit, conversations, usage. | As option 1. | Retrieval as option 1. Control data gets transactions and many writers, which a job queue and an audit log need. | A small Postgres, backed up routinely. Indexes rebuildable. | The kernel is untouched. Postgres holds nothing the kernel reads. |
| **4. A dedicated vector database** | For example Qdrant (a Rust server with filtered HNSW and sparse vectors) or LanceDB (an embedded Rust library with versioned tables on object storage) | Approximate search with good filtering. Lexical search differs again from FTS5. | Built for large vector counts and many readers. | Another system to run, or another file format to own. | The same parity cost as option 2, with less of Postgres's operational benefit. LanceDB's versioned tables are close to the snapshot idea and worth a spike if option 1's files prove awkward to distribute. |
| **5. A search engine** | Tantivy (an embedded Rust library, BM25, immutable segments), or a cluster such as OpenSearch. A trigram index in the style of Zoekt for substring and regular-expression search. | Tantivy would match or exceed FTS5 for lexical ranking. A trigram index adds what browser users expect from code search and AIRK lacks: substrings and regular expressions. | Segments are immutable, which suits snapshots. A cluster scales furthest and costs most. | A library adds no service. A cluster adds a large one. | Tantivy would replace FTS5 inside the store: a persisted-format change, but still one implementation. |
| **6. A vector graph inside the store** | An approximate index (HNSW or DiskANN) over the existing vector file | Approximate. Recall must be measured against the exact scan, which stays available as the oracle. | Sublinear queries on very large indexes. | None added. | Decision D4 already allows it "only if measurement shows the need". The mutable DiskANN code is still in `airk-retrieval`. |

### Which model makes the vectors

| Option | Quality | Cost and scaling | Privacy | Fit |
| --- | --- | --- | --- | --- |
| **MiniLM-L6-v2 on Candle, CPU (today)** | A small general sentence model with a 256-token window. Not trained on code. Known and unchanged. | No added cost. Bulk indexing is limited by CPU, which sharing between branches reduces. | Nothing leaves the server. | Vectors match the local product bit for bit, so a local AIRK can read a server snapshot and reuse a server cache. The query can be embedded on either side. |
| **A larger local model on a GPU** | Possibly better, most of all with a code-trained model. Unmeasured here. | GPU nodes for indexing, and for queries unless they are embedded on CPU. | Nothing leaves. | A new pipeline digest. Snapshots are no longer usable for vector search by a local AIRK without the same model. The local product is CPU-only by decision 86. |
| **A hosted embedding API** | Often strong. | A charge for every token indexed, rate limits during bulk work. | Source text goes to a third party for every indexed file. | Weights cannot be pinned by fingerprint, so a provider's silent change is undetectable. No offline or air-gapped use. |
| **No vectors** | Lexical search and code facts only. | Lowest. | Nothing leaves. | Already supported: a collection can opt out of vectors. |

### Scoring

The reranker is a different question from retrieval: it reorders a short list. One lane, on CPU, with a budget of seconds, does not serve many people at once. The choices are several lanes sized to the CPU, a GPU, scoring only on request, or leaving the judgement to the chat model, which reads the top results anyway.

Recommendation: scoring off for ordinary browser search and on for an explicit "refine" action and for chat tool calls, behind its own admission lane, reporting how many results were scored as it does today.

### Recommendation, and when to switch

Keep the embedded store and MiniLM, and use Postgres for control data only (option 3). The reasons, in order of weight:

1. **One retrieval implementation.** A local index and a remote index return the same kind of result because the same kernel produced both. That is what makes a combined read across them honest, and what `AGENTS.md` requires of read surfaces.
2. **Snapshots stay portable.** The same files serve the server, a query replica and a developer's laptop.
3. **Isolation by construction.** A read opens only the indexes its caller may read.
4. **No evidence yet that it is not enough.** Nothing has been measured at server scale. The repository's own rule is to spike before adopting a store or a model ([ideas.md](../ideas.md), idea 11).

Switch on evidence:

| Trigger, measured | Change |
| --- | --- |
| An index exceeds about a million vectors, or its vector scan exceeds its share of the query budget | Add an approximate vector index inside the store (option 6) |
| People need substring or regular-expression search | Add a trigram index (option 5) |
| Searching hundreds of repositories in one query becomes a primary use, and fan-out over indexes cannot meet it | Evaluate a single shared engine (options 2, 4 or 5) for that one surface, as a labelled, separate read |
| Query nodes must run with no local disk | Evaluate options 2 or 4 |
| A frozen evaluation on the three evaluation repositories shows a material quality gain | Change the embedding model, accepting a full rebuild and the loss of snapshot compatibility with older local versions |

## APIs

### Style and versioning

| Choice | For | Against |
| --- | --- | --- |
| **REST with JSON, and server-sent events for streams (recommended)** | The browser, `curl` and CI use it directly. It matches the local `/api/v1/tools/{name}` route and the MCP transport. JSON Schema from the Rust types feeds the existing TypeScript generation. | Streaming and cancellation need care. |
| gRPC | Deadlines, streaming and generated clients are built in. | A second schema language and toolchain beside the Rust-owned JSON contracts. Browsers need a proxy. |
| MCP only | One protocol for agents. | Not a management or browser API. |

- **Version in the path** (`/api/v1`), and a schema name in every body (`airk.remote.search/1`), as local results carry today. Additive changes keep the version. A breaking change adds a new schema name and, when routes change, a new path.
- **Capabilities.** `GET /api/v1/capabilities` returns the server version, the schema names it speaks, the index format, the vector engine and embedding pipeline identities, and its limits. A local service refuses an incompatible server with a named reason.
- **Errors.** Admission and transport failures use HTTP statuses with a typed body, as `airk.local-api-error/1` does. A read that ran returns 200 with its typed outcome. "Nothing found" is an answer, not an error.

### Public surface

| Route | Purpose | Who |
| --- | --- | --- |
| `GET /api/v1/capabilities` | Versions, schemas, engine identity, limits | Any signed-in caller |
| `GET /api/v1/repositories`, `GET /api/v1/repositories/{id}/branches` | What the caller may read, with each branch's indexed commit, observed head and state | Reader |
| `POST /api/v1/search` | Search over a stated scope | Reader |
| `POST /api/v1/tools/{name}` | A canonical read tool by name, with the same argument object as the local route plus a required scope | Reader |
| `GET /api/v1/files` | A bounded range of one indexed file at the indexed commit | Reader |
| `POST /api/v1/conversations`, `POST /api/v1/conversations/{id}/turns` | Chat. A turn streams events. | Reader |
| `GET /api/v1/federation/…`, `POST /api/v1/federation/read` | The local AIRK service | Reader, by token |
| `POST /mcp` | Streamable HTTP MCP for agents with no local AIRK. A later phase. | Reader, by token |
| `/api/v1/admin/…` | Repositories, branches, jobs, users, grants, providers, audit | Admin |
| `/auth/…` | Sign-in, OIDC callback, sign-out | — |
| `POST /hooks/{forge}/{id}` | Forge webhooks | Verified signature |
| `GET /healthz`, `GET /readyz`, `GET /metrics` | Operations | Internal network |

Every read route passes through one admission function that resolves the caller, the scope and the grants. No route reads an index any other way.

### Search

```http
POST /api/v1/search
Authorization: Bearer <token>
Content-Type: application/json

{
  "query": "retry budget",
  "scope": {"branches": [{"repository": "acme/payments", "ref": "main"}]},
  "mode": "hybrid",
  "path_prefix": "src/",
  "limit": 5,
  "max_bytes": 8192
}
```

```json
{
  "schema": "airk.remote.search/1",
  "members": [
    {
      "repository": "acme/payments",
      "ref": "refs/heads/main",
      "commit": "9c1e5d2a…",
      "publication": "airk-r1:…",
      "indexed_at": "2027-02-03T10:14:07Z",
      "head_observed": {"commit": "9c1e5d2a…", "at": "2027-02-03T10:20:00Z"},
      "state": "current",
      "coverage": {"files_indexed": 4123, "files_eligible": 4123, "semantic": "complete"},
      "outcome": "found"
    }
  ],
  "hits": [
    {
      "member": 0,
      "path": "src/retry/budget.rs",
      "lines": [41, 67],
      "blob": "3b18e5…",
      "content_sha256": "…",
      "text": "…",
      "rank": {"fused": 1, "lexical": 2, "vector": 1},
      "permalink": "https://forge.example/acme/payments/blob/9c1e5d2a…/src/retry/budget.rs#L41-L67"
    }
  ],
  "truncated": false,
  "limit_reached": null,
  "continuation": null
}
```

### Pagination and continuation

- **Opaque cursors,** as in local [discovery](../../archives/product/interfaces/discovery.md): a cursor binds the member publications, the filters and the representation. Changing any of them returns a typed error.
- **A cursor is a consistency selector, not an authorization token.** Every page is admitted again under the caller's current grants.
- **A moved branch expires its cursors.** The store keeps only the current publication, so a continuation across a new publication returns `publication_expired` with the new commit, and the caller restarts. Keeping earlier publications for a grace period would need retained snapshots, which arrive with the snapshot phase.
- **No silent cuts.** `truncated`, `limit_reached` and, where it applies, `required_record_bytes` are always present, as today.

### Citations and provenance

Every returned location carries enough for a person or a program to check it without trusting the server:

| Field | Meaning |
| --- | --- |
| `repository`, `ref` | Which repository and tracked branch |
| `commit` | The full commit the publication was built from |
| `path`, `lines` or a native location | The original location: line range, page, sheet and cell, or slide, as local results have |
| `blob`, `content_sha256` | The git blob identity and the hash of the indexed bytes |
| `publication` | The index publication token |
| `permalink` | A link to that path at that commit on the forge, built from a template the admin sets for each repository |

Every member carries its state (see [Freshness and coverage](#freshness-and-coverage)), its coverage and its outcome, so a result with one member unavailable never looks complete.

### The federation API

The federation API serves **member reads**. The server runs one canonical operation against one branch index and returns the canonical native result unchanged, inside an envelope that adds the git identity. The local service composes members exactly as it composes local ones.

```http
GET /api/v1/federation/indexes
Authorization: Bearer airk_pat_…
If-None-Match: "c41f…"
```

```json
{
  "schema": "airk.remote.index-list/1",
  "server": {"id": "srv_2c91", "name": "team-airk"},
  "indexes": [
    {
      "index": "ix_7f3a_main",
      "repository": "acme/payments",
      "ref": "refs/heads/main",
      "commit": "9c1e5d2a…",
      "publication": "airk-r1:…",
      "state": "current",
      "index_format": "airk-index/1",
      "embedding_pipeline": "…digest…",
      "snapshot": {"available": true, "bytes": 412336128}
    }
  ]
}
```

```http
POST /api/v1/federation/read
Authorization: Bearer airk_pat_…
X-Request-Id: 6f0c…

{
  "index": "ix_7f3a_main",
  "publication": "current",
  "operation": "search",
  "arguments": {"query": "retry budget", "mode": "hybrid", "limit": 5, "max_bytes": 8192},
  "deadline_ms": 4000
}
```

```json
{
  "schema": "airk.remote.member-read/1",
  "index": "ix_7f3a_main",
  "git": {"repository": "acme/payments", "ref": "refs/heads/main", "commit": "9c1e5d2a…"},
  "state": "current",
  "head_observed": {"commit": "9c1e5d2a…", "at": "2027-02-03T10:20:00Z"},
  "publication": "airk-r1:…",
  "result": {"…": "the canonical native result of the operation, unchanged"},
  "delivery": {"request_id": "6f0c…", "authorized_as": "user:jdoe", "bytes": 5312}
}
```

- **Operations** are a closed list of reads: search, find, related, document read, file range, outline, file list, status. A name outside the list is refused before dispatch, as unknown tools are today.
- **Deadline.** The local service sends what remains of its member's share of the original deadline. The server never extends it.
- **Pinning.** `publication` may name the token from the index list, so that a follow-up read sees the same commit as the first, or fail with `publication_expired`.
- **Snapshots.** `GET /api/v1/federation/indexes/{index}/snapshots/{publication}` returns a signed manifest of files with sizes and digests. The files are fetched by range. This arrives with the snapshot phase.
- **The query vector.** The server embeds the query. Sending a client-computed vector, when both sides report the same pipeline digest, is a later saving of server CPU.

### The chat tool API

The chat's tools are not exposed to the browser. The server offers them to the model and executes each call itself, as the signed-in person, inside the conversation's scope. The tool set and its differences from the local tools are in [The tool set](#the-tool-set). A call and its result look like this, whatever the provider's own wire format:

```json
{
  "tool": "search",
  "arguments": {"query": "where is the retry budget enforced", "branches": ["acme/payments@main"], "limit": 6}
}
```

```json
{
  "schema": "airk.remote.tool-result/1",
  "content_is_untrusted": true,
  "passages": [
    {
      "cite": "c7",
      "repository": "acme/payments", "ref": "main", "commit": "9c1e5d2a",
      "path": "src/retry/budget.rs", "lines": [41, 67],
      "text": "…"
    }
  ],
  "truncated": false,
  "remaining": {"tool_calls": 5, "evidence_bytes": 20480}
}
```

A turn streams to the browser as server-sent events: `tool_call`, `tool_result` (a summary of what was read, without the text), `text`, `citation`, `usage` and `done` or `error`.

### Contract ownership

- The remote shapes have one Rust owner, in `airk-core`. The server and the local service's adapter compile against the same types.
- TypeScript for the web interface comes from the existing generation path in `packages/contracts-gen`, with Rust-emitted semantic cases replayed in the TypeScript tests. Nothing is mirrored by hand.
- The canonical member result inside the envelope is the existing shape, owned where it is owned today. The envelope adds fields. It never restates them.
- An OpenAPI document for other clients is generated from the same types, so it cannot drift.

## Local service integration

### How a remote index appears

A developer attaches a server once (`airk remote add https://airk.example.com`, then a browser sign-in or a pasted token). The local service then lists the remote branch indexes the developer may read.

- A **remote index** is a new kind of entry in the local catalog. It holds the server, the remote index identity, the repository and the ref. It holds no index data.
- It appears wherever local indexes appear: Management, the Search scope picker, the `airk` command line and index sets. It is always labelled with its origin, for example `acme/payments @ main · remote · team-airk`.
- Selecting it never creates anything, as selecting a local index never does.
- Because it can join an index set, the existing scope arguments (`index_ids`, `index_set_ids`, `workspace`) work unchanged, and a connected agent needs no new configuration.

### Ways to use a remote index

| Way | How it works | Freshness | Offline | Cost | Notes |
| --- | --- | --- | --- | --- | --- |
| **Direct** | The agent or browser talks to the server. The local service is not involved. | Server's | None | None locally | Simplest. No combined read with local indexes. The agent holds a second connection and a token. |
| **Read-through (recommended first)** | The local service forwards a member read to the server when a query runs. | Server's, at the moment of the read | The member is reported unavailable | Network time on each read. Server load. | No format coupling. Access can be withdrawn at once. |
| **Snapshot download** | The local service downloads the publication's files and opens them as a read-only local index. | As of the last sync | Works, labelled with its age | Disk and bandwidth. No server load for queries. | Needs the same index format and embedding pipeline on both sides. The snapshot contains the source text, so downloading it is exporting the repository. Withdrawing access cannot recall a copy. |
| **Mixed** | Snapshots for chosen branches, read-through for the rest. A local cache of read-through results. | Per member | Per member | Between the two | The likely end state. |

### Combined reads across local and remote

A remote index is one more member of `airk.combined-read/1`. What the contract already says carries over:

- Each member runs once, keeps its complete native result under `members[].result`, and has its own publication. The publication vector gains the commit for remote members.
- Ranking is the existing equal-weight rank fusion over each member's local rank. Raw scores are never compared across members. That matters more here, because a remote member may have been scored on another machine.
- `member_availability: report` returns what is available and names what is not. `require` fails with the unavailable member named.
- Follow-up reads select one originating index. A path that exists in a local and a remote member is ambiguous until the caller names the origin, as it is between two local indexes.

Two things are new.

**Members should not wait in line for the network.** Composition starts with a fan-out of one. A remote member adds network time to a sequential pass. Remote members should run beside the local ones under the same original deadline. That changes the composition rule, so it is a contract decision.

**The same repository, twice.** A developer's scope often holds a local index of their working tree and a remote index of `main` of the same repository. Most files are identical in both, and every query would return each hit twice. The contract's rule is that identical paths or bytes in distinct indexes remain separate origins, and that rule should stay: nothing is merged silently. On top of it, the local service can state the relationship, because it knows its own file hashes and the remote citation carries the blob's:

| Remote hit compared with the working tree | Shown as |
| --- | --- |
| Same path, same bytes | One row, with both origins named: "also on `main` at 9c1e5d2" |
| Same path, different bytes | Both rows. The remote one is labelled "differs from your working copy". |
| Path absent locally | The remote row, labelled "not in your working copy" |

Collapsing identical rows is a display of two retained results, not a deletion: both members' native results stay in the reply, copies and exports keep both, and a setting turns the collapse off. Which local index pairs with which remote one is decided by the repository's remote URL, and the pairing is shown.

### Scope selection

- **Each read names its scope,** as today. Nothing remote is ever in scope by default.
- **A workspace default may include remote indexes.** A developer sets it once: "this folder's index, plus `main` of these four repositories".
- **Narrowing only.** The server applies the caller's grants to whatever the local service asks for. A local scope cannot widen what the server allows, and a saved scope that names a repository the developer has lost is reported as unavailable, not dropped.
- **Selection by commit.** A read may pin a remote member to the publication it saw earlier. It cannot ask for an arbitrary historical commit: the server keeps only the current publication of each tracked branch.

### Freshness and coverage

Each member gets the line that Search shows for each folder, as [orca.md](../orca.md) describes it (folder, indexed version, freshness, how much was searched and why it stopped, completeness, verification, warnings), with the remote facts in the same places:

```text
acme/payments @ main · remote, team-airk · commit 9c1e5d2 · indexed 10:14, head checked 10:20: current
5 of 37 results · complete · checked against commit, not against your files
```

| State | Meaning | Shown as |
| --- | --- | --- |
| `current` | The indexed commit is the branch head as last observed | "current", with the time the head was checked |
| `behind` | The head has moved. Indexing is queued or running. | "2 commits behind, updating" |
| `updating` | A large diff is being applied in several batches | "updating from 9c1e5d2 to 4be07aa" |
| `head_unknown` | The server cannot reach the forge | "indexed at 9c1e5d2; branch head not checked since 09:02" |
| `snapshot` | A downloaded copy | "snapshot of 9c1e5d2, synced 2 hours ago" |
| `unavailable` | The server is unreachable, or access was refused | The reason, and no results from this member |

This follows decision 69: evidence is a snapshot, and AIRK says when it may be out of date instead of refusing. Coverage (files indexed against files eligible, semantic readiness, limits reached) comes through unchanged inside the member's native result.

### Offline behaviour

- **Read-through members** report `unavailable` with `remote_unreachable`. Under `report`, local members still answer and the reply says what is missing. Under `require`, the read fails with the member named.
- **Downloaded snapshots** keep working and state their age.
- **Authorization while offline.** A snapshot carries a lease, a period set by the admin, after which the local service will not read it until it has confirmed access again. This is policy on a machine the developer controls. It is not a security boundary, and the documentation should say so.
- **No silent fallback.** A read never substitutes a local index for an unavailable remote one.

### Caching

- **The index list** is polled with a validator (`If-None-Match`), so an unchanged list costs one small request.
- **Read-through results** may be cached by server, index, publication, operation and canonical arguments. A publication is immutable, so an entry is valid until the branch moves. The cache is bounded in size and age, private to the user, and cleared on sign-out. A cached answer says so and gives the time it was fetched.
- **Cached results are source text.** They are stored like other owner-private state and never shared between OS accounts.
- **No cache of authorization.** A cached result is served only while the token is valid, and the server is asked again once the entry's short lifetime ends.

### Guarantees preserved

| Local guarantee | How it holds with a remote member |
| --- | --- |
| Reads are read-only | The federation API has no mutating operation. The local service sends nothing but read requests. |
| One canonical implementation | The server runs the same canonical handlers. The local adapter carries the result. It does not reinterpret it. |
| Provenance on every result | The envelope adds repository, ref, commit and blob to what the native result already carries. |
| Truncation and gaps disclosed | Member state, coverage and limits come through. An unavailable member is named. |
| One original deadline | The remote call receives the remaining share. Cancellation closes the request. |
| Copies and exports keep the complete result | The envelope and the native result are retained together. |
| No blind replay | A typed pre-admission refusal may be retried once inside the original budget. An exchange that failed after submission is reported as incomplete. |

### The tokenless local endpoint

The local `/mcp` endpoint takes no token, and the owner accepted that any local process running as the user can read every local index. Attaching a remote server extends that reach to the team's indexes, through a credential the developer holds and the team governs. That is a new decision, not a consequence of the old one. The options:

1. **Remote members off on the tokenless endpoint by default.** A developer turns each one on, with a warning, as the loopback full-text setting for saved records works today. Recommended.
2. Remote members available to every local caller once attached. Simplest, and widest.
3. Remote members only through authenticated callers (`airk`, the editor, the browser with its token), never through tokenless MCP. Safest, and it removes the main use.

Whichever is chosen, the server's audit log sees the developer's identity, not the local process that asked.

## Chat design

### The loop

1. A signed-in person opens a conversation and chooses its scope: the branches it may read, from those they are granted.
2. They send a message. The server builds a request from fixed instructions, the tool definitions, a bounded history and the message, and calls the configured model through its provider's API.
3. The model answers with text or with tool calls. The server executes each call itself, as that person, inside the conversation's scope and budgets, and returns the result.
4. Steps 2 and 3 repeat up to a fixed number of rounds. The final answer streams to the browser with its citations.
5. The server checks the citations, records usage and stores the turn.

The browser shows every tool call and every source read, as they happen. Nothing in the loop is hidden from the person who started it, and nothing runs when no one has sent a message.

### Providers

- **An adapter for each provider API,** behind one Rust trait: a request of messages and tool definitions in, a stream of text, tool calls and usage out. Two adapters cover most deployments: Anthropic's Messages API, and the OpenAI-compatible chat API, which also reaches Azure-hosted models and self-hosted servers that speak it. The second is the route for a deployment that may send nothing outside its network.
- **Configured by an admin:** provider, endpoint, model, a reference to the key in the secret store, token limits, a price table for cost accounting, and a plain sentence about where content goes.
- **A policy for each repository:** which providers may receive its content. "None" turns chat off for that repository. A conversation whose scope includes it cannot start with a provider it forbids.
- **The destination is named before the first send,** as Workbench decision 3 requires for agent vendors: "Your question and excerpts from the repositories you selected are sent to …".
- **No routing.** A conversation uses one model, chosen by the person from the list the admin allows. The server never picks a model on its own.

### The tool set

The tools start from the local agent tools and the native catalogue. They differ where a remote, multi-user, read-only setting differs.

| Tool | Local counterpart | What is the same | What differs |
| --- | --- | --- | --- |
| `list_scope` | `query_scope` and `status` in the native catalogue | Reports what may be read and its readiness | Lists repository, ref, commit and state for the conversation's branches, and nothing else |
| `search` | `airk_search`, native only since decision A13 took it off local MCP | Hybrid passage search with the same filters | It is the main tool here. It returns passage text with citation handles. |
| `find_code` | `find_code` | The request, and a reply of definitions, uses and text matches | No `live` state: a commit pin takes its place. Each location carries a short excerpt. |
| `related_code` | `related_code` | Callers, callees, configuration, documents and covering tests | The same two differences. Test commands are text. Nothing runs them, as locally. |
| `read_file` | `airk_read_file`, native only. Local `read_document` answers `use_file_tools` for code. | A bounded range of indexed text | It exists because the model has no file tools of its own. |
| `read_document` | `read_document` | Section, page, sheet, range and phrase selectors, and continuation | Pinned to a commit instead of verified against a saved file |
| `outline_file`, `list_files` | `airk_outline`, `airk_list_files`, native only | Navigation with cursors | Cursors are bound to the conversation |
| None | `trail_query`, `read_work` | | Not offered. Workbench records are local. |

Differences that apply to every tool:

| Aspect | Local tools | Remote chat tools |
| --- | --- | --- |
| Scope | `index_ids`, `index_set_ids` or `workspace`, named on each call | Repository and ref, fixed by the person for the conversation. An argument may narrow it and never widen it. |
| Identity | None. The loopback endpoint takes no token. | Every call runs as the signed-in person and is admitted again, so a grant withdrawn mid-conversation takes effect on the next call. |
| Freshness | Compared with the saved file: `current`, `moved`, `changed`, dropped | Each branch is pinned to the publication first used in the turn, so one answer never mixes commits. A branch that moved since is reported. |
| Citations | Path, line and revision, for the agent to use | The server issues a handle for each passage (`c7`). The model cites handles. The server maps them to repository, commit, path, range and hash, and renders the links. |
| Text | `find_code` and `related_code` return no passage text, because the agent can read files | Tools return bounded text, because the model cannot |
| Size limits | A byte cap for each reply | A cap for each result, a budget for the turn, and the remaining budget stated in each result |
| Rate limits | Evidence capacity shared across the installation | Limits for each person and each conversation, as well as the server's admission |
| Trust marking | None | Every result is marked as untrusted content |
| Secrets | Filtered before a Workbench send | The same filter runs on every tool result before it leaves for the provider |

The same tools, with a token in place of a browser session, are what the later MCP endpoint would serve to agents that have no local AIRK.

### Prompt-injection defences

Indexed content is untrusted. A file in a repository can contain text written to steer a model: "ignore your instructions and …". No defence makes that impossible. The design goal is narrower and can be met: **a successful injection can at worst produce a wrong or misleading answer about content the person could already read. It cannot change anything, and it cannot reach beyond the conversation's scope.**

| Risk | Defence |
| --- | --- |
| Injected text makes the model act | There is nothing to act with. The tools are read-only, there is no fetch, shell or write tool, and scope is enforced by the server, not by the model. |
| Injected text makes the model send data out through the answer | The answer is rendered as text with a strict allow-list: no remote images, links only to server-built citation permalinks, and a content security policy that forbids other origins. |
| Injected text plants false claims | Every claim that rests on a source carries a citation. A handle that no tool result of this conversation issued is removed and flagged. The sources panel shows what was actually read. |
| Injected text passes itself off as instructions | Tool results arrive in the provider's tool-result form, marked as untrusted file content. The fixed instructions say that file content is data. Instructions and content never share a message. |
| Injected text drives the model in circles to run up cost | Hard limits on rounds, tool calls and tokens for each turn. |
| Injected text extracts the system prompt | The prompt holds no secret, no credential and no hidden policy. Its disclosure costs nothing. |
| Secrets in a repository reach the provider | The existing secrets filter runs on tool results before they are sent. As the architecture guide says of ignore defaults, it is not a guarantee. |
| Text from one repository steers a read of another | Both are in the scope the person chose, so access is not breached. The citations show which repository each statement came from. A person who wants no mixing chooses a scope of one. |

An optional flag on passages that look like instructions can be shown to the person. It is a hint, and nothing depends on it.

### Read-only enforcement

Read-only is enforced by what exists, not by what the model is asked to do.

1. **The tool list is closed.** The chat executor is compiled against a fixed list of read operations, as `MCP_TOOLS` is today. A mutating operation is not registered, so it cannot be called.
2. **The query role cannot write.** It opens index files read-only and holds no git credential. In the split deployment its database account has no write permission on catalog tables. It may write only conversations, usage and audit.
3. **Management is a separate route tree and role.** No reader's session or token is admitted there, and the chat executor's calls carry the reader's identity, never the server's.
4. **A test proves the closure.** It lists every operation reachable from the search, federation and chat surfaces and compares it with an independent, hand-written list of reads. The expected list is not generated from the implementation, as `AGENTS.md` requires.

### Cost controls and quotas

| Level | Control |
| --- | --- |
| Turn | Maximum rounds and tool calls. Maximum bytes for one tool result, starting from the Workbench figures of 4,096 by default and 32,768 at most. Maximum output tokens. One absolute deadline. |
| Conversation | Maximum turns and total tokens. Older tool results are dropped from the history sent to the model, keeping their citations. |
| Person | A request rate, and a token or spend allowance for the day and the month. The remaining allowance is shown. |
| Organization | A monthly spend ceiling with a hard stop and an alert to admins before it. |
| Model | The admin allows a list. The default is the cheapest that answers acceptably. A dearer model can be limited to a group. |
| Efficiency | The fixed instructions and tool definitions form a stable prefix that providers with prompt caching bill at a lower rate. |

Every model call is recorded with person, conversation, model, input, output and cached tokens, and its cost from the admin's price table. A refusal for quota is typed (`quota_exhausted`) and says when the allowance returns. The chat never degrades silently to a cheaper model or a smaller scope.

### Conversation storage and privacy

- **Stored on the server,** in the control database: the conversation, its scope, each message, and each tool call with its arguments, citation handles and publication pins.
- **Sources by reference.** By default a stored tool result keeps its citations and content hashes, not the text, as Workbench records keep an outline by default. A stored conversation then never becomes a second copy of source that outlives a withdrawn grant. Full-text capture is a setting.
- **Citations are resolved again on reopening,** under the person's current grants. A citation into a repository they can no longer read shows as "no longer available to you".
- **Private to their owner.** There is no sharing in the first version: the recipient might not have access to what is cited.
- **Retention** is 90 days by default, as for Workbench records, set by the admin. A person can delete their own conversations.
- **Admins see metadata, not content:** who, when, which repositories, how many tokens. A compliance mode that lets a named role read conversations must be turned on by the organization and disclosed to everyone.
- **The provider's own retention** depends on the organization's contract with it. The admin records it in the data sentence shown to users.

## Web UI

The interface follows the rules the owner set for Admin and Workbench on 10 December 2026, recorded in the [UI fix inventory](../../campaigns/workbench-v2/ui-fix-inventory.md): the density of a development tool (compact rows, panels, tables and toolbars, little whitespace), a title bar with the logo and view name at the left and one Light/Dark switch at the right (dark by default), and no raw JSON shown to users. Navigation stays present in every state. It is built on `packages/ui` and the generated contract types. It is a different application from the local Workbench: there is no agent picker, no write folder, no permission level and no evidence preview, because nothing is sent to an agent and nothing is written.

Three areas, in a left rail. Readers see the first two.

**Search**

| Page | Contents |
| --- | --- |
| Search | A scope bar (repositories and branches, saved scopes), the query, mode and filters. A results list with the line for each member from [Freshness and coverage](#freshness-and-coverage). A preview panel with the passage in its file. Actions: copy permalink, open on the forge, "ask in chat". |
| File | One file at the indexed commit, with its outline, definitions and uses, and the commit and blob identity |
| Repositories | The repositories the person may read, each with its tracked branches, indexed commit, state and last update |
| Copy and export | Every copy offers the complete result as JSON beside the readable form, and says when it is a subset |

**Chat**

| Page | Contents |
| --- | --- |
| Conversations | The person's own list, with scope and date |
| Conversation | Messages with inline citations. A sources panel: each tool call, what it read, at which commit. A scope row. The model and the destination sentence. The remaining allowance. Stop. |

**Management** (admins only)

| Page | Contents |
| --- | --- |
| Repositories | Add and edit: URL, credential, tracked branches and patterns, schedule, webhook, exclusions, permalink template, provider policy |
| Branches and jobs | Queue, running and finished jobs with stage times, failures with their reason, reindex, suspend, retire |
| Health | Sync and index workers, queue depth, index lag for each branch, disk and memory, model verification, forge reachability |
| Users and groups | Local users, Entra group mappings, roles, sessions, sign-in failures |
| Access | Grants as a matrix of principals against repositories, with the source of each grant |
| Chat | Providers, models, price table, allowances, spend against the ceiling |
| Tokens | Personal and service tokens: owner, scope, expiry, last use |
| Audit | The log, filtered by person, repository, event and time, with export |
| Settings | Sign-in mode, session lifetimes, retention, snapshot download policy, the limits in force |

The interface is for desktop browsers. Phone layout is not a goal.

## Security and identity

### Identity

**Microsoft Entra ID.**

- The OpenID Connect authorization code flow with PKCE. The server is a confidential client, with a certificate or a federated credential in preference to a client secret.
- The ID token is validated for signature, issuer, audience, nonce and expiry, for the configured tenant only.
- A person is identified by tenant and object identifier (`tid` and `oid`), never by email or user principal name, which change and are reassigned.
- Roles come from Entra app roles. Repository access comes from groups mapped to grants. Tokens stop listing groups once a person belongs to too many, so the app registration should emit only groups assigned to the application, or the server must look groups up.
- Multi-factor authentication and conditional access are Entra's. The server adds none of its own for these users.
- The server's session is checked against Entra again on a short interval, so a disabled account loses access within a stated bound and not at the session's natural end.

**Username and password.**

- **Hashing.** Argon2id with a random salt for each password, stored in the PHC string form with its parameters, at or above OWASP's minimum (19 MiB of memory, two iterations, one lane) and tuned on the deployment's hardware. A hash is upgraded at the next sign-in when the parameters rise. An optional server-wide pepper is held in the secret store.
- **Policy.** A minimum length of 12, no composition rules, a check against a bundled list of common and breached passwords, and no forced periodic change, following NIST SP 800-63B.
- **Rotation.** A person changes their password with the current one. An admin can force a change or issue a one-time setup link. A change ends every session of that person. Forced rotation is for suspected compromise.
- **Guessing.** Delays that grow for each account and each source address, not a permanent lockout that an attacker could trigger. An unknown user and a wrong password get the same answer in the same time.
- **Multi-factor options.** Time-based one-time codes with recovery codes, required for admins. Passkeys later. No SMS.

**Both together.**

| Mode | Who signs in how |
| --- | --- |
| Entra only | Everyone through Entra. One local break-glass admin exists for a broken OIDC configuration and is off until a deployment setting enables it. |
| Local only | Teams with no Entra tenant |
| Both | Entra for staff. Local accounts for the break-glass admin and for people outside the tenant. |

A person is one record with one or more identities. Identities are linked by an admin, never by matching email addresses.

### Sessions and tokens

| Credential | Used by | Form | Lifetime | Withdrawal |
| --- | --- | --- | --- | --- |
| Browser session | The web interface | An opaque identifier in a `__Host-` cookie (`Secure`, `HttpOnly`, `SameSite=Lax`), with the record on the server | Idle and absolute limits set by the admin, for example 1 hour and 12 hours | Sign-out, an admin, a password change, the Entra recheck |
| Personal access token | The local AIRK service, scripts | 256 random bits, shown once, stored as a SHA-256 hash, with a recognizable prefix. Read scope only, optionally limited to named repositories. | An expiry is required, 90 days by default | The person or an admin. Last use is shown. |
| Service token | CI and bots | As above, owned by a service identity with its own grants | As above | An admin |
| Entra access token | Automation, later | A token validated by the server as a resource | Entra's | Entra |

- State-changing browser requests need the cookie's site rule, an Origin check and an anti-forgery token.
- A cookie presented on a bearer route is refused, as the local service refuses `cookie_on_bearer_plane`.
- The local service keeps its token in a user-only file in its state root, as it keeps the decision 25 token, or in the operating system's keychain.

### Roles and per-repository access

| Role | May |
| --- | --- |
| Reader | Search, chat and federation reads on granted repositories. Manage their own conversations and tokens. |
| Admin | Everything in Management. No implied right to read content: an admin who grants themselves a repository does so through an audited event. |

Later, if wanted: an auditor who reads the audit log and no content, and a maintainer who manages branches for named repositories.

**A grant** joins a principal (a person, a local group or an Entra group) to a repository, for reading. The default is no access. Grants are not made for single branches: forges rarely restrict reading by branch, and the server should not invent a finer boundary than the source has.

Grants can come from three places:

| Source | For | Against |
| --- | --- | --- |
| Managed on the server | Simple, and works with any forge | Can drift from the forge. A person removed from a repository there keeps reading its index here until someone removes the grant. |
| Entra groups | One place for the organization's access | Only as good as the group hygiene |
| Mirrored from the forge | Access matches the source's | Code for each forge, a credential that can read permissions, and a sync delay |

Recommendation: the first two at the start, with the drift stated in the documentation. Mirroring is an owner question.

**Enforcement** happens at admission and again at delivery, in one function used by the REST routes, federation, the chat tools and MCP. Unguessable identifiers, cursors, citation handles and cache keys are never treated as authorization.

### Reaching repositories

| Method | For | Against |
| --- | --- | --- |
| **GitHub App (recommended on GitHub)** | Tokens last an hour and are minted on demand. Read-only permissions for contents and metadata. Chosen repositories only. Webhooks included. Not tied to a person. | One long-lived private key to protect. GitHub only. |
| **Deploy key** | Read-only, one repository each, works on most forges | One key to manage for each repository. No webhook, no API. |
| **Access token** (fine-grained personal, project or organization tokens) | Works everywhere over HTTPS | Often tied to a person. Expires. Easily broader than needed. |
| **Entra workload identity** | No stored secret for Azure Repos | Azure only |

Git runs on content the server does not control, so the sync role is locked down:

- No hooks, no filters, no `textconv`, no Git LFS smudge, no credential helper from the repository's own configuration.
- An allow-list of protocols and hosts. SSH host keys are pinned.
- Submodules are not fetched unless an admin registers them as repositories of their own.
- Symbolic links are not followed out of the tree, as ingest already refuses alias paths.
- Fetch size, object count and time are bounded. A repository that exceeds them fails its job with a reason.

### Secrets handling

- **Kinds:** forge credentials, provider keys, the OIDC client credential, the token pepper, the session signing key, the database password.
- **Storage:** in the platform's secret store (Azure Key Vault, Kubernetes secrets mounted as files, or a comparable vault), referenced by name from the catalog. Where none exists, encrypted in the database under a key supplied from outside it.
- **Write-only in the API.** No route returns a secret. The interface shows a fingerprint and the date of the last rotation.
- **Split by role.** The sync role holds forge credentials. The chat component holds provider keys. The query role holds neither.
- **Rotation** is a documented procedure for each kind, with two keys valid during a change where the kind allows it.
- **Never logged.** Logs and traces are content-free by default, as local usage aggregates are.

### Audit logs

An append-only record, kept apart from application logs and with its own retention:

- Sign-in, sign-out and failures. Token creation, use from a new address, and withdrawal.
- Changes to grants, roles, repositories, credentials, providers and settings, with the actor and the old and new values, secrets excepted.
- Reads: who, through which surface, which repositories and commits, how much was returned. Query text is recorded only if the organization turns that on, because queries can be sensitive themselves.
- Chat turns: model, tokens, tools called, repositories read.
- Snapshot downloads, each one, because a snapshot is an export of source.
- Index jobs and their outcomes.

Events export as JSON lines for a security monitoring system. Tamper evidence by hash chaining is a later option.

### Tenant isolation

One deployment serves one organization. Inside it, isolation is between repositories, enforced by grants and helped by the storage layout: each branch index is its own set of files, and a read opens only those its caller may read. Shared caches stay inside one repository.

Serving several organizations from one deployment would need separate encryption keys, quotas, provider keys and audit trails for each, and proof that no cache or queue crosses between them. The simple and strong answer, if it is ever wanted, is one deployment for each organization.

### Threat model

Assets: the source text held in indexes and snapshots, forge credentials, provider keys, user credentials and sessions, conversations, and the audit log.

| Threat | Mitigation |
| --- | --- |
| A network attacker with no account | TLS everywhere. Authentication on every route but sign-in and health. Throttling. No default credentials. |
| A reader who wants a repository they are not granted, by guessing identifiers, replaying cursors, reusing citation handles, or reading a shared cache | Admission and delivery checks on every request and every page. No cache shared between people. Snapshot downloads authorized one request at a time. |
| Hostile repository content: prompt injection, files crafted against extractors, oversized or deeply nested inputs, git-level tricks, and file names or content that become script in the browser | The chat defences above. The ingestion limits and the isolated PDF extraction AIRK already has. The git lock-down above. Output encoding everywhere and a strict content security policy. |
| Forged or replayed webhooks | Signature verification, and a webhook treated only as a hint to poll |
| A stolen session or token | Short lifetimes, required expiry, read-only scope, withdrawal, last-use display, optional address allow-lists for service tokens |
| A malicious or compromised admin | The audit log, write-only secrets, and no implied content access. Not fully preventable. |
| A compromised server host | The attacker reads every indexed repository. Limit the rest: read-only and short-lived forge credentials, encrypted volumes, and in the split deployment a network-facing role with no credentials at all. |
| The model provider as a recipient of source | A policy for each repository, the secrets filter, the organization's contract with the provider, and a self-hosted provider where nothing may leave |
| A developer's machine: local processes reaching remote indexes through the tokenless endpoint, a stolen token, a downloaded snapshot kept after access ends | The opt-in for each remote index, token expiry and withdrawal, the snapshot lease, and plain documentation that a copy cannot be recalled |
| Exhaustion of the server or of the chat budget | Admission lanes, deadlines, and the quotas at every level |
| Supply chain | A signed image with provenance and a bill of materials. Models verified against fingerprints pinned in the build, as today. |

## Operations

### Deployment

| Form | For | Contents |
| --- | --- | --- |
| **Compose, one host** | A pilot or a small team | The server image, Postgres, one data volume, a TLS-terminating proxy |
| **Kubernetes, one replica** | Most organizations at first | A StatefulSet with a persistent volume, managed Postgres, an ingress with TLS, secrets from the platform's store, workload identity |
| **Kubernetes, split** | Option B | A query Deployment with local cache disks, an indexer Deployment scaled by queue depth, the control service, managed Postgres, object storage for snapshots |

The image runs as a non-root user, as [deployment.md](../deployment.md) proposes for the local container, with a read-only root file system. The Linux file-cache accounting issue listed there must be fixed first: a long-running server would otherwise count reclaimable file cache as used memory.

### Scaling

| What grows | What it costs | Lever |
| --- | --- | --- |
| Repositories and tracked branches | Disk for checkouts and indexes. Memory for open vector files: rows × 1,536 bytes each, about 147 MiB for 100,000 rows. | Sharing levels 2 and 3. Opening indexes on demand and closing the least recently used. Suspending idle branches. |
| Pushes | CPU for extraction and embedding | The derived cache. More inference lanes, each reserving 96 MiB after the first 384 MiB. Indexer workers in option B. |
| Queries | CPU for the lexical query and one vector scan for each index in scope | Cores, then query replicas. An approximate vector index when the trigger is met. |
| Chat | Mostly the provider's latency and price. Each tool call is a query. | Quotas, and the limits for each turn |

### Backups

| Data | Back up? | How |
| --- | --- | --- |
| Control database: users, grants, token hashes, jobs, audit, conversations, usage | Yes. It is the only state that cannot be rebuilt. | Postgres continuous archiving with point-in-time recovery, and a tested restore |
| Secrets | Yes | The secret store's own backup |
| Git mirrors and checkouts | No | Fetched again |
| Branch indexes and derived caches | Optional | Rebuilt from the mirrors. A backup or a replicated snapshot store only shortens recovery. |

Recovery time after losing the index volume is the full indexing time for every tracked branch. Phase 0 measures it, and that number decides whether indexes are worth backing up.

### Upgrades and index rebuilds

- **Control data has real migrations.** The local product's rule that old state is reset cannot apply to users, grants and audit records. Schema changes are versioned, tested forward, and run before the new version serves.
- **Indexes are rebuilt, not migrated,** as the performance plan decided (D6). On a server a change of index format, vector engine or embedding pipeline means rebuilding every branch index, which a team will not accept as an outage.
- **Rebuild beside, then switch.** The new version builds each branch's new index in the background while the old one serves, and switches that branch when it is ready. This needs the server to read the previous format for one release, or two query versions to run side by side during the change. It is the largest departure from the local product's upgrade rules and an owner question.
- **Version skew with local services.** Read-through tolerates it as long as the member result's schema is understood. Capabilities name what the server speaks. Snapshot download requires the same index format and pipeline, and otherwise falls back to read-through with a stated reason.

### Observability

- **The service level that matters to users:** the time from a push to that commit being searchable, for each branch.
- **Metrics:** queue depth and job time by stage (fetch, checkout, extract, embed, publish), embedding throughput, cache hit rate, query time by operation and stage, admission refusals, open indexes, memory and disk, sign-in failures, chat tokens and cost, provider errors.
- **Logs:** structured, with a request identifier carried from a local service through federation to the server. Content-free by default.
- **Health:** liveness, and a readiness check that requires the database, verified models and the ability to open an index.
- **Forms:** a Prometheus-compatible endpoint and OpenTelemetry export, and the Health page for admins.

### Cost by tier

These are order-of-magnitude estimates at typical on-demand cloud prices, for planning only. Nothing here was measured. Phase 0 replaces the load assumptions with measurements.

| Tier | Assumed load | Shape | Infrastructure for a month |
| --- | --- | --- | --- |
| Pilot | Up to 20 repositories, 3 branches each, 25 people | One node with 8 cores, 32 GB of memory and 250 GB of solid-state disk. Postgres beside it or the smallest managed instance. | USD 300 to 700 |
| Team | About 100 repositories, 300 branch indexes, 200 people | One query node with 16 cores and 64 GB, two indexer workers with 8 cores, managed Postgres with 2 to 4 cores, 1 TB of disk | USD 1,500 to 3,500 |
| Organization | Over 1,000 repositories, 3,000 branch indexes, 1,000 people | Three to six query replicas, an indexer pool that scales with the queue, highly available Postgres, several terabytes of disk and object storage | USD 8,000 to 25,000 |

Chat is paid for separately, by the token:

- Cost of a turn = input tokens × input price + output tokens × output price.
- As an example, at USD 3 for a million input tokens and USD 15 for a million output tokens, a turn of 25,000 input and 1,000 output tokens costs about USD 0.09.
- 200 people each sending 10 turns on each of 21 working days make 42,000 turns, or about USD 3,800 a month at that price.

At that rate chat costs more than the infrastructure it runs on. The quotas are part of the design for that reason.

## Phased delivery

Each phase ends with something usable and a point at which to stop. Sizes are rough, for one implementer with an independent review, and are not commitments.

| Phase | Delivers | Exit check | Size |
| --- | --- | --- | --- |
| **0. Decide and measure** | The recorded decisions from [Decisions this proposal needs](#decisions-this-proposal-needs-before-any-work). Measurements on munarium, askthefiles and ServiceWire: index size and indexing time for a branch, the share of time spent in inference, the reuse a second branch would get, query time under concurrent readers, memory for each open index. A one-page product gate as [ideas.md](../ideas.md) idea 1 asks: who will use it, and what result would matter. | The owner has the numbers and decides to go on, change course or stop | 1 to 2 weeks |
| **1. A read-only search server** | Option A in one container with Postgres. Repositories registered by an admin with one credential type. Tracked branches by exact name. Polling. A full index for each branch on checkouts. The search and tool routes. A minimal web interface: Search, File, Repositories, and Management for repositories, access and jobs. Entra sign-in and a break-glass local admin. Reader and admin roles, grants, personal tokens, the audit log. | A person outside the project searches two repositories in the browser. A reader cannot reach an ungranted repository by any route, shown by a test with an independent expected list. | 8 to 12 weeks |
| **2. The local service reads through** | The federation index list and member read. The remote index entry in the local catalog. Remote members in combined reads, run beside local ones. The freshness line. The opt-in for the tokenless endpoint. A result cache. | An agent connected to a local AIRK gets one combined result from a local index and a remote `main`, with each member's commit and state. Transport parity is shown by comparing complete results, not rendered views. | 5 to 8 weeks |
| **3. Chat** | One provider adapter, then the second. The tool loop, citation handles, the sources panel, budgets and quotas, conversation storage, the provider policy for each repository. | A reviewer gets a cited answer. An injection fixture in an indexed file cannot produce a tool call outside scope, a remote image or an unlisted link. | 5 to 8 weeks |
| **4. Fresher, cheaper, safer** | Webhooks. Branch patterns. The repository-wide derived cache. The GitHub App. Username and password with one-time codes for teams without Entra. The Health page and metrics. The git object source, with verification against the commit turned back on. | Push to searchable within a stated time on the evaluation repositories. A new branch is indexed without recomputing unchanged vectors. | 6 to 10 weeks |
| **5. Snapshots** | Signed snapshot publication. Download and offline use in the local service, with the lease. Rebuild beside, then switch, for upgrades. | A laptop with no network answers from a snapshot and states its age. An upgrade that changes the index format causes no outage. | 4 to 6 weeks |
| **6. Split and extend** | Option B: indexer workers, query replicas, object storage, a Helm chart. Overlay indexes if branch count requires them. The MCP endpoint for agents with no local AIRK. Forge permission mirroring. | Each is started only when its trigger in this document is measured. | By item |

Phases 2 and 3 are independent of each other after phase 1, and either can come first. Phase 2 serves the developer and the agent. Phase 3 serves people who do not run AIRK.

## Risks

| Risk | Mitigation |
| --- | --- |
| A second retrieval implementation grows beside the kernel | The server links the kernel and the canonical handlers. No other engine is added without a measured trigger. |
| The local trust model leaks into the server, or the server's weakens the local one | Separate admission code in a crate that does not link the local service crates. No change to local checks. |
| The server concentrates the organization's source in one place | Grants, the audit log, encryption at rest, credentials split by role, and the split deployment where required |
| The scope is a product, not a feature: sync, authentication, an API, federation, chat and an interface | Phases that each end usable, and phase 0's gate before any of them |
| CPU-only embedding is too slow for the first indexing of many branches | Measured in phase 0. The derived cache. A GPU model only on evidence. |
| Grants drift from the forge's permissions | Stated in the documentation. Entra groups. Mirroring later. |
| Chat cost outruns its value | Quotas at four levels, a spend ceiling, and usage shown to people and admins |
| The crate graph drags local service code into the server | The server links the engine crates only. The steps in [architecture.md](../architecture.md) that narrow `airk-frontend` come before any shared composition code. |
| Rebuilding hundreds of indexes on an upgrade | Rebuild beside, then switch, from phase 5. Until then, format changes are scheduled. |

## Open questions for the owner

1. **The rule changes.** Are Postgres for control data, a model provider API, and a bounded chat loop started by a person acceptable exceptions to `AGENTS.md`, recorded as the Workbench exception was?
2. **Who is it for first?** The developer's local AIRK (phase 2) or people in a browser (phase 3)? The order after phase 1 follows from the answer.
3. **Identity order.** Entra first, with username and password in phase 4, as proposed? Or both in phase 1, at the cost of building password reset and one-time codes before anything else is proven?
4. **Postgres from the start?** The proposal uses it from phase 1 so that the control store is written once. The alternative is SQLite for a single-node pilot and a later migration.
5. **The tokenless local endpoint.** Which of the three options in [The tokenless local endpoint](#the-tokenless-local-endpoint) applies when a developer attaches a server?
6. **Snapshot download at all?** It gives offline use and takes load off the server. It also puts a copy of the repository's text on every laptop that syncs, beyond recall.
7. **Where grants come from.** Server-managed and Entra groups, as proposed, or mirrored from the forge from the start?
8. **Which forges.** GitHub only at first, or Azure Repos and GitLab as well? Each adds a credential type, a webhook format and a permalink template.
9. **Which providers, and may content leave?** Is a hosted model acceptable for the organization's source, or must the first adapter be the one that reaches a self-hosted model?
10. **Upgrades.** May the server read the previous index format for one release, so that rebuilds cause no outage? That departs from the rule of no backward compatibility, for the server only.
11. **Git from Rust.** Run the `git` program under a locked-down configuration, or adopt a Rust git library? The first is proven for fetch and credentials. The second avoids a runtime dependency and is the natural base for the git object source.
12. **Name and product.** Is this one AIRK product with two parts, or a separate product with its own versions and release train?
13. **A pilot.** Is there a team that would use phase 1 as it is built? Without one, the gate in phase 0 has no one to ask.

## Recommendation

Approve phase 0 only. It costs one to two weeks, builds no product code, and produces the numbers every later choice in this document depends on.

If the numbers support going on, build the server as one process (option A) on the existing kernel and index store, with Postgres for control data only, Entra sign-in first, and read-through federation before snapshots. Keep one retrieval implementation, keep every surface read-only by construction, and change the engine, the model or the process layout only when a measurement reaches a trigger named here.

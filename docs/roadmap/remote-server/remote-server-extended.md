# AIRK Remote Server: enterprise proposal (extended)

This is a Markdown conversion of [remote-server-enterprise-proposal.docx](remote-server-enterprise-proposal.docx) ([PDF](remote-server-enterprise-proposal.pdf)). The original architecture proposal is [remote-server.md](remote-server.md).

Prepared for Ioka LLC and Tyler Jensen

12 December 2026, version 1.0

Proposed direction for owner review. Documentary assessment of the Remote Server concept and the AIRK roadmap. Recommendations below do not constitute implementation approval or a claim of production qualification.

![AIRK Remote Server workflow](remote-server-workflow.png)
# Executive recommendation

Proceed with a bounded discovery phase for AIRK Remote Server. Preserve the proposal’s central design: one canonical retrieval engine, a separate authenticated server, Postgres for control data, one organization per deployment, and read-only evidence delivered to browsers and local AIRK clients. This is a credible enterprise direction because it extends AIRK’s strongest properties—source identity, bounded retrieval and explicit coverage—to repositories a person has not cloned. The attached plan already addresses authentication, repository grants, audit, quotas, recovery, deployment options and eventual scaling. Its weakness is chiefly the completeness and sequencing of those guarantees, rather than a missing list of enterprise features.<sup>1</sup>

The first enterprise milestone should demonstrate that a team can retrieve useful, authorized, commit-correct evidence while repositories change and indexing runs. Chat is an optional consumer of that foundation. It should not determine the initial architecture or delay proof that shared retrieval is useful.

Five changes should precede a shared pilot:

- **Publish complete, immutable evidence.** Build against one commit, verify the eligible inventory and atomically select a finished publication. Retain the previous usable publication during an update. Establish server-side publication retention before introducing downloadable laptop snapshots.

- **Make access withdrawal measurable.** Define the authority for repository access, the time to detect upstream changes, and the time to enforce a new denial. Apply the decision to active reads, tokens, caches, exports and retained conversation content.

- **Treat model transmission as a separate permission.** Repository read access does not by itself authorize sending content to a provider. Reevaluate the complete outbound context, including history and generated summaries, on every provider call.

- **Bring operating evidence forward.** Qualify resource admission, storage quotas, metrics, backup, restore and a supported upgrade path before production. Several existing local-product risks become more consequential on a shared server.

- **Reconcile the implementation baseline.** Some general documentation conflicts with owning contracts. Establish a dated contract map before reusing selector, authorization, publication or vector-engine assumptions.

The strongest expansion is an enterprise evidence service that can later support named release baselines, cross-repository analysis, authenticated decision records and customer-controlled deployment. Keep task mutation, agent execution and business approvals under separately approved owners. The server should remain useful when chat is disabled and when no external model service is available.

**Decision proposed:** authorize the discovery work in Section 9 only. Require its measurements, customer evidence and resolved contracts before committing to a pilot schedule. Approve later increments separately against the acceptance criteria in this proposal.

# 1. Review basis and limits

This review covers the complete attached “An AIRK Remote Server” plan and all other roadmap documents in the requested branch: architecture, cleanup, deployment, ideas, Orca integration, pairing, tasks and known UI issues, together with the roadmap index. It also considers the root product guidance, AI orientation and trust documents, architecture guide, release-status record, relevant indexing and combined-read contracts, model documentation and operations guidance. Appendix A identifies the principal sources.

The attachment and the branch’s remote-server.md are identical after normalizing line endings. The plan states an observation baseline of d09549c3e on onnx/integrate; this review uses the later feat/workbench2 snapshot identified on the title page. The roadmap index marks these items as proposals after the current release, requiring owner approval before implementation.<sup>2</sup>

No AIRK build, installer, live server, benchmark or security exercise was run for this review. Statements about existing behavior are observations of the retrieved documents and contracts. Architectural conclusions are analysis; capacity numbers and service objectives are proposed planning assumptions. An independently written expected-result set is useful evidence, but a passing set would not prove the absence of every defect.

Three documentation conflicts matter directly to this proposal:

| Topic | Conflicting records | Treatment in this proposal |
|----|----|----|
| Vector retrieval | The Store contract specifies exact dot-product search; the architecture guide still describes DiskANN as selected. | Use the owning Store contract for capacity reasoning; reconcile the guide and diagrams before implementation. |
| Combined-read authority | The product page retains reviewed catalog-grant language; the Core contract says the old catalog binders and grant fields were removed. | Define the remote authorization contract afresh and map it to current local authority. Do not copy obsolete wire fields. |
| Release evidence | The 1.9 release page lists publication and an installed gate as pending, while the known-issues page records later 1.8.233 results and release dispositions. | Keep source identity, candidate qualification and publication status separate. Resolve the record before making release claims. |

These are concrete baseline issues, not evidence that the proposed server has failed. The relevant authority resides in the owning contract and implementation, with installed behavior established separately by qualification receipts.<sup>3</sup><sup>,</sup><sup>4</sup><sup>,</sup><sup>5</sup><sup>,</sup><sup>6</sup><sup>,</sup><sup>7</sup><sup>,</sup><sup>8</sup>

# 2. Assessment of the original plan

## 2.1 Decisions worth retaining

**Reuse the engine and canonical handlers.** A second retrieval stack would introduce another definition of ranking, coverage, citation identity and failure. The proposed reuse of Kernel and canonical reads is the right default. Postgres is appropriate to evaluate as the control database; adopting it does not require moving retrieval into pgvector or replacing MiniLM. The plan correctly separates the embedding model from the storage and search engine.<sup>9</sup>

**Start with the simplest deployable server.** One process is a reasonable pilot shape, provided the document accurately describes its shared credential and memory boundary. A split deployment can follow either a measured capacity limit or an explicit customer isolation requirement. It need not wait for a performance failure.

**Preserve complete member evidence.** Keeping original native results, per-member publications, unavailable members and one original deadline gives federation a sound basis. Read-through before laptop downloads also limits format coupling and makes prospective revocation easier to enforce.<sup>10</sup>

**Use one organization per deployment.** This keeps the initial operating model understandable and supports private-cloud, on-premises and disconnected installations. There is no customer evidence in the reviewed materials that justifies adding shared multi-organization hosting to the first implementation.

**Retain deliberate limits.** Search and chat should remain unable to edit repositories or launch agent CLIs. Provider selection should be explicit. Exact retrieval should remain the reference when evaluating approximate search. Broader engines, overlays and more models should require measured benefit.

## 2.2 Changes with the greatest enterprise value

| Priority | Finding | Required improvement |
|----|----|----|
| Before pilot | Batch atomicity does not establish whole-commit atomicity. | Build a complete candidate publication, verify it and switch the active reference atomically. |
| Before pilot | Access can drift from the forge; cache wording overstates immediate withdrawal. | Declare the access authority and bounded reconciliation; authorize each managed cache delivery under current policy. |
| Before chat | Citation references do not remove sensitive content from stored answers. | Track answer and history dependencies; reauthorize display, export and every provider send. |
| Before pilot | One process contains all internal roles. | Describe that shared trust boundary and allow process separation when required. |
| Before production | Metrics, recovery, stronger credentials and upgrade handling arrive too late. | Move the operational minimum into the pilot and qualify the production profile before broad deployment. |
| Before capacity commitments | “Any number” of repositories and branches is unbounded. | Publish a measured support envelope with index size, fan-out, concurrency, freshness and recovery limits. |
| Before coding | Reused contracts and general documents are not fully aligned. | Produce the current contract map and a short decision register with source owners. |

The original plan anticipates many of these issues. The proposed improvement is to replace broad assurances with explicit state transitions, policy ownership and observable release criteria.

# 3. Recommended architecture and publication contract

## 3.1 Product and responsibility boundaries

Treat AIRK Remote Server as a separately deployable component of AIRK, with its own supported deployment profiles and release qualification. Keep the engine shared. Avoid embedding server authentication into the existing tokenless local service or exposing that service through a network proxy as the enterprise security boundary. The local service’s same-account trust is intentionally broader than repository-level enterprise authorization.<sup>11</sup>

| Role | Owns | Boundary to preserve |
|----|----|----|
| Control | Repository registration, identity, access policy, jobs, quotas and release metadata | Versioned control records in Postgres; no unreviewed direct index access |
| Ingestion | Forge connection, fetch, commit selection, extraction and candidate builds | Read-only forge credentials; bounded processing of untrusted repository content |
| Publication | Manifest validation, active publication selection, leases and retirement | One commit identity per served publication; old readers remain valid |
| Query | Canonical read execution and evidence delivery | Current authorization at admission and delivery; no source mutation |
| Chat | Optional bounded provider interaction and answer lineage | Current outbound-content policy on every call; no management or execution tools |
| Clients | Browser, local federation, CLI and later direct MCP | Generated contracts and complete native evidence; no independent retrieval semantics |

In a single process these are code responsibilities, not separate security compartments. The process can access its own credentials and address space. Deploy ingestion separately when a customer requires network-facing query processes to hold no forge credentials. Separate chat execution when provider-key custody or outbound-network policy requires it. These changes should reuse the same publication and read contracts.

## 3.2 Publish a complete commit

The Store contract guarantees an atomic SQLite batch and a stable reader transaction. The server plan permits large commit diffs to publish in several batches and temporarily reports an updating state. Those statements do not establish that a multi-call answer can read a complete, immutable repository state throughout the update.<sup>12</sup><sup>,</sup><sup>13</sup>

The proposed server contract should require the following sequence:

1.  Resolve the tracked ref to a full commit identifier and capture the repository’s configuration and source-policy revisions.

2.  Build against an immutable source: a detached, commit-specific checkout initially, or a Git object source when qualified. Do not move the source tree used by active readers.

3.  Apply the full eligible inventory and deletion set to a candidate generation. A large build may use internal batches while remaining unserved.

4.  Verify inventory, extraction outcomes, source identities, required representations and publication metadata. Distinguish known exclusions and failures from complete coverage.

5.  Atomically select the candidate only if the expected predecessor, job ownership and policy revisions still match. Expose the new publication after its files and manifest are durable.

6.  Keep the previous publication available until active read leases and the declared retention interval end. Retire it through the existing ownership and quota disciplines.

AIRK already describes a replacement owner that builds a new incarnation, verifies coverage and compares the prior revision before switching the active slot; failed or canceled work preserves the previous selection. Reuse or generalize that mechanism where suitable, rather than introducing a second publication authority.<sup>14</sup>

An updating branch can continue to serve its previous complete commit while reporting that a newer head is pending. If lexical evidence is ready before vectors, identify both content identity and semantic readiness explicitly. A later semantic publication must remain bound to the same source commit; it must not masquerade as a newer source revision.

## 3.3 Make the proof precise

A server citation should distinguish repository identity, forge instance, Git object algorithm and full commit/blob identifiers; captured-byte hash; extraction and normalization identity; original locator; AIRK publication; and source-policy revision. A Git blob object identifier and a content SHA-256 are different identifiers and must not be compared interchangeably. Materialization can also transform bytes, so the contract must record or prohibit transformations that affect the proof.

For non-text documents, preserve the difference between the original binary and extracted text. The current Store contract retains extraction payloads and does not retain original bytes for every file type. A payload checksum therefore proves payload integrity; it does not, by itself, prove equality to an original Git blob. The server must retain or retrieve the authorized source needed for the verification it claims.<sup>15</sup>

Replace “verification off, with commit metadata” as the enterprise default with a named commit-verification mode. That mode validates the extraction-to-blob binding during publication and preserves it through reads. Until it is implemented and qualified, label results as indexed evidence with their actual verification state.

## 3.4 Coordinate files, jobs and Postgres

Index files and the control database do not share one transaction. Define durable candidate states, an idempotent publish operation, an expected-predecessor check and restart reconciliation. A completed worker must not publish after its lease has been replaced by another worker. Publish a catalog reference only after its complete artifact is durably available. A replica must verify its complete local copy before selecting it. Report later storage or transport unavailability explicitly without substituting another publication. Orphan candidates can be reclaimed only after ownership and active-reader checks.

Before supporting distributed snapshots, specify how to obtain a coherent SQLite and vector-file image while writers exist. A file digest does not make an inconsistent file copy consistent. Use the owning store’s snapshot/backup boundary and verify the complete manifest before any replica selects it. Signed manifests identify the artifact and producer; they do not replace permission checks or demonstrate semantic correctness.

## 3.5 Retain evidence deliberately

Server-side publication retention and laptop snapshot export are separate features. Bring short-lived server pins forward for active turns, paged reads, recovery and upgrades. Keep user downloads deferred and separately authorized.

The plan’s assumption that a Git mirror can always be fetched again needs qualification. Unreachable Git objects can be pruned, so a force-pushed or deleted commit may cease to be recoverable from the forge. Retain required objects or an authorized evidence snapshot for the promised citation interval, and disclose when only the citation identity remains.<sup>16</sup>

# 4. Enterprise identity, access and data policy

## 4.1 Name the authority for each repository

Every registered repository should have a data owner and one declared access model. In a **source-authoritative** model, AIRK access must remain within current forge permissions. In an **enterprise-policy** model, an approved organization policy may deliberately grant access to people without forge accounts. Both can be legitimate; an undocumented union of AIRK grants, directory groups and forge rights is not a coherent policy.

Record the authority, last reconciliation, policy revision, grant origin and review date. Define deny precedence and the behavior when authoritative information becomes stale. Manual grants may be acceptable for a tightly controlled pilot. Production requires an enforceable lifecycle path appropriate to the chosen model, plus visible drift and emergency withdrawal. “Documented drift” alone is insufficient when the promised model is source-authoritative.<sup>17</sup>

Repository-level authorization is a sensible default. Do not treat a protected branch as a confidentiality boundary: GitHub’s protection rules principally govern pushes, deletion, merge conditions and related changes. A connector that supports a genuine finer-grained read boundary must declare and preserve it. AIRK may also impose additional restrictions under enterprise policy, provided all reads, metadata and exports honor them.<sup>18</sup>

## 4.2 Specify withdrawal from detection to delivery

Use separate clocks for detecting an upstream entitlement change and enforcing it inside AIRK. A short OIDC login interval is not a complete lifecycle implementation. Microsoft documents that applications control their own session tokens and that Entra cannot directly revoke an application-issued session. Standard provisioning may run on a 20–40-minute cycle, so SCIM or periodic synchronization must not be advertised as immediate revocation.<sup>19</sup>

Provide an application-level disable operation covering browser sessions, personal tokens, service tokens and new provider calls. Reevaluate current policy at read admission and before delivery; terminate or suppress later stream output when authority changes. Previously delivered bytes cannot be recalled. Define the treatment of already accepted provider requests and cancellation explicitly.

Start read-through federation without persistent result caching unless it proves necessary. If caching is added, partition it by server, organization, principal, effective scope, policy revision, publication and operation. Revalidate current authorization before a managed cache response is delivered. Token expiry and a short cache lifetime do not establish that a repository grant remains valid.

A candidate target is enforcement of an AIRK emergency disable within 60 seconds throughout the deployment, with local dispatch and delivery fences acting as soon as the denial is applied. This is a proposed target to qualify, not a guarantee from the identity provider. Upstream detection latency must be stated separately and matched to the selected integration.

## 4.3 Broaden identity support without multiplying first-release adapters

Retain Entra as the first qualified identity provider, but put the application behind standards-based identity interfaces so another enterprise OIDC provider can be added without rewriting policy. Add SCIM or a documented equivalent when the first production customer requires automated provisioning. Define service principals with named owners, expiry and least privilege; favor short-lived workload credentials where the environment supports them. SAML can be mediated by an identity broker before a native SAML implementation is justified.

Correct the password statement. Current NIST SP 800-63B-4 requires at least 15 characters for passwords used as a single factor; passwords used only within MFA may have a minimum of eight. The plan’s 12-character minimum with optional MFA does not meet that particular requirement. Retain blocked-password checks and the rejection of arbitrary periodic changes and composition rules. Support organization-wide MFA policy and stronger privileged authentication without claiming certification.<sup>20</sup>

## 4.4 Separate administration, reading and disclosure

Bring an auditor role and a repository-maintainer role into the production design. Separate identity administration, connector administration, content reading, provider policy and audit access. A credential administrator should not automatically gain source-reading rights. Sensitive deployments should be able to require a second approval for privileged self-grants or changes that permit external disclosure.

Use distinct policy decisions for reading evidence, sending it to a model, exporting a result, downloading a whole snapshot and administering a repository. The defaults should minimize disclosure while leaving ordinary authorized retrieval straightforward. Directory groups can supply policy inputs; the enforcement owner must remain explicit.

The tokenless local MCP endpoint needs an enterprise-controlled rule. Preserve the plan’s default-off remote exposure and require the supported local client to honor an organization restriction on forwarding, with no user setting that overrides it. This controls the supported integration; it cannot prevent an authorized user or another process holding that user’s credentials from retransmitting accessible content. Offer a scoped authenticated local connection for managed agents, drawing on the existing turn-scoped Workbench pattern. Record the authenticated user or service identity separately from a reported agent label. A shared user credential cannot establish which local process made a request.<sup>21</sup><sup>,</sup><sup>22</sup>

## 4.5 Classify and delete derived content

Attach a classification and allowed-destination policy to each repository, with enforceable additional source exclusions where needed. Apply policy before indexing and before disclosure. Excluded files, secrets, source text and derived summaries should not enter telemetry accidentally. Preserve the plan’s warning that pattern-based secret filtering is not a complete detector.

Maintain a data inventory covering mirrors, candidate and served indexes, result caches, conversations, embeddings, audit records, backups and downloads. Define withdrawal, retention, deletion and any required hold behavior for each class. A repository purge must report what has been removed, what remains under retention, what expires from backup later and what previously exported copies cannot be recalled. Avoid promising deletion from a model provider beyond the applicable contract and technical capability.

# 5. Federation and enterprise evidence use cases

![Enterprise evidence federation workflows](enterprise-evidence-federation-workflows.png)
## 5.1 Preserve local context and remote identity

Keep local working-tree evidence distinct from committed remote evidence. Use a stable repository identifier and explicit local-to-remote mapping rather than relying only on a URL string; repositories can be renamed, mirrored or reached through different URL forms. Compare equivalent content hashes under a known normalization policy before collapsing a display row. Retain every original member and citation.

A missing local result does not necessarily mean the file is absent from the checkout: it may be excluded, not indexed or outside the queried scope. Use separate states for confirmed absence, unavailable local coverage and unknown comparison. Remote evidence should never silently substitute for the file a coding agent intends to edit. Identical local and remote hits should not be described as independent corroboration.

Retain the existing per-member publication vector and complete native result semantics. Concurrent remote fan-out needs bounded concurrency, a global resource allowance and deterministic composition under the original deadline. It should not give each member the entire request budget. Preserve explicit unavailable-member outcomes and conservative retry rules.<sup>23</sup>

The documented composition limit is 32 unique indexes and a 64 KiB canonical body. Confirm these against the frozen implementation during discovery. A catalog of thousands of repositories is not permission to search all of them in one request. Offer authorized metadata discovery, saved scopes and explicit staged narrowing. An omitted-member list must not reveal repositories the caller cannot discover, and a narrowed search must not imply organization-wide completeness.<sup>24</sup>

## 5.2 Add named release baselines

Introduce a later, immutable release evidence manifest: a deliberately selected set of repository commits, AIRK publications, policy identities and artifact references for a system release. This supports questions about the composition actually deployed, rather than whatever each default branch happens to contain today.

A multi-repository publication vector is not a simultaneous global snapshot. The manifest records an approved combination; it does not claim all branches moved atomically. Preserve the identity of the person or automation that assembled it and the separately verified authority of any approval. Retention of its source evidence must be a declared service option.<sup>25</sup>

## 5.3 Prioritize workflows a team can evaluate

Pilot cross-service dependency investigation, onboarding to unfamiliar repositories, QA test selection, incident investigation and architecture review. Later add explicit comparison of two retained release baselines, with evidence of changes and coverage gaps. Distinguish syntactic references and retrieved candidates from proven runtime dependencies; do not label an incomplete search a complete impact analysis.

For CI and cloud agents, offer bounded machine-readable evidence with caller identity and provenance. When direct remote MCP is introduced, qualify the selected HTTP authorization profile and discovery flow with actual clients. A proprietary bearer-token route alone should not be described as universal MCP interoperability; the current MCP authorization specification includes protected-resource and authorization-server discovery requirements.<sup>26</sup>

Keep ticketing, pull-request annotations and message delivery outside the initial read-only service. A later connector may export evidence or create an explicitly authorized record through a distinct action interface, with its own audit and permission contract.

# 6. Chat as a controlled evidence consumer

The bounded tool loop, closed read-only tool list, citation handles, explicit provider selection and per-turn limits are good starting points. Three parts of the proposal need a stronger contract before chat is offered to enterprise users.<sup>27</sup>
![AIRK controlled evidence chat](controlled-evidence-chat.png)
## 6.1 Authorize the whole outbound context

Before every model call, evaluate user input, retained messages, summaries and tool results against current access and destination policy. A conversation that was permitted at creation may no longer be permitted after a grant, classification or provider policy changes. A summary of restricted material remains derived from that material.

Bind policy to the actual endpoint, deployment and relevant processing terms, rather than only the provider’s brand. Define allowed regions, retention arrangements, external versus internal processing and permitted data classifications. Support chat-disabled repositories. Apply conservative handling to pasted content whose source lineage is unknown, under the organization’s chosen disclosure policy.

The server web UI should explain what will be sent and to whom. The original rationale that no evidence preview is needed because no agent is launched overlooks transmission to a model provider. A manual preview need not be mandatory for every tool result, but enterprises should be able to require a reviewed evidence set or block external transmission entirely. The ordinary sources panel should show which excerpts were actually sent, subject to current access.

## 6.2 Treat conversation text as derived repository data

Replace the statement that reference-only tool storage prevents conversations from retaining source. Assistant responses can quote code or disclose sensitive conclusions, and user questions can include source. Store the repository and policy dependencies of each turn and generated summary. If reliable fine-grained lineage is unavailable, conservatively bind the entire answer to every repository supplied as context.

Reauthorize affected content before displaying history, exporting it or sending it again. Withholding an affected turn is a safer initial behavior than attempting unqualified semantic redaction. Disabling a citation link alone is insufficient. Define deletion, retention and any disclosed compliance-access role across messages, caches, backups and provider records.

## 6.3 Measure support for claims and reserve cost

Valid citation handles establish that an identifier came from a tool result. They do not establish that the cited passage supports the answer. Use frozen, independently reviewed questions covering supported answers, missing evidence, contradictory branches, partial coverage, ambiguous symbols and outdated publications. Score retrieval usefulness, citation accuracy, supported claims and appropriate abstention separately.

Narrow the prompt-injection assurance to properties the server can enforce: allowed operations, current scope, permitted outbound destinations, rendered content and resource limits. Read-only tools do not prove the answer is true or that a model cannot reveal other content it was authorized to receive. Use adversarial-content fixtures to qualify the controls, without presenting them as universal immunity.

Reserve a conservative token or monetary allowance before each provider request, then reconcile actual usage. Concurrent turns must not each spend the same remaining budget. Keep uncertain calls reserved until settled or explicitly reconciled. Record the sum of all calls in a turn, including repeated history, retries and cached-input accounting where supported. Define a measured maximum overshoot rather than promising an absolute cost ceiling without a provider-enforceable bound.

Qualify each adapter’s tool calls, streaming, cancellation, usage and failure behavior. A server claiming OpenAI-compatible syntax is not automatically interchangeable across all those features. Support an approved internal endpoint and a search-only configuration from the start of the relevant deployment profile.

# 7. Operations, deployment and enterprise readiness

## 7.1 Support profiles instead of a universal deployment promise

Define three initial profiles: a single-host pilot, a managed enterprise installation, and a disconnected installation. Only advertise a profile after its installation, normal operation, upgrade and recovery paths have been exercised. Kubernetes should be available when the customer operates it; it should not be a prerequisite for a small supported installation.

The pilot needs a signed, versioned image or equivalent supported package, non-root runtime, bounded writable locations, health and metrics, backup instructions and a tested restoration path. The managed profile adds the chosen identity lifecycle integration, external audit destination, supported secret management, capacity limits and a maintenance/support policy. High availability is a further capability, not something implied by a StatefulSet or several replicas.

For disconnected operation, qualify the complete dependency chain: internal forge, internal identity or deliberate local authentication, bundled models and web assets, private certificate trust, image distribution, signature verification, updates and support diagnostics. “Self-hosted model” alone is insufficient. Supply a release bundle with manifests, licenses, software and model inventories, signatures and the verification material needed offline. Sigstore documents a bundle format supporting offline verification; AIRK must still pin and qualify its actual verifier and trust material.<sup>28</sup>

Document outbound connections and support enterprise proxies and internal certificate authorities. Disable external telemetry and runtime downloads in the disconnected profile. Test it with external connectivity unavailable, including restart and restoration.

## 7.2 Resolve applicable resource risks before shared use

The deployment roadmap calls for fixing Linux memory accounting before recommending long-running containers. The known-issues record instead defers that local-product issue unless users report it. It also records a missing logical storage-quota check in the plain writer and residual scorer-admission concerns under heavy indexing. These choices need a new applicability decision for a shared server.<sup>29</sup><sup>,</sup><sup>30</sup>

Demonstrate sustained indexing and concurrent reads under a representative container memory limit, full-disk pressure, large deltas and model demand. Verify that control and ordinary search remain responsive, optional scoring degrades explicitly, and actual storage admission protects required headroom. A UI quota value is not proof that every writer enforces it.

Include staging generations, retained readers, model copies, Git data, temporary extraction and snapshot transfer in the resource reservation. Define fairness across repositories and users so a bulk reindex cannot consume all useful capacity. Publish cold-index as well as warm-index latency.

## 7.3 Recover usable, authorized service

Define recovery-point and recovery-time objectives for usable authorized search, not just a running Postgres process. The backup set includes control data, secrets or recoverable secret references, configuration and any source/publication material required to meet the evidence-retention promise. Index backups remain optional only if a measured rebuild can meet the agreed objective and the required source is still available.

Exercise restoration from a lost host or volume. Reconcile current identity and entitlement policy before serving restored content. Restoring an older database must not silently reactivate revoked credentials or grants. When current revocation state cannot be established, invalidate affected credentials and require reauthorization.

Bring rebuild-beside-and-switch forward for supported server upgrades. Record the client/server schema compatibility window, permitted format combinations, migration preflight, rollback boundary and recovery procedure. A rollback of application code is not automatically a rollback of a control-data migration. The initial pilot may use a declared maintenance window; production commitments must reflect the qualified path rather than an assumed zero-outage upgrade.<sup>31</sup>

## 7.4 Make audit and operational evidence durable

Preserve the plan’s content-free logging default and structured audit export. Add event sequence and delivery state so an operator can distinguish emitted, exported and missing audit records. Send required audit evidence to storage outside ordinary application-administrator control. A hash chain stored beside the application cannot by itself prevent deletion or truncation.

Define the response to an unavailable audit sink. A customer may require sensitive operations to wait, or permit bounded local spooling with an alert. Bound the spool and make that policy explicit. Exclude credentials and source text from ordinary telemetry; use a separately authorized, redacted diagnostic bundle for support.

Do not treat a Kubernetes Secret object as equivalent to a managed vault. Kubernetes documents that Secret objects are unencrypted in etcd by default. The supported profile must specify encryption, key custody, access restrictions and rotation, or use an appropriate external secrets manager.<sup>32</sup>

## 7.5 Package the evidence customers need

Provide a supported-platform and integration matrix, release manifest, dependency/model license inventory, SBOM, signature-verification instructions, vulnerability-reporting channel, patch policy and end-of-support policy. Assign an operating owner and define incident severity and support response expectations before offering a production service.

The compact desktop UI can remain. Add an accessibility target, such as WCAG 2.2 AA, and qualify keyboard navigation, focus, labels, contrast, zoom/reflow and accessible authentication. Document applicable exceptions honestly; selecting a target does not establish conformance.<sup>33</sup>

Map customer control requirements to implementation evidence. Do not infer SOC 2, ISO 27001, NIST or FIPS status from a design checklist. More demanding retention, key-management or validated-cryptography profiles should be separately scoped when a real customer requires them.

# 8. Integration with the rest of AIRK’s roadmap

The server should use a bounded set of enabling changes from the surrounding roadmap. It should not require every refactor or adjacent product idea to finish first.

| Roadmap item | Implication for the server | Recommended disposition |
|----|----|----|
| Architecture | Generated package inputs, request-schema validation, deterministic test seams and narrower dependencies reduce integration risk. | Adopt steps 1, 3–5 and necessary parts of 7; pilot the operation/authorization catalog. Avoid linking broad local service dependencies for convenience. |
| Cleanup | Unreachable Management pages still contain helpers used by live screens. | Extract shared helpers and prove reachability before reuse. Do not copy fixture-only screens into the server. |
| Deployment | Containers lack a published supported image; resource and operator guidance need work. | Align the server package with signing, container qualification and recovery work. WSL packaging can remain independently useful. |
| Ideas | Product questions, evidence labels, installed journeys, decision records and real-user pilots are explicit priorities. | Make them discovery deliverables and release criteria, rather than additional features. |
| Tasks | The proposal treats tasks as primary data; its task approvals inherit the local model’s explicitly unverified authority. | Reserve stable task/evidence references. Design any shared mutable task service separately with authenticated authors and authority. |
| Pairing | The proposal distinguishes recording a pair from automatically running it. | Use paired contract review and build/verify practices; preserve independently required review. Keep server orchestration out of scope. |
| Orca | The proposed plugin consumes local AIRK through the CLI and maps worktrees explicitly. | Let it inherit remote evidence through federation; avoid a second credential store or Orca-specific retrieval API. |
| Known issues | Resource fairness, quotas, contention and installed UI failures affect shared use differently. | Reassess the relevant failures against server journeys and qualify the installed artifact. Do not inherit local risk acceptance automatically. |

These recommendations follow the specific stages and boundaries in the roadmap, rather than treating the roadmap as an approved integrated program.<sup>34</sup><sup>,</sup><sup>35</sup><sup>,</sup><sup>36</sup><sup>,</sup><sup>37</sup><sup>,</sup><sup>38</sup><sup>,</sup><sup>39</sup>

A later collaboration capability can publish selected tasks, decisions and review evidence to a shared service. It must distinguish the authenticated actor, the reported agent/model, the event observer and the person with authority to accept the work. Moving local task records into Postgres does not establish those identities. Preserve external issue trackers as the system of record where the customer already relies on them.

For Orca and remote development, an indexed branch on the server does not prove the current contents of an SSH or WSL checkout. Keep “different checkout,” scope and coverage disclosures visible. Pairing and Orca can progress independently of the server’s initial search pilot.

# 9. Proposed delivery program

Each phase below produces a usable result and a reviewable decision. Sequence by dependency and customer value, not by a commitment to complete every later option.

| Phase | Deliverable | Exit evidence |
|----|----|----|
| 0\. Baseline and feasibility | Current contract map, one pilot team, representative questions, authority/data policy, workload measurements and signed scope decisions | Sponsor can decide whether measured benefit and operating cost justify a pilot; unresolved correctness decisions are explicit |
| 1\. Shared search pilot | One qualified deployment, one forge, Entra or the chosen identity profile, immutable publications, search, file reads, grants, audit and basic operations | Real users find evidence across repositories; every surface preserves authorization and commit identity; restore and update procedures work |
| 2\. Local federation | Remote catalog entries, read-through member adapter, bounded concurrency, origin comparison and enterprise policy for local exposure | Complete-result parity across real clients; partial/offline and withdrawal behavior meet the stated contract |
| 3\. Production readiness | Authoritative identity lifecycle, required role separation, capacity envelope, supported upgrades, audit export and operating/support agreement | Installed qualification and recovery evidence meet the selected production profile; relevant known risks have dispositions |
| 4\. Optional chat | One qualified provider, bounded tools, complete-context egress checks, history lineage, budget reservations and claim-support evaluation | Useful supported answers and honest insufficiency; current access and destination policy hold throughout each turn |
| 5\. Evidence retention and export | Named release baselines, retained evidence packages and optional laptop snapshots | Retention, export authorization, integrity, offline limits and deletion behavior are demonstrated |
| 6\. Scale and broader integration | Derived-work reuse, object-source adapter, extra forges/identity providers, isolated roles, placement and HA where needed | Each item satisfies a measured constraint or a named customer requirement |

Move a capability earlier when it is a prerequisite for the selected customer. Credential separation can be required in Phase 1. Derived-work reuse may be necessary if discovery shows that branch indexing is otherwise uneconomic. A disconnected customer needs that profile before adoption. The phase numbers do not authorize bypassing a dependency.

Basic metrics, restoration and publication retention belong in Phase 1. Full operational agreements and the supported compatibility window belong before production. Downloadable snapshots, broad multi-forge support, overlay indexes and a new retrieval engine remain optional. Chat can be evaluated after shared retrieval works, while production release remains subject to its applicable gates.

The discovery package should contain one page of product intent, a contract-and-authority map, a reproducible workload manifest, measured capacity and cost, a prioritized risk register, a pilot backlog and a clear go/change/stop recommendation. Use existing engine measurements and bounded feasibility experiments; this phase does not authorize the complete product build.

# 10. Qualification and acceptance

## 10.1 Candidate pilot objectives

The numbers below are starting targets for agreement with a pilot sponsor. They are neither measurements nor promises. Freeze hardware, source commits, eligible file counts, vector counts, update sizes, query mix and concurrency before evaluation. Preserve failures as outcomes rather than removing them from the latency sample.

| Area | Proposed pilot criterion | Evidence required |
|----|----|----|
| User value | Representative architect, developer and QA users can answer agreed cross-repository questions with checkable sources | Baseline and assisted task results, source relevance and time to a checked answer |
| Publication | No mixed-commit or falsely verified result in the independently enumerated qualification cases | Large updates, failed builds, force-push, deletion, concurrent read and restart cases |
| Access | All defined denial cases pass on every read, history, cache and export surface | Independent role/repository matrix and withdrawal during an active request |
| Revocation | AIRK emergency disable reaches all serving roles within 60 seconds; upstream detection bound is separately declared | Timed application-disable, group-change and stale-authority observations |
| Search | On selected pilot hardware, p95 at or below 2 seconds lexical and 4 seconds hybrid, without reranking, for scopes of up to eight indexes and ten concurrent readers | Mixed query/indexing workload; cold and 32-member cases reported separately |
| Freshness | Candidate p95 of five minutes from observing an ordinary branch update to searchable publication | Measure detection delay separately and include it in total push-to-searchability; declare delta size and report full rebuild separately |
| Recovery | Candidate control-data RPO of 15 minutes and usable-search RTO of four hours | Restore of the largest admitted pilot corpus, secrets, policies and serving publications |
| Cost | All provider calls accounted for; reservations bound concurrent commitments | Usage reconciliation, interrupted-call handling and measured overshoot if any |

If the first measurements do not support these values, change the capacity envelope, deployment or product promise before release. Do not loosen correctness or permission criteria to make a performance chart pass.

## 10.2 Exercise the boundaries that matter

Qualification should include commit movement during a read, partial extraction, canceled indexing, exhausted disk reservations, old and new client schemas, denied members in a combined query, a provider becoming unavailable, a policy changing during chat and a database restored from an older point. Use harmless, controlled fixtures and independent expected outcomes.

Compare complete canonical results through actual REST, browser, CLI, local MCP/federation and later remote MCP paths, normalizing only documented transport identity and timing. Renderer mocks do not establish transport parity. Keep source tests, transport checks, installed journeys and production-profile evidence separately labeled, following AIRK’s existing evidence discipline.<sup>40</sup>

For retrieval and model changes, measure relevance and downstream usefulness on a frozen set before replacing the engine or encoder. A matching pipeline digest establishes declared compatibility; bit-for-bit numerical reproducibility across hardware requires its own evidence. Retain the exact scan as the oracle when evaluating approximate retrieval, and verify quality under real permission filters.

# 11. Capacity, cost and delivery realism

## 11.1 Size the working set

Replace “any number” with a support envelope covering repositories, tracked branches, source and extracted bytes, vector rows, concurrent builds, active readers, query fan-out and update rate. The number of registered branches alone is not a useful memory forecast.

The plan’s 384-dimensional FP32 vectors require 1,536 bytes per row before other data. The following arithmetic illustrates the consequence; it is not a measurement of AIRK’s evaluation repositories.<sup>41</sup>

| Illustrative open indexes | Rows per index | Raw vector bytes | Approximate GiB |
|---------------------------|----------------|------------------|-----------------|
| 1                         | 100,000        | 153,600,000      | 0.143           |
| 300                       | 100,000        | 46,080,000,000   | 42.9            |
| 3,000                     | 100,000        | 460,800,000,000  | 429.2           |

These figures exclude extraction payloads, SQLite pages, models, process memory, caches and simultaneous old/new generations. Opening indexes on demand can lower the active working set but introduces cold-start costs. Replicas that each load the same full corpus multiply memory requirements. A larger deployment needs explicit placement, routing and cache policy; replication alone is not sharding.

Measure branch similarity before choosing the repository-wide extraction/embedding cache. Keep its identity bound to prepared input, pipeline and source policy, with access isolation at the appropriate repository or stricter boundary. Overlay indexes remain a later optimization because they change masking, ranking and retention semantics.

## 11.2 Use a complete cost model

Retain the original cloud-cost table only as a dated planning scenario, not a price quotation or a supported capacity claim. Include compute, database, durable and temporary storage, backup, transfer, observability, identity integration, operational labor and support. State whether the expected deployment is cloud, on-premises or customer-operated.

The plan’s illustrative token arithmetic is correct: 25,000 input tokens at USD 3 per million plus 1,000 output tokens at USD 15 per million is USD 0.09. At 42,000 such turns the result is USD 3,780. It is valid only if those token counts represent the total billed input and output across the complete turn; multiple tool rounds can repeatedly send history. Actual provider prices and contract terms must be obtained for the selected deployment.<sup>42</sup>

The discovery report should show cost per newly indexed branch, cost per incremental update, cost per useful checked answer and the cost of restoring service. Infrastructure spend alone misses the expense of operating and qualifying an enterprise product.

## 11.3 Treat the schedule as conditional work

The original phases 0–5 total 29–46 implementer-weeks by simple addition, before the open-ended split-and-extend phase. That range is not a validated estimate. With one implementer, the independence of federation and chat does not itself create calendar parallelism.<sup>43</sup>

Reestimate after discovery by work package and risk: publication/ingest, identity and policy, API/UI, local federation, operations and optional chat. Identify the sponsor, engineering owner, identity/forge administrator, operating owner and independent reviewer. People may fill more than one role, but review and approval authority must remain clear. Include time for integration, installed qualification, documentation, customer onboarding and support readiness.

The recommended scope reduction is to prove shared search and federation first. Defer broad adapters, general collaboration, downloadable source and new engines unless they determine the pilot’s value. This preserves a meaningful stopping point after a useful product has been demonstrated.

# 12. Decisions and acceptance of the proposal

The original proposal correctly identifies owner-controlled exceptions for an external control database, a new server executable, network trust, provider access and a bounded chat loop. Keep those decisions explicit. Approval to review this proposal is not approval to implement every exception.<sup>44</sup>

| Decision | Recommended default | Evidence or exception needed |
|----|----|----|
| First customer and workflow | Cross-repository search for one real team, followed by local federation | Agreed questions, baseline effort and a willing pilot owner |
| Product boundary | Shared engine, separately deployable authenticated server | Current contract map and qualified release profile |
| Storage | Existing retrieval store; Postgres for control data | Measured capacity before adding another engine |
| Publication | Immutable commit build and active-reader retention from the pilot | Complete-commit and restart evidence |
| Access authority | Explicit policy per repository; source-authoritative where promised | Lifecycle integration, freshness limit and withdrawal tests |
| Identity and forge | One qualified combination first, preferably the pilot’s existing enterprise systems | Customer requirement before additional adapters |
| Local exposure | Remote access off on tokenless MCP by default and governed by organization policy | Scoped authenticated alternative for managed agents |
| Chat | Optional, initially disabled until its controls and value are qualified | Endpoint/data policy, history lineage, quality and cost evidence |
| Downloads and history | Server pins first; user exports and longer retention separately enabled | Data-owner permission, deletion limits and retention obligations |
| Production support | Supported compatibility window and operating agreement | Restore, upgrade, diagnostics and patch evidence |

Approve Phase 0 with this narrower enterprise contract. At its conclusion, proceed only if the team can name the users, prove the core publication and authorization design, and show a plausible operating envelope. The resulting first product should let people and their existing agents obtain reliable shared evidence while retaining AIRK’s clear separation between evidence, reasoning and authority to act.

# Appendix A. Source inventory

All repository references in the footnotes are pinned to commit 20d5f30bc9efcdfefdc3de1564220bf0b46bb75d. The attached plan was read in full and compared with the branch copy. External documentation was consulted on 12 December 2026. A source’s current URL may change after that date; the external standards and protocol versions used are named in the relevant notes.

| Source group | Reviewed material | Purpose |
|----|----|----|
| Proposal and roadmap | remote-server.md; README.md; architecture.md; cleanup.md; deployment.md; ideas.md; orca.md; pairing.md; tasks.md; ui-known-issues.md | Full proposal review, dependencies, scope and sequence |
| General product guidance | Root README.md and AGENTS.md; docs/README.md; AI orientation, overview, how-it-works and trust-and-scope; architecture guide; operations; release 1.9 status | Product identity, authority, source-versus-release distinction and deployment assumptions |
| Owning contracts | Store index contract; Core combined-read contract; Kernel indexing contract; combined-read product guide and rework design; embedded-model documentation | Publication, provenance, scope, budgets and capacity assumptions |
| Enterprise primary sources | NIST SP 800-63B-4; Microsoft Entra access revocation; Git and GitHub documentation; Kubernetes Secrets; Sigstore verification; MCP authorization; W3C WCAG 2.2 | Specific corrections and interoperability or deployment requirements |

# Appendix B. Requirements and evidence register

This register converts the review into an initial backlog. “Pilot” means before a shared pilot is represented as meeting the proposed contract; “production” means before a customer relies on the supported production profile. Optional features carry their own gate.

| ID and stage | Requirement | Completion evidence |
|----|----|----|
| E01 Pilot | Reconciled baseline and owning contracts | Dated map of local behavior, remote changes, schemas and qualification status |
| E02 Pilot | One verified commit per publication | Large-delta, cancellation, crash and concurrent-reader cases preserve a valid active publication |
| E03 Pilot | Immutable source and transformation identity | Blob, captured bytes, extracted payload and locator bindings verified for supported file types |
| E04 Pilot | Publication/job recovery across files and Postgres | Restart reconciliation and stale-worker fencing preserve the correct selected generation |
| E05 Pilot | Explicit entitlement authority | Approved repository policy, reconciliation age, denial precedence and stale-authority behavior |
| E06 Pilot | Bounded access withdrawal | Timed deny propagation across sessions, tokens, streams, histories and any cache in scope |
| E07 Federation | Enterprise policy for local forwarding | Default-off remote exposure and tested scoped authenticated access |
| E08 Federation | Complete native-result parity | Real transport comparisons preserve origin, coverage, errors and original deadlines |
| E09 Pilot | Enforced storage and memory admission | Sustained mixed workload under declared memory/disk limits, with explicit degraded outcomes |
| E10 Production | Recoverable usable service | Restore meets the agreed RPO/RTO and does not revive stale authority |
| E11 Production | Supported upgrades and compatibility | Preflight, staged replacement, client-skew and rollback/recovery evidence |
| E12 Production | Durable audit and controlled diagnostics | External audit delivery, outage behavior and redacted support bundle checks |
| E13 Chat | Complete-context access and egress policy | Policy changes affect history reuse, tool results, generated summaries and provider sends |
| E14 Chat | Sensitive conversation lineage | Revoked dependencies block affected content on display, export and reuse |
| E15 Chat | Quality and cost qualification | Frozen claim-support evaluation, abstention cases and concurrent budget reconciliation |
| E16 Export | Controlled retention and downloads | Publication leases, export permission, integrity, expiry and deletion limits demonstrated |
| E17 Profile-specific | Disconnected deployment | Offline install, search, optional chat, restart, upgrade and restore exercise |
| E18 Production | Procurement and operating evidence | Supported matrix, release/SBOM/model inventory, accessibility assessment and support policy |

The register should become the approved campaign’s acceptance record, with named owners and receipts attached to completed items. It is a proposed backlog, not a representation that the work has been performed.

## Sources

1. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Summary; Architecture options; Security and identity; Phased delivery; commit 20d5f30bc9.
2. Ioka LLC, “[Roadmap](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/README.md),” Proposal status and complete roadmap inventory; commit 20d5f30bc9.
3. Ioka LLC, “[Plain index store (airk-index/1)](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/crates/airk-store/src/index/CONTRACT.md),” Guarantees; Publication rules; commit 20d5f30bc9.
4. Ioka LLC, “[AIRK Architecture](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/architecture/airk-architecture.md),” Sections 4 and 9; commit 20d5f30bc9.
5. Ioka LLC, “[Combined read contracts and retry decisions](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/crates/airk-core/src/combined_reads/CONTRACT.md),” Retry binding; commit 20d5f30bc9.
6. Ioka LLC, “[Combined Project reads](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/product/interfaces/combined-reads.md),” Opening description and selection observation; commit 20d5f30bc9.
7. Ioka LLC, “[AIRK 1.9.0 release record](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/releases/release-1.9.0.md),” Status and installed gate; commit 20d5f30bc9.
8. Ioka LLC, “[Known risks after 1.9](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/ui-known-issues.md),” Installed suite on 1.8.233; commit 20d5f30bc9.
9. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Retrieval engines; Where the code would live; commit 20d5f30bc9.
10. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Local service integration; Guarantees preserved; commit 20d5f30bc9.
11. Ioka LLC, “[Trust and scope](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/ai/trust-and-scope.md),” The boundary; What each caller is trusted with; commit 20d5f30bc9.
12. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Data flow from fetch to published index; Verification against a commit; commit 20d5f30bc9.
13. Ioka LLC, “[Plain index store (airk-index/1)](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/crates/airk-store/src/index/CONTRACT.md),” Guarantees and snapshot lifetime; commit 20d5f30bc9.
14. Ioka LLC, “[Current indexing contract](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/crates/airk-kernel/src/current/indexing/CONTRACT.md),” Explicit vector-engine replacement; commit 20d5f30bc9.
15. Ioka LLC, “[Plain index store (airk-index/1)](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/crates/airk-store/src/index/CONTRACT.md),” Mapping of the current index: payloads; Private projections and integrity; commit 20d5f30bc9.
16. Git project, “[git-gc documentation](https://git-scm.com/docs/git-gc),” Unreachable objects and pruning; accessed December 12, 2026.
17. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Roles and per-repository access; commit 20d5f30bc9.
18. GitHub, “[About protected branches](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches),” About branch protection rules; accessed December 12, 2026.
19. Microsoft, “[Revoke user access in Microsoft Entra ID](https://learn.microsoft.com/en-us/entra/identity/users/users-revoke-access),” Session tokens; When access is revoked; Best practices; accessed December 12, 2026.
20. National Institute of Standards and Technology, “[NIST SP 800-63B-4: Authentication and Authenticator Management](https://pages.nist.gov/800-63-4/sp800-63b.html),” Section 3.1.1.2, Password Verifiers; accessed December 12, 2026.
21. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” The tokenless local endpoint; commit 20d5f30bc9.
22. Ioka LLC, “[AIRK 1.9.0 release record](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/releases/release-1.9.0.md),” Per-turn AIRK tools for Workbench agents; commit 20d5f30bc9.
23. Ioka LLC, “[Combined read contracts and retry decisions](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/crates/airk-core/src/combined_reads/CONTRACT.md),” Member execution time; Member publication observations; Retry binding; commit 20d5f30bc9.
24. Ioka LLC, “[Combined Project reads](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/product/interfaces/combined-reads.md),” Composition and canonical response budgets; commit 20d5f30bc9.
25. Ioka LLC, “[Combined Project reads](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/product/interfaces/combined-reads.md),” Publication vectors and comparison limits; commit 20d5f30bc9.
26. Model Context Protocol, “[Authorization, specification 2026-07-28](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization),” Protocol requirements; Authorization server discovery; accessed December 12, 2026.
27. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Chat design; Conversation storage and privacy; commit 20d5f30bc9.
28. Sigstore, “[Verifying Signatures](https://docs.sigstore.dev/cosign/verifying/verify/),” Bundle format and offline verification; accessed December 12, 2026.
29. Ioka LLC, “[Deployment after 1.9: WSL, Linux and the container](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/deployment.md),” Container; Linux; commit 20d5f30bc9.
30. Ioka LLC, “[Known risks after 1.9](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/ui-known-issues.md),” Follow-ups from the 1.9 CI fixes; Linux file cache and memory admission; commit 20d5f30bc9.
31. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Backups; Upgrades and index rebuilds; commit 20d5f30bc9.
32. Kubernetes, “[Good practices for Kubernetes Secrets](https://kubernetes.io/docs/concepts/security/secrets-good-practices/),” Configure encryption at rest; accessed December 12, 2026.
33. World Wide Web Consortium, “[Web Content Accessibility Guidelines (WCAG) 2.2](https://www.w3.org/TR/WCAG22/),” Accessibility and conformance requirements; accessed December 12, 2026.
34. Ioka LLC, “[Restructure the code to make change safer](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/architecture.md),” The steps; Order and size; commit 20d5f30bc9.
35. Ioka LLC, “[Cleanup after 1.9](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/cleanup.md),” They are not cleanly separate; Proposed approach; commit 20d5f30bc9.
36. Ioka LLC, “[What the last two months teach, and ideas for what comes next](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/ideas.md),” Ideas 1–3, 10–16; commit 20d5f30bc9.
37. Ioka LLC, “[A task index for AI agents](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/tasks.md),” Storage and indexing; Human review and approval; Security and scope; commit 20d5f30bc9.
38. Ioka LLC, “[First-class AI pair programming](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/pairing.md),” How Workbench and recording could support pairing; commit 20d5f30bc9.
39. Ioka LLC, “[An Orca plugin for AIRK](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/orca.md),” Design rules; Which worktree maps to which index; Recording agent activity; commit 20d5f30bc9.
40. Ioka LLC, “[Working on AIRK](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/AGENTS.md),” Source and architecture: canonical read parity; Validation and completion; commit 20d5f30bc9.
41. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” What exists today; Scaling; commit 20d5f30bc9.
42. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Cost by tier; commit 20d5f30bc9.
43. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Phased delivery: phase sizes; commit 20d5f30bc9.
44. Ioka LLC, “[An AIRK Remote Server](https://github.com/iokaio/airk/blob/20d5f30bc9efcdfefdc3de1564220bf0b46bb75d/docs/roadmap/remote-server.md),” Decisions this proposal needs before any work; Open questions for the owner; commit 20d5f30bc9.

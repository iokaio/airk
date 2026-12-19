# Deterministic project profile for AIRK 1.10.0

[Plan and decisions](../drastically-simplify.md) · [Design gallery](README.md) · [Installer sequence](implementation-plan.md#internal-installer-sequence)

## Build a project profile from indexed evidence

**The first answer should tell a reader where to look, why that location matters and what AIRK could not establish.** See the [project overview mock](overview.png) and [example agent response](mcp-and-skills.md#how-an-agent-would-use-the-profile). A developer opening an unfamiliar project and a coding agent starting a task should be able to use the same small, cited overview. For an exact symbol or known cell, go straight to the relevant read. An overview is optional.

The four supplied TheProject notes describe a router, group briefs, per-repository maps and two skills. Their useful idea is to start with the most relevant component and follow evidence outward. The archive omits the underlying maps, repositories and execution evidence. Its reported savings remain unverified. AIRK can derive this view from the index without maintaining a second documentation tree.

### What ships first

| Stage | Output | Limit |
| --- | --- | --- |
| Foundation in 1.9.204 | Group and repository boundaries, languages, explicit frameworks, solutions, packages, manifests, dependencies, entry points, tests, guidance and Office locations. | Report which signals were observed. A directory without a recognized manifest can still be useful. |
| Supported relationships in 1.9.205 | Declared project references, imports, interface and schema references, direct producer and consumer evidence, requirement mentions and test links. | Publish support by language and format. Return unresolved or unavailable when evidence is insufficient. |
| Later experiments | Cross-language inference, architectural pattern classification, inferred deployment topology and design-rule violations. | Keep these out of release acceptance. In 1.10 a deployment focus can list actual declarations and their locations. |

Keep the recognition rules in the existing Rust owners. Each rule identifies its version, supported input and bounded work, claims and citations it may emit, and conditions that make it abstain. To add a framework, supply a recognizer and examples that should and should not match. Run it on approved indexed facts. Route its output through the shared profile format so ranking and client code can stay unchanged. Test repeatability, contradictory evidence and invalidation when the rule version changes.

### Start with the existing repository map

AIRK already has a [bounded session map](../../crates/airk-core/src/agent_assist/map.rs). The [kernel implementation](../../crates/airk-kernel/src/agent_assist/map.rs) summarizes languages, test projects, command templates, folders and likely entry points. Its [tests](../../crates/airk-kernel/tests/session_map.rs) cover deterministic output, size limits and exclusion of planted instructions. The [existing contract](../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a8-the-session-map-airkagentmap1) describes a text map for hooks and CLI use. It is outside the current public MCP catalog.

Reuse the structural rules and bounded reads. Replace automatic delivery with an explicit request. Build structured claims once in Rust and render them as a Workbench overview, CLI text, Markdown, JSON or an MCP result. Do not parse the old human-readable summary to recover facts. Keep the legacy representation separate until dependencies have migrated.

### The compact briefing

A person or coding agent can begin with [the terminal briefing](console-brief.png). **Copy briefing** in [Overview](browser-overview.png) previews the same Markdown for user review. It sends nothing. The agent can skip orientation when it already knows the exact file or requirement.

```console
rk overview --brief --in group:Payments
rk overview --brief --in group:Payments --json
rk overview --brief --in group:Payments --markdown
```

Propose `brief=true` on `project_overview`. This is a compact rendering of the same evidence and access checks. Include the resolved locations, revision and index status first. Then give the stack, a short list of components and start points, relevant checks, requirements, project guidance and material gaps. Include a primary source pointer for each item. Omit empty sections unless absence is important. Keep paths relative to the identified indexed folder. Distinguish an unknown build target from a build failure.

Use the [agent walkthrough](mcp-and-skills.md#how-an-agent-would-use-the-profile) as the baseline example. Retain distinct source verification and index coverage, disclose omitted details and show the next focused read. Review the proposed 4 KiB budget against actual serialized replies, including citations and limitations. A short answer that hides a missing location fails the pilot.

### Three levels of detail

| Request | What comes back | When to ask for more |
| --- | --- | --- |
| `rk overview` or `project_overview` | Selected members and revisions, coverage, dominant languages, a short list of components and their strongest source pointers, plus material gaps. | A component, contract or test matters to the question. |
| `rk overview Exporter --in group:Payments --focus tests` | Only the relevant checks, supporting paths, working directories, known prerequisites and limitations for that component. | A file or assertion could change the conclusion. |
| `rk map write_payout_row`, `rk read` or the corresponding MCP reads | Exact relationships and original source ranges, document locators or cell values. | Follow the next supported relationship or report what could not be verified. |

For the first overview, try a **4 KiB target for the structured payload**, including citations and gaps. Measure actual serialized bytes and client token use separately. Start with at most five components and one primary pointer each. Reserve room for scope, coverage, omissions and continuation before adding detail. If the required metadata will not fit, page the authorized inventory or ask for a narrower request. Never silently omit a member or invent an exact total. A component focus spends its budget on that component. This is a pilot target, independent of the older map's approximate token budget.

### How AIRK identifies a project

1. **Start at the authorized boundary.** Use the selected publication for each approved root. For [agent reads](mcp-and-skills.md#shared-mcp-availability), build claims, citations and totals from the allowed subset. Drop or recompute a cached whole-folder summary if any of its inputs fall outside that subset. A folder can contain many projects, a group can span repositories and a requirements folder may contain no source code. Identify an item by member and relative path within its revision. Keep same-named checkouts distinct.
2. **Locate components.** Prefer explicit solution and workspace membership, package declarations and project references. Associate files with the nearest applicable project unless evidence assigns them elsewhere. Preserve shared files, overlapping memberships and unresolved conditions. Without a manifest, show a directory or document collection as a navigation aid. Do not invent a build target.
3. **Classify evidence.** Use [existing extraction profiles](../product/indexing/formats.md) and [schema recognizers](../../crates/airk-ingest/src/project_schemas.rs). Count source, tests, configuration, documents and unknown files separately. Flag generated, vendored, example or proposal material where supported. Do not let a large generated client or a test harness define the production stack.
4. **Join only supported relationships.** Record direction, kind, supporting locations and unresolved alternatives. An explicit project reference is stronger than an import spelling. A shared field name or matching deployment suffix is a lead. Never run a build, load project plugins, fetch a remote schema or follow a path outside the approved selection.
5. **Rank for the question.** Prefer an exact component or containing path, then direct references, documented links and finally pattern matches. Break ties by stable member identity, relative path and original locator. Show competing owners when ambiguity affects the answer. A folder group provides context and never expands permission.

### What each profile section can establish

| Focus | Deterministic inputs | What an agent can responsibly infer |
| --- | --- | --- |
| `stack` | Language profiles, SDKs, package manifests, supported lockfile entries, imports and framework registration sites. | Separate declared, resolved and observed use. Report the version range and resolved version separately when both exist. A test-only dependency provides no evidence of production use. |
| `components` | Solutions, workspaces, package roots, entry declarations and build targets. | Show candidate edit sites and component roles. A file named `main` is a possible entry point until supported by stronger evidence. |
| `dependencies` | Project references, package edges, static imports and written call sites. | Show who depends on whom. A declared dependency does not prove a runtime call. Preserve conditional, dynamic and ambiguous edges. |
| `interfaces` | OpenAPI operations, GraphQL fields, schema definitions, SQL declarations and written producer or consumer references. | Follow a field to both sides of a boundary. Keep version, direction and missing compatibility checks visible. |
| `deployment` | Container image declarations, build contexts, Compose services, Kubernetes selectors and CI definitions. | Identify candidate deployment counterparts. A manifest alone cannot establish the running production configuration. |
| `tests` | Test projects, catalog matches, references, test names and declared scripts. | Distinguish a direct assertion, a source-text check, a fixture and a name match. Label a suggested command as documented or a template. Discovery never counts as execution. |
| `guidance` | Applicable instruction paths, contracts, ADR headings, explicit status and supersession links. | Point to originals for the client to interpret under its own instruction hierarchy. Keep draft, accepted, superseded and unknown status distinct. |
| `requirements` | IDs, heading paths, slides, table headings, worksheet addresses and explicit references. | Connect a requirement to possible implementations and checks. A matching ID proves a mention. Compliance requires independent evidence. |

**Architecture is a view across these sections.** This table sets evidence boundaries for each focus. Use the staged scope above to decide which recognizers belong in the release. Show the observed boundaries and dependency directions first. For example, the [existing .NET test fixture](../../crates/airk-kernel/tests/session_map.rs) declares the .NET SDK, contains C# source and uses xUnit syntax in a test. Those signals support a C# component and a test candidate. They leave the application's deployment model, architectural style and production framework open. A decision record can document a layered design. A cross-layer reference can then be shown beside that decision for review. Avoid an unsupported architectural verdict.

### Evidence, freshness and cost

For each claim, keep the subject, relationship or property, value or target, rule and rule version, supporting member-qualified citations and indexed revisions. Include counterevidence where two sources disagree. Label the basis independently of [freshness](search-and-locations.md#index-freshness-and-source-verification). Reserve **Source verified** for a successful comparison to saved bytes. An inference can be supported by two verified sources and still be an inference.

| Basis | Example |
| --- | --- |
| **Observed** | A saved source line directly writes `submitted_at` into column two. The observation concerns that line. |
| **Documented** | A workbook defines settlement date as the bank posting date. |
| **Inferred** | An importer fixture using the same three columns may depend on that writer. |
| **Unknown** | No observed check feeds this writer's changed output to that importer. |

The indexed profile must be repeatable for the same authorized publications, rules, settings, focus and budget. Keep time-dependent verification observations separate. Before treating a relationship as current, compare saved bytes for its supporting endpoints, including each relevant manifest. A local change at the same Git HEAD invalidates the old observation. Show stale, moved, unchecked and missing evidence separately from extraction or budget limits. Unsaved buffers are outside the check. An aggregate describes the indexed snapshot unless its inputs were actually verified.

Build the first view on demand from published facts. Cache bounded, per-member results only where measurements justify it. On refresh, invalidate derived claims that depend on changed, removed or renamed sources. Re-evaluate a consumer link when the producer changes, even if the consumer is untouched. Assemble cross-folder views only after scope checks and recheck access before delivery, including cache hits, exports and continuations. Never leak names, counts or paths from denied members. Preserve the last usable publication during rebuild and label its age.

Keep the [existing combined-read boundaries](../product/interfaces/combined-reads.md). A new persistent store, graph database, model, background profiling service or repository-side metadata folder is unnecessary for the first version. Any new wire or stored representation requires review. Indexing and ordinary search must remain usable if a profile section fails.

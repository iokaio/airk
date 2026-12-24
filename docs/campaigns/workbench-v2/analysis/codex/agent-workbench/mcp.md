# MCP for the AIRK Agent Workbench

**Propose three new reads.** Make `workbench_help` available to every AIRK-connected MCP agent, including before a workspace opens. On an authenticated Workbench turn, also offer `find_work` and `read_work` for permitted project records. Alongside the three existing reads this gives an ordinary agent four tools and a Workbench agent six. Each screen prepares purpose-specific indexed context on entry and adapts it for each send. The agent can use these tools to answer questions the packet leaves open. [Workbench design](summary.md) · [Screen skills](skills.md)

## The six questions an agent can answer

| When the user asks… | Tool | What the agent gets |
| --- | --- | --- |
| “Where is this defined or mentioned?” | `find_code` · existing | Indexed locations for a name or phrase, with source ranges and freshness evidence. |
| “What depends on this, and which test should I run?” | `related_code` · existing | Related code, call paths, candidate tests, and focused commands. |
| “How do I use AIRK’s service and tools?” | `airk_help` · existing | General AIRK usage guidance. |
| “How do I keep a decision but exclude the brainstorming?” | **`workbench_help` · new** | Short, cited Workbench instructions from the installed Master Index, accessible from any screen and to standalone agents. |
| “Which requirement, passage, decision, or prior run bears on my question?” | **`find_work` · new** | A short list of permitted, revision-specific references with enough evidence to choose one. |
| “Show me exactly what that says, or how it led to this outcome.” | **`read_work` · new** | The cited item as used, or a bounded trail of evidence around that item. |

Use `read_work` immediately when the screen already supplies the reference. Use `find_work` when the user knows the question but has no starting reference. Both tools can serve a folder of documents without a Git repository.

## What the three new tools return

### `workbench_help` guides the user

One read-only MCP tool has two input forms. Search with `workbench_help(query, screen?, host?, limit?)`, or reopen a passage with `workbench_help(ref)`. Supply exactly one of `query` and `ref`. Search returns bounded passages with guide ID, heading, locator, applicable host and Workbench version, publication, and an openable reference. A reference resolves its exact guide revision or reports that it is unavailable. Distinguish no matching topic from an unavailable local publication. Screen and host narrow the guide search. The service fixes the collection to the bundled **Master Index**. The tool accepts no workspace path, private record reference, or arbitrary index selector.

For example, a standalone CLI asks `workbench_help(query="exclude brainstorming but keep the decision")`. It can answer using the three controls in the cited guide. A follow-up about switching CLI retrieves the handoff guide from the same index. Both work before project indexing and offline with the local service. [Master Index, examples, and availability checks](workbench-help.md)

### `find_work` finds a starting point

`find_work(query, kinds?, within?, limit?, cursor?)`

The query is a plain-language phrase or an exact record label. Optional kinds narrow the search to document passages, briefs, decisions, changes, receipts, conflicts, or conversation excerpts explicitly available to this turn. An optional `within` reference narrows the turn’s existing read scope to a selected project, work item, or run. Omitting it uses the scope shown for that turn.

For each match, return its kind, title, a short matching excerpt or basis for the match, repository or collection, source version, locator, and an opaque `ref` the agent can open. Label a draft as a draft and an observed run as an observation. An agent asking about “Manuscript Cut scenes” should be able to distinguish an approved contract from an experimental guide with nearly identical wording before spending context on either. Search the permitted indexed sources and the permitted Workbench records through their owning services. Private receipts and conversations retain their own access rules.

Return the scope actually searched, any unavailable member within that visible scope, and a continuation when permitted matches exceed the budget. An empty complete result and an incomplete search support different conclusions. Rank by relevance within the visible set. Search order alone says nothing about who has authority.

### `read_work` opens a version or follows its evidence

`read_work(ref, view?, direction?, limit?, cursor?)`

The required `ref` identifies one version of a source passage or Workbench record. The host can put it in the screen packet, or a previous read can return it. Two views answer different questions about that same item.

| View | Returned evidence |
| --- | --- |
| `detail` (default) | For a source, return the bounded passage with its original document locator, collection, revision or digest, and available freshness information. For a record, return its kind, status, attributable contents, and cited references. A decision can carry its maker, authority basis, scope, rationale, and superseding decision. A test receipt can carry its CLI instance, invocation, build, fixture, command, observed result, and capture gaps. Supply each field only to the extent the record supports it. |
| `trace` | Follow recorded relationships from the same reference. `direction` selects the basis of the item, its consequences, or both. Return a bounded list of items and labeled connections such as *authorized by*, *implemented by*, *tested on*, *contradicts*, or *supersedes*. Give each connection its supporting reference and distinguish a witnessed relationship, a person’s assertion, and an inferred candidate. Order by dependency where established. A timestamp alone establishes sequence. |

Opening yesterday’s citation must reproduce yesterday’s bytes or report that the version is unavailable. If today’s source differs, identify it separately so the user can choose to compare. For traces, bound the number of items and hops, handle cycles, preserve both sides of a conflict, and identify where the available proof ends. A resumed page belongs to the same request, versions, effective scope, and audience. If these change, retire the cursor and explain how to repeat the read. A user who can see a launch receipt but lacks a completion witness should get **completion unknown**.

This design folds three illustrative names from the mocks into one operation. `read_citation` and `read_receipt` open their respective references with `view="detail"`. `trace_change` opens the selected change with `view="trace"`. Likewise, the mock’s `covering_tests` cue uses the tests and commands in `related_code`. The skills can retain their screen-specific questions while adapters advertise one vocabulary across all screens. [Skill vocabulary](skills.md#tool-vocabulary)

## How the existing tools change

The Rust model-facing catalog currently allows **`find_code`, `related_code`, and `airk_help`**. The broader native and Workbench catalogs also contain search, scope, and planning operations. Their presence in a CLI, a screen, or an older retrieval skill does not establish that a configured model can call them. The proposal adds the fixed-scope help read to ordinary and Workbench connections. Only the latter advertises the two private work reads when bound to a permitted turn. Inspect the actual catalog when a CLI attaches. [Core tool allowlist](../../../../../../crates/airk-core/src/tool_names.rs) · Agent catalog construction (`git show 816ca8cba:crates/airk-mcp/src/open.rs`) · [Current MCP scope documentation](../../../../../product/interfaces/mcp.md)

| Existing tool | Workbench adaptation | Compatibility |
| --- | --- | --- |
| `find_code` | Run the existing query against the permitted source selection. The Workbench adapter associates a returned location with a `read_work` reference when it can identify the exact source publication and range. This lets a developer pin the evidence and a writer reopen the same passage. | Keep the query, kind, path, limit, detail, ranking, and native reply intact. Supply references in a Workbench-only companion field keyed to the returned locations. |
| `related_code` | Associate eligible locations and test candidates with source references in the same way. An agent can discover the test here, then use `find_work` to find a receipt for that test on a particular build. | Retain the existing target-or-change input, purposes, tests, commands, limits, and freshness fields. Its `purpose="trace"` follows a code path. The new `read_work` trace follows decisions, actions, and observations. A suggested command is evidence about what to run. Proof it ran comes from a receipt. |
| `airk_help` | Keep general AIRK help and refer Workbench how-to questions to `workbench_help`. The active profile supplies its actual capabilities. | Keep the public name, help input, and documentation lookup. Live facts about a project or private session come through the two scoped reads. |

Keep human-facing search, saved queries, and context preparation available. Reuse their service implementations where the requested behavior matches. One service owner should resolve equivalent reads for the screen and MCP, preserving scope, publication identity, coverage, and continuations. The signatures and companion fields above are proposals for contract review. The examples in this document describe intended behavior. [Existing source-read contracts](../../../../../../crates/airk-core/src/agent_assist/CONTRACT.md)

## Who can see and do what

- **Bind the turn before discovery.** The local service authenticates the Workbench adapter and binds the human, selected CLI instance, turn, audience, allowed collections and revisions, and selected object. Apply that binding to all source and record reads before ranking, counting, producing snippets, or following links. Recheck access when opening a reference or resuming a page. A reference identifies evidence and conveys no permission. Avoid disclosing even the existence of inaccessible records. The existing tokenless loopback endpoint ignores an Authorization header. Use a distinct owner-bound channel for Workbench reads, and configure the restricted profile without a broader fallback. [Current local endpoint](../../../../../product/interfaces/mcp.md)
- **Honor the conversation the user prepared.** The effective turn can exclude messages, excerpts, and private recommendations. Apply the same exclusions to summaries, searches, linked records, and traces. For an independent review, allow the reviewer to inspect the underlying permitted source and reach their own conclusion. Withhold the previous reviewer’s recommendation wherever it is represented. If a vendor’s resumed history would reintroduce it, use the Workbench’s curated handoff before dispatch. [Conversation design](summary.md#a-continuous-conversation-the-user-can-curate)
- **Separate evidence, suggestions, and actions.** Quiet entry makes no agent call. **Propose Options** gives the selected CLI read-only research capabilities for that turn. **Use in draft** copies a suggestion into the composer. On a direct send, the CLI can edit files or run tests under the assigned root and native approvals. The adapter must enforce the requested mode across native tools as well as MCP. If that capability is unavailable, show it before dispatch. An answer may offer a pin, brief, redline, or annotation attached to the issuing object and revision. The host previews and applies the selected draft action. Approvals, publication, and native writes belong to their authorized actors.
- **Keep the story outside Git.** The Workbench service retains permitted work records and references to revisions, including records for unversioned folders. Hooks record only harness-reported actions and returned results. They never search named files or enrich a prompt. On later sends the screen selects relevant permitted history, and the agent may ask for more through an explicit read. An agent can attach an interpretation as a claim. A hook, decision record, or test receipt supplies its own provenance. Recording the difference lets another reader reconstruct what happened after a CLI exits. [Observed hook coverage](../../../../../history/campaigns/bearing/analysis/phase2-route-proof.md)

## From a disputed requirement to a verifiable change

A writer opens the Manuscript conflict and asks, **“Can I promise that Cut scenes are omitted?”** On **Propose Options**, the selected agent calls `find_work` for the rule, then opens the approved contract passage in DOC-17 and QA-17 receipt with `read_work`. The rule promises omission. On the earlier tested build, QA observed both the Active and Cut sentences in the exported DOCX. The writer can now choose to qualify the guide, request a code correction, or ask the owner to reconcile the conflict. Each option can cite the same two witnesses.

After the owner records D17 reaffirming the Manuscript rule, a developer asks a CLI bound to the writer repository to repair the export. `find_code` locates the filter. `related_code` identifies the affected path and candidate tests. The CLI makes the authorized edit and runs the fixture through its normal tools. A later QA reviewer opens D17 with `read_work(view="trace")` and follows it to the surviving patch and any observed retest. If the only receipt is QA-17 on the earlier build, the reviewer can say exactly which verification is still needed. Archive remains an open question. From that trace, QA can draft the next brief with the decision, failing fixture, patch revision, and outstanding check. The next agent can start with those four references. [Worked conflict](summary.md#two-situations-where-this-changes-the-work)

## What would demonstrate that this works

1. **Historical accuracy.** Pin a passage, edit it, and reopen the pin from another host. Verify the original text and locator or an explicit unavailable-version response. The current text must have its own identity.
2. **Restricted and independent review.** Put a private recommendation and a permitted source in overlapping scopes. Search by exact title, follow a shared decision’s links, replay a reference, and try a prior cursor after access changes. Check that names, counts, excerpts, and relationship descriptions reveal only permitted material. Verify that the independent reviewer can still reach the original source.
3. **Multiple repositories and agents.** Give one CLI an editable Exporter root and read access to Importer, then give QA a receipt for an older Exporter build. Ask for release evidence. The answer should identify the build mismatch, the responsible instances, and the outstanding consumer check. An inaccessible or unindexed member should never turn into a successful check.
4. **Screen and transport parity.** Open the same permitted record through localhost, VS Code, Orca, and a configured CLI. Compare revision, locator, provenance, results, gaps, and continuations. Check that quiet entry costs zero turns, options mode causes zero writes, and a cancelled native run with only a start receipt stays unresolved. Verify that the three existing tools keep their reply contracts, that the fourth ordinary tool can answer before a project opens, and that the six-tool Workbench connection scopes private reads to its turn.

# Answer loop completion plan

**Gather Context review, 28 November 2026.** The [proposed single-Arbiter amendment](topical-index-research.md#proposed-amendment-for-review-on-28-november-2026) was accepted for execution through a Rust port decision. It specifies the local evidence and end-to-end checks required before a Gather Context Rust port. The broader Windows results review remains in force.

The [combined Gather Context strategy and implementation runbook](retrieval-strategy-combined.md#implementation) is ready for Windows review. The product goal is to gather useful, cited context for whatever task an agent brings to `gather_context`, including unfamiliar tasks in other repositories. Use the 20 investigations as worked examples and regressions. Test whether the same code chooses useful reads on independently written tasks.

**Paused at the Windows results review, 26 November 2026.** Sol finished 2 of 20 tasks correctly after receiving all 113 required source spans. The next decision is how Gather Context should help an agent use the evidence it retrieves. The [retrieval strategy](retrieval-strategy-openai.md) traces all 20 tasks with ordinary source tools, maps the steps to AIRK and lays out the design for review. The baseline and change sets await that review.

**A second trace for the same review, 26 November 2026.** At the user's
request Claude gathered the context for the same 20 tasks with its own
harness tools and no AIRK read. It took 109 turns and 312 calls, a mean of
5.5 turns per task. The run is unjudged and was not scored against the
reference notes. Today's AIRK reads cover 47 of those turns as they stand,
51 in part and 11 not at all. No task's first turn is fully covered. Those
turns relied on exhaustive counts, loose or non-identifier literals and path
patterns. The analysis is design input for the review. It is not evaluation
evidence and changes no gate, limit or approved experiment.
[Retrieval analysis by Claude](retrieval-strategy-anthropic.md) · [Open proposals](#decisions-for-the-user-at-this-review)

Complete section 1, the index research and the [autonomous repair milestone](#autonomous-index-repair)
in that order, then continue with sections 2 to 5. The
[agent-facing tool surface](#agent-facing-tool-surface) stage
starts after the Windows review and is frozen before the sealed run.

## Goals and how progress is measured

The Windows research question is whether an agent can make a correct change,
write a grounded requirement or finish a review after giving Answer the task
once. Answer should do the searching, following of leads and reading that
would otherwise consume the agent's next several turns. The index goal and
the acceptance rule below serve that question.
[Windows experiment and acceptance](#3-stage-l7-with-a-windows-first-review) · [Search findings](search-improvement-plan.md#what-we-achieved-and-where-it-falls-short)

### Where the evidence stands

| Measure on the 20 development scenarios | Result |
| --- | --- |
| Essential notes covered by an agent's tool results by the end of a session | Search 55 of 113 in 8.65 turns on average. The three Answer arms 37 to 44 of 113 in 9.70 to 10.15 turns. |
| Essential notes in the first reply | Search 14 of 113 originally and 20 of 113 with the selected Step 8 policy. Answer 19 of 113 at the loop baseline and 24 to 28 of 113 in the change set 1 replays. |
| Scenarios whose first Search reply covered every essential | 0 of 20 |
| Correct finishes | Two in the six judged reports, both by Search on airk in the one-turn series. The loop gate, the loop baseline and loop change set 1 had none. |

In the last judged comparison Answer covered fewer notes than Search and
took more turns. These are historical results on their own inputs. The fresh
baseline in Stage A measures today's stack.
[One-turn baseline](answer-evaluation/01-baseline.md) · Loop gate · Loop baseline · Change set 1

### What the gate needs and how to steer toward it

The approved substantial-win rule is unchanged and remains the gate. A
correct finish needs every essential note of the scenario in the agent's
tool results, decided by script, and every one judged correct in the brief.
The 20 scenarios carry 113 essentials, between five and six each on average.
As a rough guide only, if notes were covered independently, full coverage on
12 of 20 scenarios would need about nine notes in ten covered. The best
session arm covers about half. The gate can therefore read zero through a
large real improvement, and it cannot express fewer turns while no arm
finishes.
[Rubric and rule](answer-evaluation/rubrics.md)

**Steering measures.** The coverage half of a correct finish is decided by
script from the turn log, so native replays can compute it with no agent and
no judge. Report these for every replay and every judged arm:

- scenarios whose first delivery covers every essential, and scenarios one
  essential short;
- the turn at which each essential is first covered, and the external
  searches and reads still made after the first delivery;
- essentials covered per repository and task kind.

They steer the change sets. They do not replace the gate.

**Complete-evidence experiment (decided 25 November 2026).** Before the
Windows baseline, give GPT-6.2 Sol the cited source spans for every
essential in the first Answer reply. Verify that the delivered bytes cover
all essentials. Use the ordinary brief, follow-up tools, turn cap and
rubric. Run one fresh session on each of the 20 development scenarios.
Two independent Astra sessions score each brief, and one separate Sol judge
provides a diagnostic verdict. Budget up to 40 scoring and 20 diagnostic
judge sessions. Only the Astra verdicts enter adjudication.

Report Sol's correct finishes overall and separately for the ten tasks in
each repository. Proceed to the normal baseline if Sol finishes at least
12 of 20 correctly and at least five in each repository. If either count
falls short, bring the failed briefs, the delivered passages and the judge
disagreements to the user for review before proceeding. The matched Search
and Parse comparisons in the normal baseline establish turn savings.

Astra and Terra can serve as agents in an optional later extension on the
same frozen inputs. That extension requires a separate decision. Retain
the Sol results under their original freeze and keep these cases out of
tuning.

### Agent and judge models

The user chose OpenAI for all model-assisted implementation and testing and
named GPT-6.2 Sol to implement the plan after approval. Use Codex for that
work, including delegated reviews, probe preparation, smoke tests and
judging. The proposed evaluation roles below preserve the five-path gate,
the stronger-agent comparison and the two independent judges. AIRK runs
its local MiniLM, Focus and Arbiter models inside the service under test.

| Role | OpenAI model ID | Coverage |
| --- | --- | --- |
| Gate agent | `gpt-6.2-sol` | All 20 scenarios on Search, Parse, Focus-only Answer, Arbiter-only Answer and Answer with both. Apply the substantial-win rule within this model at the baseline and each of the three change sets. |
| Capable-agent panel | `gpt-6.2-astra` | All 20 scenarios on Search, Parse and Answer with both local models at the baseline and the last change set. Compare Answer with Astra's own controls. |
| Complete-evidence agent | `gpt-6.2-sol` | All 20 development scenarios before the baseline. Optional later comparison agents are `gpt-6.2-astra` and `gpt-6.1-terra`. |
| Scoring judges | `gpt-6.2-astra` | Two fresh, tool-free sessions per judged brief. Give each the same blinded packet and apply the existing adjudication rule. |
| Diagnostic judge, ceiling only | `gpt-6.2-sol` | One extra tool-free verdict per ceiling brief. Report agreement with each Astra judge by agent model. Only the two Astra verdicts enter adjudication. |

Use medium reasoning effort throughout the evaluation. Give each agent a
fresh session, including when the implementer and gate agent share a model.
Keep model and path labels out of the judge packet. Record the limits of
blinding where the reply format reveals a path. Historical Anthropic
sessions retain their original identities. Establish a fresh OpenAI baseline.

**Headless runner.** Port the existing agent and judge launchers, pass
specifications and probes to OpenAI Codex before the first model-assisted
test. The implementation and tests must run with Claude Code absent and
without Anthropic credentials. Use a synthetic task to check the selected
model and effort, each distinct agent tool catalog, the 12-call cap and a
tool-free judge's schema-valid verdict. An agent sees only the tools for its
path. Exclude built-in shell, direct file and web access, other MCP servers
and inherited repository instructions. Reconcile the offered tools and
attempted calls, including refusals, with the wrapper log. Preserve failure,
timeout and discard outcomes. If the runner cannot establish isolation or
serve a selected model, record the blocker before collecting benchmark data.
Agent launcher (`git show 609d3ae1e:scripts/arbiter-answer-eval/run_session.py`) · Judge launcher (`git show 609d3ae1e:scripts/arbiter-answer-eval/judge.py`) · [Codex non-interactive mode](https://developers.openai.com/codex/noninteractive/)

**Freeze and reporting.** Pin the runner version and executable hash,
provider, model IDs, effort, prompts, tools and verdict schema for every role
before its first measured session. Give each agent model a separate pass
identity. Check that both scoring verdicts belong to the frozen judge model
and to distinct sessions. Reuse a control only when its model, effort,
freeze, publication and other comparison inputs match. Report usage by
role, with measured or estimated cost identified and missing cost shown as
unavailable. Update the harness defaults, its README and the current rubric
directions with the baseline harness, retaining the historical freezes.

The current grader groups by scenario, configuration and device. Two models
on the same path can overwrite each other's first sample. Before the
baseline, have the grader reject a model or effort outside the pass freeze
before grouping rows, including resumed sessions, reused controls and
close-call samples. Test one synthetic scenario where Sol wins and Astra
loses against their respective controls. Each pass must report its own
outcome in either processing order. A mixed pass must fail explicitly.
Grader (`git show 609d3ae1e:scripts/arbiter-answer-eval/grade.py`) · Pass and reuse checks (`git show 609d3ae1e:scripts/arbiter-answer-eval/run_pass.py`) · Prompt freeze (`git show 609d3ae1e:scripts/arbiter-answer-eval/prompts_freeze.py`) · [Judge and adjudication](answer-evaluation/rubrics.md#the-judge)

### Task kinds the gate judges

The judged gate uses the 20 frozen coding, writing, testing and architecture
scenarios. Judges assess the agent's work brief. On 25 November 2026 the
user chose separate, unjudged diagnostics for debugging and patch review:
give Sol a known failure and a specific patch and record the evidence Answer
surfaced or missed. Report those examples outside the gate totals.
[Scenario inventory](answer-evaluation/scenarios.md) · [Agent task reviews](https://github.com/iokaio/airk/blob/23ebc9575935ef00e1aeae26cd1b1a5e50c414d5/docs/history/campaigns/arbiter/completion-plan.md#what-an-agent-must-be-able-to-do-with-the-reply)

### The index goal and its cost envelope

Show that the settled indexes do not cap Answer. Change an index only for a
measured class of misses that query-time work on the settled publications
cannot recover. For this round, keep the existing bundled FP16 MiniLM, its
CPU route and platform support. Compare each pilot with a fresh control
using the same representative inputs, host, indexing scope, query workload
and settings for each repository. Final index bytes, full build time,
incremental build time and 95th-percentile query latency must **each** be
at most 1.10 times that repository's control value. Use the same changed
files for the incremental build. The historical lexical-only measurements
provide context. The matched runs determine whether a pilot fits.
[Plain-store results](../../../indexing/performance-plan.md#10-status-report-and-handoff-24-november-2026) · [Delivery priorities](../../../campaigns/agent-current-work.md)

### Decisions for the user at this review

Dated entries record the user's choices. The remaining proposals are open.

1. **Development quality and cost (decided 25 November 2026).** For
   task-derived queries, require a net gain of at least six of the 113
   essential facts within the top 40. Every fact the control covers within
   the top ten must still be covered there in its own repository. Apply the
   [10% cost limits](#the-index-goal-and-its-cost-envelope) separately to
   all four measures in each repository.
2. **Held-out confirmation (decided 25 November 2026).** Freeze 30 probes
   per repository before piloting. Compare the control and one finalist
   once. Require at least as many successful probes in each repository,
   more in at least one, and no new false match on any no-match probe.
3. **Index pilots and rebuild authority (decided 25 November 2026).** Test
   at most two small changes with the existing MiniLM. A passing finalist
   earns a rebuild proposal for the user's decision. Otherwise reuse the
   settled indexes.
4. **Implementation and evaluation models.** The user requires OpenAI
   throughout and named GPT-6.2 Sol for implementation after approval.
   The proposed evaluation roles and model IDs are in the table above.
5. **Complete-evidence scope (decided 25 November 2026).** Run Sol first
   on all 20 scenarios with up to 60 judge sessions. Apply the overall and
   per-repository review trigger above. Additional agent models are optional.
6. **Windows retrieval scope (decided 25 November 2026).** Test Code Facts,
   Document Facts, Relationships and a scoped literal scan of retained
   indexed text under today's limits first. Then compare one versus two
   follow-up reads per open need per later round and test need-based excerpt
   sizes. Hold total calls, bytes, three rounds and deadline fixed. Defer
   handle-only delivery until after the Windows review.
7. **Index model scope (decided 25 November 2026).** This round uses the
   existing MiniLM. A different embedding model falls outside these pilots.
8. **A third outcome at the Windows review:** ship the retrieval gains
   without the turn-saving claim.
9. **Debugging and patch review (decided 25 November 2026).** Use a known
   failure and a pinned patch as unjudged Sol diagnostics. The judged gate
   keeps its original 20 scenarios, four task kinds and scoring rule.
10. **Answer's public call shape (decided 25 November 2026).** Advertise
    `task` as the only required argument. The service supplies the schema
    and default budget and honors an explicit valid budget. Accept the
    existing full `question` request throughout the 1.9 release line.
11. **Default MCP tool profile and leaner default schemas (decided 27
    November 2026, replacing the deferral to the free-choice comparison).**
    MCP offers only seven core retrieval tools, with no scope arguments: a
    connection's scope is configured (`agents connect --scope`). The CLI
    stays full featured. `find_references` is renamed
    `find_identifier_occurrences`.
    [What MCP offers](../../../archives/product/interfaces/unified-mcp.md#what-mcp-offers)
12. **Public tool names (decided 26 November 2026).** Adopt the nine
    proposed names now, without first testing them in the free-choice arm.
    The rename is clean at 1.9: an old public name is not callable.
    [Public tool names](../../../archives/product/interfaces/unified-mcp.md#public-tool-names)
13. **Autonomous index repair (decided 25 November 2026).** Add post-index
    and idle checks plus retrieval-triggered tickets. A proven, bounded
    repair can improve the triggering reply within twice the
    ordinary time allowance and all applicable hard deadlines.
    [Repair rules and acceptance](#autonomous-index-repair)
14. **Proposals from Claude's retrieval analysis (open, raised 26 November
    2026).** None is approved or scheduled. Decision 6 already approves the
    literal scan itself. These describe its contract and five further
    changes.
    - *Scan contract.* Return counts per file, matching lines with context,
      and a receipt of the files and bytes examined with a completion flag.
      Accept any literal string with ignore-case, whole-word and word-prefix
      options.
    - *Patterns.* Add a bounded pattern subset to the scan only if replays
      show misses that the literal options leave.
    - *Inventory.* Match indexed files by path pattern and return totals
      per folder.
    - *Census before ranking.* Start each need that has a literal anchor
      with an exact count scan. Decide whether that pass counts against the
      three rounds.
    - *Instruction files.* Read the repository's instruction files at the
      start of a request, within a small byte allowance.
    - *Reads.* Clamp a range that runs past the end of a file, read the
      enclosing definition or section, and stop at a line boundary with a
      continuation.

    [Gaps](retrieval-strategy-anthropic.md#23-gaps) · [Strategy](retrieval-strategy-anthropic.md#3-strategy-to-fill-the-gaps) · [Proposed process](retrieval-strategy-anthropic.md#4-how-answer-could-work)

15. **Gather Context strategy and development tasks (decided 27 November
    2026).** The working development set is 6 of the existing broad tasks,
    3 per repository, and 14 new narrow tasks, 7 per repository (4 coding,
    2 architecture, 1 writing), of the kind an agent meets in everyday
    development. Bookbuilder's narrow tasks stay inside its `pro` folder.
    Coding tasks start from mined commits and are adjusted by Claude's
    judgment toward typical requests. The narrow set counts four times the
    broad set. The 10 untuned tasks left out of the working set are a
    holdout. The goal is to reduce what an agent spends on its model. It
    comes from fewer round trips, not none: the agent is expected to call
    Gather Context several times in a task, and an average reduction of
    30 percent with results no less correct would be an outstanding
    outcome. Elapsed time is recorded and is not a constraint in the first
    solution. The means are deterministic
    fetching, a map-first reply, stated absences and calls cheap enough to
    repeat, with the model only choosing among what was fetched. This
    adopts the census, instruction-file and whole-definition proposals of
    item 14 as experiments in that order of work. The gate's own task
    kinds and rubric are unchanged.
    [Strategy](retrieval-strategy-combined.md#strategy-from-27-november-2026)
16. **Acting models for the Gather Context comparison (decided 27 November
    2026).** Sonnet and Opus act on each task with Gather Context and
    without it. The result is the percentage lower model cost with the
    tool, guarded by a result no less correct against the frozen truth.
    Round trips, tokens and time are reported beside it. Each arm is run
    three times; steering runs use Sonnet, and milestones use both models.
    The user accepted that cost. Claude judges correctness directly; no
    separate judging agents are used. This applies to the Gather Context
    development comparison and does not change the gate's role matrix.
    [Measures](retrieval-strategy-combined.md#strategy-from-27-november-2026)

## Milestones

| Milestone | Exit evidence or decision |
| --- | --- |
| Index and Search quality | Complete the rank census, the label and corpus audit, the source-fidelity checks and the two query-time checks. Run at most two matched representation pilots chosen from the census. Select and freeze the configuration for both repositories against the agreed bar. [Research and selection](#how-to-test-indexing-for-agent-tasks) |
| Autonomous index repair | Prove post-publication and idle discovery, same-request recovery within budget and autonomous background completion on isolated fixtures. [Repair rules and acceptance](#autonomous-index-repair) |
| Windows review | You choose another Windows round, Linux, or shipping the retrieval gains without the turn-saving claim. Each additional Windows round returns to the same review. |
| E8 and E9 | Run sealed confirmation once on your word, on the frozen tool surface. Record the evaluation report and route decisions. |
| Rental and delivery | Request booking after platform preparation. Qualify the selected routes on each rented target, prove CPU fallback, and verify the final deliverables. |

## First milestone — Research and test indexing for agent retrieval

Start here on resumption, after the identity, disk and input-freeze steps of
section 1 and before Windows Answer changes, model tuning, or a judged
Answer baseline. This milestone asks two separate questions. Did indexing
lose or distort evidence? Could an accurate index be organized better for
agents using ordinary retrieval tools? A clean fidelity audit answers only
the first. The milestone is bounded. It ends with a selection against the
agreed bar, and the default is to reuse the settled publications.

Every measurement here is deterministic and runs on native replays,
read-only probes and scripts. Agent sessions are used once, at the end, on
the control and the selected configuration.

### Index and Search quality before Answer

**What we verified in this review.** The two *post-refactor* index pairs
behind historical Windows CS1 and the Search study have byte-identical
complete vector files per repository. Across all 8,116 Bookbuilder paths
and all 1,023 Munarium paths, the stored source hashes and extraction
digests match between the two builds. Both directions of the comparison
also matched chunk identities and citations, lookup selectors, committed
unit membership and embedding keys mapped to physical vector rows. Fresh
installations have different artifact handles and publication identities.
The checks do not compare every lexical posting or establish how the
pre-refactor producer behaved. Six Step 8 UTF-8 excerpts, three per repo,
also matched independently reconstructed pinned source, including
Bookbuilder's CRLF checkout representation. These results justify reusing
the settled indexes while investigating retrieval.
[Comparison scope and receipts](../simplify/one-process-ledger.md#25-november-2026--answer-planning-and-index-quality-review)

**What the index stores today.** Three properties of the current
representation bear on the candidates below. They are read from source.
Their effect on ranking is not yet measured.

- Each chunk's lexical row is the deduplicated set of terms from its path
  and text, in one column. BM25 therefore sees every term once per chunk. It
  has no term frequency and cannot weight a path, heading or symbol match
  apart from body text. This is a candidate cause of the Bookbuilder loss
  when ranked keywords were introduced.
- Terms are whole identifiers plus their underscore and camel-case parts,
  lowercased, with no stemming or plural folding. A run of capitals such as
  `APIKey` stays one term. Prose task wording can miss identifiers for that
  reason. The base lexical branch requires every query term to match.
- A vector unit targets 256 tokens, already carries up to 32 tokens of
  written heading or definition context, and has no overlap.

[Lexical terms](../../../../crates/airk-core/src/lexical.rs) · [Chunk rows](../../../../crates/airk-store/src/current/lexical.rs) · [Index schema](../../../../crates/airk-store/src/index/schema.rs) · [Vector units](https://github.com/iokaio/airk/blob/d947f801c3e266b7f41f60a7d2f0e2ee14da716a/crates/airk-retrieval/src/vector_units.rs)

**Step 1. Rank census.** For all 113 development notes on the two settled
publications, record the exact rank of the best qualifying unit where one
exists. For the two notes that require multiple passages, record the first
rank at which the retrieved prefix covers the note under the existing
same-path overlap rule. Count each fact once at each cutoff. Measure ranks

- in the full vector scan, in the ranked lexical list, and after fusion,
- for three query forms: the instruction as sent, a focused query derived
  from the task text alone with the Step 2 subquery derivation, and a query
  built from the note's own fact sentence.

Hold publication, model state and budgets fixed. The vector scan is exact,
so the full rank is available without a wider public reply. Only five of the
20 requests retained pre-fusion traces, and 16 of the 22 misses traced there
have a qualifying unit of unknown rank. The census replaces that sample and
sorts every miss into one of three classes.

| Class | Evidence | Owner |
| --- | --- | --- |
| Representation | The qualifying unit ranks poorly even for the query built from its own fact | An index pilot from the table below |
| Query wording | It ranks well for a focused or fact-built query and poorly for the instruction | Answer's planning and follow-up queries in Stage A |
| Search policy | It is inside a branch list and is lost at fusion, selection or byte packing | Ordinary Search, repaired where the control regresses |

The fact-built query uses the labels. It is a diagnostic, and nothing is
tuned on it. Trace the two lost Bookbuilder essentials through the same
stages.
[Vector coverage and limits](search-improvement-plan.md#step-6-result--committed-vector-coverage) · [Subquery derivation](search-improvement-plan.md#step-2-result--focused-semantic-queries)

**Step 2. Label and corpus audit.** Bookbuilder holds 48 of the 66 original
misses with no hit from an accepted path. Before those count against the
index, have an independent grader check a sample of the returned hits for
missed notes. Does a hit establish the note's fact from a location the note
does not list? Report accepted alternatives beside the frozen counts.
Changing a frozen note stays under the freeze rule and is the user's
decision. Then classify both corpora by path class (source, tests,
generated, vendored, documentation and bundled payloads) and report each
class's share of files, units and top-40 candidates. If a class crowds the
shortlist, source selection or a path-class weight is the first index
candidate.
[First-Search miss attribution](../simplify/one-process-ledger.md#25-november-2026--first-search-miss-attribution) · [Freeze rule](answer-evaluation/scenarios.md#how-the-instructions-are-used)

**Step 3. Source-fidelity checks.** Start with retained receipts and
read-only probes on the two settled publications. Use an independently
enumerated source manifest, a scoped literal scan and reads of the pinned
Git exports as the reference. Keep reference answers, probe design and
diagnostic-only source access out of product inputs and judged agent
sessions. Report Bookbuilder and Munarium separately.

| Question | Discriminating check | What the finding changes |
| --- | --- | --- |
| Did indexing admit the intended evidence? | Reconcile eligible paths, file hashes and declared skips against the selected, pinned export. Check former hits, current misses and a stratified sample of independent files, including code, tests, documentation, long files, duplicate names and excluded controls. Track intentional exclusions separately from unexplained omissions. | A missing eligible file, an incorrect revision or out-of-scope inclusion belongs to selection, ingest or publication. Fix that path before judging downstream changes. |
| Did it preserve useful content and locations? | Open known paths through the native reader. Compare exact lines and boundaries to independent source bytes. For extracted formats use independent page, sheet or section anchors and the original location mapping. Check clipped sections, duplicate content at different locations, update/delete and unchanged-file reuse in a small disposable fixture. | A reproducible missing or mislocated passage in a known file is an index or materialization defect. Isolate the writer from the reader, correct it, and rerun the affected probe. |
| Does lexical and structural lookup find what was stored? | Compare known unique literals, punctuation-bearing identifiers and scoped whole-name matches with the direct scan. Check postings or candidate membership before ranking, then source range after ranking. For symbols, facts and edges record provider support and ambiguity. | Distinguish an absent posting or misbound symbol from tokenization policy, a bounded query or a later ranking loss. Missing optional provider data becomes an explicit coverage gap. |

The existing vector audit established that 111/113 development notes have
one qualifying committed unit and the other two need a union of passages.
This narrows the suspected failure without establishing global rank, vector
quality, lexical coverage, or end-to-end index fidelity. Reuse that audit
where it already answers the question.
[Cross-route decision D5](../../../indexing/performance-plan.md#4-decisions)

**Step 4. Two query-time checks on the settled publications.**

- *Follow-up queries.* Steps 1 to 8 of the Search study were selected on the
  first query of each scenario, a 40 to 68 word instruction. Of the 41 notes
  the historical Search sessions recovered later, further searches first
  found 19 and targeted reads first found 22. Replay those recorded searches
  and ranges verbatim under the original policy and the Step 8 policy, with
  equivalent scope, budgets and source revision, naming any incompatible
  call. Freeze Step 8 as the control only if it does not lose on these
  queries.
- *A wider Focus set.* The 40-candidate shortlist held 28 essentials and the
  first ten held 18. Focus scores four hits and has not added an essential
  to a reply in any step. Score 16 and then 40 shortlist candidates once and
  report essentials in the first ten, latency and device memory. This is the
  direct test of whether a reranker converts the shortlist into the reply.

[Step 7 shortlist](search-improvement-plan.md#step-7-result--wider-shortlist-and-cutoff-selection) · [Later Search calls](../simplify/one-process-ledger.md#25-november-2026--first-search-miss-attribution)

**Historical cause.** Old-format indexes are abandoned at 1.9 and the
earlier producer is retired. Whether a weakness predates the plain store
does not change the next action, so no lineage study runs. Report a current
defect or limitation with origin unknown. If the census points at a specific
writer change, a small matched old and new build on identical representative
files can test it. The retained pre-refactor Bookbuilder depth probe used
different queries, limits and embedding pipeline. It is not a matched
comparison.

**Exit decision.** Produce one report per repository with the census table,
the audit results, the fidelity findings and the two query-time checks. Show
denominators, the first failing stage, a reproducer, confidence and
unexplained cases. The primary measure is essentials whose qualifying span
is in the top ten and in the top 40 for task-derived queries, including
facts covered jointly by multiple passages. Hold Answer
changes for any demonstrated upstream defect that prevents a required fact
from being recovered, or for an unexplained material source-fidelity
mismatch. Repair and recheck the affected layer on a small fixture first.
If a correctly represented passage is lost by ordinary Search, repair a
repeatable Search regression where it affects the control and remeasure, or
demonstrate an alternative canonical read that reaches it from the task or a
previously observed clue within Answer's actual scope and budget. Opening
the grader's known target only establishes storage. A bounded limitation
can proceed with its affected tasks explicit in the report. Reconcile the
frozen publications or take a documented index proposal to the user before
a full build. Carry this disposition into the experiments below.

### How to test indexing for agent tasks

1. **Freeze the control and the held-out probes.** The control is the two
   settled publications with the Search policy that passed the follow-up
   check. On both pinned exports keep the 20 development scenarios and add
   the held-out retrieval probes agreed at this review. Include
   natural-language probes that omit the exact identifier, negative and
   ambiguous lookups, and known successes as well as misses. Establish
   expected facts, accepted locations or a no-match outcome independently,
   using a session with no access to development notes or tuning results.
   Freeze each probe, its scoring rule and its hash before the first pilot.
   Keep labels and known
   target paths out of queries, indexed metadata and training. Keep the
   sealed set closed.
2. **Measure each reader alone.** Extend the census to the structural
   readers. For each note, can Symbols, References, Document Facts or
   Outline reach its location from an anchor in the task text, and from an
   anchor in the first Search reply? Record which readers share an
   underlying representation and where provider coverage is absent. Reader
   sequences are measured once, in change set 1 with both models off, as
   fixed recipes. Driving them here would need a script written with
   knowledge of the labels, or an agent, and an agent run is the Search arm
   of the baseline.
3. **Build and test small matched representations.** Choose at most two
   candidates from the table below, each from a census class or an audit
   finding, and state what each should recover. Test a query-time candidate
   on the settled publications first. For an index-time candidate, index
   identical representative sources with the control and candidate writers.
   Hold query policy, model and budgets fixed. If a change needs a new
   reader, report a writer and reader result until their contributions can
   be separated.
4. **Select on development data, then confirm once.** With Focus off,
   compare eligible pilots on the development facts and matched costs.
   Report gains, displaced notes, wrong citations and each cost ratio per
   repository. Select one finalist that meets decision 1. If none qualifies,
   keep the control and leave the held-out set closed.

   Freeze the finalist and evaluate it and the control once on the 30
   untouched probes per repository using the prespecified success criteria.
   Apply decision 2 and report the paired counts and any new false matches.
   If it misses, keep the control. Do not tune or try the other pilot on
   those probes. Use development cases for the separate Focus-on check.
5. **Confirm with agents once, then choose.** Give a fresh agent the control
   and the selected configuration on the same bounded task and compare
   correct work briefs, remaining direct-file reads, turns and bytes. Skip
   this when the control is selected. Record the tested candidates,
   limitations and selection in the research report and ledger. Reject an
   index with no demonstrated improvement on that evidence. If a candidate
   warrants a full rebuild, present its measured gain, cost, migration and
   recovery plan to the user first. Qualify and freeze the selected
   publications, or reuse the existing ones when they win the comparison.
   Only then establish the current-stack Answer baseline. A later L7 trace
   can reopen a specific indexing question.

### When to change an index

The candidates are ordered by what the measurements so far point to. Each
names its trigger from the census or the audit, and whether it can be tested
on the settled publications or needs a pilot build.

| Trigger | Candidate | Tested on |
| --- | --- | --- |
| A path class crowds the top 40, or accepted paths never enter it | Source selection, or a path-class weight | Settled publications for the weight. A pilot build for selection. |
| Prose queries miss chunks whose identifiers hold the word in another form | Query-side singular, plural and split-capital variants. If that recovers notes, fold the same normalization into indexed terms. | Settled publications first |
| Ranked lexical order is flat, or favors the wrong chunks of the right file | Lexical rows that keep term frequency, with path, heading, declared symbol and body as separately weighted columns | Pilot build |
| Scoped scans recover exact strings or identifier fragments that lexical lookup misses | The retained-text scan of change set 1 is the control. Add positional literal or trigram postings, with final retained-byte verification, only if the scan is too slow at corpus size. | Settled publications for the scan. A pilot build for postings. |
| The correct file ranks but useful context crosses a unit boundary | Query-time parent expansion first. Then unit overlap, or file and section links to passages. Keep the corpus-wide passage route for isolated facts. | Settled publications first |
| A qualifying unit ranks poorly even for the query built from its own fact | Add path or enclosing-symbol text to the context a unit already carries, with the same MiniLM. Verify citations against original source spans. | Pilot build |
| Impact work stalls on aliases, implementations, config consumers or test discovery | A provider-backed definitions and references index with typed edges and coverage, and explicit document links, heading IDs and supersession metadata for governance questions. Keep inferred associations distinguishable from verified edges. Neither publication has provider data today, and none of the 83 symbol-annotated essentials names its symbol in the query, so this pays only on follow-up hops. Last in order. | Pilot build and a provider |

Pin identical source revisions, selection and query policy in control and
treatment. Change one representation at a time and compare its own searchable
publication with the control. Measure rank gains and losses on the
development notes and the four matched costs for each pilot. Record memory,
peak temporary disk and migration or rollback needs. Only the frozen
finalist and control enter held-out confirmation. Reserve a matched Answer replay for L7 after
selection. Propose a full build only with repeatable recoveries on distinct
tasks, a measured cost inside the envelope above and a plan for affected
existing publications. Discuss the specific representation and evidence with
the user first. Keep accepted originals available and record contracts for
any persisted format or digest change.
[Index alternatives and prior audit](search-improvement-plan.md#alternatives-to-test) · [Step 4 structural result](search-improvement-plan.md#step-4-result--exact-structural-evidence)

### Autonomous index repair

Build and qualify these two mechanisms on isolated fixtures after the index
research and before the Windows baseline. Use the service's existing scheduler,
maintenance guards and canonical retrieval path. Keep measured publications
and budgets frozen during the pilot, judged and sealed comparisons. Exercise
repairs in their own tests. The loop runs locally without a human judge,
ticket triage or per-repair approval.

1. **Check each published index and revisit it during idle periods.** After a
   successful indexing run publishes changes, coalesce changed artifacts by
   collection, root and publication. Check that expected identifiers resolve to
   retained passages, citations reproduce the indexed bytes, and sampled
   semantic units bind to the expected inputs once vectors are ready. Rotate
   through older artifacts on idle sweeps, including when no files change.
   Reuse physical Verify where applicable. Yield to foreground work and bound
   the queue, disk, CPU and I/O per sweep. Repair-generated events cannot
   schedule another sweep of the same work.
2. **Let retrievals nominate defects and verify them automatically.** A
   broken citation or a missing posting for a known indexed term can trigger
   a check on the first occurrence. Repeated empty or truncated results can
   trigger sampled diagnosis. Use pinned, independently checkable evidence
   to distinguish storage or indexing faults from ranking, legitimate
   no-match, readiness and capacity outcomes. Merge reports of the same
   defect into one local ticket. Respect usage-recording settings. Retain
   only a bounded diagnostic recipe with opaque scoped identifiers, defect
   class and outcome. The original query stays in memory for its call.

**Repair on the triggering retrieval.** Keep the ordinary result available.
For example, retained bytes and the active tokenizer can establish that an
eligible identifier is missing from a lexical posting. If a bounded repair
is available, replay the original request once through ordinary retrieval
after repairing that posting. Return the corrected result **on this call**
when the replay recovers the expected cited span and passes the original
filters, scope, revision and response limits. Only include verified evidence
in a fallback reply and report any resulting coverage loss.

Let `B` be the ordinary time allotted to this retrieval operation at
admission. Allow at most **2 × B total from request arrival**, capped by
the earliest caller, parent-operation, service or transport hard deadline.
For example, a 100 ms allowance gives the entire call 200 ms, or 150 ms
if the caller's deadline is 150 ms from arrival. The first lookup, diagnosis,
lease acquisition, repair, verification, replay and response all share that
clock. Admit one attempt only when a measured bound for that repair class
fits the time remaining, with time reserved to deliver the fallback. If
either allowance or repair bound is unknown, time is short or capacity is busy, return
promptly and leave the ticket to the background worker. Honor cancellation
immediately. Nested reads share the outer deadline and work budgets.

**Repair authority and ticket closure.** Both paths use the same bounded
set of repairs that regenerate derived data from retained, authorized inputs.
Test the proposed repair against its independent probe and nearby known
success and no-match controls before publication. If a check fails, retain
the previous state. The maintenance owner rechecks the captured incarnation,
publication and settings under its lease and publishes atomically. Concurrent
reports share one repair. A request with an explicit publication pin keeps it. A request
that permits the repaired publication may replay wholly against it and cite
its revision. On a race, discard stale work and recheck in the background.
Close a ticket as repaired only after its probe succeeds through normal
retrieval on the committed state. Verification replays cannot open tickets.
A nonreproducing signal expires. A failed or ineligible repair records the
reason and goes dormant after bounded retries until relevant inputs change.
Source edits, full rebuilds, destructive fallback and ranking or model changes
fall outside the loop's authority.
[Maintenance guards](../../../archives/architecture/service/service-maintenance.md#preview-and-approval) · [Index verification](../../../../crates/airk-store/src/index/CONTRACT.md) · [Local usage](../../../product/usage/usage-reporting.md)

**Acceptance.** Seed an omitted posting with a known cited answer and show
that the very first external request returns that answer within the cap.
Use an injected clock to exercise a tighter caller deadline, a slow repair
and cancellation. For the slow repair, show a timely fallback and a later
ordinary retrieval that succeeds after background verification. Exercise
a post-publication defect with no user traffic, an older defect found by
an idle sweep, a legitimate empty result, a pinned reader during a
publication race, and concurrent readers producing one repair. Compare
against a healthy control per repository. Record the fraction of confirmed
defects fixed on the triggering call, background recoveries, incorrect
repairs and p95 latency for ordinary and repair-triggering calls separately.
Require zero incorrect repairs, scope violations and hard-deadline overruns
in these cases. Apply the existing 1.10× p95 cost limit to the matched
ordinary workload, including its observed mix of repair attempts.

## 1. Reconcile the starting point

1. **Start with the completed build.** The ledger records a signed Windows
   1.8.209 installer and a VSIX built from `16aa576d` with r7 static ONNX
   Runtime and bundled MiniLM. It lists both package hashes. The review on
   `7a1bc1fe` passed workspace Clippy and 183 selected native spot checks.
   The newer build receipt establishes packaging; live install, upgrade,
   Linux and model qualification still need evidence. Match each receipt to
   its exact source, binaries, features, runtime and selectors before
   reusing it. Use a sealed, matched service and CLI pair for evaluation.
   [Build and review receipt](../simplify/one-process-ledger.md#24-november-2026-at-1820-utc--review-of-the-codex-ui-merge-a-dead-link-fix-and-the-18209-installer-and-vsix-candidate)
   · [1.8.209 release notes](../../../releases/release-1.8.209.md)
   · [Build order](../../../development/ci-and-builds.md)

## 3. Stage L7 with a Windows-first review

### Stage B — Stop for manual review of Windows results

Present the Windows baseline and series comparisons, Sol's complete-evidence
correct finishes by repository, the steering measures and the Astra panel
alongside the Sol gate. Report what Focus and Arbiter each added, which acceptance criteria
were missed, and which candidate and receipts support the comparison. Include both index-quality dispositions, unresolved retrieval
failures, and examples of external work displaced or still required.
Wait for the user's decision before starting Linux LX or L7.

- **Repeat on Windows.** Agree on the next changes and number of iterations
  at the review. Preserve the original baseline, rerun the affected
  measurements and comparators, and bring the new results back for manual
  review. Repeat this decision point until the user approves moving to Linux.
- **Proceed to Linux.** Freeze the Windows-reviewed candidate, model and
  calibration identities, scenarios, rubrics, harness configuration, and
  comparison set. Carry forward the agreed evaluation scope for Linux.

Once the retrieval and Answer behavior is accepted at this review, the
[agent-facing tool surface](#agent-facing-tool-surface) stage starts. It
applies under each of the three outcomes above.

## Agent-facing tool surface

Start this stage when the Windows review accepts the retrieval and Answer
behavior. It can run alongside Stage C, because it changes what an agent is
shown and not how a route computes. Freeze its result before the sealed
run, so that E8 confirms the surface that ships. The approved `task` call
must already be in place for the Stage A baseline.

**What the evaluation tests and what the product advertises.** The harness
wrapper offers an agent six tools on the Answer and Search paths and one on
Parse. It prescribes the first call, and it supplies Answer's `schema` and
`budget` itself, so the judged agent calls Answer with a question alone.
The product advertises more and asks more:

- The installed service read for this review listed 30 tools to its MCP
  client. The branch builds its public catalog from the native tool router
  plus the Explorer drafting, template and help tools.
- The Core Answer request requires `schema`, `question` and a `budget` that
  carries every loop limit. The advertised `schema` is a string with no
  description.
- The server guidance routes identifiers to Symbols, References and reads,
  and concepts to Search. It does not mention Answer. Answer's description
  says what it does and not when to prefer it.
- Four tool definitions read on the installed service ran to roughly 3 to
  5 KB each. Most of that is ten shared scope, response and verification
  parameters that the evidence tools repeat.

A passing gate therefore shows what Answer does when it is called the
wrapper's way. It does not show that an agent holding the product's tools
chooses Answer, or can call it. The installed service may be older than
the candidate, so the first step below records the candidate's own catalog.
Wrapper tool lists (`git show 609d3ae1e:scripts/arbiter-answer-eval/README.md`) · [Server guidance](../../../../crates/airk-mcp/src/unified.rs) · Public catalog (`git show 816ca8cba:crates/airk-mcp/src/combined.rs`) · Answer request (`git show 609d3ae1e:crates/airk-core/src/arbiter/answer_loop.rs`)

**Approved public Answer call for the Stage A baseline.** The user selected
option A on 25 November 2026. Advertise `task` as the only required argument.
The service maps its text to the canonical Answer question and supplies the
request schema. An omitted budget uses the service's complete default. An
explicit valid budget passes through with the caller's values. Existing
clients can send the full `schema`, `question` and `budget` request throughout
the 1.9 release line.

During implementation, record this public input contract in the owning
contract and remove the wrapper's injected schema and budget. Send the same
`task` through the real public tool and the benchmark. Compare the canonical
question, schema and every effective budget field at the service. Exercise
an omitted budget and an explicit non-default valid budget, then check the
existing full request against its equivalent `task` call.
Answer contract (`git show 609d3ae1e:crates/airk-core/src/arbiter/CONTRACT.md`)

**Step 1. Record the candidate's catalog.** From the accepted build, save
the public tool list as an MCP client receives it. Report the tool count,
the bytes of definitions and guidance, the parameters the tools share, and
each statement in a description that the accepted behavior made untrue.

**Step 2. Free-choice arm.** Give a fresh agent the task and that catalog
unchanged: every advertised tool, its description and schema, the server
guidance, no prescribed first call and no supplied arguments. Use the gate
agent on the 20 development scenarios with the same turn cap, audit and
judges. Record:

- the first tool called, and the order of tools through the session;
- whether the first Answer call is accepted, and each refusal with its
  reason;
- calls to tools that could not serve the task, and repeated or abandoned
  calls;
- the steering measures, turns and bytes, beside the prescribed-first-call
  results for the same candidate.

This arm is the control for each change below.

**Step 3. Test changes against that control.**

| Change | What it is | Needs |
| --- | --- | --- |
| Guidance and descriptions | Rewrite the server guidance and each description to say when to use the tool, what it returns and what to call next. State when Answer is the first call and when a direct lookup is. Remove statements the accepted behavior made untrue. | Regenerated catalog fixtures and help text |
| Tool names | Rename the public tool names that mislead or that collide with an agent's own tools, as proposed below. | The user's recorded decision, a ruling on old names, and an update to everything that names a public operation |
| Default tool profile | Advertise a small evidence set by default. Proposed start: Answer, Search, Symbols, References, Read File, Context, Outline, List Files, File Info and Status. The drafting, template, proposal, handoff and diagnostic tools move to a full profile that a user or client opts into. | The user's recorded decision and a contract for the profile setting |
| Leaner default schemas | Leave shared verification, response and scope parameters out of the default schemas where their defaults serve an agent. The handler and its defaults do not change. | The user's recorded decision |

Test the description rewrite first, because it needs no decision. Test the
names next, and compare the full catalog with the narrowed profile last, so
the three effects stay separate.

**Proposed names.** A name can decide the choice before a description is
read. One MCP client observed in this review listed the AIRK tools by name
alone until their definitions were loaded, and several current names are
generic enough to lose to an agent's own file reader and search. This is a
hypothesis until the free-choice arm measures it. Rename only where the
current name misleads or collides.

| Current public name | Proposed | Reason |
| --- | --- | --- |
| `answer` | `gather_context` | The tool returns cited evidence for a whole task and does not answer. |
| `search` | `search_passages` | Says what comes back, and separates one ranked query from the multi-round tool. |
| `symbols` | `find_definition` | The tool defaults to exact written definitions. |
| `references` | `find_references` | Joins the verb family. Its description must open with "textual occurrences", because the name suggests resolved references. |
| `read_file` | `read_indexed_range` | Collides with an agent's own reader. Says the read is bounded and comes from the indexed revision that citations point to. |
| `context` | `read_around` | Vague today, and it would collide with `gather_context`. |
| `outline` | `outline_file` | Says it takes one file. |
| `list_files` | `list_indexed_files` | Collides with directory listing. |
| `file_info` | unchanged | Clear enough. |
| `status` | `index_status` | "Status" alone could mean Git or the service. |

- The baseline already uses the approved `task` argument. Hold it fixed
  while comparing proposed tool names. The 1.9 compatibility decision for
  the existing full request applies independently of any tool rename.
- The catalog already separates public names from native ones, `answer`
  from `airk_answer`. The rename changes the public layer only. Native names
  and CLI commands stay.
- The feature keeps the name Answer in documents, Admin and Workbench. Only
  the public tool name changes.
- Prepared Parse plans, the extension, Workbench and the harness catalog
  name public operations. Update each with the rename.
- The user adopted these names on 26 November 2026 without first running
  the free-choice comparison, as a clean rename at 1.9 (decision 12). Parse
  plan steps keep operation names, because prepared plans are digest-bound
  and a retained fixture pins one.

**Rules for narrowing.**

- Narrow what MCP advertises. Remove no capability. The CLI keeps every
  operation, and Admin and Workbench keep theirs.
- Each operation keeps one canonical handler. Whether MCP advertises it is
  a per-operation applicability entry, as it already is for management
  operations. Add no MCP-only implementation, and no alias that makes
  surfaces look equivalent. The old public name of a renamed tool is a
  separate ruling, listed with the proposed names.
- The full profile restores the present catalog. A parameter left out of a
  default schema keeps its default and stays in the full profile.
- Prepared Parse plans, the extension, Workbench and the harness catalog
  name public operations. Check each before a tool leaves the default list.
- An advertised tool keeps full read parity for the inputs and fields it
  advertises.
- Decide each cut on the free-choice comparison. A tool leaves the default
  profile when agents finish at least as well without it.

**Acceptance.** Adopt a surface change when, in the free-choice arm, it
raises the scenarios whose first delivery covers every essential or lowers
the turns to coverage, lowers neither repository, and every first Answer
call an agent makes is accepted. Report the Astra panel beside the Sol gate
agent on the final surface. Then freeze the catalog, names, guidance and
profile with the candidate, regenerate the harness catalog from that build, and run
the sealed confirmation on it.
[Read parity](../../../product/interfaces/read-interface-parity.md) · [Steering measures](#what-the-gate-needs-and-how-to-steer-toward-it) · [Agent and judge models](#agent-and-judge-models)

## 4. Close the parallel Section 12 work

- **L2c–L2e, job delivery and clients.** Reuse the merged L2c work and its
  receipts. Finish evidence-first replies. After the Windows review, settle
  how an authorized client recovers a lost reply and how a second authorized
  client retrieves earlier evidence. Record those semantics before adding
  handle-only continuations. Prove one worker execution across
  disconnect and reattach, separate executions for `fresh`, and correct
  selection authority, retention, and per-delivery records. Count a
  continuation as another agent turn. Implement and verify distinct
  “Stop waiting” and “Cancel job” behavior and full recovered-result parity
  across the applicable clients. Apply the planned independent and
  security reviews. Independent job and client checks may run alongside L7
  with the evaluated Windows delivery protocol held fixed. Keep the policy
  fixed within each series. If a later series takes a
  changed job policy, record it as an evaluated change. Report open
  items at inspection with their next executable action.
  Job contract (historical, see `crates/airk-service/src/service_runtime/answer_jobs/CONTRACT.md` at `2a455bffd`)
  · Answer contract and continuation proposal (`git show 609d3ae1e:crates/airk-core/src/arbiter/CONTRACT.md`)
  · Combined Answer contract (historical, see `crates/airk-frontend/src/combined_frontend/answer/CONTRACT.md` at `2a455bffd`)
  · [Read parity selections](../../../product/interfaces/read-interface-parity.md)

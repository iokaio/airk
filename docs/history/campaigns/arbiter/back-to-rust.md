# Back to Rust: what the prototype taught, what an agent actually needs, and how to find out

Written 28 November 2026 at the user's request, after the single-Arbiter
end-to-end comparison, and reorganized the same day once the evidence
study had run and the user had accepted a design. It draws on the
[research record](topical-index-research.md), the
[handoff](topical-index-handoff.md), the
[kernel loop page](gather-context-loop.md), the kernel and index
contracts, the study pages ([study](agent-needs-study.md),
[sources](agent-needs-sources.md), [sessions](agent-needs-sessions.md))
and the user's hook pages ([survey](agent-hooks.md),
[event map](agent-hooks-map.md)).

**Where things stand.** The study is done through two paid series. The
design of section 6.10 and its 28 answers are accepted by the user. The
implementation plan is section 10 and is proposed: no product code has
been changed, and nothing is built until the user says go.

### How this document is organized

Section numbers are kept as they were, because other pages link to them.

| Part | Sections | What it holds | Status |
| --- | --- | --- | --- |
| Why the direction changed | 1 to 4 | Summary; the experiment levers; why the prototype misleads; the question we should have asked | Record. Current |
| Evidence | 5 | The study: transcripts, sources, paid series Egret and Firefly | Done; results in 5.5 and 5.7 |
| Design | 6 | The review (6.1 to 6.9), the accepted design (6.10), the three clients' hooks (6.11) | 6.10 and 6.11 are current and accepted. 6.1 to 6.9 are the reasoning that led there |
| Set aside | 7, 9 | The policy value and runbooks | Superseded by 6.10; kept as record |
| Index | 8 | Topical against lexical index | Conclusion stands: the lexical index stays |
| Plan | 10 | The phased implementation plan for the accepted design | **Proposed; awaits the user's go** |
| Decisions and limits | 11, 12 | What is settled; what this analysis cannot claim | Current |
| Checklist | 13 | Every task, done or not | Kept up to date |

To review the plan, read section 1, section 6.10 and section 10.

## 1. Summary

1. **We optimized the wrong measure.** The experiments scored a reply by
   whether it held passages a grader marked as relevant. We never
   established which of the agent's own actions those passages would
   replace. A better score could mean a better answer, or a longer one the
   agent still had to check. The first draft of this plan would have
   rebuilt that measure in Rust.
2. **The unit of value is a piece of work the agent no longer does:** a
   search, a sequential read, a wrong edit, a repair cycle. The one session
   that used Gather Context and won did so in 3 turns instead of 5, by
   reading three files in parallel on its second turn.
3. **The last comparison measured the price of offering AIRK, not the
   quality of Gather Context.** In three of four AIRK sessions the agent
   never called `gather_context`. Those three still cost 27 to 78 percent
   more.
4. **Most of that extra cost is a fixed charge at session start.** Three
   AIRK sessions wrote about 12,900 more tokens to the one-hour cache than
   their ordinary pairs (17,130, 16,895 and 17,089 against 4,258, 4,023 and
   4,217). At the comparison's $4 per million that is $0.052 a session. On
   the Munarium narrow task that charge is the whole difference ($0.1253
   against $0.0730). The likely content is the seven tool definitions and
   the skill; the receipts do not itemize it, so that is an inference.
5. **The Python prototype is a poor stand-in for the product** (section 3).
   Its numbers compare rules with each other. They do not predict product
   cost, latency or agent behavior.
6. **The work went in three stages.** *Study* (section 5) and *design
   review* (section 6) are done. The third stage is no longer a policy
   value and runbooks for experimenting on Gather Context (sections 7 and
   9, set aside); it is the phased plan of section 10 for the accepted
   design.
7. **Keep the lexical index.** Add the topical map as a derived view and
   read-only live reads beside it (section 8).
8. **The solution may not be a retrieval tool.** The interventions that
   improved agents in published work mostly reached the agent without it
   choosing a new tool. Sections 6.6 to 6.9 set out what a solution might
   be, first within AIRK's present shape and then without that limit: a
   local scout, a context manager, a verification service, memory learned
   from sessions, and structure-aware search and read. This is speculation.
   The paid sessions are shaped to measure the ceiling of each (section
   5.6).
9. **The accepted design is hooks, a session map and two tools** (section
   6.10; accepted by the user on 28 November 2026 with all 28 of its
   questions answered). AIRK is called by the client at six points in a
   session and adds short facts without the agent having to choose a
   tool: first of all, which tests cover what was just edited and how to
   run only those. A map of the repository is injected at session start
   and written nowhere in the repository. Two small MCP tools, `find_code`
   and `related_code`, replace the seven. People keep Explorer, Workbench
   and the CLI on the same engine.
10. **Two paid series are in** (section 5.7). Egret: 56 unaided sessions
    on 28 tasks in four repositories, with tests and project guidance,
    $11.81. The agent was correct almost every time, and it did not know
    which tests cover its change: 27 of 93 test runs ran everything.
    Firefly: 20 sessions with concise test output, $3.77. A coding
    session's cost is discovery 47 percent, writing 16 and verification
    37, and concise output alone cut the cost of a session by 16 percent.
    Study spend is $15.65 of $200.
11. **The plan is eight phases** (section 10): prove the idea by hand and
    probe delivery; the test facts for every indexed language; hooks on
    Claude Code; the session map; the two tools; the same facts for
    people; Codex and Copilot; qualification of a 1.9 candidate on
    Windows. Four gates stop for the user. Section 13 is the checklist.

## 2. Inventory of experiment levers

Every variable that an experiment changed, from 27 and 28 November 2026.
"Free" means replay with no agent. "Paid" means agent sessions. Effects are
the measured ones; where a result was inside the noise it says so.

### 2.1 What the agent sees before it calls anything

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 1 | Number of MCP tools | about 30, 10, 7 | Not measured as a cost by itself. The 7-tool surface plus skill still adds about 12,900 prefix tokens (E2E). |
| 2 | Tool names | old names; review names (`find_identifier_occurrences`) | Not measured separately. |
| 3 | `gather_context` description | `d0-build`, `d0b-no-untrusted`, `d1-selective`, `d2-build` | With the prototype's own content, no visible difference. `d1-selective` was never run. |
| 4 | Server guidance text | distrust sentence; none; trust line | Paid, munarium-T1, perfect content: distrust 9 percent saving, trust line 41 percent. |
| 5 | Skill | none; explicit invocation (Badger); natural, original text; natural, revised text (Caribou) | Explicit: Gather use 0 of 5 to 5 of 5, correct patches 4 of 5 to 2 of 5. Natural: used in 7 of 10 live sessions; 1 of 4 in E2E. |
| 6 | Scope | agent chooses; configured on the connection | Decision, not measured. Removes a listing round trip. |
| 7 | Tool offered at all | plain arm against offered arm | E2E: offering costs 37 percent more over four pairs. Aardvark: within noise on three tasks. |

### 2.2 Whether the tool answers

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 8 | Decline rule | off; version 1; version 2 (wide words in task only, files that define named symbols, language scoping) | Free: declines 4 narrow tasks, passes the 5 required. Paid: loss on munarium-N-C2 falls from 74.8 to 4.4 percent, on bookbuilder-N-C4 from 82.9 to 36.9. |
| 9 | `NARROW_FILES` threshold | 3 | Only value tried. |
| 10 | Refusal wording | three drafts; the user's sentence | Not compared in paid runs. |
| 11 | Refusal file list | with; without | With: the list was wrong on bookbuilder-N-C4 and agents ignored it. Dropped. |

### 2.3 The reply

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 12 | Layout | full (16 files, census, outline); focus (6 files); ranges without text; passages | Paid, perfect content, munarium-T1: passages 20 to 29 percent saving, ranges 15 to 20. Full layout with prototype content: 7 to 19 percent dearer than no tool. |
| 13 | `use` line | none; assurance; plus no-reread; plus completeness; the old line with a partial-read instruction | Paid, perfect content: 20.0, 17.9, 14.6, 23.3 and 40.8 percent saving. Only the old line is clearly outside noise. Its partial-read instruction is untested alone. |
| 14 | Files in the reply | 6, 16 | Free: 47 truth files in the first 6, 72 in the first 16, of 168. |
| 15 | Passage byte cap | 8,000; 14,000; 16,000; 20,000 | Free with Qwen: 14,000 to 20,000 moves 40 to 46 of 113 notes for 29.5 percent more bytes. No paid evidence that the extra bytes pay. |
| 16 | Whole-reply cap | 8,192; 14,000; 20,000; 24,000; 131,072 | Free: a tight complete-frame cap removes most of the gain from extra passages. |
| 17 | Ranges per file | 4 | Free trace: the cut at 4 loses 12 of 61 overlapping notes. Other values not tried. |
| 18 | Range width | 60 lines; passages of 14 lines | Free: shorter excerpts lose one line hit. |
| 19 | First turn per file | off; on | Free: 28 to 30 notes at the lines, 43 to 53 files pointed at, two passage losses. |
| 20 | Offer ranges before full-layout trimming | off; on | Free: 43 to 44 at file level. |
| 21 | Spare-capacity expansion | off; up to 16 adjacent lines each side, originals protected | Free: 29 to 35 of 86 needs get a whole reference; 1,187 more bytes on average; no loss. |
| 22 | Novelty rule for extra ranges | half the lines new | Free: dropped real evidence (an OpenAPI range). Rejected. |
| 23 | Need-first ordering | off; on | Free: part of the adaptive-budget comparison; no clear gain. |
| 24 | Per-need status | covered; "not individually scored" | Kept for honesty; not measured. |
| 25 | Census section | present (10 files, 8 lines a term) | Not isolated. |
| 26 | Outline section | 10 files, 40 names | Not isolated. |

### 2.4 Finding and ranking files (deterministic)

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 27 | Term sources | anchors, quoted strings, identifiers in task and needs, map names holding feature words | The base design. 89 of 113 notes get a search hit in their lines. |
| 28 | Map-name expansion | 28 names; a name needs two words or a rare word | Not varied. |
| 29 | Too-common cut | a term in more than 20 percent of files is not listed | Not varied. |
| 30 | Term weights by source | anchor, quoted, named 2.0; wiring 0.9; enclosing definition 0.7; referred name 0.6 | Not varied. |
| 31 | Defining-file bonus | 1.6 | Not varied. |
| 32 | Distinct-term multiplier | 1 + 0.25 a term | Not varied. Interacts with extra hop terms. |
| 33 | Role weights | source 1.0, test 0.8, configuration 0.7, build 0.6, document 0.35, guidance 0.9; test 1.2 when a test is wanted | Document boost on literal match: 12 of 22 documents reach the first 16, but 6 truth files leave the first 6. Rejected. |
| 34 | Named-language rule | off; other-language siblings at 0.3 | Free: 43 to 47 in the first 6. Kept. |
| 35 | Second hop | 6 files, 24 terms, 40-file cut; all terms at 0.15; score only | All terms: 9 of 113 at the lines (was 28). Score only: reaches 5 more files at ranks 113 to 283, trades 3 gains for 4 losses in the first 6. Rejected. |
| 36 | Hop term order | alphabetical; by use in the top files | No difference. |
| 37 | Sibling test by name | off; on | One file reached at rank 109. No note changed. |
| 38 | Nearest project file | off; on | Two manifests at ranks 87 and 90. No note changed. |
| 39 | File nomination by need | off; on | First 6 fall 47 to 41. Rejected. |
| 40 | Path named in the request | direct credit | Not varied. |
| 41 | Path-word credit | 0.5 of rarity | Not varied. |
| 42 | Map version | `topical`, `topical-v3` | v2 used throughout the later work. |
| 43 | Definition patterns and role tables | one set of regular expressions | Not varied. Language coverage is whatever the patterns catch. |

### 2.5 The model

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 44 | Model | none; Qwen3-Reranker-4B, 8-bit weights, FP16 compute | Free: first 6 from 47 to 64 of 168; qualifying passages 28 to 40 of 113; 17 gains, 5 losses. |
| 45 | What is scored | file cards; ranges; both | File cards chosen. Range scoring with 80 judgments gains 8 needs and loses 7. Joint adds nothing. |
| 46 | Candidate pool | first 40 files | Ceiling with perfect choice and packing: 60 to 70 of 113. |
| 47 | Card content | path plus 480 characters from each of up to 4 ranges; short line-complete card | The short card is worse (19 against 29 of 86). |
| 48 | Query form | task, needs and anchors bundled; one need per judgment; labeled fields; direct-evidence wording; anchors omitted | Bundled 29 of 86 with 800 judgments. Per-need full matrix also 29 with 3,920. Direct wording 25. Anchors omitted 27. |
| 49 | Judgments per call | 40; 80; full matrix | 80 range judgments: 30 against 29. |
| 50 | Input token limit | 1,024 | 3 of 800 cards clipped. |
| 51 | Protected deterministic leader | off; on | 41 against 40, with two new task regressions. Rejected. |
| 52 | Second judgment, weak-need handling, rounds | earlier loop prototype | Weak-need handling changed nothing. Rounds beyond the first help only open needs. |
| 53 | Judging cost | 600 against 2,300 to 4,250 judgments a task | 600 keeps most of the delivery. |

### 2.6 The agent and the harness

| # | Lever | Values tried | Measured effect |
| --- | --- | --- | --- |
| 54 | Evidence source | perfect (oracle); hand-selected; prototype; native kernel | Perfect evidence saves 6 to 9 percent over 20 tasks, 22 to 32 on five of them. |
| 55 | Test access | none; `run_tests` in the session | E2E: both arms 4 of 4 with tests. Without tests, munarium-T1 passes 1 of 5. |
| 56 | Repair turn with test output | without; with | Dragonfly: same repairs, 70.3 percent cheaper with output. |
| 57 | Task kind and width | coding, research; broad, narrow | Narrow tasks lose with any Gather reply. The gain is in broad tasks. |
| 58 | Acting model | Sonnet 5.5 | Only one tried. A weaker actor is untested. |
| 59 | Price basis | invoice; one price for all cache writes | Required for any comparison; cache lifetime alone moves cost. |
| 60 | Session start state | cold prefix; cached prefix | Not controlled. It decides whether the fixed charge in summary point 2 appears. |

### 2.7 What the inventory says

- The levers with a measured effect larger than noise are few: the `use`
  line (13), the reply layout (12), declining narrow tasks (8), the model
  choosing files (44), spare expansion (21) and whether the tool is called
  at all (5, 7).
- Most ranking constants (28 to 32, 40, 41) were never varied. They are
  guesses that worked on twenty tasks.
- Two things dominate cost and are outside retrieval: the fixed charge for
  offering the tools, and whether the agent chooses to call Gather.
- Free replay scores and paid results disagree often enough that a free
  gain is a reason to test, not a result.

## 3. Why the prototype misleads

| Aspect | Prototype | Product |
| --- | --- | --- |
| Search | Python regular expressions over every text file per term; 5 to 10 s a call | SQLite FTS5 and selector lookups; milliseconds |
| Source text | Live files of a frozen snapshot | Stored extraction payloads, with a check against live bytes |
| Documents (PDF, Office, notebooks) | Skipped as binary | Extracted and indexed |
| Model | Separate Python process, block-rounded weights, 58 s for one live call | Native inference lane; a native 4B Arbiter is not qualified yet |
| Gather options | A subset (`budget`, `known`, continuations and several modes are missing) | Full contract |
| Scope, exclusions, denied paths | Re-implemented in the harness; one denied-path leak was found and fixed | Enforced by the kernel |
| Freshness | A changing inventory could expire mid-call | Publications and pinned readers |
| Other six tools | Borrowed from the native service | Native |

A rule that wins in the prototype has shown that an idea is worth trying.
It has not shown what the product would do with it.

## 4. The question we should have asked

"What does a coding agent need, that it often lacks, to save turns and
finish at lower cost?" The working answer, from Codex's review of the
failed campaign and of the ordinary-tools sessions, which this analysis
accepts:

> A coding agent often lacks a cheap way to resolve the uncertainty that
> decides its next action. A tool saves time and money when its answer lets
> the agent skip work it would otherwise have done.

### 4.1 Where an agent gets stuck

| The agent is unsure of | What would help | Work it removes |
| --- | --- | --- |
| Which path actually runs | The entry point, the implementation and the configuration that selects it | Reading several plausible implementations and tracing each |
| What to inspect before editing | A small set of related locations, each with its role: the rule, where it is applied, a representative test | Finding one location a turn, because each read reveals only the next name |
| What would show the change is wrong | The right test selector, its fixture, what the environment allows | A speculative patch, the wrong suite, debugging the test setup |
| What is supposed to happen | The product decision or compatibility promise, or a clear statement that none exists | Searching code for intent the code cannot hold; rework |
| Whether earlier findings still hold | Which revision and working-tree state a finding describes, and what changed since | Defensive re-reading after an edit; acting on stale evidence |

### 4.2 What the ordinary-tools sessions show so far

These are observations from few sessions and are hypotheses for the study.

- Sonnet searches and reads in parallel without help. In all 60 baseline
  sessions the first turn was a search, and every session issued parallel
  reads at some point.
- 19 of 60 sessions spent two or more search-only turns before the first
  read. That marks where to look. It does not show those turns were wasted.
- In four fresh sessions the avoidable work was specific each time: a
  service behind a handler found one turn late; a second search needed only
  to get line numbers; a test strategy the environment forbade, found after
  the tests were written. In the fourth session nothing arrived late, and
  no tool could have helped.
- A noisy search result is not by itself a problem. One session got a
  250-file result and read the right two files on its next turn.

### 4.3 The test for any proposed feature

For each costly stretch of a session, ask: **what is the smallest fact,
available at that moment, that would have changed what the agent did
next?** A feature is worth building only if we can name

1. the fact,
2. the turns, reads or repairs it removes, and
3. the change in behavior that would prove it: sequential reads become
   parallel, a wrong edit does not happen, the right test runs first.

"Here are six relevant files" fails this test. "The CLI and the HTTP
endpoint both call this function, and this test exercises the failing
branch" passes it.

### 4.4 What this changes in the earlier analysis

- The lever inventory (section 2) stays as a record. Most of its ranking
  and packing levers tune the old measure and lose priority.
- The reply's purpose changes from "the passages" to "what to read
  together, and why each matters".
- Verification becomes a subject in its own right. It was absent from the
  first draft, although the Dragonfly series had already shown test output
  cut repair cost by 70 percent.
- The other six tools matter as much as Gather Context. A search hit that
  carries path, line and enough context to choose a range saves a turn
  without any brief.
- The case for the Rust index gets stronger. "The handler delegates to this
  service" is a call edge. The index stores call edges; the Python map does
  not.

## 5. The study: evidence before design

No Rust change is made until this stage has reported and the user has
reviewed it. It has three parts. The first costs nothing and starts the
others.

**Progress on 28 November 2026.** Part A has a first result and Part C a
second pass with the sources read. Part B's first series, Egret, has run:
56 sessions for $11.81. Findings are in the
[study record](agent-needs-study.md) and the
[sources page](agent-needs-sources.md); section 5.5 carries the earlier
points that change this plan and **section 5.7 holds the Egret results,
which await the user's review before any further action.**

### 5.1 Part A: the transcripts we already have

- **Material.** The 60 ordinary-tools baseline sessions (20 tasks, three
  repeats), the E2E controls, and the Aardvark, Badger, Caribou and
  Dragonfly sessions, including their failures.
- **Method.** Code each session turn by turn: search, read, edit, test,
  repair. Mark every *late fact* (something learned on one turn that an
  earlier turn needed), every repeated read, every edit later undone, and
  every failed check with its cause.
- **Output.** A table of late facts by kind, with the work each cost, and a
  failure list by cause. A first count of how much of a session's cost is
  discovery, how much is writing, and how much is verification and repair.
  That last split sets the ceiling on what any retrieval tool can save.
- **Maintained tooling.** The coding script lives under
  `scripts/arbiter-answer-eval/` with a README. Judgments are made directly
  by the primary agent, as before; no judge agents.

### 5.2 Part B: new Sonnet sessions with ordinary tools only

Purpose: watch what an unaided agent does on a wider and more realistic
range of work than twenty development tasks in two repositories.
Section 5.6 lists the eight measurements every session must yield; the
task set and the coding rules are built to produce them. The detailed
plan (series, tasks, arms, preparation) is in
[agent-needs-sessions.md](agent-needs-sessions.md).

- **Budget: $200**, a hard ceiling across the whole study, tracked from
  session receipts. Sessions so far have cost about $0.06 to $0.25 each,
  so the budget is far more than a first round needs. Spend in tranches
  and stop when new sessions stop showing new kinds of late fact:

  | Tranche | Ceiling | Purpose |
  | --- | --- | --- |
  | 1 | $40 | Breadth: new tasks across all four repositories, tests available in the session |
  | 2 | $60 | Depth: the task kinds where tranche 1 found the most avoidable work, with repeats |
  | 3 | $60 | Hand-supplied help on fresh matched tasks: a hand-written map, the map with two stand-in tools, and a deliberately stale map (section 6.10) |
  | Reserve | $40 | Reruns after harness faults; unspent if not needed |

- **Conditions.** Sonnet with its ordinary file tools and the ability to run
  tests, as in normal development. No AIRK, no MCP tools, no skill. Full
  transcripts and token categories kept.
- **Tasks.** Coding and research, broad and narrow, including bug fixes
  from a failing test, changes that cross several files, changes that need
  a product decision found only in documents, and work after an edit has
  made earlier findings stale.
- **Repositories** (set by the user, 28 November 2026). Four local
  checkouts under `D:\code\Github`, each used from a frozen snapshot:

  | Repository | Tracked files | In earlier experiments |
  | --- | ---: | --- |
  | `bookbuilder` | 8,250 | Yes |
  | `munarium` | 1,038 | Yes |
  | `askthefiles` | 839 | No |
  | `ServiceWire` | 161 | No |

  The two additions give sizes from 161 to 8,250 files and tasks the
  earlier rules were never tuned on. Tasks are spread across all four;
  findings are reported per repository as well as together. `airk` was
  on the list at first and the user removed it the same day as too large
  and too volatile.
- **What is recorded.** Turns, tool sequence, bytes entering context by
  tool, cost at one price, time, final correctness by independent check,
  and the Part A coding.
- **Tranche 3 is the cheapest honest test of an idea.** It checks whether a
  fact helps before any system is built to produce it. It predicts a
  behavior change and looks for it. First candidates, each supported by
  our transcripts and by outside studies (section 5.5): the hidden
  dependencies of the code being changed, with each file's role; the tests
  that cover that code; a short map of how the repository builds and runs
  its tests.
- **Repeats and controls.** Identical runs vary about twofold on average,
  here and in published work. Every condition is repeated and compared
  only with controls run at the same time, with model settings recorded.
- **Correctness is measured in every session.** Published work finds that
  more time before the first edit goes with more success, so a saving in
  discovery counts only if correctness holds.
- **Series names** continue the animal alphabet from E.
- **Rules that still bind.** One price for comparison. Private task text
  and source sent to Anthropic need the user's consent for each new
  repository. The earlier direction that model-assisted work uses OpenAI
  models stands; Sonnet is the subject being observed, by the user's
  decision.

### 5.3 Part C: online research

Purpose: learn what others have measured, so the study does not rediscover
it at our expense.

- **Questions.**
  1. Where do coding agents spend turns and tokens: locating code, reading,
     editing, or verifying and repairing?
  2. Why do coding agents fail? Published failure analyses of agent
     trajectories on real repository tasks.
  3. Which kinds of context have been shown to help or to hurt: repository
     maps, call graphs, retrieval, test selection, documentation?
  4. What is known about the cost of offering tools: definition size, tool
     count, skills, and how often agents choose an offered tool?
  5. What do the makers of agents and models advise about tool design and
     context, and what evidence do they give?
  6. How do other code-context products for agents present results, and
     what have they reported about measured benefit?
- **Sources to search.** Peer-reviewed and preprint studies of agent
  trajectories on repository benchmarks; engineering write-ups from model
  and agent makers; reports from code-search and code-assistant products;
  public evaluations of MCP servers. Each claim is traced to its primary
  source and marked as measured, reported or opinion.
- **Output.** `docs/history/campaigns/arbiter/agent-needs-sources.md`: findings by question,
  each with its citation, the strength of its evidence and what it implies
  for AIRK. Claims that conflict with our own transcripts are listed, not
  smoothed over.

### 5.4 The study report

One document, `docs/history/campaigns/arbiter/agent-needs-study.md`, that answers:

1. What does the agent do, by task kind?
2. Which facts arrive late, how often, and what does each cost?
3. Why do sessions fail?
4. How much of the cost could any outside help remove at all?
5. Which hand-supplied facts changed behavior and cost, and which did not?
6. What do outside sources add or contradict?
7. What is the measured ceiling of each candidate direction (the eight
   measurements of section 5.6)?

The user reviews this report before the design review begins.

### 5.5 Findings so far that change this plan

From our own transcripts ([study record](agent-needs-study.md)):

1. Without tests, 73 percent of a coding session's cost and 94 percent of a
   research session's comes before the first edit. With tests (four
   sessions) it is 51 percent, with 23 percent in verification.
2. Reading is sequential: 824 files read in 62 sessions, 150 of them in the
   first wave; a median of five read waves a session.
3. Of 639 files first read in a later wave, 575 had already been named in
   an earlier search result. The agent had the path and lacked the file's
   role. The other 64 were found by searching for a name taken from the
   file just read: a handler to its service, a call to its handler through
   a message name.
4. The same task with the same inputs cost $0.55 and $0.17 twelve hours
   apart.

From outside sources ([sources page](agent-needs-sources.md); preprints,
some read as abstracts only):

5. For strong models, reaching the right code is not the main failure: 60
   to 69 percent of failures edit the right functions and still produce a
   wrong patch. Agents open 8 to 12 times more files than needed, and read
   operations take about three quarters of tokens in one measurement.
6. A dependency-graph tool offered to Claude Code was called in 42 percent
   of trials despite an instruction, and never on one task group. It
   reached 99.5 percent of required files when called and 80.2 percent
   when not.
7. A code-to-test map cut test regressions from 6.08 to 1.82 percent.
   Instructing the agent to work test-first without the map raised them to
   9.94 percent.
8. Across agents, delaying the first edit correlates with resolving the
   task (0.68), and so does the share of effort spent validating (0.50).
9. The makers of Claude Code replaced a pre-built index with live grep,
   citing stale indexes, and advise few tools, concise replies and content
   loaded when needed.

What changes:

- **Aim.** Narrow what the agent reads and support verification. Locating
  code is not where a strong agent needs help.
- **Delivery.** Put structural evidence inside replies the agent already
  asks for. A tool the agent must choose is often not chosen, here and
  elsewhere.
- **Information, not instruction.** Give the dependency, the test map, the
  role of a file. Do not tell the agent how to work; the Badger skill and
  the test-first instruction both lowered results.
- **Guard.** Correctness in every comparison.

### 5.6 Measurements the paid sessions must produce

The sessions are unaided, so they cannot test a solution. They can
measure how much room each candidate in sections 6.8 and 6.9 has. Every
session is coded for the eight measurements below, and tranche 3 tests the
facts by hand.

| # | Measurement | How it is taken | What it decides |
| --- | --- | --- | --- |
| 1 | Which late fact dominates: a hidden dependency, the covering test, or how to build and run | Each late fact from the Part A coding is classed by kind, per repository and task kind | Which information to supply first |
| 2 | How much reading is waste | Files and ranges read that the session never edits, cites or uses in its answer, as a share of bytes read | The room for narrower reads and for a reading set |
| 3 | How much of discovery is reading to find, and how much is reading to understand | Reads of files later used count as understanding; reads that only led to the next search count as finding | The ceiling for a local scout |
| 4 | How much context is carried but never used again | Tool results that no later edit, answer or search draws on, weighted by the round trips they were carried through | The ceiling for a context manager |
| 5 | How often facts and failures repeat across sessions of one repository | The same late fact or the same failure cause seen in two or more sessions | The value of memory learned from sessions |
| 6 | What verification costs and why | Verification cost split into choosing tests, running them, reading results and repairing; whether the first run was the right tests | The room for a verification service |
| 7 | Whether a hand-written orientation card reduces read waves with correctness held | Tranche 3: matched pairs with and without a card of build, test layout and main components | Whether an up-front map earns its tokens |
| 8 | Whether enriched search results are used and help | Tranche 3: matched pairs where search results are given by hand with the enclosing range, callers and covering tests | Whether structure inside ordinary answers works |

What this adds to the session design in section 5.2:

- Tasks are chosen so each repository has several sessions of related
  work. Measurement 5 needs repeats within a repository, not only across
  them.
- Every coding task has tests the agent can run, and the commands it runs
  are recorded. Measurement 6 needs them.
- Each session's final answer or patch is kept with the transcript so that
  what was used can be told from what was only read (measurements 2 to
  4). These three are judged directly from the transcript and will carry
  some judgment; the coding rules are written down before the sessions
  run.
- The orientation card and the enriched results for tranche 3 are written
  by hand from the repository, before the matched sessions, and never from
  a task's reference answer.

### 5.7 Egret results, for review (28 November 2026)

The first paid series of the study. **Nothing has been acted on.** Firefly,
Gecko, the design review and all Rust work wait for the user's review of
this section. Session plan and preparation record:
[agent-needs-sessions.md](agent-needs-sessions.md). Measurement rules,
fixed before the transcripts were read: section 12 of that page.

**What ran.** 28 tasks in four repositories (`ServiceWire` 8,
`askthefiles` 8, `munarium` 8, `bookbuilder` 4), two sessions each: 56
sessions. Sonnet 5.5 in Claude Code 2.1.330, its ordinary file tools, a
tool to run the repository's tests, and the repository's own guidance file
placed before the task. No AIRK, no retrieval tools, no skill.

**Spend.** $11.81 invoiced for the 56 sessions, the four pilot sessions
included; $0.21 a session on average. With $0.07 of probe calls the study
has spent $11.88 of its $200.

#### Correctness

| Task kind | Sessions | Passed | How checked |
| --- | ---: | ---: | --- |
| Bug fix, small change, feature, document rule, two-step | 34 | 34 | Hidden tests, each proven to fail on the starting code and pass on the real change |
| Write tests | 6 | 5 | Planted faults; one session caught 2 of 3 |
| Research | 16 | 16 | Rubric: 12 by a citation check, 4 by reading where the check or the rubric fell short |

The unaided agent finished essentially everything correctly. Two rubrics
were found wanting while judging: one listed too few places that enforce a
rule, and one cited the older of two code paths where the agent correctly
traced the current one.

#### Where the cost went

At one price, by round trip. "Discovery" is everything before the first
edit; "verification" is everything from the first test run on.

| Sessions | Count | Discovery | Writing | Verification | Final answer |
| --- | ---: | ---: | ---: | ---: | ---: |
| Coding, with tests and guidance | 40 | 42% | 6% | 52% | 0% |
| Research, with guidance | 16 | 83% | 0% | none | 17% |
| Earlier baseline, coding, no tests, no guidance | 44 | 73% | 27% | none | 0% |

**With tests available, verification costs more than discovery.** The
earlier picture, in which discovery was three quarters of a coding
session, came from sessions that could not run tests.

One caution on the 52 percent, in the next table's last row.

#### How the agent verified

40 sessions ran tests, 93 runs in all, 2.3 a session.

| Observation | Count |
| --- | ---: |
| Test runs that selected nothing and so ran everything offered | 27 of 93 |
| Test runs that failed | 30 of 93 |
| Runs stopped by the output limit or the time limit | 9 |
| Runs that failed to compile, in test files the agent itself had just written | 6 |
| Coding sessions (not test-writing) in which the agent added a test file unasked | 10 of 34 |
| First test run of the session passed | 26 of 40 |
| Share of all tool output bytes that was test output | 22% |
| Output of one passing test run, median | 7 KB; 31 KB in `askthefiles` |

- **The agent does not know which tests cover its change.** It ran
  everything, or picked test classes by their names: after an identity
  change in `askthefiles` it ran account-flow, scaffold and help tests in
  turn, each returning 30 to 50 KB.
- **Running everything often fails for reasons unrelated to the task,**
  such as the output limit, and that round trip is paid for.
- **It writes its own tests and then repairs them.** Six runs were spent
  on compile errors in tests the agent had just written.
- **A flaw in our own test tool inflates these figures.** The setting
  added to show failing tests' messages also lists every passing test, so
  a passing run returns far more text than a developer would see. Test
  output was 22 percent of all tool output. The 52 percent verification
  share is therefore an upper reading. The tool should report a passing
  run in a few lines, and the share should be measured again before it is
  relied on. The direction of the finding does not depend on it: the
  wasted and repeated runs are in the transcripts.

#### Measured again with concise test output (series Firefly)

The user chose to fix the test tool and measure again. The tool now
reports a passing .NET run in a few lines and keeps full detail for
failures: 50 passing tests return 420 bytes. Firefly then ran the 20 tasks
that have tests, one session each, with everything else as in Egret. Cost
$3.77.

| Measure, tasks with tests | Egret (40 sessions) | Firefly (20 sessions) |
| --- | ---: | ---: |
| Cost a session, at one price | $0.219 | $0.185 |
| Discovery share | 42% | 47% |
| Writing share | 6% | 16% |
| Verification share | 52% | 37% |
| Test runs a session | 2.33 | 2.35 |
| Runs that selected nothing and ran everything | 27 of 93 | 16 of 47 |
| Runs that failed | 30 of 93 | 13 of 47 |
| Runs stopped by the output or time limit | 9 | 0 |
| Output of a passing run, median | 7,184 bytes | 442 bytes |
| Test output a session, mean | 29,900 bytes | 7,800 bytes |
| Passed the hidden check | 39 of 40 | 18 of 20 |

| Repository | Egret cost a session | Firefly cost a session | Egret verification | Firefly verification |
| --- | ---: | ---: | ---: | ---: |
| `ServiceWire` | $0.108 | $0.109 | 43% | 29% |
| `munarium` | $0.189 | $0.182 | 33% | 32% |
| `askthefiles` | $0.309 | $0.186 | 68% | 50% |
| `bookbuilder` | $0.370 | $0.422 | 46% | 31% |

What the comparison shows:

- **The true verification share is about 37 percent, not 52.** About a
  third of the verification cost in Egret was our own tool's verbose
  output. Verification is still the second largest part of a coding
  session, close behind discovery at 47 percent.
- **Making test output concise cut the cost of a session by 16 percent,
  and by 40 percent in the repository with the heaviest tests,** with no
  retrieval and no change to the agent. Short tool output is worth real
  money, and the change costs nothing at run time.
- **The agent's behavior did not change.** It still made 2.35 test runs a
  session, still ran everything in a third of them, and still failed
  about three runs in ten. The finding that it does not know which tests
  cover its change stands on the cleaner data.
- **Two sessions failed their checks.** In `askthefiles-E3` the redirect
  was placed after a check that answers "service unavailable" for account
  pages, so one case in ten returned the wrong status: a real ordering
  mistake, in one of three sessions of that task. In `munarium-E5` the
  agent's new tests again missed the same planted fault, as in one of the
  two Egret sessions: a real weakness in the tests it writes for that
  rule. Over both series, coding and test-writing sessions passed 57 of
  60.

Limits of the comparison: Firefly has one session a task against two, the
two series ran some hours apart on the same day, and single sessions vary
about twofold. `bookbuilder`'s two sessions are too few to read.

Study spend after Firefly: $15.65 of $200.

Series names: "Firefly" was planned for the depth series and was used
here for the re-measurement, since each new series takes the next letter.
The depth series and the hand-supplied-help series, if run, take the
letters that follow.

#### How the agent read

| Measure | Coding (40) | Research (16) |
| --- | ---: | ---: |
| Round trips, median | 6 | 7 |
| Files read, median | 5 | 10.5 |
| Read waves before the first edit, median | 1.5 | 4 |

| Measure, all 56 sessions | Value |
| --- | ---: |
| Files read | 374 |
| Of those, never used (not edited, not cited, not tested) | 111 (30%) |
| Bytes read from unused files, share of bytes read | 18% |
| Finding (searches and unused reads) against all search and read bytes | 37% |
| Carried context that belonged to searches and unused reads | 35% |
| Late facts (used files first read late) | 145 |

Late facts by kind:

| Kind | Coding sessions | Research sessions |
| --- | ---: | ---: |
| Dependency (another source file) | 14 | 89 |
| Covering test | 16 | 4 |
| Intent (a document) | 19 | 0 |
| Build or run (project or configuration file) | 3 | 0 |

- **For coding tasks of this size, discovery is already short.** A median
  of 1.5 read waves and five files leaves little for a reading set to
  save. In coding sessions the late facts were tests and documents as
  often as source files.
- **Research and tracing tasks are where reading is sequential:** four
  waves, ten files, and 89 dependencies found late across 16 sessions.
- **About a third of what is searched, read and then carried is never
  used.** This is the room a narrower read or a context manager has. It is
  smaller than the 8 to 12 times over-reading published for benchmark
  agents.
- **Late facts repeat within a repository.** 44 files were a late fact in
  two or more sessions. In `askthefiles`, one registration file was found
  late in four different tasks and the program's start-up file in three.

#### By repository

| Repository | Sessions | Cost at one price | Round trips, mean | Verification share | First test run passed |
| --- | ---: | ---: | ---: | ---: | --- |
| `ServiceWire` | 16 | $2.06 | 4.9 | 46% | 12 of 12 |
| `munarium` | 16 | $3.08 | 6.1 | 36% | 12 of 12 |
| `bookbuilder` | 8 | $2.52 | 9.5 | 49% | 0 of 4 |
| `askthefiles` | 16 | $4.65 | 7.9 | 71% | 2 of 12 |

Cost follows the test suite more than the code size: the two repositories
with slow, large or environment-dependent tests cost the most.

Narrow and broad tasks differed little (6.9 against 6.6 round trips).

#### What this says about the plan

Stated as readings for review, not decisions.

1. **Verification is the first place to help.** Telling the agent which
   tests cover the code it is changing, and how to run only those, attacks
   over a third of coding cost (37 percent on the corrected measurement)
   and the behavior seen most often: running everything, guessing, repairing its own tests. Outside
   work found the same (a code-to-test map cut regressions by two thirds).
   This moves the "verification answers" direction of section 6.3 and the
   verification service of section 6.9 to the front.
2. **A reading set matters for tracing and research, less for small
   changes.** The two-tool design of section 6.10 keeps `related`, but its
   test should be on tracing tasks and larger changes, not on the kind of
   coding task used here.
3. **The map should carry how to test.** Per project: the command, the
   selector for one class or one test, which tests need what, and which
   test classes cover which area. The pilot showed guidance changes what
   the agent does.
4. **Short tool output is worth real money.** A passing run in a few lines
   instead of 30 KB is a saving with no retrieval in it. This applies to
   anything AIRK returns.
5. **Learned repository memory has a measured basis:** the same files are
   found late again and again within a repository.
6. **The unaided agent is correct here.** No help can raise correctness on
   tasks like these; the gain can only be cost and time, and correctness
   can only be lost. Harder tasks are needed to see failures.

#### Limits

- The tasks are small: a median of six round trips, and task statements
  written with enough detail to make a hidden check fair, which itself
  shortens discovery. Real requests are often vaguer.
- 28 tasks, two sessions each, one model, one client. Single sessions vary
  about twofold.
- `bookbuilder`, the largest repository, supplied only four tasks.
- The measurement rules are mechanical. "Used" is judged from edits, the
  final answer and test selectors, and file kind from the path.
- Guidance was placed before the task as a stand-in for how a client
  loads it.
- The test tool's output setting inflates verification cost by an amount
  not yet measured.

#### Choices for the user

1. **Fix the test tool's output and measure again.** Done on the user's
   word: series Firefly, above. Verification is 37 percent of a coding
   session, and concise output alone cut cost 16 percent.
2. **Firefly as planned, or revised.** The plan's depth series repeats the
   tasks with the most avoidable work. On this evidence it should repeat
   the verification-heavy and tracing tasks.
3. **Gecko's arms.** The plan tests a hand-written map, the map with two
   stand-in tools, and a stale map. On this evidence add an arm that gives
   only the covering tests and how to run them, since that is the
   narrowest test of the largest finding.
4. **Harder tasks.** Add larger and vaguer tasks, so that there is
   discovery to shorten and failure to prevent.

### 5.8 Phase 0 results (from 28 November 2026)

The user said go on 28 November 2026 for phases 0, 1 and 2 of section 10.

#### Step 0.1: delivery probe on Claude Code

`scripts/arbiter-answer-eval/hook_probe.py`, Claude Code 2.1.330 headless,
`claude-sonnet-5-5`, a synthetic folder holding one two-line file and no
repository content. Every hook logs the input the client delivered and
adds one marker line as `additionalContext`. Receipts:
`study/probes/hooks-r1` (inside the `airk` checkout, whose folder the
client trusts) and `study/probes/hooks-r2-outside-trusted` (run under the
session's temporary folder, which has no trust record, then copied).
Cost $0.56 for nine calls, a first attempt with a path fault included.

| Question | Answer, with the call that shows it |
| --- | --- |
| Do hooks run headless | Yes, in every call |
| In a folder with no trust record | Yes, from flag-level settings (`--settings`, call A) and from the folder's own `.claude/settings.json` with `--setting-sources project` (call B), both outside any trusted parent |
| Does session-start context reach the model | Yes. It arrives as a hook-context message in a system position near the start, not inside a tool result |
| Does `UserPromptSubmit` and `PreToolUse` context reach it | Yes, both (question 5 of section 6.10: the route exists, the first version still does not use it) |
| Does after-tool context reach it | Yes, as a hook-context message right after the tool result |
| Does a sub-agent see session-start context | **No.** The sub-agent reported only its own start marker and its own tool markers |
| Does sub-agent-start context reach the sub-agent | Yes |
| Do tool hooks fire inside a sub-agent | Yes. Their input carries `agent_id` and `agent_type` (`general-purpose`); so do `SubagentStart` and `SubagentStop` |
| A slow hook | An after-tool hook that sleeps 20 s with `"timeout": 3` was cancelled (`outcome: cancelled`); the session went on and finished in 7.2 s with nothing added. Fail-open holds on the client side |
| Effect on the prompt cache | A session-start addition of about 3,040 tokens left the cached prefix intact: cache reads stayed at 2,655 tokens and the addition was written to the one-hour cache (3,748 against 705 tokens written). Identical additions in two consecutive sessions were written both times, since each session's own context comes before them. So the map costs one cache write a session, and does not break the cache of the tools and system prompt |
| Input fields | Every event: `session_id`, `transcript_path`, `cwd`, `hook_event_name`. Tool events add `tool_name`, `tool_input`, `tool_use_id`, and after the tool `tool_response` and `duration_ms`. `SessionStart` gives `source`; `SessionEnd` gives `reason`; `UserPromptSubmit` gives `prompt` |

Two facts found on the way that the product adapter must handle:

- **Claude Code on Windows runs hook commands through Git Bash.** A
  command line with backslash paths failed in the first attempt (`command
  not found`, the backslashes removed). The installed hook command must
  use forward slashes or no path at all.
- A session started with `--setting-sources project` inside the `airk`
  checkout loaded that checkout's own `CLAUDE.md` from the parent folder
  (55,000 tokens written to the cache in call B of `hooks-r1`). Study
  sessions keep `--setting-sources ""` and pass hooks with `--settings`.

**Consequence for Gecko (step 0.4):** the map and the covering tests are
delivered through real hook commands, as in the product, not through the
prompt prefix.

#### Step 0.2: sixteen harder tasks

Twelve coding tasks and four tracing questions, private inputs under
`study/tasks-gecko`, frozen in `freeze.json` (revision 2). Each coding task
starts from the head commit with a behavior taken out (by hand edits, or by
reversing a commit's changes to named files); its hidden check is the
repository's own test file for that behavior, deleted from the starting copy
and laid back for grading. Every check was proven by `study_task_check.py`:
it fails on the starting copy and passes on the real code, and the proof now
records which tests failed.

| Task | Kind | Files the fix touches | Hidden check |
| --- | --- | --- | --- |
| `servicewire-G1` | TCP connect under a saturated thread pool, sockets not leaked | 4 (revert of c0f9992) | `IssueRegressionTests` |
| `servicewire-G2` | Framed-wire error answers as the protocol document says | 2 | `WireV2Tests` |
| `servicewire-G3` | Exceptions from service methods reach the caller | 2 (one deleted file to rebuild) | `CompiledDispatchTests` |
| `askthefiles-G1` | Two data-connector safeguards (address notations, edit guards) | 2 | `DataConnectorReviewTests` |
| `askthefiles-G2` | Help shows each person only their sections and links | 2 | `HelpTests` |
| `askthefiles-G3` | Ingress trust as the deployment documents say | 1, rule in documents | `ScalingTests` |
| `askthefiles-G4` | Report export and download need a recent MFA sign-in | 2 | `ScaffoldTests` |
| `munarium-G1` | Python client never resends a delivered command | 2 | `test_replay_safety`, five review-batch tests |
| `munarium-G2` | Profile-less turn bytes unchanged; both transports agree | 2 | `test_evidence_hierarchy` |
| `munarium-G3` | The same retry rule in the .NET client | 2 | The .NET client test project |
| `munarium-G4` | Recovery checkpoint pages within the documented size | 1 (Rust), rule in documents | `munarium-store-mem` tests |
| `munarium-G5` | Budget replacement sends exactly the budgets | 2 | `test_max_tokens`, synchronous tests |

Tracing questions with rubrics: `servicewire-T1` (sync and wire choice),
`askthefiles-T1` (answering a question), `munarium-T1` (platform action
ledger), `bookbuilder-T1` (Ironspire generation job). The two Egret rubrics
found wanting were corrected (`askthefiles-E7` accepts the start-up
authorization policies; `servicewire-E6` accepts the v2 call path).

Departures, stated: two tasks touch one file, with their rule written in
documents; "several files" is two for most. Async Python tests are left out
of two checks because the test tool's offline guard refuses the socket pair
asyncio needs on Windows. `askthefiles-G1`'s statement was revised after the
price probe: its check asserts two exact refusal messages and a link-local
address, which the first statement did not give; both probe sessions that
failed it had done reasonable work.

#### Step 0.3: maps and covering-test facts

Four maps written by hand from the repositories' structure, never from a
task's answer: `study/gecko/maps/<repository>.md`. Rendered sizes: ServiceWire
about 2.2 KB, askthefiles 7.7 KB, munarium 6.3 KB, bookbuilder 2.2 KB, each
under its budget by the map-size rule. Test-file names in a map are rendered
from the session's own working folder, so a map never names a file the
session's checkout lacks (the hidden check files among them).

Covering tests after an edit are not written by hand per task. The hook
(`study_hook.py`) finds them mechanically in the working folder: the names
the edited file defines, looked up in its test files, at most three files,
with the `run_tests` selector that runs only those. This is the same rule as
the product's code-to-test map, so Gecko tests the product's form of the fact.

#### Step 0.4: Gecko, price probe

One session of each arm on `askthefiles-G1` (receipts in
`agent-cost/Gecko-price-probe`): $0.54, $0.51 and $0.43. The map-and-tests
arm used 7 round trips and 1 test run against 10 and 5 for the control.
At a mean of about $0.49, 144 sessions cost about $71, against the $70
ceiling; the ceiling was restated to $80, which keeps the plan's projected
total (study so far $17.8, Gecko $80, Heron $45, Ibis $45) under $200. The
series runs in two parallel streams by repository; results follow when it
ends.

#### Series Gecko results (gate A), 28 November 2026

All 144 sessions ran: 16 tasks, three arms, three sessions each, Sonnet,
$63.97 against the $70 ceiling (`agent-cost/Gecko/series.jsonl`, the first
line with a cost for each session). Arms: **plain** (the control), **map**
(the hand-made session map of step 0.3 at session start) and **map-tests**
(the map, plus the covering tests and command after each edit). Both were
delivered by a real hook (`study_hook.py`), not a prompt prefix.

| Tasks | Arm | Cost | Against plain | Round trips | Test runs | Checks passed |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 12 coding | plain | $16.28 | | 10.5 | 2.92 | 30 / 36 |
| | map | $14.83 | −8.9% | 10.4 | 2.44 | 29 / 35 |
| | map-tests | $15.36 | −5.6% | 10.7 | 2.67 | 29 / 35 |
| 4 tracing | plain | $6.19 | | 8.9 | | not graded |
| | map | $5.78 | −6.6% | 8.3 | | not graded |
| | map-tests | $5.54 | −10.4% | 8.3 | | not graded |
| All 16 | plain | $22.47 | | 10.1 | | |
| | map | $20.60 | −8.3% | 9.9 | | |
| | map-tests | $20.91 | −6.9% | 10.1 | | |

By task, the map arm cost less than plain on 13 of the 16 tasks and
map-tests on 12. Mean wall time per coding session fell from 206 s to
177 s with the map. The map added 2.2 to 4.4 KB at session start, and
map-tests added up to 1.1 KB more after edits.

What the series shows:

- **The map lowers cost with correctness held.** The saving, about 8%, is
  real but half the 15% goal of section 10.1. Checks are unchanged:
  askthefiles-G3 and G4 fail in every arm and every session, and the other
  ten coding tasks pass everywhere.
- **Covering tests after an edit add nothing over the map on these tasks.**
  map-tests is between plain and map on cost. It ran fewer tests than plain
  but more than map, and its checks are the same. The agents mostly found and
  ran the right tests already: plain averages under three test runs a session.
- **Round trips barely move** (10.5 to 10.4 on coding tasks). The saving comes
  from smaller turns, not fewer of them.

Limits:

- Three sessions a cell. The median spread of cost within a cell is $0.033,
  so a per-task difference under about $0.05 is noise. Only the totals and
  the 13-of-16 count carry weight.
- The maps were made by hand by the rules of section 6.10. The built
  generator (Phase 3) is measured by Heron.
- Two coding sessions finished but have no grade: munarium-G3 map r1 and
  munarium-G4 map-tests r2. They count as neither passed nor failed above.
- askthefiles-G3 and G4 failing in all nine sessions each points at the
  tasks or their checks rather than the arms. They are to be re-proved before
  Heron uses them.
- The 12 tracing answers per arm are not yet graded by their rubrics, so
  only their cost is reported.

Gate A reading, by the rule of Phase 0 ("if the map and the covering tests
do not lower cost with correctness held, the phases below are reconsidered"):
the map does lower cost with correctness held; the covering-tests addition
does not add to it on these tasks. The phases continue; Heron part 1 measures
the built map and the hook's covering tests with the product's own hooks.
This is for the user's review.

### 5.9 Phase 1 results (from 28 November 2026)

#### Accuracy by running (step 1.7)

The tests that fail when a change is taken out are known for every proven
coding task of Egret and Gecko: the check files. The native kernel answered
`covering_tests` for each source file the change touched, on a clean export
of the solution commit (`covering_tests_accuracy.py`, receipts in
`study/covering-accuracy-r1`).

| Measure | Result | Bar (question 9) |
| --- | ---: | --- |
| Cases | 22 (ServiceWire 3, askthefiles 8, munarium 9, bookbuilder 2) | |
| Failing test files named | 20 of 25 (80 percent) | At least 75 percent |
| Cases naming more than ten files | 3 of 22 | No more than ten for a change |
| Other files named, median | 7 | |

The five misses are tests that reach the code through an HTTP request to the
application (`askthefiles-G4`, `askthefiles-E3`), through a default object
the test never names (`servicewire-G3`), or through the other client of a
pair (`munarium-G1`, `munarium-G3`, one of two files each). Static reading
cannot see these, as section 6.10 said it would not. The bar is met in
aggregate; the three cases over ten are changes to two files whose links
were added together.

Timings, slowest call a repository, debug build, three measurements on
the same exports:

| Lookup | ServiceWire | askthefiles | munarium | bookbuilder | Failing files named |
| --- | ---: | ---: | ---: | ---: | ---: |
| r1: read every test file of the language (up to 600) | 0.36 s | 1.33 s | 2.47 s | 12.88 s | 20 of 25 |
| r2: read only test files the lexical index finds a name in | 0.35 s | 1.11 s | 0.87 s | 8.41 s | 19 of 25 |
| r3: count names found per file, read the 40 best and the paired | 0.47 s | 1.11 s | 1.85 s | 1.93 s | 20 of 25 |

The r3 lookup is kept: every call fits the 3-second after-tool limit of
section 6.10 with the same accuracy as reading everything. These are debug
builds of the kernel called directly; a release build through the service
is measured with the hooks (Phase 2).

#### Verification by reading (step 1.8)

One public repository per catalog family, cloned at depth 1 into
`study/catalog-verify-r1` (28 clones, about 130 MB; D: had 748 GB free
against the 200 GiB floor; nothing from a clone was built or run). The
native kernel indexed each clone and the catalog classified every file
(`catalog_verify.py`, `measure_test_recognition_on_a_repository_copy`); the
clone's own CI and contributor lines that run tests were compared with the
catalog's commands by reading.

| Family | Repository | Test files recognized | Framework seen | Repository's command | Level |
| --- | --- | ---: | --- | --- | --- |
| .NET | jbogard/MediatR | 76 | xUnit | (build script) | verified: run on the study repositories |
| Rust | serde-rs/json | 33 | built-in | `cargo test` | verified: run on munarium |
| Python | psf/requests | 15 | pytest | `python -m pytest tests` | verified: run on munarium |
| JavaScript | expressjs/express | 92 | Mocha (named Vitest before the fix below) | `npm test` | consistent |
| Go | spf13/cobra | 17 | testing | `go test ./...` | consistent |
| JVM | google/gson | 146 | JUnit | `mvn test` | catalog: commands are Gradle's, Maven's in a note |
| C, C++ | fmtlib/fmt | 56 | GoogleTest | `ctest -C <type>` | consistent |
| Swift | apple/swift-argument-parser | 65 | Swift Testing | (none found) | catalog |
| Ruby | rack/rack | 44 | Minitest and RSpec | `bundle exec rake test` | catalog: rack runs Minitest through rake |
| PHP | guzzle/guzzle | 72 | PHPUnit | `./vendor/bin/phpunit` | consistent |
| Dart | dart-lang/args | 11 | package:test | `dart test` | consistent |
| Elixir, Erlang | elixir-plug/plug | 37 | ExUnit | `mix test` | consistent, after the fix below |
| Haskell, OCaml | commercialhaskell/path | 9 | Hspec | `cabal test` | consistent |
| Clojure | clojure/data.json | 5 | clojure.test | (none found) | catalog |
| Julia | JuliaLang/Example.jl | 1 | Test | (none found) | catalog |
| R | tidyverse/glue | 9 | testthat | (coverage job only) | catalog |
| Perl | libwww-perl/URI | none | none | `prove -lr t` | catalog: the indexer does not classify `.t` and `.pm` files as Perl, so nothing could be checked |
| Lua | lunarmodules/penlight | 63 | Busted | `busted` | consistent |
| Zig | karlseguin/http.zig | none | none | (none found) | catalog: tests are blocks inside the source files, as the entry's note says |
| PowerShell | pester/Pester | 102 | Pester | `Invoke-Pester` | consistent |
| Bash | bats-core/bats-core | 38 | none | `bats test` | catalog: `.bats` files are not indexed as Bash |
| Solidity | transmissions11/solmate | 39 | Foundry | `forge test` | consistent |
| Apex | trailheadapps/apex-recipes | 62 | Apex tests | `sf apex test run` | catalog: the repository spells the command differently from the catalog |
| Fortran | fortran-lang/stdlib | 44 | none (test-drive) | `ctest` | catalog; test-drive added and a ctest note |
| Pascal | VSoftTechnologies/DUnitX | 28 | DUnitX | (none found) | catalog |
| VHDL, Verilog | VUnit/vunit | 203 | VUnit | `run.py` | catalog: no command by design |
| COBOL | openmainframeproject/cobol-check | none | none | Gradle for the tool itself | catalog: `.cut` suites are not indexed |
| Database code | utPLSQL/utPLSQL | 127 | utPLSQL | (Docker database) | catalog: no command by design |

Corrections made from this reading: Elixir's `.exs` extension marked
configuration files as tests and was removed (tests are `*_test.exs`);
framework detection now prefers an import over a marker, and the JavaScript
frameworks that are imported carry no markers, so a Mocha repository is not
named Vitest; Fortran gained test-drive. Each family's level is recorded in
the catalog (`verification`): 3 verified, 10 consistent, the rest catalog
alone. Gaps that belong to the indexer, not the catalog, are listed as
found: Perl `.t`/`.pm`, `.bats` and `.cut` files are not given those
languages, so their tests cannot be recognized yet.

Gate B, as the plan defines it: the map names at least three quarters of the
failing tests (80 percent) and ten or fewer files for most changes (19 of
22); every language family has a verification row. It reports and does not
wait.

### 5.10 Phase 6 results (from 28 November 2026)

#### Step 6.1: delivery probe on Codex and GitHub Copilot

`scripts/arbiter-answer-eval/client_hook_probe.py`, the counterpart of the
Claude Code probe of step 0.1: harmless marker lines (codenames, a covering
test) in a synthetic folder outside any repository, every hook input logged
as received. The user's own client configuration was never written: Codex
hooks were passed per run with `-c hooks.<Event>=[...]` (Codex lists them
from a `<session-flags>` layer) and Copilot hooks were the temporary folder's
own `.github/hooks/probe.json`, that folder trusted for one run with
`COPILOT_ALLOW_ALL=true`; Copilot's persisted `trustedFolders` were checked
unchanged after every call. Receipts (ignored): `artifacts/back-to-rust/probes/`
`codex-hooks-r1` to `r4`, `codex-hooks-quote`, `copilot-hooks-r1` to `r4`.
Codex 0.171.0 headless (`codex exec`, the user's default model, usage on the
user's ChatGPT plan: 11 calls; the nine with full receipts used 469,635 input
tokens, 401,280 of them cached, and 1,921 output tokens);
Copilot CLI 1.0.117 (`copilot -p`, model `auto`, at most 30 AI credits a call:
5 calls, 3 premium requests in all). The first Codex attempt (`r1`, `r2`) ran in folders
inside the `airk` checkout, so Codex loaded the repository's `AGENTS.md` and
the agent spent its turns on identity checks; `r3` onward ran outside any
repository.

| Question | Codex 0.171.0 | Copilot CLI 1.0.117 |
| --- | --- | --- |
| Do hooks run headless | Yes, every event (`r3` B) | Yes (`r3` B) |
| Without trust | An unreviewed hook does not run, silently: none of ten configured events fired (`r3` A). `--dangerously-bypass-hook-trust` runs them for one invocation and warns | A folder's own hooks are skipped with a warning naming `trustedFolders` (`r2` A). User-level hooks need no folder trust (documented; not probed, since it needs the user's own folder) |
| Session-start context reaches the model | Yes, as developer text (`r3` B) | Yes, reported as a user message (`r3` B) |
| Sub-agent sees session-start context | **Yes:** the sub-agent reported the session-start codename as inherited developer text | No, neither sub-agent |
| Sub-agent start fires, and its context arrives | Yes, `agent_type` `default`; the context reached the sub-agent | `explore`: the event fired but its context did **not** reach the agent. `general-purpose`: the event **did** fire, against the documentation, and its context reached the agent in the first user message |
| After-tool context reaches the model | Yes, as developer text | Yes, appended to the tool result |
| Tool hooks inside a sub-agent | Yes, with `agent_id` and `agent_type` | **No:** neither sub-agent's `view` call fired a tool hook |
| A slow hook | An after-tool hook sleeping 20 s with `timeout: 3` was cut off at 3 s; the session went on (`r3` C) | The same with `timeoutSec: 3`: each call cut off at about 3 s, the session went on (`r3` C) |
| Output cap | About 6,000 tokens of session-start context were cut to Codex's default 2,500 (head and tail kept, the whole saved under `%TEMP%\hook_outputs`, the model told) (`r2` D). With `additionalContextLimit: 12000` all of it arrived (`r2` E) | Not measured (documented: 10 KB on after-tool additions, none stated for session start) |
| Edit input | `apply_patch` with the patch in `tool_input.command`, paths relative to the folder (`r4` F) | `apply_patch` with the patch text itself as `toolArgs`, absolute paths (`r4` D); `view` and `rg` with object `toolArgs` |
| Windows command line | Run through PowerShell: a quoted program path failed silently; `commandWindows` with `& "<path>" ...` ran (`codex-hooks-quote`) | `powershell` field on Windows |
| Other fields | `turn_id`, `model`, `permission_mode` on most events; `SessionEnd` `reason` `other`; Codex clamps a `SessionEnd` limit to 3 s | No event name in the input; `source` `new`; `parentAgentId` on sub-agent events; `sessionEnd` `reason` `complete` |
| After compaction | Not probed (documented: session start runs again with source `compact`) | Not probed and not documented |

Known limits written down from this (contract A4/A7 amended, README, known
issues):

- **User-profile installation (D8).** The config writer can create a missing hook file at an eligible private path. Existing ordinary profiles require manual installation, repair and removal because their folders do not meet D8's retained-replacement requirements. Check the hook result separately from MCP connection, inspect the file with `rk agents hooks status --client` and a client name, and merge only AIRK's event entries. Review new or changed Codex hooks in `/hooks`. [Manual procedure and exact entry shapes](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#manual-hook-setup-repair-and-removal)
- **Copilot sub-agents get no tool facts:** no tool hook fired inside a
  Copilot sub-agent, so covering tests and related locations reach only the
  main agent.
- **Copilot's `general-purpose` sub-agent may get no map:** Copilot documents
  that it emits no start event. The CLI 1.0.117 probe saw one; VS Code was not
  probed, and the documented behavior is treated as the limit.
- **Copilot's `explore` sub-agent did not see its start context** in the one
  probe call; whether that holds for every model is not known.
- **Copilot after compaction:** not documented whether session start runs
  again; the before-compaction event still marks earlier facts as possibly
  forgotten, so they can be given once more.
- **Codex trust:** Codex runs AIRK's hooks only after the user trusts them
  with `/hooks`; a repair that changes a limit or path needs that again.
- **Codex sub-agents inherit the session map** and also get their own
  sub-agent map, so one may see both.
- **Codex reads and searches through the shell,** so there is no read event
  for related locations; edits (`apply_patch`) are recognized.
- Copilot's `preToolUse` fails closed when the hook errors, so AIRK does not
  register it for Copilot.

### 5.11 Heron observations during qualification

In ServiceWire G1 repeat 2, Sonnet opened IssueRegressionTests.cs and received the
definitions of both regression tests later named by the after-edit hook. Its earlier
search also returned InteropMatrixTests.cs. The hook supplied 859 UTF-8 bytes after
editing TcpChannel.cs. The ordinary Edit result confirmed the successful write in both
arms. Compare lines 45, 72, 125 and 127 of the private cover-only stream with line 72
of the plain stream under agent-cost/Heron-part1-r1.

G1 and G3 repeat 2 each emitted one covering-tests addition. Of eight test-file
entries, one had already been opened, four had appeared only as search hits, and
three were new to the recorded exchange. Finding a path in a search establishes
exposure to its name. It does not establish that the agent knew its relationship to
the edited file. Both pairs had incomplete net48 discovery and are excluded from
matched effectiveness. Their original tool exchanges still show what the hooks added.

The session tracks recognized Read paths. Related-location suggestions consult them.
Covering-test suggestions instead use one supplied-fact key per edited path. The
renderer does not consult prior reads or track each suggested test or command. The
Claude adapter takes paths from tool inputs, so returned search matches and the
specific ranges read are unavailable to this filter. This falls short of section
6.10's session-tracking requirement. Heron measures the frozen implementation.

#### Approved correction and retest

1. Extend the client hook event with bounded, optional evidence of what a
   successful read or search returned. Preserve the file path and inclusive
   line range when the response establishes it. A filename-only result
   establishes only the path. Keep these observations in the scoped session
   working state and discard raw tool output. Historical events without
   observations continue to work.
2. Decide separately for every test relationship and runnable command. A
   demonstrated reference or a read covering the relevant definition can
   suppress that relationship. Seeing a filename or a declaration alone
   cannot. Return any useful command separately, describe its selection
   accurately and return no addition when all facts have been seen. Record
   only facts actually delivered, including after formatting and size limits.
3. Replay the recorded ServiceWire sequence before another paid run. Verify
   both already-read methods disappear, a new relationship survives, and
   every suggested command selects the advertised tests. Exercise partial
   reads, filename-only search, missing or failed results, a different
   session and repeated edits. Preserve the prior candidate and its spend.
   Retest the revised binary under a new identity against matching controls,
   using the approved roster and remaining Heron budget. Report actual
   injection text/bytes separately from correctness, trips and cost.

A successful edit invalidates session observations about the edited file immediately.
In a watched source root, the existing filesystem watcher delivers a durable change
notice and the background service reconciles it. Hook completion does not wait for
publication or enqueue a second job. Library setup enables watching by default.
A linked worktree outside the watched roots can use the main index for candidate
locations, subject to confirmation against the worktree. It does not change the
registered source for that index. Test the real write-to-searchable-publication
path separately from the frozen, watch-disabled Heron sessions.

The retained G1 replay against cbbfffd4 returned 855 bytes after the first edit
and 610 after the next edit of the same file, compared with 859 and zero in the
original exchange. The second addition moved on to another four ranked files.
None of the four Dispose rows in the first addition established a call to
TcpChannel.Dispose. For example, the interop helper disposes a process. Keep
this failed replay as evidence of both the timing and precision problems. The
next candidate must stay silent on an unchanged truncated selection and
distinguish a directly referenced source member from a shared identifier.

#### Part 2 live map comparison

The first paid ServiceWire G1 pair used product candidate `7717f061` with default and half map budgets. Both startup transcripts contained the identical 1,318-byte map (SHA-256 `4b3afa72b1944d225db0594af1a4c0cdaede8701ea739714728d41f992eded69`). Both actors passed the frozen verification. The half-budget run took five trips and cost $0.1886211. The default run took seven and cost $0.2419607. The matching map text precludes attributing that difference to map size. All additions are preserved in the private `study/heron/payload-part2-r4-servicewire-G1-r1/index.html` export.

To verify that the planned budget manipulation actually changes an input before repeating it, a free Munarium T1 preflight used separate sessions on the same frozen publication. The half-budget map was 4,993 UTF-8 bytes and the default map was 5,584. The latter showed seven additional test directories and five repository areas. `study/heron/munarium-t1-map-preflight-r4/maps.json` preserves the exact text. The paid roster therefore prioritizes Munarium T1 next, keeping both existing profiles, the $20 ceiling and all safe matched tasks.

On the paid Munarium T1 repeat, the observed startup text matched the preflight in both arms. The small arm covered five of seven essential tracing facts in nine trips ($0.3839552). The default arm covered six in ten trips ($0.4087194). Both missed the checkpoint digest algorithm and failed the complete rubric. Neither received later additions. The private `study/heron/payload-part2-r4-munarium-T1-r1/index.html` includes both texts and the diff.

During the next ServiceWire tracing pair, the physical D-volume delta reached 2,167,382,016 bytes against a 2 GiB reservation. Its two actor directories and indexes accounted for under 17 MB. Concurrent Cargo staging had its own 32 GiB reservation on D. The wrapper stopped as configured. Five completed sessions cost $1.4746931 and the sixth ended without a billing receipt. Retain its partial stream, close the original series, reserve its full $1 limit separately from actual spend, and rerun the interrupted pair under a fresh series. The wrapper now records concurrent owners and their reservations before launch and enforces the physical floors throughout. Keep the same $20 ceiling and both map budgets.

The private fixture later queued the ServiceWire G3 source-index job for 664.154 seconds behind background semantic jobs from completed scopes. Indexing itself took 2.375 seconds. A fixture-only observer now pauses outstanding vector work on a completed benchmark scope after confirming its service binding, terminal actor and grade. Active actors and verification jobs remain eligible. This operational change leaves the OS watcher and personal indexes alone. The private `study/heron/part2-map-review/index.html` lists both planned repeats and links the exact per-arm transcripts and results as they settle.

Across the first 18 fully graded pairs each map arm passed 15. The small arm used 173 trips and 24 test runs (billed $6.1166030); default used 162 trips and 16 test runs ($5.9251721). Nine pairs had identical startup text and nine had 591 additional default-map bytes. The provider refused a later request in the nineteenth small-map session after seven trips; its terminal receipt records `seven_day` rejected and organization overage disabled. The exact failed session cost $0.21175 and has no grade. The actor did receive its 4,993-byte startup map. Settled Part 2 spend, including unmatched and failed sessions, is $12.5049618, plus the separate $1 reservation for the earlier unbilled interruption. Preserve the four remaining repeat-two pairs (Munarium G4, G5, T1 and ServiceWire G1). Provider reset evidence indicates 14:00 UTC on 29 November; do not infer restored capacity from the date alone.

A free native smoke on the newer regular product at `3fbff6e7` reproduced all four startup additions for ServiceWire G1 and Munarium T1 exactly from the older paid runs. The private `study/heron/map-parity-3fbff6e7-r1/parity.json` contains the payloads and SHA-256s. It establishes parity of startup delivery for these fixtures; the recorded decisions, costs and grades belong to the paid actors.

#### Ordinary Part 1 admission after Part 2

All 11 task, prepared-source and verification inputs passed preflight. The 14 admitted prior actor receipts from the pilot and the 4B study total $4.208652. The first ordinary G1 pair was rejected by automatic approval review before process start. The remaining authorization concerns disclosure of frozen task prompts and private source excerpts to Anthropic for the 11 tasks, both repeats and the G1 timing actor. No fresh ordinary actor ran or incurred a charge. The available amount under the $25 phase ceiling is $20.791348.

The private service, coordinator and observer exited after all 52 registration responses settled. The exact source, binaries, G1 replay and both prior billing histories are retained. Resume under a fresh private fixture identity and seal with a free G1 replay, as described in the private teardown receipt `artifacts/v190/final-plan/exec-20261116T052942Z/answer-eval-r1/study/heron/native-gate-c-r4-product/teardown-and-resumption.json` (not present in this checkout) (SHA-256 `70d519abb28af348a83849aaf96bf5c22ec3f94ec6627158c08afce955b2dc7c`).

#### Completed Part 2 results

Both arms used the same Sonnet release and the frozen, approved 11-task subset, with two repeats. The provider accepted a fresh pair after the weekly reset. All 22 pairs delivered a recorded startup map and produced matched grades. The five excluded tasks were `askthefiles-G1/G2/G3/G4` and `servicewire-G2`. They are outside the denominator.

| Observed startup exposure | Small map passed | Default map passed | Trips, small / default | Observed test runs, small / default | Billed USD, small / default |
| --- | ---: | ---: | ---: | ---: | ---: |
| Identical, 10 pairs | 8/10 | 8/10 | 88 / 82 | 8 / 4 | 3.4311172 / 3.3189649 |
| Default added 591 UTF-8 bytes, 12 Munarium pairs | 11/12 | 10/12 | 122 / 120 | 22 / 18 | 4.3133627 / 4.3114402 |
| All 22 pairs | 19/22 | 18/22 | 210 / 202 | 30 / 22 | 7.7444799 / 7.6304051 |

Both arms passed all 14 coding cases. Small passed 5/8 tracing cases and default 4/8. The single discordant pair was Munarium T1 repeat two. Small covered all seven essential facts and the supporting fact. Default omitted how the handler builds `ActionAdmission` from the verified identity and peer service, and how each exported artifact carries its original `received_at`. Both used nine trips. Their first reads were `platform_records.rs` and `checkpoint.rs` respectively. With two repeats on this subset the data do not establish a general advantage for either budget.

Matched common-price estimates were $6.8385124 / $6.7823291. Actual paired charges totaled $15.3748850. One unmatched session cost $0.2514367 and the refused partial cost $0.2117500. Receipted charges total $15.8380717; the separate $1 allowance for an interrupted session brings total commitment to $16.8380717 of the original $20 ceiling. The private task-by-task dashboard `artifacts/v190/final-plan/exec-20261116T052942Z/answer-eval-r1/study/heron/part2-map-review/index.html` (private study data, not in the repository) preserves the literal additions, their hashes, the next new assistant action, the grades and failed attempts. The completed Part 2 report SHA-256 is `84975d4caec2c5b303621859f4f6707e4f8db89530377e85c05a14ab91e3ef6d`.

#### First-read treatment and same-binary control

The ServiceWire G1 exchange establishes a concrete timing opportunity. The first
search returned five test filenames. The next assistant message requested three
production-file reads and a glob. Its read of TcpChannel.cs preceded the search
that found the CreateSocket call in IssueRegressionTests.cs. Only the following
assistant message opened that test. A hint on the source read could influence
that later search, while calls already issued in the same batch would still run.

For a successful source read, offer one representative test whose reference to the
read code can be verified against current files. A shared method name such as
Dispose does not establish the receiver. A failed read or a range outside the
relevant definition supplies no evidence. Respect isolation, prior exposure and
the session budget. Remember the delivered relationship across subsequent reads
and edits. A precise test command can still be useful after the edit.

Use the existing settings file and Admin settings surface. The covering-tests
master switch controls this feature, and `hooks.covering.onRead` controls early
delivery independently. Its default is true. At false, covering tests remain an
edit-time feature. Leave watcher policy and user profiles as configured.

Replay the same recorded tool calls twice on the same revised binary and frozen
source, holding the map off and toggling only first-read delivery. Retain the
actual text per event, the order of the target read, subsequent search and edit,
the observation of the two relevant test bodies, and the first and repeated edit
results. The frozen replay demonstrates delivery. Use subsequent matched actor
runs to measure search decisions, code correctness, trips and cost. The historical
edit-only run and each new treatment retain their own identity and billing.

On the sealed Windows product build `7717f061`, the original G1 sequence passed
all 14 checks across the first-read and edit-only profiles. Both started silently.
At result 18, the first-read profile supplied 201 bytes identifying the direct
`CreateSocket` call in `IssueRegressionTests.cs:123`. The edit-only profile
supplied zero. The targeted search at 45 and test read at 72 were silent in both.
At the first edit (127), each supplied only the 232-byte exact Issue90 test command.
The repeated edit (138) was silent. A separate default-map startup on the same
publication produced 1,318 bytes across 22 lines in 138 ms. These free native
replays measured delivery only. Paid actor choices and costs are recorded separately.

#### Prompt clues and the resident Qwen comparison

The earlier prompt event extracted code-like names and paths. The optional
`hooks.prompt.useNames` setting gave matching related locations priority.
The original and renewed timing controls keep that behavior off. The user
approved an additional comparison using the same set of verified candidates.

1. At prompt submission, extract bounded task clues locally. Carry explicit
   code identifiers, useful error or symptom terms and recognizable constraints
   in session working memory. Replace these clues on the next prompt. Avoid
   storing the prompt, quoted secrets, credentials or free-form instructions
   in service state, model traces or persistent hook receipts.
2. Add `hooks.prompt.ranking` with `off` (default), `literal` and `qwen` modes.
   Off retains the deterministic candidate order. Literal ranks existing
   verified candidates by matching task clues. Qwen may reorder those same
   candidates when the configured local reranker is already resident, eligible
   for the request, and has completed within the hook's time allowance.
   Prompt submission and tool delivery do not wait for model loading.
   With no useful clues, fewer than two eligible candidates, a busy or absent
   model, or a missed deadline, use the deterministic fallback. Neither ranker
   can create a relationship or widen index scope.
3. Qualify all three modes on identical verified candidates and a fresh session
   per case. Include a plausible distractor, a renamed or unverified target,
   a changed prompt and a single-candidate control. Report the candidate IDs,
   order, selected item, deterministic fallback reason, actual model execution,
   added UTF-8 bytes and elapsed time. Verify a real resident positive case
   separately from absent, late and busy cases. The ServiceWire G1 replay
   measures timing; if it has only one verified candidate, it cannot establish
   a ranking improvement. Record the authenticated model ID and device. The
   native result must come from the current service and candidate. Evaluate
   this design using fresh runs on the same binary and verified candidates.
4. Compare agent choices, later searches, correctness and cost on eligible
   matched tasks using separate treatment identities and the existing Heron
   spending limits. Keep the main early-versus-late and map-size comparisons
   fixed. Record exact additional text for paid arms as well as tests run.
   Report what a replay proves separately from what the agent actually did.

#### Primary test: does prompt intent make the delivered hint more useful?

Use the current implementation, fresh results and the authenticated local
Qwen3-Reranker-4B checkpoint. The primary comparison is the same retrieval and
hook **with 4B versus without 4B**. The native Focus 0.6B qualification is
separate. It does not establish that 4B ran. Prior passage rankings play no
part in choosing candidates, judging results or estimating treatment effects.

- Freeze the prompt, source publication, current file/range, eligible verified
  references, available literal clues, hint size, client and ordinary tool result.
  Compare the non-model ordering with 4B reranking those exact candidates using
  the current prompt clues. Neither arm may invent a reference. Record the
  deterministic literal baseline; include an offline control with task clues
  withheld from 4B to distinguish prompt signal from the model's ordering alone.
- Use contrasting prompts whose useful next tests differ on the same source.
  Include a clue expressed as a symptom rather than an identifier. Seal expected
  locations independently before observing either ranking. Keep a one-candidate
  case as a delivery control and exclude it from the ranking comparison.
- For each arm record the ranked IDs, actual selected reference, exact decoded
  text added to the tool result, first relevant search/read, task outcome,
  elapsed time, model identity and execution receipt. Record missed deadlines
  and fallback. A run in which 4B never influenced an eligible ranking cannot
  demonstrate 4B-assisted delivery. Equal orders with verified inference remain
  valid measured ties.
- Keep fresh scored-candidate replays separate from paired agent runs. Observe
  behavior on genuinely delivered hints for the latter. Retain all charges
  within Heron's shared limits and disclose unmatched runs, exclusions, ties
  and losses. Mask arm identity during independent answer grading.

#### Frozen-passage 4B results, 29 November 2026 UTC

Four diagnostic prompts asked about different behavior on the same ServiceWire source read.
Each saw the same six source-checked candidate methods in two test files. Case a17, the
predeclared paired actor task, concerned a failed first call after replacing the service
at the same address. The independent method, file and answer criteria were sealed before
scoring, along with one opposite-intent partner for each prompt. The ranker received only
the prompt and candidate passages.

| Input used for ordering | Correct top method | Correct top file |
|---|---:|---:|
| Frozen candidate list in its input order | 0/4 | 2/4 |
| 4B with the full question | 2/4 | 3/4 |
| 4B with the same neutral question for every case | 1/4 | 2/4 |
| 4B with the paired opposite question | 0/4 | 1/4 |

There were no top-score ties. The full question selected the exact timestamp and
host-configuration tests. On a17 it moved the first result from the correct interop file
to the wrong unit-test file. For the compressed cross-version request it kept the correct
file but chose the plain-request test. Across the secondary controls, the full prompt
selected the expected method in both Notebook cases. The neutral prompt did so in one.
The single-candidate control and the existing Munarium coding prompt earned the same
method credit under all their measured orderings. The Notebook assertions provide
little behavioral differentiation, so those two cases carry less weight.

The authenticated local Qwen3-Reranker-4B ran 68 prompt–passage judgments on the RTX
A6000 with 8-bit weights and float16 computation. No inputs clipped. The instance
recorded 2.547 seconds of model work. Opposite-intent grading reused measured scores
only for identical ordered passages. The frozen list is a file-input baseline. Live
retrieval order, the actual bounded clues, literal ranking, emitted bytes, wait time
and actor choices still require their own receipts. This result establishes an offline
change in relevance and does not establish a product default or a cost saving. The
private receipt hashes and checkpoint revision are in the campaign ledger.

#### Exploratory second suggestion

On the same four ServiceWire questions, the full-prompt 4B ordering placed the correct
method second on both first-choice misses. The pair contained a correct method and file
on all four cases. On the compression question both suggestions were in the same file.

| Case | Correct method rank of 6 | First score | Second score | Difference |
|---|---:|---:|---:|---:|
| a17, replacing a service at the same address | 2 | 0.017177 | 0.009634 | 0.007543 |
| b42, a returned time interpreted as local | 1 | 0.151028 | 0.004332 | 0.146696 |
| c08, compressed arrays across releases | 2 | 0.178956 | 0.162380 | 0.016576 |
| d63, newer wire format switched off | 1 | 0.955651 | 0.350421 | 0.605230 |

For a17, the configuration-switch test ranked first and the actual server-replacement
regression ranked second. The third item scored 0.004332. For c08, the plain TCP test
ranked just above the compressed TCP test. Across the comparison controls, top-two
method/file coverage was 1/4 and 2/4 for frozen input order, 1/4 and 4/4 for the
neutral prompt, and 0/4 and 3/4 for opposite prompts. No score ties crossed the cutoff.

This retrospective lookup counts a hit anywhere in the first two. It gives no credit
for saving the actor a decision between them. Only two distinct files appeared in this
six-method roster, so file coverage alone overstates precision. The four score
differences do not establish a confidence threshold. Whether showing a second location
helps enough to justify its additional text and attention requires held-out questions
and actual one-versus-two delivery evidence.

#### ServiceWire candidate recall and ranking inputs

The first r4 native capture admitted two methods from `WireV2Tests.cs`. Four
independently verified calls to `StreamingChannel.ClearCachedSyncInfo()` in
`InteropMatrixTests.cs` were missing. The C# grammar reported two semicolons
as errors and a missing semicolon around the conditional expression-bodied
`ConfigurationName` property at lines 25–29. Both the reference prover and
the xUnit selector rejected the entire tree. Each of the four test methods
parsed cleanly in isolation from that error. The downgrade test occupies
lines 209–248 and calls the method at line 215.

The corrected prover checks both arms of this specific preprocessor construct
at the original byte and line offsets. Both whole files must parse cleanly
and yield identical evidence. A neighboring xUnit attribute can appear as a
subscript in the defective tree. The regression covers that shape, malformed
branches and methods, aliases, shadowing and overloads. Three focused native
checks passed. The signed r4b publication recovered all six frozen method
identities across both files on each of the four reads.

A separate 4B experiment kept all six candidates and the original queries.
It added assertion lines and one preceding source line from the same verified
method, capped at 1,536 bytes per candidate. Across 48 local comparisons on
the four previously examined questions, correct first choices for full prompts
rose from 2/4 to 3/4. Neutral controls fell from 1/4 to 0/4 and opposite
controls stayed at 0/4. Only c08 improved its full-prompt position. On a17,
the configuration-switch test still ranked first (0.171061) and the downgrade
test second (0.042088), even with its failure, eviction and successful retry
assertions. This reused cohort measures sensitivity to passage content.
It cannot establish an improvement on independent tasks.

The separate a17 actor-facing score receipt retained the query
`src/ServiceWire/StreamingChannel.cs request connection read`. The task
contributed `request` and `connection`. The prescribed first Read supplied
the path and `read`. The clue budget had capacity. Exact-word matching
lost “failed,” the older release at the same address, and the contrast between
the first request and the later successful connection. The user described
the events without naming a cache or eviction.

A model-free check normalized inflections to four existing labels
(`failure`, `request`, `connection`, `reconnect`). It added `failure` on
a17. On the 20 independently frozen AIRK and Bookbuilder scenarios it added
`request` on AIRK C2 and `failure` on Bookbuilder C2. The other 18 inputs
had no additional matches. Production extraction retains its current
privacy guard and vocabulary. Revisit normalization if held-out ranking
demonstrates a benefit and its controls show no regression.

#### Source-only terms from a transient prompt fingerprint study

The signed natural-query control used the task text without the actor's
prescribed first Read. Only a17 supplied existing clues (`request connection`).
The remaining three tasks produced empty queries. The native literal fallback
selected the plain TCP interop test first in all four cases.

A test-only Rust comparison used the same whole-prompt privacy guard and
rejected quoted text. It captured up to 96 eligible alphabetic words as paired
keyed fingerprints in memory, with fresh keys for each prompt. At lookup it
compared the fingerprints with CamelCase components of authenticated candidate
method names. It returned at most eight source terms and excluded terms common
to every candidate. The extractor had no access to grades. No prompt text,
keys or fingerprints were written by the matcher.

| Case | Additional source terms | Correct method rank in six | Methods tied for first |
| --- | --- | ---: | ---: |
| a17 | none | 4 | 6 |
| b42 | date, round, time, trip | 1 | 1 |
| c08 | tcp, old | 2 | 2 |
| d63 | host, wire, client, new | 4 | 4 |

Ranks above are an offline lexical grading of the original verified passages,
using overlap count and the native candidate order for ties. Top-one accuracy
went from 0/4 to 1/4. The three previously empty queries all acquired terms,
but only b42 identified a unique correct first choice. Four of 20 independently
frozen AIRK and Bookbuilder tasks also acquired source terms when compared
with these unrelated ServiceWire methods. Three matched `new` and one matched
`date`. Each credential-marker perturbation returned no terms, and adding
an unrelated nonce word preserved all 20 original outcomes.

The held-out tasks measure false activation. These results leave held-out
positive ranking benefit, model performance and end-to-end privacy unverified.
A verified source term can also occur in an unrelated or negated request.
Keep this method in the study harness pending independent evidence that it
improves first choices without activating unrelated prompts.

#### Prospective ambiguity rule for two verified locations

Keep the model's ordinary first location. A second may be offered when the authenticated,
finite model scores tie for first, or when the model and literal ranker prefer opposite
winners from exactly the same top pair. The pair must be distinct and uniquely bounded.
A third candidate tied with the runner-up prevents the extra suggestion. For a reversal,
the literal winner must have a strictly positive score and both rankings must strictly
separate their winner, runner-up and any remaining candidates. With only two candidates
a zero-score runner-up is eligible. An exclusive model tie does not require a literal
preference.

Both locations must independently pass existing scope, live witness, prior exposure,
time and byte checks. Never substitute a third candidate for an ineligible second,
or record a partial or suppressed fact as delivered. An absent, stale or incomplete
model ranking cannot authorize the additional location. Qualify the decision on the
ten frozen score examples, then exercise exact native text, retained facts, byte
limits and repeat silence. Held-out actor evidence is needed to judge whether the
second suggestion improves decisions. The existing Part 2 actors compare session-map
sizes and retain their original grading protocol.

#### What the delivered hints changed

Two paid Sonnet sessions traced the same a17 issue on identical starting sources. Both
received an initial Read instruction. The matched source check found six candidates.
The literal hook delivered `HostWithWireV2Disabled_ServesV1Clients` (191 UTF-8 bytes).
The authenticated local 4B reranker delivered `OldServerTcp_NewClient_Compression`
(193 bytes) after scoring all six with the bounded query shown above. Neither hint
named the expected downgrade regression. Both actors next searched for cache symbols,
found the relevant evidence, and earned 3/3 in five round trips. The literal session
cost $0.0735337 and the 4B session $0.0782684. This one matched pair showed a change
in the first recommendation with the same answer grade and round-trip count.

The four native replays used the original natural questions without the actor's Read
instruction. Only a17 supplied clues (`request connection`) and invoked the reranker.
The other three emitted no clues and retained literal order. In frozen case order
(a17, b42, c08, d63), the gold method ranked 4, 6, 2, 5 under literal ordering and
5, 6, 2, 5 under the effective 4B condition. Both selected the correct file first in
2/4 cases and the correct method first in 0/4.

Two native tests exercised positive second-hint decisions using controlled scores and
verified that the renderer could emit a second complete, unseen relationship. The
opt-in hook returned a second recommendation in **0/4 natural cases**. The separate
paid-prompt a17 replay also retained its first recommendation. One preregistered
Notebook diagnostic then scored three verified candidates with `KeepsBookmark restore
cursor`. Literal and 4B both selected `KeepsBookmark`, with the intended `RestoresPlace`
second. The opt-in response preserved the 138-byte first hint. All five natural and
Notebook cases added zero extra bytes and their repeated Reads were silent. No live
case demonstrated a positive ambiguity trigger or an actor benefit from a second hint.

Private receipts under `answer-eval-r1/study/heron/` include
`payload-part1-r2-servicewire-rank-a17-r1/paid-report.json` and its exact client
transcript view `index.html`, `four-case-literal-r2/comparison.json` and
`ambiguity.json`, `hook-4b-native-a17-r2/proof.json` and `ambiguity.json`,
and `second-hint-notebook-r2/ambiguity.json`. The native test receipt is
`qualification-verified-read-r4/20261129T063722632Z-r4b-signed-native.json`.

#### Retrospective second location under bounded clues

The table uses the recorded second candidate in each order. **Every second bullet below was calculated. The hooks delivered zero extra bytes.** Bytes count one LF followed by the complete UTF-8 bullet `- path:line: test uses symbol`. They exclude the unchanged first hint and JSON transport framing. Gold means the exact method identified before scoring.

| Input | Ordering | Second test and verified call line | Calculated extra bytes | Gold in first two? |
| --- | --- | --- | ---: | --- |
| Paid a17 prompt | Literal | `WireV2Tests.cs:141 V2RoundTrip_PreservesDateTimeKind` | 113 | No |
| Paid a17 prompt | 4B | `InteropMatrixTests.cs:105 OldServerTcp_NewClient_Plain` | 114 | No |
| Natural a17 | Literal | `InteropMatrixTests.cs:127 OldServerTcp_NewClient_Compression` | 120 | No |
| Natural a17 | 4B | `InteropMatrixTests.cs:150 OldServerNp_NewClient_Plain` | 113 | No |
| Natural b42 | Literal fallback | `InteropMatrixTests.cs:127 OldServerTcp_NewClient_Compression` | 120 | No |
| Natural c08 | Literal fallback | `InteropMatrixTests.cs:127 OldServerTcp_NewClient_Compression` | 120 | Yes |
| Natural d63 | Literal fallback | `InteropMatrixTests.cs:127 OldServerTcp_NewClient_Compression` | 120 | No |
| Notebook | Literal and 4B | `BookmarkTests.cs:14 RestoresPlace` | 75 | Yes |

Across the four natural inputs, taking two would raise exact-method coverage from 0/4 to 1/4 under either condition. Correct-file coverage stays at 2/4. On c08 the scorer received no clues, so the gain comes from the fallback order. The synthetic Notebook method's name matches the recovery intent. Its assertion checks the same return value as the other candidates. Neither paid actor received a second bullet.

The ServiceWire bullets use `ClearCachedSyncInfo` and the full paths under `src/Tests/Interop/InteropTests/` or `src/Tests/Unit/ServiceWireTests/`. The Notebook bullet uses `AdvancePage` and `tests/Notebook.Tests/BookmarkTests.cs`. An actual extra bullet would expose that verified path, line, test and symbol to the actor. The opt-in rule still requires an authenticated tie or reversal, current source and scope, a distinct unseen relationship, and enough time and bytes for the complete bullet. A previously returned fact suppresses delivery. Raw prompts, scores, candidate rosters, source passages and hidden grading keys remain in the private study artifacts. These calculations establish neither live eligibility nor an actor benefit. Paid prompt orders: `artifacts/v190/final-plan/exec-20261116T052942Z/answer-eval-r1/study/heron/hook-4b-native-a17-r2/proof.json` (private study data, not in the repository), natural orders: `artifacts/v190/final-plan/exec-20261116T052942Z/answer-eval-r1/study/heron/four-case-literal-r2/comparison.json` (private study data, not in the repository), Notebook delivery: `artifacts/v190/final-plan/exec-20261116T052942Z/answer-eval-r1/study/heron/second-hint-notebook-r2/ambiguity.json` (private study data, not in the repository).

#### Other duplicate-context cases found in the hook review

| Sequence | Evidence and follow-up |
| --- | --- |
| Grep displays a caller line, then the related-location hook recommends it | The renderer checks whole-file Read history only. Compare the returned relationship with the current line evidence. Conversely, a partial or unsuccessful Read should leave an unseen caller in the same file eligible. A filename-only search cannot establish a relationship. |
| An explicit AIRK tool returns tests or related locations, then an edit or read triggers the same recommendation | The adapters classify these MCP calls as other tools. On clients exposing a successful structured result and session identity, record the delivered facts from that result. Preserve the full answer to an explicit request. A directly executed test selector is another potential source of command evidence when its exact scope is available. |
| Two simultaneous starts or related-lookups both decide to add the same text | Eligibility is checked before asynchronous work and delivery is later recorded under a new lock. Recheck eligibility at delivery. Exercise two competing callbacks and require one addition. A second compact-start notification can likewise repeat the map after a single compaction. |
| Codex child starts with the parent map already in context | The probes established inheritance on the tested Codex version. Compare actual parent and child rows before sending a focused map. Keep genuinely new rows. Keep other client families and sub-agents with independent contexts separate. |
| Related results reach text or fact limits | Related rows are keyed by path/start, so distinct relationships at one location can collide. The renderer collects IDs before cutting text and charges once per ID. Keep distinct relationship identities and charge once per emitted message. Withhold new items that cannot fit into the supplied-facts record. |

These are source-review findings. The two ServiceWire transcripts above demonstrate
actual visible overlap. A retry after compaction may deliberately restore lost
context; a new prompt alone does not establish that the agent forgot it.

### 5.12 Phase 7 results (29 November 2026)

Recorded for gate D, the Windows results review. Sonnet 5.5 in Claude Code,
headless, every session at one price (input $2, output $10, cache read $0.10,
cache write $4 per million tokens). Coding sessions are graded by hidden
checks; tracing answers by an independent blinded judge against frozen
rubrics, with arm identity kept in a separate mapping.

#### Heron Part 1: covering tests alone

Frozen build `7717f061`, rebuilt in a private target with the retained
`airk.exe`; the free G1 replay reproduced the earlier hook text byte for byte
before any paid session. Series `Heron-part1-r5` and its continuation `r6`
(bookbuilder removed from the lineup partway through repeat 2), 11 tasks, two
repeats, plain against `cover-only`.

| Kind | Pairs | Passed, plain / cover-only | Cost at one price | Trips | Test runs | Runs of every test | Failed runs |
| --- | ---: | --- | --- | --- | --- | --- | --- |
| Coding | 14 | 14 / 14 | $4.01 / $3.76 (**−6.2%**) | 146 / 131 (−10.3%) | 30 / 27 | 15 / 13 | 11 / 8 |
| Tracing | 8 | 8 / 8 | $3.16 / $3.03 (−4.1%) | 77 / 73 | — | — | — |

Billed for the 44 sessions: $19.29. Phase 1 total with the two closed
predecessors: $23.50 of the raised limit. The bookbuilder tracing pairs were
run before the lineup change and stay in the table.

#### Ibis: the whole product through hooks

Built from `6a0cf7b1` (before 7.5), profile `whole-product`: session map at
full budget, covering tests on read and after edit, related-code additions.
The two MCP tools were not connected (the harness has no wiring for them; see
below). 10 tasks without bookbuilder, one repeat, plain against
`whole-product`, $8.36 billed under a $45 ceiling. Each paid session's hook
delivery was confirmed against the service trace.

| Kind | Pairs | Passed, plain / whole-product | Cost at one price | Trips | Test runs | Runs of every test | Failed runs |
| --- | ---: | --- | --- | --- | --- | --- | --- |
| Coding | 7 | 7 / 7 | $2.06 / $1.90 (**−7.9%**) | 74 / 63 (−15%) | 13 / 11 | 7 / 8 | 6 / 5 |
| Tracing | 3 | 3 / 3 | $1.37 / $1.40 billed (+2.7%) | 25 / 27 | — | — | — |

The tracing grades for Ibis were made by the judge, but its verdict files
were not written: the write to the new folder was blocked by the permission
check and awaits the user's word. Per session, whole-product added 1.8 to 8.8
KB of hook text. Several related-code additions cited configuration lines
(`.github/workflows`, `.gitignore`) that name a project rather than relate to
the edited file; worth fixing before more related-code measurement.

#### Acceptance list of section 10.1

| # | Criterion | Result |
| --- | --- | --- |
| 1 | AIRK sessions cost less than the same-time control, no more failed checks; goal 15% | **Partly.** Cheaper with equal correctness in both series (−6.2% Heron coding, −7.9% Ibis coding); the 15% goal is not reached. Few pairs; single sessions vary about twofold |
| 2 | Runs of every test at least halved; failed runs lower | **Not met for the first half.** 15 → 13 (Heron), 7 → 8 (Ibis). Failed runs are lower: 11 → 8 and 6 → 5 |
| 3 | Cold and cached tokens for the definitions, the catalog and each injection | **Partly.** Map 659 tokens a session, related addition 170 each (step 4.6). The three tool definitions are not measured |
| 4 | Nothing instruction-like written into an indexed repository; no test run by the product | **Met by the Phase 3 and Phase 2 checks** (planted instruction text stays out of the map; the product runs no tests). Not re-tested after 7.5 |
| 5 | "Nothing" within 50 ms for an unindexed folder; every hook fails open | **Met by the Phase 2 measurement** on the native build |
| 6 | Validation matrix on Windows; read parity for the new operations | **Under the local-candidate rule** (gate 7.2, 94.7%, failures listed); workspace Clippy passed after 7.5. Read parity for the new operations was not rerun after 7.5 |

#### What these results say

- Delivering facts through hooks lowers cost a little and does not hurt
  correctness. It does not change the habit the design aimed at: the agent
  still runs every test about as often. A fact that a covering test exists
  is not enough; the next experiment should test the fact at the moment the
  agent chooses its command (Bearing coding-playbook C1).
- The whole product (map plus related code) did better than covering tests
  alone on trips. Both effects are inside the noise of these sample sizes.

#### Spend

Study total after Phase 7: about $131 of the $300 limit (Heron Part 1 this
session $19.29, Ibis $8.36, the token probe $0.05).

### 5.12a Not done in the rescoped Phase 7

- Ibis with the two MCP tools; their token cost (4.6); a full workspace test
  run after 7.5; read parity after 7.5; the installer (withdrawn); the index
  size before and after 7.5.

## 6. Design review: what AIRK can do against what it should do

Before any kernel change, the evidence is set against AIRK as it is. The
review expects to redesign or refactor some or all of the MCP tools.

### 6.1 Assumptions to challenge

| # | Assumption built into AIRK today | Why it is in doubt |
| --- | --- | --- |
| 1 | An agent is best served by passages of source text | Agents read the files anyway; the win observed was parallel reading |
| 2 | One large Gather call beats several small exact answers | Narrow tasks lose with any Gather reply; small facts may be the product |
| 3 | The agent will state its needs well | Needs were often too general to fetch from |
| 4 | The agent will choose the tool when it helps | Natural use was 1 of 4 in E2E; forced use lowered correctness |
| 5 | Seven tools is the right surface | The surface itself costs about 12,900 tokens a cold session |
| 6 | MCP tools plus a skill are the right delivery | A shorter surface, a single tool or another route has not been compared |
| 7 | A reranking model is needed | Its gains were on the old measure; no paid result shows it pays |
| 8 | An index as of its last publication is fresh enough | Agents edit as they go, then doubt what they read earlier |
| 9 | AIRK's job ends at finding text | Verification, where much cost sits, is outside it today |
| 10 | One reply form suits people and agents | A person wants an answer to read; an agent wants its next action settled |

### 6.2 Capability against need

A first reading, to be corrected by the study.

| Agent need (section 4.1) | What AIRK holds today | Gap |
| --- | --- | --- |
| Which path runs | Definitions, call edges and users in the index's code facts; configuration files indexed | Edges are syntax candidates, not resolved calls. No reply says "this is the one that runs, selected by this setting" |
| What to inspect together | The structure rule follows callers, callees and users | Results come back as passages inside a brief, not as a short set of locations with roles |
| What would show I am wrong | Test files indexed; file roles in the prototype map | No link from code to the tests that exercise it, no test selector, no knowledge of how tests are run |
| What is supposed to happen | Documents, decisions and contracts indexed, including PDFs and Office files | Search finds them by words; nothing ties a decision to the code it governs |
| Can I rely on it | Publications, revision identity, a check of saved sources against live bytes | Shown as provenance detail, not as a plain answer to "has this changed since I read it" |

AIRK's strongest material for an agent may be what ordinary tools cannot
get cheaply: call structure, document knowledge and revision identity. Its
weakest is the thing it has spent the most effort on, returning text the
agent can read for itself.

Outside evidence already bears on several rows (section 5.5): rows 4 and
6 by the 42 percent adoption of an offered graph tool; row 5 by a strong
model doing as well with a shell alone at half the cost; row 8 by Claude
Code's own move from an index to live search; row 9 by the measured effect
of a code-to-test map.

### 6.3 Possible directions for the tools

Candidates for the review, not decisions. Each must pass the test in
section 4.3.

- **Evidence inside the replies the agent already asks for.** A search hit
  or a definition reply carries the structural neighbors and the covering
  tests, so the benefit does not depend on the agent choosing another
  tool. One published design does this inside the agent's own search loop.

- **A reading set instead of a brief.** Gather Context returns five to ten
  locations with one-line roles, built to be read in parallel, with
  passages optional.
- **Exact answers that include the next step.** A definition reply names
  its main call sites and its test. A search hit carries path, line and the
  range of the enclosing definition.
- **Verification answers.** Which tests exercise this symbol or file, how
  that project selects and runs them, and what fixtures they need.
- **Intent answers.** The decision, contract or guidance that governs a
  piece of code, or a statement that none is indexed.
- **Change awareness.** What changed in these files since a given
  publication or since the agent last read them.
- **A smaller surface.** Fewer tools, or one tool with modes, if the fixed
  charge proves to matter in real use.
- **Declining.** Saying quickly that ordinary tools will do, which the
  evidence already supports for narrow requests.

### 6.4 People keep what they have

AIRK remains a search and answer tool for human users through Workbench,
the CLI and Explorer.

- The standing rule holds: CLI, Admin, Workbench and MCP reads use one
  canonical implementation. An agent-facing reply is a different view of
  the same read, not a second engine.
- New capabilities built for agents (the tests for a symbol, the decision
  behind a file, what changed) become available to people through the same
  surfaces.
- The CLI stays full. The MCP surface stays small.
- Answer-style results for people (a readable answer with citations) and
  action-style results for agents (what to read, what to run) are two
  renderings chosen by the caller, each under contract.

### 6.5 Output of the review

`docs/history/campaigns/arbiter/agent-surface-review.md`: each assumption kept, changed or
dropped, with its evidence; each direction in sections 6.8 and 6.9 with
its measured ceiling from section 5.6 and a verdict; the proposed tool set
or other delivery, with each part's purpose stated as the agent work it
removes; what changes for human surfaces; and the contract decisions
required. The user approves this before code.

### 6.6 What the sources say about few tools, and what improved agents

The advice to offer few tools has more opinion behind it than
measurement.

- Anthropic's posts call bloated tool sets a common failure mode and
  advise a minimal set. Claude Code has about 20 tools and a high bar for
  adding one. No threshold or measurement is given.
- The harness study has the only numbers. One strong model did as well
  with a shell alone as with the full tool set, at half the cost (69.4% at
  $1.11 against 65.8% at $2.33). Another collapsed with a shell alone
  (45.4% against 68.6%). "Fewer is better" depends on the model.
- Figures such as accuracy degrading past 30 to 50 tools are second-hand;
  the originals were not found.
- Our own measurement is about 12,900 tokens for seven tools and a skill.

The firmest evidence concerns whether an offered tool is used at all: the
dependency-graph tool was called in 42 percent of trials despite an
instruction.

What improved agents, and how it reached them:

| Intervention | Result | How it reached the agent |
| --- | --- | --- |
| Dependency graph | 99.4% of required files on hidden-dependency tasks, against 76.2% | A separate tool, called less than half the time |
| Build-and-test map, about 5,200 tokens | Time down 54%, accuracy up 12% | Loaded up front; no call needed |
| Code-to-test map | Test regressions 6.08% to 1.82% | A static text file the agent queries |
| Graph expansion inside lexical search | File accuracy up 12 to 14 points | Inside the search the agent already runs |
| Pruning what reads return | Tokens down 23%, success unchanged | Inside the agent's own read step |
| Concise reply format | About a third of the tokens | A parameter on an existing tool |

The gains that did not depend on the agent's choice arrived whole. The
one that did was capped by adoption. Sources and their limits are on the
[sources page](agent-needs-sources.md).

### 6.7 AIRK's challenges against that pattern

1. **AIRK sits outside the agent's loop.** The two strongest designs
   changed the agent's own search and read steps. AIRK, as an MCP server,
   is a set of extra tools beside them.
   Documented hooks in several clients offer a way in; see
   [agent-hooks.md](agent-hooks.md) and the event map in
   [agent-hooks-map.md](agent-hooks-map.md).
2. **The fixed charge.** Seven definitions and a skill are paid for before
   any benefit.
3. **Adoption.** Natural use was 1 in 4 in the last comparison.
4. **Freshness.** Claude Code's makers dropped a pre-built index because
   indexes go stale as the agent edits.
5. **Over-reading.** Agents open many times more files than they need,
   and a reply that adds text does not stop them.

### 6.8 What a solution might look like, close to AIRK's present shape

Speculation. The paid sessions decide which parts survive.

- **An orientation card.** A small per-repository map generated from the
  index: how the repository builds and tests, where tests live, its main
  components and entry points. Delivered as a file the agent loads at
  start, like the project's guidance file. No tool call and no adoption
  problem. (Measurement 7.)
- **Structure inside answers the agent already wants.** A search hit
  carries its enclosing definition's range, its callers and its covering
  tests. This works only if AIRK's search is a strict improvement on grep,
  so the agent uses it out of habit. (Measurement 8.)
- **Reaching into the native loop.** Some agents let an outside program
  add context to a tool result; in Claude Code that is a hook after Grep
  or Read. AIRK could append "related: these three files, this test" to an
  ordinary grep result. It is specific to each client and untested.
  **Reference for implementation:** [agent-hooks.md](agent-hooks.md),
  added by the user on 28 November 2026. It surveys which agents document
  a hook that adds context after a native tool call (Claude Code, Codex,
  GitHub Copilot, Gemini CLI, Cursor, OpenCode, Cline, Kiro and Devin are
  listed), with a sample adapter for each of the first three, and proposes
  a design: one shared retrieval operation behind small per-client
  adapters; a narrow job for the hook ("given what the agent just searched
  or read, is there a small amount of related evidence"), cheap to
  decline; client events normalized before retrieval; task intent kept in
  a session record; additions capped at roughly 200 to 400 tokens with two
  to four explained references; no repeats across a session; evidence
  bound to the active working folder and its freshness; and a delivery
  probe with a marker before any quality is measured. Its own statement
  of limits applies: it compares documented mechanisms as of that date,
  and none of the integrations has been run. Its four-way comparison
  (native tools; with AIRK tools; with automatic additions; with both) is
  the experiment to run once measurement 8 of section 5.6 shows that
  enriched results help when supplied by hand.
  **Companion reference:** [agent-hooks-map.md](agent-hooks-map.md),
  added by the user on 28 November 2026. It maps the ten lifecycle
  purposes that Claude Code, Codex and GitHub Copilot share (session
  start, prompt submitted, before and after a tool, permission request,
  subagent start and finish, turn finishing, before compaction, session
  end), says what AIRK could do at each, and notes where the clients
  differ in what a hook may do in response. It proposes neutral AIRK
  event names with per-client adapters, a separate list of response
  capabilities (observe, add context, change arguments, deny, replace a
  result, request continuation), and a first implementation on four
  events: session started, prompt submitted, after tool execution and
  before compaction. Like the first document, it compares documented
  behavior and reports no run. Three of its events bear on other parts of
  this plan: session start is one route for the always-present map of
  section 6.10; after tool execution is where test results and searches
  could be enriched, which Egret points to (section 5.7); and turn
  finishing and session end are where the repository memory of section
  6.9 would be recorded.
- **One or two tools, not seven.** Likely a "what belongs with this" call
  that returns a reading set with roles and tests, and little else. The
  rest stays in the CLI for people. Section 6.10 develops this, with the
  hooks and the session map beside it.
- **Narrower reads.** The index knows where definitions start and end, so
  AIRK can offer the part of a file that matters. (Measurement 2.)
- **Live bytes.** Reading current files at reply time answers the
  staleness objection.

A first guess, held loosely: the orientation card and in-loop enrichment
carry most of the value, and Gather Context shrinks to the reading-set
call.

### 6.9 Without the constraint of what AIRK is today

The user's direction of 28 November 2026: do not be constrained by what
AIRK is today. Without that limit the question is what would remove the
most agent work, and the answer may not be a retrieval tool. Most cost is
the agent reading its way to understanding; most failure is a wrong
change a test would have caught. Five directions follow, ordered by where
the money is.

1. **A local scout that does the reading for free.** Discovery is 73 to
   94 percent of cost in our sessions, and every token of it is billed.
   AIRK already runs a model on the user's GPU. Instead of reranking
   passages, a local model runs the search-and-read waves on local compute
   and hands the paid agent a reading set with roles. Anthropic describes
   sub-agents returning 1,000 to 2,000 tokens from tens of thousands
   explored. The catch: the paid agent must still understand the code, and
   time before the first edit goes with success. The scout hands over what
   to read, not a summary to trust. (Measurement 3.)
2. **A context manager between the agent and its model.** Cache reads are
   the largest token category in every phase, and pruning what reads
   return cut tokens 23 percent with no loss of success. A layer that
   trims tool results, drops repeated reads and keeps the lines that
   matter attacks cost whatever the agent is doing. It is not search, and
   it needs a position inside the agent's loop. (Measurement 4.)
3. **A verification service.** It answers three questions: which tests
   cover what I am about to change; what is the cheapest way to run them
   here; what does the failure mean, in three lines. Test output made
   repairs 70 percent cheaper in the Dragonfly series, and a code-to-test
   map cut regressions by two thirds. It could go as far as running the
   tests in a sandbox and returning the verdict. (Measurement 6.)
4. **Repository memory learned from the sessions themselves.** In the
   Caribou series eleven failing patches hit the same fault, reusing one
   HTTP response object across sync and async tests. Every session
   rediscovered it or failed to. A system that watches agent sessions,
   extracts the fact that arrived late or the mistake that recurred, and
   writes it into what the next session starts with would have prevented
   most of those failures. The study done by hand here becomes the
   product. (Measurement 5.)
5. **A replacement for the agent's own tools.** Agents ignore optional
   tools but always use search and read. Ship structure-aware versions of
   those: a search that returns the hit, its enclosing definition, its
   callers and its tests; a read that returns the relevant part. This
   means being a plug-in, or the harness itself. (Measurements 2 and 8.)

They are layers of one thing, a system that makes a repository cheap for
an agent to work in:

| Layer | Removes | Evidence so far |
| --- | --- | --- |
| Learned memory and orientation card | Rediscovery of repeated facts and mistakes | Caribou repeats; build-map study |
| Local scout | Paid reading waves | Our cost split; the sub-agent pattern |
| Structure-aware search and read | Follow-the-name chains, over-reading | Our late-read finding; in-loop graph study |
| Context manager | Carried and repeated context | Pruning study; cache-read share |
| Verification service | Wrong patches, repair cycles | Dragonfly; code-to-test map |

The index stays underneath all five as the source of structure, tests and
history. People keep search and answer on top of the same index.

What is not known:

- Whether a local model is a good enough scout. A weak model fails at
  localization about half the time in published work.
- Whether clients allow the in-loop position. It differs for Claude Code,
  Codex and Cursor, and some may allow none.
- Whether pruning context costs correctness on harder tasks than the
  benchmark's.
- Several of these cross lines the project has drawn so far: agent
  orchestration, running tests, sitting between the agent and its model.
  Each is a decision for the user (section 11).

### 6.10 The proposed design, for full review: hooks, a session map and two tools

Revised 28 November 2026 after the Egret and Firefly results (section 5.7)
and the user's direction that day. It replaces the earlier version of this
section, which leaned on a generated file in the repository and a skill.
**Nothing here is built.** The design and the answers to its 28 open
questions were accepted by the user on 28 November 2026; building follows
the plan of section 10 and waits for the user's go. Section 6.11 holds
the comparison of the three clients' hook documentation that this section
relies on.

#### What the user has directed

1. AIRK stays useful to people through Explorer, Workbench and the CLI.
2. For coding agents (Claude Code, Codex, GitHub Copilot) AIRK
   specializes: hooks, and one or two MCP tools in place of seven.
3. The map is injected at session start, not written to a file. Nothing
   that looks like a prompt or an instruction is written into the user's
   indexed repository. Hook configuration may be written.
4. The two tools are **in addition to** hooks on six events:
   `SessionStart`, `SubagentStart`, `PreToolUse`, `PostToolUse`,
   `PreCompact` and `UserPromptSubmit`. They do not replace them.

#### The evidence the design answers

| Observation (section 5.7 unless noted) | What the design does about it |
| --- | --- |
| The agent is already correct: 57 of 60 coding sessions, 16 of 16 research answers | Aim at cost and time. Guard correctness; do not expect to raise it on tasks like these |
| Verification is 37 percent of a coding session | Tell the agent which tests cover its change and how to run only those |
| A third of test runs ran everything; three in ten failed | The same, delivered at the moment of the edit or the test run |
| Concise test output alone cut cost 16 percent | Every AIRK reply and addition is short by default |
| A tool the agent must choose is rarely chosen (1 session in 4 here; 42 percent in one outside study) | Deliver through hooks, which need no choice |
| Seven tool definitions and a skill cost about 12,900 tokens a cold session | Two small tool definitions, no skill body in context |
| Discovery is short on small changes (1.5 read waves) and sequential on tracing work (4 waves, 10 files) | Related-files help is for tracing and larger changes, and is offered, not pushed, on small ones |
| 30 percent of files read are never used | Point at ranges and roles; do not add text the agent did not ask for |
| The same files are found late again and again in one repository (44 files) | The map carries what earlier sessions kept having to find |
| Project guidance does not load in a folder the client does not trust (section 11.4 of the session plan) | Do not depend on guidance files |

#### The three parts

| Part | What it is | Reaches the agent | Cost in context |
| --- | --- | --- | --- |
| Hooks | AIRK is called by the client at six points in a session | Without the agent choosing | Only what AIRK adds, and nothing when it has nothing useful |
| The session map | A short description of the repository, generated from the index | Injected by the session-start and sub-agent-start hooks | 1,000 to 6,000 tokens by index size ("Map size" below), once a session |
| Two MCP tools | `find` and `related` | When the agent asks | Two small definitions always present; replies on call |

No skill is proposed. The pilot of the earlier skill raised tool use and
lowered correctness, and a skill is one more thing to keep in step.

#### What AIRK does at each hook

One shared operation behind small adapters, one for each client, as the
user's [hooks survey](agent-hooks.md) and [event map](agent-hooks-map.md)
propose. A session record held by the AIRK service ties the events
together: the working folder and its index, the task as last stated, what
AIRK has already supplied, the files the agent has read and edited, and a
budget.

| Event | AIRK does | Adds to context |
| --- | --- | --- |
| `SessionStart` | Resolves the working folder to an index. Starts the session record. Handles every source the client reports, including `compact`, when the map is added again | The session map. Nothing, returned at once, when the folder is not indexed |
| `SubagentStart` | Starts a record for the sub-agent under its parent | A smaller map chosen by the agent's type: components and entry points for one that explores, how to test for one that changes code |
| `UserPromptSubmit` | Records the task and the names, paths and constraints in it. Resets the per-request budget | Nothing in the first version |
| `PreToolUse` | Notes the intended operation and prepares the lookup, so the answer after the tool is fast | Nothing in the first version. Never denies and never rewrites arguments |
| `PostToolUse` | On a successful source read, check whether a test directly references the code in the returned range. On an edit, check for new coverage and a runnable selector. Tracing reads and searches can also find related locations. | Before the next assistant decision, offer one verified representative test with its path, method and location. After an edit, offer still-useful relationships or exact commands within the session budget. |
| `PreCompact` | Saves the session record outside the conversation | Nothing. The map returns through `SessionStart` with source `compact` where the client does that |

Rules for anything a hook adds:

- **Short.** A session map sized by rule from the index ("Map size"
  below). An addition after a tool of 200 to 400 tokens at most, with two
  to four references.
- **Each reference says why.** "`X.Tests.cs:90-125` covers the empty-input
  case of what you edited", not a list of paths.
- **Never twice.** The session record suppresses what was already given.
- **Cheap to decline.** "Nothing to add" is the usual and correct answer.
- **Timed and fail open.** Each call has a limit set from measured times
  ("Time limits" below), written into the hook configuration AIRK
  installs. On a miss, a stale index or an error, AIRK adds nothing and
  the session goes on untouched.
- **Bound to the live files.** An addition names the working folder's
  current files and is checked against them. A reference AIRK cannot
  confirm is left out.
- **Facts, not instructions.** Additions state what is so. They never tell
  the agent how to work. Both a skill here and a test-first instruction in
  published work lowered results.
- **Built from structure, not from prose.** The map and the additions are
  assembled from what the index knows (definitions, references, test
  layout, project files). Free text from repository files is not copied
  into them, so a file cannot plant instructions in what AIRK injects.

#### The session map

Generated from the index when a publication completes, kept ready, and
handed over at session start. It is never written into the repository.

What it holds, in a fixed order:

1. What the repository is, in two lines, and its main projects.
2. **How to test.** For each project: the command, how to run one class
   or one test, and what a test needs (a database, a feature, a fixture).
3. Where tests live and how they map to code.
4. The main components and their entry points, one line each.
5. Files that earlier sessions kept finding late in this repository, with
   their role, once that record exists.
6. That `find` and `related` exist, in one line each, stated as fact.

Not in it: file listings, line numbers, anything one commit changes, any
instruction.

People can see it: Explorer and the CLI show the current map for an
index, and each session's record says what was injected.

#### The two MCP tools

They replace `gather_context`, `search_passages`, `find_definition`,
`find_identifier_occurrences`, `read_indexed_range`, `outline_file` and
`list_indexed_files` on the agent surface. Those seven are dropped
outright: nobody is using them and backward compatibility is off the
table (user decision, 28 November 2026). The CLI, Workbench and Explorer
keep what they do for people. The tools are written `find` and `related`
in this section; the proposed final names are `find_code` and
`related_code` (question 23).

Design rules for both, from the evidence:

- A reply is a short list of locations with roles, built to be read in
  parallel with the agent's own read tool. No passages unless asked.
- Concise by default, with a `detail` option, and a hard cap on size.
- Every location carries the range of its enclosing definition, so the
  agent reads the part and not the file.
- Scope is the connection's, as today. The agent never chooses it.
- Each reply states the index revision it describes and names any cited
  file that has changed since.
- Typed, short errors. "Not indexed" and "nothing found" are answers, not
  failures.

**Tool 1: `find`** — where something is, with what a plain search does not
give.

| | |
| --- | --- |
| Use it when | The agent has a name or a phrase and wants the places that matter, not every line that matches |
| Input | `query` (a name, a dotted name, or a phrase); optional `kind` (`definition`, `uses`, `text`; default: definition first, then uses, then text); optional `path` filter; optional `limit` (default 8); optional `detail` |
| Each result | Path and line; the range of the enclosing definition; the file's role (source, test, configuration, document); for a definition, how many places use it and the first few; the tests that cover it, when known |
| Also returns | The total number of matches when the list is cut, and the index revision |
| Replaces | `search_passages`, `find_definition`, `find_identifier_occurrences`, `outline_file`, `list_indexed_files` |
| Why an agent would prefer it to grep | One call gives the definition, its users and its tests, which today take a search, a read and one or two more searches |

**Tool 2: `related`** — what belongs with this, for a change or a trace.

| | |
| --- | --- |
| Use it when | The agent is about to change something, or must follow how something works across files |
| Input | `target`: a path, a `path:line`, or a symbol; or `change`: one or two sentences saying what is to be changed. Optional `purpose` (`change` or `trace`; default `change`); optional `detail` |
| Returns for `change` | Five to ten locations, each with its role: the definition, what calls it, what it calls that matters, the configuration or registration that selects it, the document that states its rule when one is indexed. Then the tests that cover the target and the exact command to run only those |
| Returns for `trace` | The path through the code in order, entry point to outcome, each step with its file, range and a one-line role |
| Also returns | What in those files changed since the session began, and the index revision |
| Replaces | `gather_context`, `read_indexed_range` |
| Why an agent would use it | It turns a chain of read, search, read into one parallel read. The one Gather session that saved money did exactly this |

What the two tools are not: they do not run tests, do not answer
questions in prose, do not return whole files, and do not take a scope.

Target for the surface: both definitions together under about 600 tokens,
against about 12,900 today for seven tools and a skill. To be measured.

#### How hooks and tools divide the work

| Need | Hook | Tool |
| --- | --- | --- |
| Orientation at the start | Session map | None |
| Which test should I inspect before deciding how to edit | First relevant successful source read, with `hooks.covering.onRead` enabled | `related_code` when the agent asks |
| Which tests cover what I just edited | `PostToolUse` after the edit | `related`, if the agent asks before editing |
| What belongs with this file | `PostToolUse` after a read, sparingly | `related` |
| Where is this defined and used | None | `find` |
| Trace how something works | None | `related` with `purpose: trace` |

The same lookups serve both. A hook addition and a tool reply for the same
question are the same facts in the same form.

#### What AIRK cannot produce today, and what will be built

**Accepted by the user on 28 November 2026 with three modifications,**
marked below: test coverage and test commands must cover every
programming language the indexer supports, and the hook path must keep a
session so that the same facts are not supplied again on repeated searches.

What exists today is a first reading from the index contract, module
names and constants. Section 10.2 corrects it from a survey of the code.

| # | Capability | Today | Accepted proposal |
| --- | --- | --- | --- |
| 1 | Which tests cover a piece of code | Nothing links a symbol to its tests | A code-to-test map, for every supported language (below) |
| 2 | How to run those tests | Build files are read by ingest adapters; nothing an agent can use | A test-run catalog, for every supported language (below) |
| 3 | The session map | None | Generated from index facts when a publication completes; kept with the index, never in the repository |
| 4 | Related files with roles | The structure rule follows callers, callees and users, and returns passages | The same lookups returned as locations, each with a role from its edge kind; candidate edges marked or filtered |
| 5 | The session record | None; each call stands alone | Kept by the service for each client session (below) |
| 6 | Working folder to index | Scope is configured on the MCP connection | Resolve a path to the index whose root contains it, worktrees included; "not indexed" answered fast enough to run at every session start |
| 7 | Live confirmation | Saved sources can be compared with live bytes | Before a location is sent: the file exists in the working folder and the range still holds the definition named; otherwise re-locate by name or drop it |
| 8 | Hook adapters | None; `airkctl agents connect` writes MCP configuration | One small command for all clients, session-aware through the service (below) |

**1. The code-to-test map, for every supported language.**

The indexer parses about forty programming languages, among them C#, F#,
Rust, Python, JavaScript, TypeScript, Go, Java, Kotlin, Scala, Groovy, C,
C++, Objective-C, Swift, Ruby, PHP, Dart, Elixir, Erlang, Haskell, OCaml,
Clojure, Julia, R, Perl, Lua, Zig, PowerShell, Bash, Solidity, Apex,
Fortran, Pascal, COBOL, Verilog and VHDL, besides data, markup, build and
shader languages. A design that knew three of them would not meet the
user's condition, so the map is built from a language-neutral core and a
catalog of conventions.

- *Language-neutral core.* Three kinds of evidence, each recorded on the
  link it produces:
  1. **Reference.** A test names or calls the symbol. This uses the
     definition, call and use facts the index already extracts, so it
     works for any language that has them.
  2. **Naming and layout.** A test file or test project paired with a
     source file or project by the conventions of its ecosystem.
  3. **Observed runs,** later: which tests the agent itself ran after
     which edits, as seen by the after-tool hook. AIRK never runs a test:
     indexing and hooks examine tests and catalog them (user decision, 28
     November 2026).
- *What makes a test a test* differs by language and framework: an
  attribute in C#, a `#[test]` item in Rust, a name prefix in Python and
  Go, a `describe`/`it` call in JavaScript, a class that extends a base in
  Java and Swift, a file suffix in Ruby and Dart. This is data, held in
  the catalog below, not code scattered through the indexer.
- *Every link carries its evidence and a confidence.* A link by direct
  reference outranks one by name alone. Replies say which.
- *Where static reading cannot see* (a test that reaches code through an
  HTTP call, reflection or a generated client), the map says it has no
  link. It does not guess.
- *Check.* For each language with a study repository, suggested tests are
  compared with the tests that actually fail when the code is changed.

**2. The test-run catalog, for every supported language.**

One catalog, owned in Rust like the model catalog, with an entry for each
language the indexer's adapter registry lists. An entry holds, per test
framework of that language:

- how a test is recognized (for the map above);
- the project or build file that marks a test project;
- the runner command, and the selector for one file, one class or suite,
  and one test;
- how to pass a feature flag or configuration where the ecosystem has
  one;
- what output marks pass and fail.

A first proposal of entries, from general knowledge and each to be
verified against a real project before it is trusted:

| Language | Frameworks | Runner and selector |
| --- | --- | --- |
| C#, F# | xUnit, NUnit, MSTest; Expecto | `dotnet test <project> --filter FullyQualifiedName~<name>` |
| Rust | built-in tests, nextest | `cargo test -p <package> <name>` with features |
| Python | pytest, unittest | `pytest <file>::<test>` |
| JavaScript, TypeScript | Vitest, Jest, Mocha, node:test | the runner with a file and a name pattern |
| Go | testing | `go test <package> -run <name>` |
| Java, Kotlin, Groovy | JUnit, TestNG, Kotest, Spock | Maven `-Dtest=<Class>#<method>` or Gradle `test --tests <pattern>` |
| Scala | ScalaTest, MUnit | `sbt "testOnly <class>"` |
| C, C++ | GoogleTest, Catch2, CTest | `ctest -R <pattern>` or the test binary's own filter |
| Swift, Objective-C | XCTest, Swift Testing | `swift test --filter <name>` or `xcodebuild -only-testing` |
| Ruby | RSpec, Minitest | `rspec <file>:<line>` |
| PHP | PHPUnit, Pest | `phpunit --filter <name>` |
| Dart | package:test, Flutter | `dart test <file> -n <name>` |
| Elixir, Erlang | ExUnit; EUnit, Common Test | `mix test <file>:<line>`; `rebar3 eunit` |
| Haskell, OCaml | Hspec, Tasty; Alcotest, dune | `cabal test` or `stack test` with a match; `dune test` |
| Clojure, Julia, R, Perl, Lua, Zig | clojure.test; Test; testthat; prove; Busted; built-in | each ecosystem's runner and filter |
| PowerShell, Bash | Pester; Bats | `Invoke-Pester` with a name filter; `bats <file>` |
| Solidity, Apex | Foundry, Hardhat; Apex tests | `forge test --match-test <name>`; `sf apex run test` |
| Fortran, Pascal, COBOL, Verilog, VHDL | pFUnit, fpm; FPCUnit, DUnit; cobol-check; cocotb, VUnit | entries where a convention exists, otherwise "none known" |
| Shader, assembly, data and markup languages | none of their own | covered through the host language's tests, or "none" |

Rules for the catalog:

- **Every indexed language has an entry, even if the entry is "no test
  convention known".** A conformance test fails when a language is added
  to the indexer without one. "None" is an answer AIRK can give; silence
  is not.
- **A repository's own way wins.** Where the repository has a test
  script, a task runner entry or a CI definition, the command is read from
  there. The catalog is the fallback.
- **No command without confidence.** A wrong command costs the agent a
  failed run, which is the behavior this is meant to remove. Where AIRK
  cannot tell, it names the tests and gives no command.
- **Preconditions are stated when known** (a feature, a service, an
  environment setting) and never assumed.
- **Three levels of trust,** shown in replies: verified on a real project
  by running it; from the catalog and consistent with the project's
  files; from the catalog alone.
- Verification order follows use: C#, Rust, Python and TypeScript first
  (the study repositories), then Go, Java and the other large ecosystems,
  each with one real project.
- The catalog is one data file compiled into the product, so correcting
  an entry is a data change with a test, not new logic (section 10.3).

**5 and 8. The session record and the hook adapter, session-aware.**

A hook is a short-lived command: the client starts it for one event and it
exits. It cannot remember anything itself. The session therefore lives in
the AIRK service, and the adapter's one job besides translation is to
carry the session's identity on every event.

- The adapter passes the client's session identifier, the sub-agent
  identifier where the client gives one, and the working folder. The
  service keys the session record on them.
- **Nothing is supplied twice.** The record holds every fact AIRK has
  added in this session: each location, each test link, each test
  command, the map. Before adding anything after a search or a read, the
  service removes what the session already has. Repeated greps over the
  same code get nothing after the first.
- **What the agent has already seen for itself is not supplied either.**
  The record notes the files and ranges the agent has read and the paths
  its searches returned. A related file the agent has already opened is
  not offered as news.
- **A budget for each request and for the session.** Once it is spent,
  AIRK adds nothing until the next user prompt resets the request budget.
- **Sub-agents have their own record under the parent's,** so a fact given
  to the parent can still be given to a sub-agent that never saw it, and
  not twice to either.
- **After compaction the record survives,** since it is outside the
  conversation, but the conversation has lost what was added. The record
  marks earlier additions as possibly forgotten, so the facts that still
  matter to the current task may be offered once more. The
  `PreCompact` event is where that mark is made.
- **If the service cannot be reached, the adapter adds nothing.** With no
  session it cannot know what was already given, and repeating is worse
  than silence.
- **Retention, decided by the user on 28 November 2026.** The record has
  two parts with different lifetimes:

  | Part | Holds | Kept | Stored |
  | --- | --- | --- | --- |
  | Working state | The task as last stated, names and paths from prompts, files and ranges the agent read | One hour after the session's last event | Memory only, never on disk |
  | Supplied-facts list | Identifiers of what AIRK already added: locations, test links, commands, whether the map was given. No prompt text, no file content | 24 hours after the last event | Memory, with a small file in AIRK's own state folder so it survives a service restart |

  - Both parts end at once when the client reports the session ended.
  - Caps apply as well as time: a maximum number of sessions and a maximum
    size for each; the oldest go first.
  - `airkctl` lists the sessions AIRK is tracking and clears one or all.
    Explorer shows what was injected into a session while its record
    exists.
  - Nothing is written into the repository and nothing is sent anywhere.
  - When the working state has expired and the list has not, AIRK still
    avoids repeats and ranks additions without task context, using a
    stricter threshold for adding anything.
  - The 24 hours covers a break and an overnight resume. No measurement
    supports that figure over 8 or 72; it is a setting.
  - What sessions teach about a repository (question 21) is a separate
    record with no prompt text and no session identity, and neither timer
    applies to it.

#### What stays for people

- Explorer, Workbench and the CLI keep search and answer on the same
  engine. The standing rule of one canonical implementation holds.
- What is built for agents becomes a feature for people on the same
  surfaces: the tests for a symbol, what belongs with a file, the
  repository map, what changed.
- The CLI keeps the seven operations. Only the agent surface shrinks.
- The lexical index stays (section 8).

#### Recommendations

1. **Adopt this shape:** hooks first, the session map second, two tools
   third, no skill.
2. **Start with verification.** The first thing built is the code-to-test
   map and the `PostToolUse` addition after an edit.
3. **Test by hand before building.** One paid series with the help
   supplied by hand (section 5.7, choices 3 and 4), on larger and vaguer
   tasks, to see whether covering tests and a session map lower cost with
   correctness held.
4. **Probe delivery on each client before any design depends on it,** with
   a harmless marker, as was done for guidance files.
5. **Claude Code first, then Codex, then Copilot.** Claude Code documents
   the most and is where our sessions run.
6. **Keep the first version to observing and adding context.** No
   denying, no rewriting of tool arguments, no replacing of results, no
   running of tests.
7. **Measure the surface.** Report the tokens of the two definitions and
   of each injection, cold and cached, in every experiment.
8. **Retire Gather Context as a passage-returning call and the Python
   prototype.** Neither showed a paid benefit. The local reranking model
   stays as an optional step within the time limits below, on the user's
   direction, and whether it pays is measured.

#### Questions that need answers before moving forward

About the clients, to be settled by probes and reading (section 6.11 has
what the documentation says):

1. Does a Codex or Copilot sub-agent see context added at session start,
   or only what its own start hook adds?
2. Do tool hooks fire inside Codex and Copilot sub-agents, and do they
   identify the sub-agent?
3. Copilot's built-in general-purpose sub-agent emits no start event. Does
   anything reach it?
4. Does Copilot run session start again after compaction? If not, how is
   the map restored?
5. Can `PreToolUse` and `UserPromptSubmit` add context in each client, and
   where does that context appear to the model?
6. Do hooks run in headless mode and in a folder the client does not
   trust, in each client?
7. What does each client do when a hook is slow or fails? How long can
   AIRK take before the user feels it?
8. How does context added by a hook count against the prompt cache in
   each client? Does a session-start addition break the cached prefix?

About what AIRK can produce:

9. How accurate can a code-to-test map be from static reading alone?
   The user requires every indexed language to be covered, so the question
   is asked per language: what is the measure, what accuracy is enough to
   help more than it misleads, and which languages can only ever answer
   "no link known"?
10. How is the test-run catalog verified for some forty languages? The
    entries proposed above come from general knowledge. Each needs a real
    project. Which languages are verified before a first release, and
    what does AIRK say for the rest?
11. What does AIRK say when tests need something that is not running, as
    with the database in `askthefiles`?
12. Can a session map under 2,000 tokens say something useful about a
    repository of 8,000 files?
13. How are call edges that are only candidates presented, so that a
    wrong edge does not send the agent to the wrong file?
14. How fast is each lookup on a real index, against the time limits
    above?

About the product, for the user:

15. May AIRK ship a hook adapter for each client? **Answered, 28
    November 2026: yes.** The user removed the rule against sidecars from
    the project's standing rules (`CLAUDE.md` and `AGENTS.md`). The rule
    against unapproved agent orchestration stays, and the adapter does
    none: it is a short-lived command that translates one event and calls
    the service.
16. May `airkctl agents connect` install and update hook configuration at
    user level, as it writes the MCP entry today?
    **Answered, 28 November 2026: it must.** Connecting a client installs
    the hooks and the MCP entry together.
17. Is a hook file inside the repository acceptable for Copilot's cloud
    agent, which reads hooks from nowhere else? It is configuration, not
    instructions.
18. A user-level hook fires for every repository the user opens. Is that
    acceptable, given that AIRK returns nothing for folders it does not
    index?
19. Codex ties trust to the hash of a hook, so each change to a hook
    definition needs the user's approval again. Is one stable command
    that calls the service the right answer?
20. The session record holds the user's prompts and what the agent read.
    Where is it kept, for how long, and can the user see and clear it?
    **Answered, 28 November 2026:** working state in memory for one hour
    after the last event; a list of supplied facts, without prompt text,
    for 24 hours; both visible and clearable. Details under "The session
    record and the hook adapter" above.
21. May the map carry what earlier sessions found late? That means
    learning from sessions, with a person able to review what was learned.
22. What happens to users of the seven tools? A period with both
    surfaces, or a clean change with the CLI as the fallback?
23. The two tools' names and reply shapes are new wire shapes. They need
    a recorded contract decision before code.
24. The code-to-test map is new stored index content. Is that a new index
    format, with a rebuild of every index?
25. Is running tests for the agent ever in scope, or does AIRK only say
    which tests and how?

About proving it:

26. What result would count as success for the hand-supplied series? A
    proposal: cost at one price at least 15 percent lower on tasks with
    tests, with correctness not lower, and the predicted change in
    behavior seen (fewer runs of everything, fewer failed runs).
27. Where do larger and vaguer tasks come from, given that small
    well-specified tasks leave little to save?
28. Is one acting model enough, or must Codex and Copilot be measured
    before their adapters are built?

#### Accepted answers

On 28 November 2026 the user asked for the recommendation to be applied to
every open question and set out for review. The user reviewed them the
same day, changed eight (7, 9, 10, 11, 12, 22, 26, 28), had already
settled three (15, 16, 20), and then accepted the rest as proposed.
**All 28 answers below are accepted by the user as of 28 November 2026.**
Two readings were accepted with them: verifying the test-run catalog
means examining each cloned repository, with tests run only where a
toolchain is already installed; and the product never runs tests while
the evaluation on the study repositories still does, to learn which tests
truly cover a change. Acceptance settles the design. It is not a go to
build: the implementation plan is section 10 and awaits the user's go. The numbers match the questions above.

*About the clients. These cannot be settled by discussion; the proposed
answer is how each will be found out.*

| # | Question, in short | Proposed answer |
| --- | --- | --- |
| 1 | Does a Codex or Copilot sub-agent see session-start context | Assume it does not. Always supply the sub-agent's map through its own start hook. Confirm with a marker probe when each adapter is built |
| 2 | Do tool hooks fire inside Codex and Copilot sub-agents | Probe each client. Until confirmed, do not rely on after-tool additions reaching sub-agents there |
| 3 | Copilot's general-purpose sub-agent has no start event | Accept the gap. It gets no map, and after-tool additions only if question 2 confirms tool hooks fire for it. Document it as a known limit |
| 4 | Does Copilot re-run session start after compaction | Probe. If it does not, re-add the map at the first tool event after a compaction that the before-compaction hook reported |
| 5 | Can before-tool and prompt hooks add context | Not needed for the first version, which adds context only at session start, sub-agent start and after a tool. Probe when a use for them is proposed |
| 6 | Do hooks run headless and in untrusted folders | Probe on Claude Code first, at once and for a few cents, with the marker method used for guidance files. The study harness depends on the answer |
| 7 | What happens when a hook is slow or fails | **Changed on the user's direction, 28 November 2026:** retrieval and local reranking take longer than one or two seconds, so the limits are set from what was measured (table "Time limits" below): 5 seconds at session and sub-agent start, 3 seconds after a tool when no model is used, 8 seconds after a tool when the local model reranks, 15 seconds for a `related_code` call and 5 for `find_code`. AIRK writes these limits into the hook configuration it installs. Each client's behavior on a deliberate timeout is measured in the probe |
| 8 | Does injected context break the prompt cache | Measure in the probe, from token categories, as was done for the session-start charge in section 5.7 |

*About what AIRK can produce. The proposed answer is a small build and a
measurement.*

| # | Question, in short | Proposed answer |
| --- | --- | --- |
| 9 | How accurate is a static code-to-test map, per language | **Changed on the user's direction, 28 November 2026: build it for every language AIRK can index,** not for four. First as a view derived from existing index facts. Accuracy is measured in two ways. Where a toolchain is installed and a repository's tests run (the study repositories), by running: of the tests that fail when a change is taken out, what share does the map name, and how many does it name that do not matter. For every language, by reading: on the public repository of question 10, does the map find the tests the repository has, and does it pair each sampled source file with the tests a reader would pair it with. Proposed bar for the first kind: at least three quarters of the failing tests named, and no more than ten named for a change |
| 10 | How is the catalog verified for forty languages | **Changed on the user's direction, 28 November 2026: a well-known public repository is found for each language, cloned, and the catalog verified against it, for all of the languages.** For each: the catalog's rule for recognizing tests finds that repository's tests; its project markers find its test projects; and its runner command and selectors match what the repository's own documentation and CI definitions use. Clones are private inputs under the campaign folder, never committed, with the disk budget recorded first. Verification is by examining the repository, in line with question 11; tests are run only where a toolchain is already installed, as extra evidence |
| 11 | Tests that need something not running | **Decided by the user, 28 November 2026: hook implementations and indexing do not run tests. They examine tests and catalog them.** AIRK therefore never learns a precondition by trying. It says what is needed only when the repository states it (a skip message, a setting read by the test, a compose file beside it), and otherwise gives the command without a claim about preconditions |
| 12 | Is a 2,000-token map useful for a large repository | **Changed on the user's direction, 28 November 2026:** the map may be larger where the study shows it is needed, and its size is set by a deterministic rule for any index (table "Map size" below), not by a fixed figure. Maps for the study repositories are written by that rule and tested in the next paid series before the generator is built into the product |
| 13 | Call edges that are only candidates | Send an edge as a fact only when the called name has one definition in scope. Otherwise leave it out of hook additions, and show it in tool replies marked as a candidate |
| 14 | How fast are the lookups | Measure on the real indexes of the study repositories with the first build, against the limits of question 7. One limit stays tight because it is paid in every repository the user opens: 50 milliseconds to answer "not indexed" |

*For the user.*

| # | Question, in short | Proposed answer |
| --- | --- | --- |
| 15 | May AIRK ship hook adapters | **Decided: yes.** The sidecar rule was removed |
| 16 | May `airkctl agents connect` install hook configuration | **Decided by the user, 28 November 2026: it must.** `airkctl agents connect` writes the hook configuration together with the MCP entry, in the one command, at user level. Kept from the proposal: the command shows what it writes; one stable command line for each event, with all behavior behind it; AIRK changes only its own entries; `airkctl agents disconnect` removes both and a status command shows what is installed |
| 17 | A hook file in the repository for Copilot's cloud agent | No. The cloud agent runs on GitHub's machines and cannot reach an AIRK service on the user's computer, so the file would do nothing. Out of scope while AIRK is local. Nothing is written into the repository |
| 18 | A user-level hook fires in every repository | Accept, with a "not indexed" answer in under 50 milliseconds, failing open, and a per-user list of folders where AIRK stays silent |
| 19 | Codex ties trust to a hook's hash | One stable command at a path that does not change between AIRK versions, so the user approves it once |
| 20 | Session retention | **Decided:** one hour for working state in memory; 24 hours for the list of supplied facts |
| 21 | May the map carry what earlier sessions found late | Yes, within limits: per repository, only counts of files found late and of test commands that failed, with no prompt text and no session identity; a fact enters the map after three sessions; shown in Explorer; clearable; one switch turns it off |
| 22 | What happens to users of the seven tools | **Decided by the user, 28 November 2026: drop them.** Nobody is using them and backward compatibility is off the table. The seven are removed from the MCP surface with no period of overlap and no replacement notice. The CLI keeps its operations for people |
| 23 | Names and reply shapes of the two tools | Names `find_code` and `related_code`, since a bare `find` reads like the agent's own file search. Reply schemas `airk.agent.find/1` and `airk.agent.related/1`, owned in Rust and recorded in the MCP contract before code |
| 24 | Is the code-to-test map a new index format | Two steps. First a view derived when an index is opened, with no format change, used to measure accuracy. Stored in the index only after it meets the bar of question 9, as a new format with a rebuild, by a recorded contract decision at that time |
| 25 | Is running tests in scope | No. AIRK says which tests and how. Reconsider only if agents still run the wrong tests after being told |

*About proving it.*

| # | Question, in short | Proposed answer |
| --- | --- | --- |
| 26 | What counts as success for the hand-supplied series | **Decided by the user, 28 November 2026.** The goal is cost at one price at least 15 percent lower than the same-time control on tasks with tests, no more failed checks than the control, and the predicted behavior seen (runs of everything at least halved, failed runs lower). It is a goal, not a pass mark: a moderate improvement on some tasks and a large one on others counts as a win. Results are reported task by task so that an uneven gain is visible. Three sessions for each task in each arm. Injected tokens reported |
| 27 | Where harder tasks come from | Twelve larger tasks from the three repositories whose tests run cleanly, each a change of several files, stated as a user would state it: the symptom or the wish, with no file or symbol named. Proven with hidden checks as before. Plus four tracing questions |
| 28 | Is one acting model enough | **Decided by the user, 28 November 2026:** Sonnet is enough for this implementation and for a 1.9 release. A later 2.0 release will require more testing and refinement, which is where other models and clients are measured. Delivery probes on Codex and Copilot are still needed before their adapters are relied on, since those are about the client, not the model |
| 29 | A help tool beside the two (raised by the user, 28 November 2026) | **Decided by the user, 28 November 2026: approved for Phase 5 (step 5.3).** A third MCP tool `airk_help` taking one `question` in plain words and returning the one to three short help documents that best match it, under a byte budget. It answers how AIRK works for people asking through an agent; it does not retrieve code, so it does not compete with `find_code` and `related_code`. Its cost is one short definition in every session's cached prefix. Contract A13 and `MCP_TOOLS` are amended in 5.3, when it is built |
| 30 | Should the levers of section 6.12 become settings | **Decided by the user, 28 November 2026: yes, with more levers for hooks, the model and the tools, in one JSON file like VS Code's, edited on an Admin page with Restore Default per value and Restore All Defaults; no Explorer editor.** Built as contract A14 (`airk-core/src/agent_assist/CONTRACT.md`). First proposed: one typed policy in `airk-core` holding the time limits, map table, session retention and budgets, and the tool and hook caps, each with its compiled default and a hard limit; read from the service's own settings at start; the values in force reported in `airkctl agents sessions` and in study receipts. Needs a contract decision for the settings shape |

#### Time limits

Set from what this campaign measured, on the user's direction that one or
two seconds is too short for retrieval with local reranking.

| What was measured | Time |
| --- | --- |
| Local reranking model, 40 candidates, already loaded | 3.3 seconds median (2.3 to 4.3) |
| The same model loading from disk | 15 seconds |
| Gathering candidates without a model, Python prototype | 5.3 seconds mean |
| The one live call with model in the Python prototype | 58 seconds |
| The kernel's full loop with hundreds of judgments | 100 to 385 seconds |
| Native index lookups | Milliseconds by design; not yet measured for these lookups |

| Call | Limit | What fits inside it |
| --- | --- | --- |
| "Not indexed" answer, any hook | 50 milliseconds | A path lookup. Paid in every repository the user opens |
| Session start, sub-agent start | 5 seconds | Resolving the folder and handing over a prepared map. No model |
| After a tool, no model (covering tests after an edit) | 3 seconds | Index lookups and live confirmation |
| After a tool, with reranking (related files after a search or read) | 8 seconds | Lookups, then reranking of at most 40 candidates on a loaded model |
| `find_code` | 5 seconds | Lookups and live confirmation |
| `related_code` | 15 seconds by default, with a caller deadline up to 30 | Lookups, reranking, live confirmation |

Rules that go with them:

- **The model is used only when it is already loaded.** A hook never
  waits 15 seconds for a load. With the model cold, AIRK orders by rule
  and starts the load for next time.
- **Work starts before the tool finishes.** The before-tool hook starts
  the lookup, so the after-tool hook mostly collects a result that is
  ready.
- **At the limit, AIRK adds nothing.** A late addition is dropped, not
  delivered on a later event.
- **A wait after every search is a cost to the user even when it is
  within the limit.** Reranking after a tool is used only when the
  candidate set is large enough for order to matter, and the time each
  hook took is recorded in the session record so that the real delay can
  be reported.
- These limits are settings. They are to be measured on the native build
  and tightened where the native lookups allow.

This changes recommendation 8 above: the local reranking model is not
retired from the agent path. It is an optional step inside these limits,
and whether it pays is measured, as before.

#### Map size

The map's size is worked out from the index by a fixed rule, so the same
index always gives the same map, byte for byte.

| Index size (indexed source files) | Token budget |
| --- | ---: |
| Under 500 | 1,000 |
| 500 to 4,999 | 2,500 |
| 5,000 to 49,999 | 4,000 |
| 50,000 and more | 6,000 |

- **What fills the budget, in order,** each part taking what it needs
  before the next: what the repository is; how to test, for each test
  project; where tests live; components and entry points; files found
  late in earlier sessions; the one line for each tool.
- **How entries are chosen when not all fit.** Test projects and
  components are ordered by how much else depends on them, then by size,
  then by path, and taken in that order until the part's share is used.
  Each cut is stated in the map ("12 more test projects not listed; ask
  `find_code`").
- **In a large repository the map is centered on the working folder:** its
  own projects in full, the rest of the repository at the top level only.
- **The figures are a first setting.** The next paid series compares maps
  of different sizes on the same tasks; the table is changed from that
  evidence, and the rule stays deterministic.
- **Client limits.** Codex caps a hook's model-visible output near 2,500
  tokens by default and offers a setting to raise it for a handler. The
  configuration AIRK installs sets that limit to the largest budget.
  Where a client cannot be raised, the map is cut by the same ordering to
  what the client allows.

### 6.11 Delivering the map by hook: what the three clients document

The user's direction of 28 November 2026: prefer injecting the map at
session start over writing it to a file, so that nothing resembling a
prompt or instruction is written into the indexed repository. The
earlier draft of section 6.10 proposed a generated file and a managed
block in the repository's guidance; section 6.10 as revised uses the hook
route described here. The table is from each client's documentation as read on
that date (Claude Code: hooks, sub-agents, memory and context-window
pages; Codex: hooks and subagents pages; Copilot: hooks reference, the VS
Code hooks page and the CLI hooks guide). **None of it has been run.**
"Not stated" means the pages read do not say.

| Question | Claude Code | Codex | GitHub Copilot |
| --- | --- | --- | --- |
| Session-start hook can add context the model sees | Yes, `additionalContext` | Yes; plain output or `hookSpecificOutput.additionalContext`, added as developer context | Yes, `additionalContext`; whether it arrives as system or user text is not stated |
| What the hook is told | Working folder, session, source | `cwd`, `session_id`, model, permission mode, `source` (startup, resume, clear, compact, fork) | `cwd`, `sessionId`, `source` (startup, resume, new), optional first prompt |
| Does a sub-agent see what session start added | No: a sub-agent starts with a fresh context (its own system prompt, the delegated task, `CLAUDE.md`, git status) | Not stated | Not stated |
| Sub-agent start hook can add context | Yes | Yes, `additionalContext` as developer context for the sub-agent; matched by agent type | Yes, `additionalContext` prepended to the sub-agent's first user message; matched by agent name |
| Sub-agents that emit no start event | None noted | None noted | The built-in `general-purpose` agent emits no sub-agent start or stop event; the other built-in agents and custom agents do |
| Tool hooks fire inside a sub-agent | Yes, same configured hooks, with the agent's id and type in the input | Not stated; the tool-hook inputs list no agent id | Hooks that fire inside a sub-agent carry agent id and type; not stated outright that tool hooks do |
| After-tool hook can add context | Yes | Yes, for shell, patch, MCP and other local tools; not hosted tools | Yes, appended to the tool result (10 KB cap on combined additions); can also replace the result |
| After compaction | Earlier hook context is summarized away; session start runs again with source `compact` | Session start runs again with source `compact`; there are before- and after-compaction hooks | A before-compaction hook exists, notification only; whether session start runs again is not stated |
| Hook configuration outside the repository | User-level settings | `~/.codex/hooks.json` or the user's `config.toml` | `~/.copilot/hooks/` or user settings, for the CLI, VS Code and the app |
| Where it must be in the repository | Nowhere | Nowhere | The cloud agent reads only `.github/hooks/*.json` in the repository |
| Trust | Project-level agent hooks need the workspace trusted | Hooks must be reviewed and trusted; trust is tied to the hook's hash, and a changed hook is skipped until trusted again | Repository hooks need a trusted folder |
| Limits | Not gathered | 600 s default time limit; about 2,500 tokens of model-visible output per hook by default | 30 s default time limit, failing open; 10 MiB output cap |
| Status | Not gathered | Enabled by default | VS Code hooks in preview; cloud sessions experimental |

What this means for the implementation:

1. **One adapter per client, three events to start:** session start,
   sub-agent start, after tool execution. All three clients document all
   three, with the exception below.
2. **The map is registered twice,** for session start and for sub-agent
   start. A sub-agent gets a smaller map chosen by its type: components
   and entry points for one that explores, test commands for one that
   changes code.
3. **Handle the `compact` source.** In Claude Code and Codex the
   session-start hook runs again after compaction and must add the map
   back. For Copilot this is not documented, so the before-compaction hook
   and a check on the next tool event are the fallback.
4. **Size the map by rule** (section 6.10, "Map size"). Codex caps a
   hook's model-visible output near 2,500 tokens by default and has a
   setting to raise it, which the installed configuration must set.
5. **Answer within set limits and fail open** (section 6.10, "Time
   limits"). Copilot's default is 30 seconds and it ignores a hook that
   times out. The map is prepared when the index publishes, not when the
   session starts.
6. **Configuration lives at user level** for all three local clients, so
   nothing is written into the repository. Two consequences: the hook runs
   for every repository the user opens, so it must return nothing quickly
   for a folder AIRK does not index; and Copilot's cloud agent cannot be
   served without a file in the repository, which is configuration, not
   instructions, and is the user's decision.
7. **Codex's hash-bound trust** means every change AIRK makes to its hook
   definition must be approved again by the user. The hook definition
   should be a stable one-line command that calls the AIRK service, with
   all behavior behind it.
8. **Known gaps to test with a marker probe on each client** before
   building on them: whether a Codex or Copilot sub-agent sees
   session-start context; whether tool hooks fire inside Codex and Copilot
   sub-agents and identify them; Copilot's general-purpose sub-agent, which
   gets no start event and so no map; whether Copilot re-runs session
   start after compaction; and whether hooks run in headless mode and in
   untrusted folders.

Both decisions this raised are settled (section 6.10, questions 16 and
17): hook configuration is written at user level only, with no repository
file for Copilot's cloud agent, and `airkctl agents connect` must install
it together with the MCP entry.

### 6.12 Levers left for testing and fine tuning

Recorded 28 November 2026 from the plan and the code as built through
Phase 4. The plan calls several of these "settings". As built, almost
all of them are compiled constants: changing one needs a rebuild, and no
reply records which values produced it. The last column says which.

#### What a person or caller can change today, without a rebuild

| Lever | How | Default |
| --- | --- | --- |
| Hooks installed or not, per client | `airkctl agents hooks install`, `remove`, `status`; repaired by the installer | Installed by `airkctl agents connect` |
| Folders where AIRK stays silent | `airkctl agents silence` | None |
| Sessions tracked | `airkctl agents sessions` lists, clears one or all | — |
| `find_code` per call | `kind` (definition, uses, text), `path`, `limit` up to 32, `detail` | Definition first, then uses, then text; 8 |
| `related_code` per call | `purpose` (change, trace), `detail`, caller deadline up to 30 s | change; 15 s |
| Local reranking | Used only when the Arbiter model is installed and already loaded | Off when cold |

#### Compiled constants

| Area | Lever | Value | Where |
| --- | --- | --- | --- |
| Time limits | Hook timeouts written into the client's configuration | Session start 5 s, sub-agent start 5 s, prompt 3 s, before tool 3 s, after tool 10 s, before compaction 3 s, session end 3 s | `airkctl/src/agents/config/hooks.rs` `EVENTS` |
| | Tool limits | `find_code` 5 s; `related_code` 15 s, deadline cap 30 s | `airk-core/src/agent_assist/tools.rs` |
| | Targets the plan sets, not enforced as values | "Not indexed" 50 ms; after tool 3 s without the model, 8 s with it | Section 6.10, "Time limits" |
| Map | Token budget by indexed files | Under 500: 1,000; under 5,000: 2,500; under 50,000: 4,000; otherwise 6,000 | `airk-core/src/agent_assist/map.rs` `budget_tokens` |
| | Components listed; project files read; maps cached | 24; 200; 32 | `airk-kernel/src/agent_assist/map.rs` |
| | Entry-point names; sub-agent focus by type words (explore, search, plan, research → components; else testing) | 10 names | The same, and `MapFocus::for_agent_type` |
| Session record | Working state; supplied-facts list | 1 hour; 24 hours (the plan: "it is a setting") | `airk-core/src/agent_assist/session.rs` `Policy` |
| | Sessions; facts; paths | 256; 512; 2,048 | The same |
| | Additions per request; per session | 6; 60 | The same |
| | State file; silent-folder file | 4 MiB; 256 KiB | `airk-service/src/service_runtime/agent_hooks.rs` |
| After-tool additions | Bytes per addition | 1,600 | `airk-core/src/agent_assist/hook.rs` |
| | Reads before a session counts as tracing; related locations offered | 3; 2 to 4 | `agent_hooks.rs` |
| Reranking | Smallest candidate set worth reranking | 12 | `tools.rs` `RERANK_MIN_CANDIDATES` |
| `covering_tests` | Files examined; names looked up; lexical chunks; candidates read | 600; 128; 100; 40 | `airk-kernel/src/agent_assist.rs` |
| | Tests per link; shortest name; common names skipped | 6; 3 characters; 24 names | The same |
| `find_code` | Definition files; use chunks; definitions with tests; first uses; text hits | 64; 100; 3; 3; 16 | `airk-kernel/src/agent_assist/find.rs` |
| | Reply size, concise and detail | 8 KiB; 32 KiB | `tools.rs` |
| `related_code` | Locations; seeds; callees; callers; candidates per name; tests | 10; 3; 12; 6; 2; 4 | `airk-kernel/src/agent_assist/related.rs` |
| | Trace up; trace down | 3; 5 | The same |
| | Reply size, concise | 12 KiB | `tools.rs` |
| Test catalog | Commands, patterns and verification level for 102 languages | Data, compiled in | `airk-core/src/agent_assist/test_catalog.json` |

#### Levers in the study, not the product

| Lever | Values | Where |
| --- | --- | --- |
| Arms | plain, map, map-tests (Gecko); airk-hooks (Heron) | `study_series.py --arms` |
| Map size | Two sizes on the same tasks | Heron part 2 (Phase 3) |
| Acting model | Sonnet (question 28) | Harness defaults |
| Spending | $200 study ceiling; per-series ceilings | Section 5 |

#### The gap

Section 6.10 says the time limits, the map table and the 24-hour
retention are settings, to be measured and tightened. As built, a
change to any of them means a rebuild, and a study result cannot be tied
to the values that produced it except by the commit. The superseded
`GatherPolicy` (section 7) solved the same problem for Gather Context
with one typed value: a compiled default and hard limit for each lever,
and the values reported with each result. Whether to build the same for
these levers is open: question 30.

**Built, 28 November 2026 (question 30 decided).** All of the levers above,
and the further ones the user reviewed, are settings: 128 keys in 19 groups
in `agent-settings.json` in the service's control root, defaults equal to
the values built before, with profiles (`[profile:NAME]`, chosen per session
by `AIRK_ASSIST_PROFILE`) and repository sections, read again on change, and
every reply stamped with the digest of the values in force. The Admin page
"Agent settings" edits them. Contract A14 lists the keys' rules, the
amendments to A4 to A12 and two levers not built (deferring the model's load
at start, and test catalog overrides).

## 7. Porting the best of the prototype, with levers

> **Superseded, 28 November 2026.** This section planned a policy value
> for experimenting on Gather Context in Rust. The accepted design
> (section 6.10) retires Gather Context as a passage-returning call, so
> this work is not scheduled. It is kept as the record of what the
> prototype held. The plan is section 10.

### 7.1 What is already in Rust

- The seven-tool surface, configured scope, the passage assurance and the
  removal of distrust text (commits of 27 November 2026).
- A gathering loop with seven switchable rules
  (`crates/airk-kernel/src/arbiter/answer/rules.rs`, `GatheringRules`:
  lanes, standing, guidance, cited, structure, cross, delivery). A private
  evaluation build can bind another set for its process.
- About seventy compiled constants that are levers in all but name: reads
  per sub-need, search limits, lane hits, callers and callees followed,
  merge gap, read lines, held share, brief and passage byte caps
  (`answer/extend.rs`, `retrieve.rs`, `deliver.rs`, `nominate.rs`,
  `airk-core/src/arbiter/answer_loop.rs`, `airk-mcp/src/response/brief.rs`).

### 7.2 What to port

This list is provisional. It ranks the prototype's ideas by the old
measure, passages placed in a reply. The study in section 5 and the review
in section 6 decide what is built; an item stays only if it removes a
named piece of agent work. In order of the evidence so far:

1. **Decline for narrow requests** (lever 8). Cheap, deterministic, and the
   only change that turned a large loss into a small one in paid runs.
2. **The focused reply** (12, 14, 15, 19): six files, a passage cap, a
   first turn for each file.
3. **Spare-capacity expansion** (21): fill unused reply space with adjacent
   lines, never displacing an original passage.
4. **Term extraction and the census** (27 to 29): anchors, quoted strings,
   identifiers, and index names that hold the request's feature words; exact
   counts for each term. The index already answers exact name lookups well
   (90 of 97 truth items); the prototype's gain came from asking it this
   way.
5. **Ranking weights** (30 to 34): term source, defining file, role and the
   named-language rule.
6. **File scoring by the Arbiter over the first 40 files** (44 to 50), once
   a native 4B lane is qualified. Until then the step exists and is off.

Not ported: file nomination by need, the novelty rule, the protected
leader, uncapped hop terms, the document boost. They stay recorded as
rejected.

### 7.3 The shape: one policy value

- One Rust owner, in `airk-core`: `GatherPolicy`. It holds every lever as a
  typed field with a compiled default and a compiled hard limit. The
  existing `GatheringRules` switches become fields of it.
- The kernel reads the policy once per request and passes it down. No step
  reads a constant directly.
- The first change is mechanical: move constants into the default policy
  and prove replies are byte-identical on the retained fixtures. Behavior
  changes come after, each behind a lever that defaults to today's
  behavior.
- Every reply receipt records the digest of the resolved policy, so a
  result can always be tied to the settings that produced it.

## 8. Topical index: replace the lexical index, or add to it

> **Status, 28 November 2026.** The conclusion stands and is part of the
> accepted design: the lexical index stays. Of section 8.4, live
> confirmation of locations is in the plan (section 10, phase 2); the
> derived topical tables are not scheduled.

### 8.1 What the two hold

| | Lexical index (`airk-index/1`) | Topical map (prototype) |
| --- | --- | --- |
| Unit | Chunk of extracted text | File |
| Stored | Chunk terms (FTS5), selectors (fact name, kind, call edges), extraction payloads, vectors | Per file: role, defined names with lines, path words. Two tables: word to names, word to files |
| Source text | Stored payload | Not stored; read live |
| Finds | Chunks holding all query terms, BM25 order; definitions and call sites by name | Names by feature word; files by name, role and path |
| Size | Proportional to content | A few percent of content |
| Freshness | As of the last publication | The map as of its build; text always live |

### 8.2 Work to replace lexical with topical

1. Build the map in the scan: role classification, definition lines, word
   tables. Most inputs exist already (selectors, file records, language).
2. A live search engine in Rust: parallel exact and case-insensitive scans
   of the root's text files, limited to the index's file inventory so that
   exclusions and denied paths hold.
3. Re-implement `search_passages`, `find_identifier_occurrences` and the
   Gather lanes on live scans. `find_definition`, `outline_file` and
   `list_indexed_files` move to the map.
4. A new persisted format and a rebuild of every index. This needs a
   recorded contract decision.
5. Remove FTS5 chunks, or keep them only for extracted documents.

### 8.3 Is replacement worth it

No. Four reasons.

1. **The measured gain did not come from storage.** The kernel's Gather
   reply named 32 of 113 notes at their lines; the prototype named 74. But
   the index's own exact lookups find 90 of 97 truth items. The difference
   is how the request was turned into lookups, which is section 7.2 item 4
   and needs no new index.
2. **Live scanning does not cover what the product indexes.** PDFs, Office
   files, notebooks and OCR text cannot be searched live. Sources that are
   not checked out or are slow to reach cannot either.
3. **Cost grows with repository size.** A live scan reads every file for
   every term. That is acceptable at the evaluation repositories' size and
   wrong for a large monorepo, where the index is the point.
4. **Concept search needs content terms.** `search_passages` on a question
   with no identifier in it has nothing to look up in a map of names.

### 8.4 What is worth keeping

- **The map as a derived view.** Word to names, word to files, roles and
  path words, built from records the index already holds. First version: in
  memory when a reader opens, with no format change. Persist it only if the
  build time is a problem, and then by a contract decision.
- **Roles as a first-class attribute.** Source, test, configuration, build,
  document, guidance. They drive weights, standing needs and the runbook's
  matching (section 9).
- **Live reads as a lane, read-only.** Three uses, each a lever:
  1. *Delivery from live bytes.* The index gives the location. The passage
     text is read from the file. If the file's hash differs from the
     indexed revision, re-locate by the enclosing definition's name, or
     fall back to the stored payload and say so in the citation.
  2. *Exact census.* A bounded live scan for the request's rare terms, to
     count occurrences the chunking may have split. Bounded by bytes
     scanned and by the request deadline.
  3. *Freshness.* A file changed since publication is read live for the
     ranges being returned, instead of being reported as differing.
- **Rules that must hold.** Reads only, never writes. Only paths in the
  index's inventory for the configured scope. Root and collection isolation
  as today. Citations keep the indexed revision and add the live
  observation. If the source cannot be read, the reply uses the index and
  reports it. This is consistent with the standing rule that sources are
  read-only to indexing and retrieval.

## 9. Runbooks: changing behavior without rebuilding

> **Superseded, 28 November 2026.** Runbooks were the instrument for
> tuning Gather Context and the seven tools. With that surface dropped
> they are not scheduled. One idea survives in another form: the test-run
> catalog is data, not logic (section 10.3). Kept as record.

### 9.1 What a runbook is

A JSON file that resolves to one `GatherPolicy` and one tool-surface
description for a request. The compiled program holds a fixed vocabulary of
steps and limits. The runbook chooses, orders and tunes them. It is data,
not code.

```json
{
  "runbook": "airk.runbook/1",
  "name": "egret-a",
  "layers": [
    { "when": {}, "set": { "reply.files": 6, "reply.passage_bytes": 14000 } },
    { "when": { "scope.primary_language": "csharp", "scope.has_role": "test" },
      "set": { "rank.role.test": 1.0, "gather.standing": ["project_file", "di_registration"] } },
    { "when": { "request.named_symbols": { "max": 2 }, "request.wide_words": false },
      "set": { "decline.enabled": true } },
    { "when": { "request.deliverable": "document" },
      "set": { "rank.role.document": 1.0 } }
  ],
  "pipeline": ["terms", "expand_names", "search_exact", "search_lexical",
               "hop", "rank", "arbiter_files", "ranges", "expand", "pack"],
  "tools": {
    "gather_context": { "description": "…", "use_line": "assurance" },
    "search_passages": { "default_limit": 8, "hit_bytes": 768 }
  }
}
```

### 9.2 Stacks

"Stack" works in two senses and both are useful.

- **A stack of layers.** Layers apply in order; later ones win. A typical
  resolution is: built-in defaults, then the base runbook, then a layer for
  the technology stack, then a layer for the request class, then an
  experiment layer. `airkctl runbook explain` prints which layer set each
  final value.
- **The technology stack of the scope.** Layers match on attributes the
  index can compute once per publication:

  | Attribute | Source |
  | --- | --- |
  | Primary language and language shares | File records |
  | Role mix (share of tests, documents, configuration) | Topical roles |
  | Frameworks and build systems (.NET solution, Cargo workspace, Vue, pytest) | Project and manifest files already parsed by ingest adapters |
  | Size class (files, bytes) | Index meta |
  | Several clients of one API, generated code present | Path and role patterns |

  and on attributes of the request: deliverable, named symbols and how
  widely they are defined, wide words, a named language, a named path,
  number of needs, the caller's budget.

  So a C# and Vue desktop application can get dependency-injection
  registrations and message routers as standing needs, and a repository with
  five language clients can get the named-language rule, without either
  rule touching the other.

### 9.3 The step vocabulary

Each step is compiled Rust with typed parameters. A runbook can omit a
step, order the retrieval steps and set parameters within hard limits.

| Step | Parameters (examples) |
| --- | --- |
| `terms` | sources used, stop list, minimum length, quoted and dotted handling |
| `expand_names` | names added, words required, rarity floor |
| `search_exact` | selector kinds, hits a term, too-common share |
| `search_lexical` | lanes (all, source only, configuration only), limit, hit bytes |
| `search_vector` | on or off, limit, share of budget |
| `search_live` | bytes scanned, deadline share, roles included |
| `hop` | files followed, terms, kinds (enclosing definition, referred name, wiring key), weight |
| `structure` | callers, callees, users, bases, margins |
| `rank` | weights by term source, role, definition, language, path |
| `arbiter_files` | pool size, card form, query form, token limit |
| `ranges` | ranges a file, width, merge gap, first turn |
| `expand` | adjacent lines, protect originals |
| `pack` | files, passage bytes, need ordering, reply cap |
| `decline` | thresholds, wide-word list, refusal text |

### 9.4 The other six tools

The same file carries a section for each tool:

- description and field documentation served by `tools/list` (so a
  description experiment is an edit, not a build);
- defaults and caps: hits returned, hit bytes, context lines, page size;
- reply form: terse or full fields, whether a hit carries its enclosing
  definition, whether `outline_file` includes line ranges;
- cross-tool hints: whether a `find_definition` reply lists the top call
  sites, saving a second call;
- whether the tool is offered at all, which makes surface size (lever 1)
  testable down to one or two tools.

### 9.5 More variables a runbook could control

- A prefix budget: a cap on the bytes of `tools/list` plus server guidance,
  with the runbook choosing what to cut first. This targets the fixed
  charge directly.
- Reply shaping by caller budget: different packing below 8 KB, 14 KB and
  24 KB.
- Second-call behavior: what a repeat `gather_context` in the same session
  returns (only new passages, or a wider pool).
- Per-need treatment: standing needs by deliverable and stack, weak-need
  handling, per-need byte shares.
- Citation density: full provenance, or path and lines only.
- Passage form: numbered lines or plain; enclosing definition header or
  not.
- Decline alternatives: refuse, or answer with a three-line pointer.
- Freshness policy: live delivery always, never, or only when hashes
  differ.
- Deadlines by step, so a slow step is cut rather than the whole call.

### 9.6 How far toward a scripting language

Start declarative: layers, a step list and typed parameters. This covers
every lever in section 2 and is checkable before it runs.

If conditions outgrow simple matching, two steps up are possible, each a
user decision because each adds a dependency:

1. A small expression form in `when` (`and`, `or`, comparisons, set
   membership), written as JSON and evaluated by AIRK's own code. No new
   dependency.
2. An embedded scripting engine for custom scoring. Powerful, but it makes
   results harder to reproduce and review. Not recommended until the
   declarative form has been outgrown by evidence.

### 9.7 Guard rails

- A runbook can never widen scope, read outside the index's inventory,
  exceed a compiled hard limit, skip an exclusion or change an identity or
  digest input. Those are not in the vocabulary.
- Unknown keys or out-of-range values reject the whole runbook. The request
  then runs on built-in defaults and the reply says so.
- Wire shapes stay under contract. A reply-form lever may only choose among
  fields the reply schema already allows. A new field is a contract
  change, not a runbook edit.
- The runbook is read from the service's own configuration folder, owned by
  the same user as the service. The release build ships one built-in
  runbook; loading another is an explicit setting.
- The resolved policy digest and the runbook name go into every receipt.

### 9.8 The fast loop

The point is to iterate inside the compiled program on real indexes:

- `airkctl gather replay --runbook <file> --calls <calls.json> --scope <name>`
  runs recorded calls against a real index. No agent, no cost. Its main
  score is the one from section 4: of the files and facts the unaided agent
  reached over several turns, how many the reply gives together, early.
  Placement against task notes is kept as a secondary figure.
- `--trace` reports, for each step, how many candidates entered and left
  and where each reference item was lost. This is the stage trace Codex
  built in Python, as a product diagnostic.
- `airkctl runbook check | explain | diff` validates a file, shows the
  resolved policy for a scope and request, and compares two runbooks.
- `airkctl tools surface --runbook <file>` prints the bytes and estimated
  tokens of `tools/list` plus guidance: the fixed charge, measured without
  an agent.
- The service picks up a changed runbook on the next request. No restart.

## 10. Implementation plan for the accepted design

Rewritten 28 November 2026 at the user's request, after the design of
section 6.10 and its 28 answers were accepted. It replaces the three-stage
plan that stood here (study, design review, policy value and runbooks).
The study and the design review are done and recorded in sections 5 and 6.
**The user said go for Phases 0, 1 and 2 on 28 November 2026.** Progress is in sections 5.8 and 5.9 and the checklist of section 13.

### 10.1 What is built, and what done means

For the 1.9 release, on Windows first:

| # | Deliverable | Reaches | Section |
| --- | --- | --- | --- |
| D1 | A code-to-test map and a test-run catalog, for every language the indexer lists | Hooks, tools, CLI, Explorer | 6.10, capabilities 1 and 2 |
| D2 | Hooks on six events, behind one adapter command, with a session record in the service | Claude Code first, then Codex and Copilot | 6.10, capabilities 5, 6 and 8 |
| D3 | A session map generated from the index, sized by rule, injected at session and sub-agent start | The same three clients | 6.10, capability 3 |
| D4 | Two MCP tools, `find_code` and `related_code`; the seven present tools leave the MCP surface | Agents | 6.10, capabilities 4 and 7 |
| D5 | The same facts for people: tests for a symbol, what belongs with a file, the map, what a session was given | CLI, Explorer, Workbench | 6.10, "What stays for people" |
| D6 | `airkctl agents connect` installs the hook configuration with the MCP entry; `disconnect` removes both; a status command shows both | All three clients | 6.10, question 16 |

Done, for 1.9, means all of the following, each with a receipt:

1. On tasks with tests, sessions with AIRK cost less than the same-time
   control at one price, with no more failed checks. The goal is 15
   percent; an uneven gain is still a win and is reported task by task
   (question 26).
2. Runs of every test at once are at least halved and failed test runs are
   lower than the control's.
3. Report cold and cached marginal tokens for the two read definitions
   (target under about 600 tokens together), the additional `airk_help`
   definition approved in decision 29, the complete catalog and each injection.
4. Nothing that looks like a prompt or an instruction is written into an
   indexed repository, and no test is ever run by the product.
5. A folder AIRK does not index gets an answer of "nothing" within 50
   milliseconds, and every hook fails open.
6. The checks of the validation matrix for the changed surfaces pass on
   Windows, and the read-parity rule holds for the new operations across
   CLI, Explorer, Workbench and MCP.

### 10.2 Where it lands in the code

From a read-only survey of the workspace on 28 November 2026. It corrects
the capability table of section 6.10, which was written from contracts.
Line numbers are as surveyed and will drift.

| Need | What exists | What is missing | Owner for the new work |
| --- | --- | --- | --- |
| The list of languages | One registry, `AdapterRegistry::baseline().descriptors()` in `crates/airk-ingest/src/adapters/registry.rs`; languages are plain strings, about a hundred descriptors counting data and document formats | Nothing; a conformance test can iterate it | Test in `airk-ingest` |
| Code facts | `Fact` and `CodeEvidence` in `airk-core`; kinds emitted by syntax extraction: definition, import, key, call, exception_handler, inherits. Selectors by fact name, fact kind, edge source and edge target. Readers: `facts_page_with_options` (definitions), `outline`, `Kernel::relationships` (callers and callees), `references_page` (occurrences, lexical) | No fact for a plain use of a name; no notion of a test or of a file's role (only a path priority used for ordering) | Derived in `airk-kernel` from existing facts and indexed text |
| Build files | Written evidence from MSBuild (project and package references, target frameworks), CMake targets, Make targets, compose services, `package.json` scripts and dependencies, `Cargo.toml`, `pyproject.toml`, Gradle, Bazel | No classification of a test project or a test framework; CMake `add_test` is not captured | Classification by the catalog, in `airk-kernel` |
| A step after publication | Every publication passes `CurrentUpdater::apply_plain` in `airk-kernel/src/current/update.rs`; a post-commit drain already runs in `current/indexing.rs`. Derived data is kept in the `resources` table under a closed list of keys | A place for the map; a new resource key is a change to a persisted format | First in memory, keyed by the publication token (no format change); stored later by contract decision |
| The read path | MCP bridge, `OpenBackend`, `open_reads::response` in the service, project worker over local IPC, `AirkServer` handlers in `airk-mcp/src/lib.rs`, then the kernel. CLI, Explorer, Workbench and Admin converge on `airk_frontend::tool_call` and the same handlers | The two new operations | Handlers beside the existing ones; kernel entries in a new module |
| What is offered on MCP | `MCP_TOOLS` in `airk-core/src/tool_names.rs`, pinned by tests there and in `airk-cli/tests/mcp.rs`, `airk-cli/tests/combined_reads.rs` and `airk-mcp/src/remote/combined_tests.rs` | — | Change the list and its pins together |
| Folder to index | `WorkspaceDefaults::matching(path)` picks the longest stored folder containing a path, from a per-user defaults file. Index source folders are listed (`CatalogListing.sources[].canonical_path`) but only for display | A function from any path to the index whose source folder contains it; worktrees | `airk-core/src/agent_scope.rs`, used by the service |
| Live confirmation | `verify_saved_source` in `airk-ingest/src/source_read.rs` hashes a whole live file against the saved digest | A read of a live range; capabilities report no live fallback today | `airk-ingest/src/source_read.rs`, read-only, inside registered roots |
| `airkctl agents` | `connect` and `remove` in `crates/airkctl/src/agents/`, for Claude Code, Codex and VS Code Copilot, at project or user level; merges into JSONC and TOML, repairs its own entry, refuses a foreign one, removes only what it recognizes | Hook entries; Copilot CLI's hook folder | The same module and its `config/CONTRACT.md` |
| A short command reaching the service | `airkctl` over same-user IPC (named pipe on Windows), `ControlMethod::ToolsCall` | A control method for a hook event | `airk-ipc` control methods, `airkctl`, service dispatch |
| State for a session | The service holds per-connection scope leases (`AgentPlane`, 300 seconds idle) and per-MCP-session status | A record keyed by the client's session identifier | New module under `airk-service/src/service_runtime/` |
| The local model | `NativeController::focus_rank` in `airk-kernel/src/arbiter.rs`; whether a model is resident is queryable (`resident_eligibilities`) | — | Used as is, only when resident |
| Explorer and Workbench | `packages/vscode/src`; every read goes through `airkctl tools call` | Views for the new facts | `packages/vscode`, after the native operations exist |
| Generated outputs | Tool-name fixture, help content, CLI help and reference, UI pilot cases, contract schemas and TypeScript types, Explorer catalog and help manifest, each with a write switch (CONTRIBUTING, "Agent command reference") | — | Regenerated in the phase that changes the catalog |

No new crate is needed. The work is new modules inside owning crates.

### 10.3 Choices this plan makes, for review with it

These follow from the accepted design and the survey. Each is a
recommendation; say so if any should change.

1. **One native operation set, four callers.** The kernel gets one module,
   `airk-kernel/src/agent_assist/`, with five lookups: `covering_tests`,
   `find`, `related`, `session_map` and `locate_folder`. Hooks, the two MCP
   tools, the CLI and Explorer all call these. A hook addition and a tool
   reply for the same question are the same facts in the same form.
2. **The hook adapter is a subcommand of `airkctl`,** `airkctl hook
   <client> <event>`. It reads the client's JSON on standard input, sends
   one request over the existing same-user IPC, and prints what the client
   expects. No new process stays resident, in line with the one-resident-
   process rule. Its command line never changes between versions, which is
   what Codex's hash-bound trust needs.
3. **The 50-millisecond answer is measured before it is promised.** It
   includes starting `airkctl` and one IPC round trip. If the native build
   cannot meet it, the service keeps a small list of indexed folders in
   AIRK's own state folder and the adapter reads that list without calling
   the service. That fallback is built only if the measurement requires
   it.
4. **Tests are recognized by catalog patterns over what is already
   indexed,** not by a new extraction fact: path and file-name
   conventions, definition names and syntax kinds, imports of a test
   framework, and marker patterns (an attribute, a macro, a call) matched
   in the indexed text of candidate files. This keeps the index format and
   its digest inputs unchanged for the first version, as question 24
   requires.
5. **A reference from a test to code** is a call edge from a test
   definition to the symbol, an import of its module, or an occurrence of
   its name inside a test definition's range. The first is the strongest
   evidence, the last the weakest, and each link says which it rests on.
6. **The catalog is one data file compiled into the product,** owned by
   `airk-core` beside its Rust types, with an entry for every registry
   descriptor. Correcting an entry is a data change with a test.
7. **The map is generated when an index publishes and held in memory,**
   keyed by the publication token, and regenerated on first use after a
   service restart. It is not stored in the index in 1.9.
8. **A worktree is served by the index of its main checkout,** found
   through the worktree's `.git` file, and every location is confirmed
   against the worktree's own files before it is sent.
9. **The seven operations stay in the native catalog** for the CLI,
   Explorer and Workbench. Only the list offered on MCP changes.
10. **The agent manual and any skill text that `airkctl agents connect`
    places in an agent's context are removed** from the agent path, since
    the design has no skill. Help for people stays.

### 10.4 Phases

Each phase lists its work, the contract decisions to record before code,
its checks and its exit. Paid series continue the animal names: Gecko,
Heron, Ibis.

#### Phase 0: prove the idea by hand, and probe delivery

No product code. Study tools only, in `scripts/arbiter-answer-eval/`.

| Step | Work | Done when |
| --- | --- | --- |
| 0.1 | Delivery probe on Claude Code with a harmless marker: do user-level and project-level hooks run headless and in a folder the client does not trust; does added context reach the model at session start, at sub-agent start and after a tool; do tool hooks fire inside a sub-agent; what happens on a deliberate timeout; what the addition does to the prompt cache | Each answer recorded with the receipt. A few cents |
| 0.2 | Sixteen harder tasks (question 27): twelve changes of several files stated as a user would state them, from the three repositories whose tests run cleanly, and four tracing questions. Hidden checks proven as before. The two rubrics found wrong in Egret are corrected | Every task has a proof file; tasks frozen |
| 0.3 | For each study repository, by hand and by the rules of section 6.10: a session map at the size the rule gives, and for each task's likely edits the covering tests and the command to run only those | Files under the campaign folder, never in a repository |
| 0.4 | Series **Gecko**: three arms (control; map; map and covering tests after an edit), three sessions for each task in each arm. Delivered through a real hook script if 0.1 allows, otherwise through the harness's prompt prefix | Results by task: cost at one price, checks, test runs of everything, failed runs, injected tokens |

- **Spend:** one session of each arm is run first to measure the price of
  a larger task. Ceiling for the series $70, enforced by the series
  runner.
- **Exit, gate A (stops for the user):** the results are written into
  section 5 for review. If the map and the covering tests do not lower
  cost with correctness held, the phases below are reconsidered before
  more is built.

#### Phase 1: the test facts, for every language

Costs no agent credits. Its steps may start while Gecko runs.

| Step | Work | Owner |
| --- | --- | --- |
| 1.1 | Catalog types and data file: for each descriptor, the test frameworks; how a test is recognized; what marks a test project; the runner and its selectors for a file, a class and a test; flags; trust level. "No test convention known" is a valid entry | `airk-core` (new module `test_catalog`) |
| 1.2 | Conformance test: every descriptor of the registry has a catalog entry | `airk-ingest` |
| 1.3 | Test recognition and file roles (source, test, configuration, document) as a view derived when an index is opened | `airk-kernel/src/agent_assist/` |
| 1.4 | The code-to-test map as a derived view: links by reference and by naming and layout, each with its evidence and a confidence; "no link" where static reading cannot see | The same |
| 1.5 | The command for a set of tests: the repository's own script, task or CI entry first, then the catalog; no command where AIRK cannot tell; preconditions only where the repository states them | The same |
| 1.6 | `covering_tests` as a native operation, reachable from `airkctl tools call`; a first feature for people and the instrument for the measurements below | `airk-mcp` handler, `airk-frontend`, `airkctl` |
| 1.7 | Accuracy by running, in the study harness only: on the four study repositories, of the tests that fail when a change is taken out, the share the map names, and how many it names that do not matter | `scripts/arbiter-answer-eval/` |
| 1.8 | Verification by reading, for every language: one well-known public repository for each language family, cloned shallow under the campaign folder; the catalog's recognition finds its tests, its markers find its test projects, and its commands match the repository's own documentation and CI | The same, with a results table in this document |

- **Contract decisions first:** the reply shape of `covering_tests`
  (`airk.agent.tests/1`) and the catalog's schema, in the owning
  `CONTRACT.md` files, with Rust-emitted semantic cases.
- **Disk:** the clones are private inputs. Free bytes on D:, the
  estimated size of the shallow clones and the 200 GiB floor are recorded
  before the first clone, one representative clone is measured first, and
  the clones are removed after their results are retained.
- **Checks:** unit tests with literal expectations for recognition and
  linking on small fixtures in each of the first five languages; the
  conformance test; scoped Clippy and tests for the touched crates;
  read-parity for the new operation.
- **Exit, gate B:** on the study repositories the map names at least
  three quarters of the failing tests and no more than ten for a change
  (question 9), or the shortfall is reported by language with its cause.
  Every language family has a verification row: verified, consistent, or
  catalog alone.

#### Phase 2: hooks on Claude Code, with covering tests after an edit

| Step | Work | Owner |
| --- | --- | --- |
| 2.1 | `locate_folder`: a path to the index whose source folder contains it, worktrees included; "not indexed" as a fast, ordinary answer | `airk-core/src/agent_scope.rs`, service |
| 2.2 | The session record: keyed on client, session identifier and sub-agent identifier; working state in memory for one hour; the supplied-facts list for 24 hours with a small file in AIRK's state folder; caps on count and size; ends when the client reports the session ended | New module under `airk-service/src/service_runtime/` |
| 2.3 | One hook operation with exhaustive dispatch over the six events and a neutral event form; budgets for a request and a session; nothing supplied twice; nothing the agent has already read | The same module, calling `agent_assist` |
| 2.4 | A control method for a hook event, and `airkctl hook <client> <event>`; the Claude Code translation of input and output; time limits; fail open on any error, timeout or unreachable service | `airk-ipc`, `airkctl` |
| 2.5 | After an edit: the covering tests and the command, once for each changed area, confirmed against the live files | `agent_assist`, live range read in `airk-ingest/src/source_read.rs` |
| 2.6 | `airkctl agents connect` writes the Claude Code hook entries with the MCP entry and shows what it writes; `disconnect` removes both; `status` shows both; a per-user list of folders where AIRK stays silent | `crates/airkctl/src/agents/` |
| 2.7 | `airkctl` lists and clears tracked sessions and shows what a session was given | `airkctl`, service |

- **Contract decisions first:** the neutral hook event and reply
  (`airk.agent.hook/1`); the supplied-facts state file as a new state
  format; the hook entries `airkctl` owns in each client's configuration.
- **Checks:** decision tests with an injected clock for retention, caps,
  budgets and "never twice"; adapter tests on recorded client inputs with
  literal expected outputs; fail-open tests with the service stopped and
  with a forced timeout; connect, repair, refuse-foreign and disconnect
  on real configuration files in a temporary profile; the 50-millisecond
  measurement on the native build.
- **Paid check, series Heron, part 1:** control against AIRK hooks on the
  Gecko tasks, covering tests only. Ceiling $25.
- **Exit:** hooks deliver in real headless sessions; timings are within
  the limits of section 6.10 or the limits are restated from the
  measurement.

#### Phase 3: the session map

| Step | Work | Owner |
| --- | --- | --- |
| 3.1 | The generator: fixed order of parts, the size rule of section 6.10, entries chosen by dependence, then size, then path, cuts stated; built from structure only, with no free text copied from repository files | `agent_assist` |
| 3.2 | Generation after a publication commits, held in memory by publication token | `airk-kernel/src/current/`, through an owning hook, not a branch in generic indexing |
| 3.3 | Session start and sub-agent start add the map; a smaller map by sub-agent type; the `compact` source adds it again; before compaction the record marks earlier additions as possibly forgotten | Session module |
| 3.4 | People can see the map: `airkctl` and Explorer show the current map of an index | `airkctl`, `packages/vscode` |

- **Checks:** the same index gives the same map byte for byte; the budget
  holds for each size class; a fixture repository whose files contain
  instruction-like text yields a map with none of it.
- **Paid check, series Heron, part 2:** adds the map arm, and compares two
  map sizes on the same tasks. Ceiling $20.
  For each matched task and repeat, show the actual startup map in each arm
  and every later addition in event order. Retain the exact decoded client
  text, original transcript line, UTF-8 byte length and digest. Distinguish
  empty successful responses, failed callbacks and missing observations.
  Report client hook output separately from any inferred final model input.
- **Exit, gate C (stops for the user):** Heron's results, task by task,
  against the goal of 10.1.

#### Phase 4: the two tools, and the seven leave MCP

| Step | Work | Owner |
| --- | --- | --- |
| 4.1 | `find_code`: definition first, then uses, then text; each result with the range of its enclosing definition, the file's role, a count of uses and its tests | `agent_assist`, handler in `airk-mcp` |
| 4.2 | `related_code` for a change and for a trace: locations with roles from edge kinds; a candidate edge sent as fact only when the called name has one definition in scope; the covering tests and command; what changed since the session began | The same |
| 4.3 | Optional reranking with the local model, only when it is resident and the candidate set is large enough for order to matter; ordered by rule otherwise | `agent_assist`, through `NativeController` |
| 4.4 | After a search or a read on tracing work, the after-tool hook offers two to four related locations, sparingly | Session module |
| 4.5 | `MCP_TOOLS` becomes the two tools; pins, fixtures, help content, schemas, TypeScript types and the Explorer catalog are regenerated; the agent manual and skill text leave the agent path | `airk-core/src/tool_names.rs` and the generated outputs of 10.2 |
| 4.6 | Measure cold and cached tokens for the two read definitions, `airk_help`, the three-tool catalog and each injection under the measurement protocol (`git show 609d3ae1e:scripts/arbiter-answer-eval/surface_token_measurement.md`) | Study harness |

- **Contract decisions first:** `airk.agent.find/1` and
  `airk.agent.related/1`, with their time limits and typed errors, in the
  MCP contract; the change to `MCP_TOOLS` recorded with the user's
  decision of question 22.
- **Checks:** literal expected results on fixture indexes; live
  confirmation tests (an edited file is re-located or dropped); the
  5- and 15-second limits under load; read-parity across CLI, Explorer,
  Workbench and MCP for both operations through real transports.

#### Phase 5: the same facts for people

| Step | Work | Owner |
| --- | --- | --- |
| 5.1 | CLI: tests for a symbol or a file, what belongs with a file, the map, sessions | `airkctl`, CLI reference regenerated |
| 5.2 | Explorer and Workbench: the same four views, through `airkctl tools call` as every read goes today | `packages/vscode` |
| 5.3 | Help rewritten after the changes land (asked by the user, 28 November 2026): the help topics become small documents, one question each, with a title and the words people use for it, so a help call can pick the right ones from a plain-language question; stale topics about the dropped tools are removed; `airk_help` (question 29) serves them as the third MCP tool, with its pins, schema and contract amendment | `airk-mcp/src/help`, regenerated help manifest |

- **Checks:** type check, behavior tests and regenerated assets for the
  extension; parity comparisons on full results.

#### Phase 6: Codex and Copilot

| Step | Work | Done when |
| --- | --- | --- |
| 6.1 | Delivery probe on each client, as in 0.1, covering the gaps listed in section 6.11 | Each answer recorded; known limits written down |
| 6.2 | Adapter translations for Codex and for Copilot (CLI and VS Code); the installed configuration raises Codex's output cap to the largest map budget | Recorded-input tests pass |
| 6.3 | `airkctl agents connect` writes each client's hook entries at user level; nothing in the repository | Real-file tests pass |
| 6.4 | Document Copilot sub-agent map and tool-hook limits, including the difference between documented and observed general-purpose behavior | In the README and the known-issues page |

No paid series on these clients for 1.9 (question 28). The probes show
delivery, not benefit.

#### Phase 7: qualify the 1.9 candidate

**Rescoped by the user on 29 November 2026, to about four hours of work.**
No installer is built: Bearing will change too much. Bookbuilder leaves the
test lineup from now on, including Bearing; its recorded sessions stay as
history. 7.5 is done the simple way: the history code is deleted, indexes are
built fresh (no migration), and freshness is a SHA-256 check of the live file
against the indexed hash, the existing capability 7 check; the stat fast path
is not built. Ibis runs on the Gecko tasks without bookbuilder, one repeat.
7.2 passes under the user's local-candidate rule (more than 90 percent of the
workspace tests pass), with every remaining failure listed by cause in the
known issues.
| Step | Work |
| --- | --- |
| 7.1 | Series **Ibis**: the whole product (hooks, map, two tools) against the same-time control on the Gecko tasks and on the Egret tasks that have tests. Ceiling $45 |
| 7.2 | The validation matrix rows for every changed surface; final workspace gate on Windows |
| 7.3 | Withdrawn 29 November 2026 by the user: no installer for this candidate. The documentation and version checks at 1.8.209 stand as recorded |
| 7.4 | Results written into this document and the ledger |
| 7.5 | Retire retained change history completely; answer with authority only after a per-file freshness check, reading the live file when it fails (proposed 29 November 2026; [plan](#retiring-retained-change-history-75)) |

- **Exit, gate D (stops for the user):** the Windows results review, with
  the acceptance list of 10.1 marked item by item. Push, PR, merge and
  publication each need the user's word.

#### Windows qualification evidence for the Heron candidate

The hook originally placed its resident-only instruction in the signed Focus request source, changing eight derived policy identities. The private worker control now carries the scheduling choice separately. The Focus request file matches pre-hook Git blob `4c88efb6cee8a3489f82b8bc008a4694863c8285`. Native tests passed for policy identity, private routing, rejection of cold and busy stages, and the public HTTP exclusion. The broader corrective group passed 32 of 42 selectors. Six Answer assertions, two CPU admission checks and two CLI expectations still failed in that run.

The complete workspace Cargo run recorded 5,553 passing tests, 313 failures and 234 ignored tests. The installer EOF case also failed to finish. The first failing release assertion and its same-binary reproduction are documented below. Use the recorded target and selectors to validate corrective changes. A provider reset or a successful map comparison does not close this gate.

The separate current-version service-client preflight used the matched 1.8.209 service and CLI. It passed in 275.52 seconds across three clients and six connections, with 16 indexed fixture files in each of two roots. The receipt verifies the three advertised tools, complete equivalent response content, published snapshot and shutdown. Optional Answer validation was outside this run. Receipts under the private qualification directory include `20261129T095758569Z-windows-workspace-all-features-complete-coverage.json` and `service-client-preflight-current.json` (SHA-256 `37c2d854ff147ade1b6cfcddea8857cf7b76a41921c430560f189b1cfa0d5c19`).

The corrected client suites passed all 23 recovery controls and all eight affected CLI integration cases across scoped runs. Removing inherited Git variables in the child restored the original D8 positive on the unchanged binary; ordinary private profiles retain their manual procedure. The regenerated UI fixture passed both independent no-write projections across all 12 cases. The four current transport checks passed, including a real HTTPS connection that closed one session and read the source again through a surviving session. The legacy sealed stdio invocations both failed before initialization with the service-only CLI refusal. The [compatibility inventory](../../../development/testing/ignore-triage.md#split-transport-coverage-for-the-former-installer-stdio-cases) records each surviving duty and executable check. Final installer/CLI Clippy passed and the active SDK EOF check passed 1/1 (441 filtered).

Repository checks passed over 11,076 files. The unchanged boundary checker reported the same two unreachable files and six module-cycle failures on both pre-Phase-6 `1b97e9d0` and the corrected tree. Private receipts include `bc42a157-workspace-consistency.json` and `boundary-baseline-comparison.json`. The historical workspace run remains failed and the retained-history gap remains open.

#### Windows gate 7.2 — retained indexed changes

The all-feature workspace run on 29 November stopped at the CLI conditional
evidence test. In the same run, all four conditional reads correctly returned
`not_modified` for identical evidence. A current-token changes request verified
its baseline and returned an empty delta. After the file edit and successful
index operation, the same index incarnation advanced from generation 5 to 7.
The previous token returned `baseline_unavailable`. Each coverage floor was
`unsupported` through generation 7. The failed historical assertion reproduced
in isolation at a short private path and again with token/coverage diagnostics.

The active plain writer passes no change record to its SQL batch. The current
reader consequently serves the absent-history view. The indexing performance
plan already assigns this port to the plain store. CLI, kernel and MCP still
owe their positive retained-window behavior. Gate 7.2 remains open.
[Original port](../../../indexing/performance-plan.md#open-work-in-order-for-the-next-session) ·
[Public behavior](../../../architecture/service/service-change-retention.md)

**Storage decision for review.** Keep the existing SQLite store and public
revision tokens. Specify how the existing parent tokens, timestamps, event
bodies, digests and five coverage floors map to its change rows. Record each
source change or known empty publication in the same SQL transaction as
the new sequence, including vector and maintenance publications. Apply the
public 64-publication, 24-hour, 10,000-record and 16 MiB limits, with complete
group eviction. Read through the selected snapshot and enforce source scope
on both endpoints. An existing database starts its provable window at its
first newly recorded parent. Older or discontinuous history remains explicitly
unavailable. Review the on-disk mapping and reopening behavior before writing
it. Qualify the existing kernel, CLI and MCP positive controls alongside
expiry, gaps, corruption and foreign/forked baseline refusals.

#### Retiring retained change history (7.5)

Proposed and approved 29 November 2026 at the user's direction: retire the history feature
completely, and let AIRK answer with authority only when a check of the file
itself shows the index is current. This replaces the storage decision above;
gate 7.2 no longer owes a positive retained-window result.

**Why.** Nothing in the Bearing direction (`docs/history/campaigns/bearing/`) reads index
history. Bearing resolves facts against the current revision, Git, run
receipts and the live worktree. The 64-publication, 24-hour window duplicates
`git diff` weakly and carries a persisted format, coverage floors and tests.
What agents and people actually need is "is this answer still true now", which
a check of the file answers directly.

**What exists today.** The plain store's `files` table already holds
`source_hash` (SHA-256 of the indexed bytes), `stat_size`, `stat_modified_ns`
and `stat_file_id`; a stat refresh does not publish. Its `changes` table
exists but the writer never fills it, so the saving in SQLite size is the
empty table and its code, plus the old store's `RecentChanges` map in indexes
not yet rebuilt. `related_code` already confirms each cited file live (the
capability 7 rule) and reports `changed` from live edits; its `since` input
alone uses history, and degrades with a note today. `airk_changes` is no
longer an MCP tool but is still compiled, and the CLI change command and
Explorer's Inspect view still call it.

**The freshness rule.** One owner function in the kernel's read path, used by
every read that answers with authority:

1. *Fast path:* the live file's size, modification time (nanoseconds) and
   file identity equal the stored values, and the stored modification time is
   older than the moment of indexing by more than a racy-time margin (2
   seconds, after Git's "racily clean" rule). The index is current.
2. *Otherwise* hash the live bytes (bounded, as capability 7 bounds them) and
   compare with `source_hash`. Equal: the index is current, and the stat is
   refreshed without a publication, as today.
3. *Different:* the answer is served from the live file. Text reads return
   live bytes. Derived facts (symbols, edges, covering tests, map entries)
   for that file are re-located as capability 7 does today, or marked
   `live_changed` and given `basis: candidate`, never stated as fact from the
   stale rows. The watcher's reindex is not awaited.
4. *Missing, unreadable or over the bound:* dropped and counted, as today.

Every reply says which happened (`current`, `live`, `moved`, `dropped`).
Index readiness alone never establishes freshness, as the public contract
already says.

**Steps.**

| Step | Work | Owner |
| --- | --- | --- |
| 7.5.1 | Contract decisions first: history removed; `changes` table dropped and the plain store's `user_version` raised from 1 to 2, so earlier databases report "rebuild" through the existing D6 path (installs through 1.9.0 start empty anyway); the freshness rule above; `related_code` loses `since` (A10 amended) and keeps `changed` from the freshness check; the decision on remembered-evidence validation (below); whether `files.changed_sequence` serves anything but history | `airk-store/src/index/CONTRACT.md`, kernel current and `agent_assist` contracts, MCP and CLI contracts |
| 7.5.2 | The freshness function, with an injected clock and file observer, replacing `agent_assist/live.rs`'s private copy | Kernel read path |
| 7.5.3 | Apply it to every authoritative read: `find_code`, `related_code`, the hook additions, and the CLI, Explorer and Workbench reads (file, outline, context, search citations) through one canonical implementation | Kernel, `airkctl`, `packages/vscode` |
| 7.5.4 | Remove history: the kernel `changes` operation and `current/changes.rs`; the store's `recent` and `recent_events` modules and the journal's recent observation where reachable; `IndexReader::changes_since` and the writer's change log; the compiled `airk_changes` handler and its capabilities block; the CLI change command; Explorer and Workbench change views; help documents; generated schemas and TypeScript types. Deletion on evidence: a clean compile and Clippy after each removal | Owning crates |
| 7.5.5 | Tests: remove only tests of the removed behavior (parts of `changes_v2`, `continuity_v2`, `file_moves_v2`, `suggestions_v2`, CLI and MCP change tests) and keep move and continuity checks of current behavior. Add decision tests for the freshness rule: stat match; a same-size edit inside the racy margin; a file replaced with the same time and a new identity; hash-equal stat refresh; missing, unreadable and over-bound files. Add read parity across CLI, Explorer and MCP through real transports | Owning crates |
| 7.5.6 | Documents: `service-change-retention.md` and `changes.md` marked retired with the date; README, CLI reference, help, release notes and known issues corrected; the ledger records the decision and the measured index size before and after on one study fixture | `docs/` |

**Remembered-evidence validation.** `airk_changes` also validates evidence an
agent saved earlier (`not_modified` for an identical citation). That is a
freshness question, not history. Proposal: fold it into the freshness function,
validating a saved path, range and hash against the live file, and drop the
separate operation. The alternative is to keep a small validation-only
operation. This is one of the 7.5.1 decisions.

**Order.** After Heron Part 1, which runs on the frozen 7717f061 build and is
unaffected. Before the 7.2 workspace gate and the 7.3 installer, so the
qualified candidate is the one without history. Ibis measures the whole
product, so it should run on this build too; if Ibis is wanted sooner, it runs
before 7.5 and the difference is recorded.

**Risks.** A modification time preserved by a copy or extraction tool, with
the same size, passes the fast path wrongly; the file identity and the racy
margin narrow this, and a hash check on every read is the fallback if a
fixture shows it matters. Hashing large files on every read costs time; the
existing bound applies, and a file over it is answered live or dropped, never
as fact from stale rows.

### 10.5 Order, and where the work stops

| Phase | Depends on | Paid | Stops for the user |
| --- | --- | --- | --- |
| 0 | Nothing | Gecko, up to $70 | Gate A |
| 1 | Nothing; runs beside phase 0 | None | Reports at gate B, does not wait |
| 2 | 0.1, 1, gate A | Heron part 1, up to $25 | No |
| 3 | 2 | Heron part 2, up to $20 | Gate C |
| 4 | 1, 2 | None | No |
| 5 | 1, 3, 4 | None | No |
| 6 | 2, 3 | Probes, under $5 | No |
| 7 | All | Ibis, up to $45 | Gate D |

- **Budget.** $15.65 of $200 is spent. The ceilings above sum to $165,
  leaving about $19 in reserve. They are estimates from Egret's prices
  for small tasks; the first sessions of Gecko measure a larger task, and
  the ceilings are restated from that before the series runs. If the
  restated total would pass $200, the work stops and the user is asked.
- **One deliverable in integration at a time,** closed with its review,
  checks and local commit before the next. Phase 1 beside phase 0 is the
  one planned overlap, since phase 0 is sessions and phase 1 is code.
- **One Cargo owner for the Windows target.** Mechanical moves are
  separate commits from behavior changes.

### 10.6 Risks, and what each would change

| Risk | Sign | Response |
| --- | --- | --- |
| Hooks do not run headless or in an untrusted folder | Probe 0.1 | Gecko delivers through the prompt prefix; the study prepares a trusted folder, as it did for guidance. The product is unaffected, since real use is interactive |
| A static code-to-test map is too inaccurate in some languages | Gate B | Ship those languages as "catalog alone", naming tests without a command; do not claim more |
| Recognizing tests from indexed text is too slow when an index opens | Phase 1 timings | Build the view lazily by project, then move it into the index under the contract decision of question 24 |
| Starting `airkctl` for every hook costs more than the limits | Phase 2 measurement | The folder list of choice 3; if still too slow, the limits are restated to the user, not hidden |
| The agent ignores the facts it is given | Gecko, Heron | The predicted behavior (fewer runs of everything) is measured apart from cost, so this shows early |
| Added context breaks the prompt cache and costs more than it saves | Probe 0.1, Gecko | Additions are placed where the client appends them; if the cache still breaks, additions are limited to session start and after edits |
| Removing the seven tools breaks a pinned test or generated file we did not list | Phase 4 | The pins found in the survey are changed together; a clean compile and Clippy find the rest |
| Codex or Copilot behaves differently from its documentation | Phase 6 probes | The client ships with its limits documented, or waits for 2.0 |

### 10.7 Not in 1.9, with the reason

These are accepted parts of the design that this plan places after the
1.9 candidate. **Withdrawn by the user on 29 November 2026:** none of them will be done in this plan. After Phase 7, `feat/bearing` is created from the completed `feat/arbiter-final` and the work continues under `docs/history/campaigns/bearing/`. The table is kept as the record.

| Item | Reason |
| --- | --- |
| The map carrying what earlier sessions found late (question 21) | It needs sessions with the product to exist first; the session record of phase 2 collects the counts, and the map part is added once there is data to judge it |
| Links from observed test runs (code-to-test evidence of the third kind) | The same |
| The code-to-test map stored in the index (question 24) | Waits for gate B and a recorded contract decision; the derived view serves 1.9 |
| Paid measurement on Codex, Copilot and other acting models (question 28) | The user placed it with 2.0 |
| Linux and macOS qualification | The standing assignment stops at the Windows results review |
| Context added before a tool or at prompt submission (question 5) | No use is proposed yet; the two events are observed only |

Withdrawn, not deferred: the policy value and runbooks (sections 7 and 9),
replacing the lexical index (section 8.2), and the Python prototype.

### 10.8 Needed before the work starts

1. **The user's go.** Acceptance of the design was not a go, and approval
   of this plan is not one either.
2. **The standing assignment updated.** `CLAUDE.md`, `AGENTS.md` and
   `docs/campaigns/agent-current-work.md` still name the Answer loop and FP16
   completion plan as the current assignment and reserve model-assisted
   work to OpenAI models. If this plan becomes the assignment, those
   lines need the user's wording, in both files identically.
3. **Consent for the public clones** of phase 1.8 and for sending the new
   task text of phase 0.2 from the named study repositories, as before.
4. **Any change to the choices of 10.3 or the deferrals of 10.7.**

## 11. Decisions: what is settled

The questions this section once listed are answered. The record:

| Earlier question | Outcome |
| --- | --- |
| The $200 ceiling and what it covers | Stands. $15.65 spent; section 10.5 allots the rest |
| Consent to send task text and source from the named repositories | Given for bookbuilder, munarium, askthefiles and ServiceWire. airk was dropped from the study |
| How the online research runs | Done; recorded in `agent-needs-sources.md` |
| Whether the policy value and runbook steps may proceed during the study | Withdrawn with sections 7 and 9 |
| Whether sessions load each repository's guidance | They did, in a trusted folder (session plan, section 11.4) |
| The questions of section 6.10 | All 28 answered and accepted, 28 November 2026 |
| Work outside retrieval | Hook adapters: yes, the sidecar rule was removed. Running tests: no. Watching sessions to learn from them: yes within the limits of question 21. A local scout model and sitting between the agent and its model: not proposed; the rule against unapproved agent orchestration stands |
| Whether the MCP tool set may change to two tools | Yes; the seven are dropped outright |
| Whether AIRK may answer verification questions | Yes; it is the first thing built |
| Lexical index | Kept |
| Read-only live reads | Accepted as live confirmation of locations (capability 7) |
| Tool descriptions from a runbook | Withdrawn with section 9 |
| How the session-start charge is counted | Both ways, cold and cached, in every report |

What remains open is listed in section 10.8.

## 12. Limits of this analysis

- Sections 6.8 and 6.9 are speculation. No part of them has been built or
  tested, and the evidence behind each is a different study, on different
  agents and tasks, mostly preprints.
- Measurements 2 to 4 in section 5.6 depend on judging what the agent
  "used". They will be approximate.
- Section 6.10 is an accepted design, not a result. Its account of the
  clients comes from their documentation (section 6.11); no hook has been
  run. The two tools' value is argued from sessions in which no tool was
  offered.
- The E2E comparison is four pairs, one session each. The arithmetic on the
  session-start charge is exact; its cause is inferred from token
  categories.
- The account of what agents need (section 4) rests on a few sessions and
  on reasoning. It is the hypothesis the study tests, not a finding.
- The capability table (section 6.2) was written from contracts, module
  lists and constants, not from tracing code paths. Section 10.2 corrects
  it from a survey by a read-only sub-agent, whose file and function names
  were not each opened again by the author.
- The lever effects in section 2 come from two repositories, twenty
  development tasks and one acting model. Many were measured on one task.
- The outside sources (section 5.5) are nearly all preprints. Four were
  read as abstracts only, and long pages were cut off, so some figures come
  from a reader's summary. None was reproduced.
- The transcript findings come from two repositories, twenty tasks and one
  model, and most of those sessions had no tests.
- No product code was changed. What ran is the study: its tools are in
  `scripts/arbiter-answer-eval/` and its sessions in the session plan.
- The spend ceilings of section 10.5 are estimates from the price of small
  tasks. The price of a larger task has not been measured.
- Section 10 has not been reviewed by anyone but its author.

## 13. Checklist

Added 28 November 2026 at the user's request. One line for each task of
this document, in order. A checked box means done and recorded; the
section or step named holds the detail. Update this list as work closes.

### Study (section 5)

- [x] Inventory of the experiment levers (section 2)
- [x] Transcript coding tools and the analysis of existing sessions (5.1)
- [x] Online research, with sources and five corrections recorded (5.3)
- [x] Study report (`agent-needs-study.md`)
- [x] Session harness: task files, proofs, grading, series runner
- [x] Headless guidance probe and trusted-folder check
- [x] Task set for four repositories, each task proven (28 tasks)
- [x] Series Egret: 56 sessions, $11.81 (5.7)
- [x] Series Firefly: 20 sessions with concise test output, $3.77 (5.7)

### Design (section 6)

- [x] Design review against the evidence (6.1 to 6.9)
- [x] Hook documentation compared for the three clients (6.11)
- [x] Design proposed: hooks, session map, two tools (6.10)
- [x] Eight capabilities accepted with the user's three modifications
- [x] Sidecar rule removed from `CLAUDE.md` and `AGENTS.md`
- [x] Session retention decided
- [x] All 28 questions answered and accepted
- [x] Time limits and the map-size rule set
- [x] Implementation plan rewritten for the accepted design (section 10)
- [x] The user's review of section 10, with its choices (10.3) and deferrals (10.7)
- [x] The user's go
- [x] Standing assignment updated in `CLAUDE.md`, `AGENTS.md` and `docs/campaigns/agent-current-work.md`

### Phase 0: prove the idea by hand, and probe delivery

- [x] 0.1 Delivery probe on Claude Code
- [x] 0.2 Sixteen harder tasks with proven hidden checks
- [x] 0.3 Hand-written maps and covering-test facts for the study repositories
- [x] 0.4 Series Gecko, three arms (144 sessions ran; section 5.8 gives the missing grades and the $63.97 spend)
- [x] Gate A decision, 28 November 2026. After the Gecko report, the user authorized Heron with Sonnet on a matched subset and requested its results before Ibis.

### Phase 1: the test facts, for every language

- [x] Contract decisions recorded: `airk.agent.tests/1`, catalog schema
- [x] 1.1 Catalog types and data file
- [x] 1.2 Conformance test over the language registry
- [x] 1.3 Test recognition and file roles
- [x] 1.4 Code-to-test map as a derived view
- [x] 1.5 Test commands, the repository's own way first
- [x] 1.6 `covering_tests` native operation, reachable from the CLI
- [x] 1.7 Accuracy by running, on the four study repositories
- [x] 1.8 Verification by reading, one public repository for each language family
- [x] Gate B: accuracy and verification table reported

### Phase 2: hooks on Claude Code

- [x] Contract decisions recorded: `airk.agent.hook/1`, supplied-facts state file, owned hook entries
- [x] 2.1 Folder-to-index lookup, worktrees included
- [x] 2.2 Session record with retention and caps
- [x] 2.3 One hook operation over the six events, with budgets and no repeats
- [x] 2.4 Control method and `airkctl hook`, Claude Code translation, fail open
- [x] 2.5 Covering tests and command after an edit, confirmed live
- [x] 2.6 `airkctl agents connect`, `disconnect` and `status` handle hook entries; silent-folder list
- [x] 2.7 `airkctl` lists and clears sessions
- [x] The 50-millisecond "not indexed" answer measured on the native build
- [x] Series Heron, part 1: 22 matched pairs, all passed (section 5.12)

### Phase 3: the session map

- [x] 3.1 Map generator with the size rule (28 November 2026; contract A8;
  `airk-kernel/tests/session_map.rs`: planted instruction text stays out,
  same bytes from a fresh kernel, budget held on the fixture; the size
  rule's four classes checked as values, not on indexes of each size)
- [x] 3.2 Held by publication token (at most 32 maps). Generated on the
  first request for a publication rather than as the publication
  commits, so no hook into the commit path was needed; the first hook of
  a new publication pays the generation
- [x] 3.3 Session start, sub-agent start by type and `compact`
  (`airk-cli/tests/agent_hooks.rs`, 11 passed through a reviewed service)
- [x] 3.4 The map shown in the CLI and Explorer (`airkctl map`; Explorer in 5.2)
- [x] Series Heron, part 2 (all 22 matched pairs graded; see [completed results](#completed-part-2-results))
- [ ] Gate C: Heron reviewed by the user

### Phase 4: the two tools

- [x] Contract decisions recorded: `airk.agent.find/1`, `airk.agent.related/1`, the `MCP_TOOLS` change (decisions A9 to A13 in `airk-core/src/agent_assist/CONTRACT.md`)
- [x] 4.1 `find_code`
- [x] 4.2 `related_code`, for a change and for a trace
- [x] 4.3 Optional reranking when the model is resident (through the canonical Focus path; not exercised with a resident model)
- [x] 4.4 Related locations after a search or a read
- [x] 4.5 The seven tools leave MCP; pins and generated outputs regenerated; MCP server instructions rewritten for the two tools; no product code installs a skill. The study-only `crates/airkctl/skills/airk-tools/SKILL.md` still names the seven tools and is left for the harness owner, since Gecko checks its digest
- [ ] 4.6 Surface tokens measured, cold and cached. **Hook additions measured 29 November 2026** (`hook_probe.py measure`, Claude Code headless, Sonnet 5.5, one replicate, $0.05): the exact 1,318-byte session map from an Ibis whole-product session adds **659 input tokens**, written to the one-hour cache in every new session, cold or warm; a 329-byte related-code addition after a Read adds **170 tokens** each time it is delivered, written at the next request. Totals are treatment minus control across all input counters; the cold map row moves tokens between read and write because the control warmed the shared prefix. Not measured: the three tool definitions (they need the MCP connection, moved to Bearing) and client request bodies. Private receipt `study/probes/surface-tokens-r1/*/measurement.json`

### Phase 5: the same facts for people

- [x] 5.1 CLI commands and reference (28 November 2026: `airkctl tests`, `find`, `related`, `map`; `agents sessions` from Phase 2; reference regenerated; checked through a reviewed service in `airk-cli/tests/agent_hooks.rs`)
- [x] 5.2 Explorer and Workbench views (28 November 2026: Code › Outline "What AIRK gives agents" with covering tests, related code and the map, per-row Tests and Related; Management › Agents tracked sessions, read only; Workbench "Agent facts…"; tested on recorded replies, not a live service; `find_code` has no Explorer view)
- [x] 5.3 Help as small documents, served by `airk_help` (question 29, approved; 28 November 2026: 106 documents in `airk-mcp/src/help/docs.md`, `question=` ranking, `airk_help` the third MCP tool; Explorer guides relinked to the documents)

### Phase 6: Codex and Copilot

- [x] 6.1 Delivery probe on each client (section 5.10)
- [x] 6.2 Adapter translations (recorded inputs and Windows service journey passed)
- [x] 6.3 User-level installation, repair and removal on supported paths (real CLI processes for three clients). Existing ordinary profiles that fail D8 require the manual procedure in section 5.10.
- [x] 6.4 Known limits documented in the README and known issues (section 5.10)

### Phase 7: qualify the 1.9 candidate

- [x] 7.1 Series Ibis, hooks only, 29 November 2026 (section 5.12): 10 pairs, $8.36
- [x] 7.2 Passed under the user's local-candidate rule, 29 November 2026: the full Windows run passed 5,553 of 5,866 tests run (94.7 percent); every one of the 313 failures is listed by cause in [known issues](knownissues.md#windows-workspace-tests-for-the-phase-7-candidate-gate-72). The run predates 7.5; workspace Clippy passed on the merged tree. No full rerun was made
- [x] 7.3 Withdrawn by the user, 29 November 2026: no installer. Documentation and version consistency checked at 1.8.209
- [x] 7.4 Results recorded in section 5.12 and the ledger
- [x] 7.5 Retained change history retired (merge `61c4904a`, 29 November 2026): store format 2 without the `changes` table, no `changes` operation, `airk_changes` tool, CLI command or change views, `related_code` without `since`; freshness is the existing SHA-256 live check. Workspace Clippy (all features, `-D warnings`) passed on the merged tree in 2 min 39 s. Scoped tests: every failure seen was already failing in the 29 November full run except a UI pilot fixture the regeneration had emptied, restored in `dae96048`. Kept, for `feat/bearing`: the old journal store's recent-changes component, still read by its integrity audit and registry rows (retire with the old store), and the trained Workbench intent class `changes`, which now maps to no supported operation. Index size before and after was not measured.
- [x] Gate D: Windows results reviewed by the user, 29 November 2026: "Phase 7 complete". Work continues on `feat/bearing` (section 10.7)

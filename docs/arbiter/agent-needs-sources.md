# What others have measured about coding agents: sources

Part C of [the study](agent-needs-study.md), for
[the back-to-Rust plan](back-to-rust.md#53-part-c-online-research).

**State on 28 November 2026: second pass.** The sources below were fetched
and read by delegated readers, and this page was corrected from their
reports. How much of each source was read is stated in its row:

- *full* means the full text was fetched, though long pages were cut off
  and some figures came from a reader's summary of the remainder;
- *abstract* means only the abstract page was read.

Nearly all are arXiv preprints. None of these figures has been checked by
re-running anything. The first pass, taken from search summaries, had five
errors, listed at the end.

## 1. Where agents spend tokens and turns

| Finding | Source | Read |
| --- | --- | --- |
| OpenHands with Sonnet 4.5 on SWE-bench Verified: Setup 10.0%, Explore 30.4%, Fix 33.5%, Validate 16.6%, Closeout 9.5% of tokens. Input tokens dominate, and cache reads are the largest category in every phase. Repeated file views and edits predict high cost. Accuracy peaks at intermediate cost. Runs of the same task can differ by up to 30 times in tokens; on average the dearest run is about twice the cheapest. | [How Do AI Agents Spend Your Money?](https://arxiv.org/abs/2604.22750) | full |
| Mini-SWE-Agent with Sonnet 4.5 on SWE-bench Verified: read operations (`cat`, `grep`, `head`) 76.1% of tokens, execute 12.1%, edit 11.8%. Pruning read output cut tokens 23.1% (0.911M to 0.701M) with success 70.6% to 72.0%. The paper's introduction says 39%; its table says 23.1%. | [SWE-Pruner](https://arxiv.org/abs/2601.16746) | full |
| "Many high-token runs appear to spend budget on repeated exploration, noisy search, or ineffective repair loops." An observation from a cost plot; not measured. | [BeyondSWE](https://arxiv.org/abs/2603.03194) | full |

Against our transcripts:

- Our sessions put 73 to 94 percent of cost before the first edit without
  tests and 51 percent with tests. The published phase split gives
  exploration 30 percent. The 76 percent for read operations is closer to
  ours, since reading continues through fixing. The measures differ and
  should not be forced to agree.
- The run-to-run spread they report matches our finding that the same task
  cost $0.55 and $0.17 on consecutive days. Large variance between
  identical runs is normal, which strengthens the case for same-time
  controls and repeats.

## 2. Why agents fail

| Finding | Source | Read |
| --- | --- | --- |
| Failed runs still matched the right files in 72 to 81% of cases on SWE-bench Lite, and 59 to 67% on Verified. Failed runs are longer than successful ones for all three agents. | [Understanding Code Agent Behaviour](https://arxiv.org/abs/2511.00197) | full |
| For capable models, 60 to 69% of failures "reach and edit the correct functions yet still produce incorrect patches". The dominant failure "is not localization". Agents open 8 to 12 times more files and 17 to 25 times more functions than needed. | [Coherence Collapse (TRAJEVAL)](https://arxiv.org/abs/2603.24631) | full |
| 9,374 trajectories, 19 agents, 500 tasks. Within a task, resolved runs are slightly longer than failed ones (44.0 against 39.6 steps). Across agents, delaying the first edit correlates with resolution (rho +0.68), and so does the share of effort spent validating (rho +0.50). | [Beyond Resolution Rates](https://arxiv.org/abs/2604.02547) | full |
| A pipeline tool's failures are mostly localization (51.3% of its failed issues). Agent tools fail later: about half their failed issues contain iteration and validation errors. Causes overall: flawed reasoning about 65%, missing knowledge about 25%, environment about 10%. | [An Empirical Study on Failures in Automated Issue Solving](https://arxiv.org/abs/2509.13941) | full |
| A weak model fails at file localization in about half of its unresolved runs. Stronger models fail at localization in about 16% and at implementation in 60 to 65%. One strong model did as well with a shell only (69.4% at $1.11) as with the full tool set (65.8% at $2.33); another did far worse with a shell only (45.4% against 68.6%). | [An Empirical Study of Harness Design for Coding Agents](https://arxiv.org/abs/2609.20804) | full |

What this means for AIRK:

- For a strong model, finding the code is not the main failure. This
  agrees with our own result that a perfect retrieval reply saved 6 to 9
  percent.
- Agents read far more than they need. That is cost, and it is the saving
  available to a tool that narrows reading.
- **A caution.** More context gathering before the first edit goes with
  more success. A tool that shortens discovery must not shorten
  understanding. Correctness has to stay the guard in every experiment.
- About a quarter of failures are put down to missing knowledge. That is
  the share outside information can address at all.

## 3. Which context helps

| Finding | Source | Read |
| --- | --- | --- |
| A dependency-graph MCP server for Claude Code (Sonnet 4.5), 30 tasks on one application. Share of required files reached: hidden-dependency tasks 76.2% unaided, 78.2% with BM25, 99.4% with the graph. Semantic tasks 90.0%, 100.0%, 88.9%. Structural tasks 79.7%, 85.1%, 76.4%. **The agent called the graph tool in only 42% of trials, despite a prompt instruction**; it reached 99.5% of required files when it did and 80.2% when it did not. On structural tasks it never called it. One author, one repository. | [The Navigation Paradox](https://arxiv.org/html/2602.20048v1) | full |
| A deterministic build and test map (components, runners, tests, packages) of about 5,200 tokens given to Claude Code, Cursor and Codex on 8 repositories: accuracy +12.2% relative, completion time -53.9%. Larger gains on multi-language repositories. Seven of the eight repositories are synthetic. | [Repository Intelligence Graph](https://arxiv.org/html/2601.10112v1) | full |
| Defines relevance for agents as "what an agent needs next" and names four kinds: direct, structural-indirect, workflow-conventional and causal-indirect. Logged agent trajectories never touch a reference file in 27 to 35% of samples. The best embedding reaches recall of about 0.70 in the first 20 results. | [Agent Retrieval Bench](https://arxiv.org/abs/2607.24882) | full |
| Starts from lexical matches and expands along a code graph inside the agent's own search loop, with no separate graph tool. File-level accuracy in the first five +11.8 to +13.9 points on a localization benchmark. | [LARGER](https://arxiv.org/abs/2605.16352) | abstract |
| A code graph added to four systems raised SWE-bench Lite resolution by about 2 points each (for example 27.33 to 29.67). Cost rose slightly. | [RepoGraph](https://arxiv.org/html/2410.14684v2) | full |

What this means for AIRK:

- Structure helps where dependencies are hidden and does not help plain
  lookup. That matches the plan's direction.
- **A separate tool is often not called.** The graph study saw the same
  thing we did: 42 percent use with an instruction, zero on one task
  group. Its mean benefit was limited by adoption, not by the tool's
  quality. LARGER's answer is to put the structural evidence into the
  search the agent already runs. For AIRK this argues for enriching what
  search and definition replies return over adding a tool the agent must
  choose.
- A small, fixed map of how a repository builds and tests cut time by
  half in one study. This is cheap to try by hand in the paid sessions.

## 4. Verification

| Finding | Source | Read |
| --- | --- | --- |
| A code-to-test dependency map, delivered as a static text file the agent queries, cut test regressions from 6.08% to 1.82% on a small open model. **Adding test-driven instructions without that map raised regressions to 9.94%, worse than doing nothing.** In another setup resolution rose from 24% to 32%. | [TDAD](https://arxiv.org/abs/2603.17973) | abstract |
| Minimizing the regression suite to a small relevant subset raised resolution by 8.0 to 12.9% relative across three agents, at $0.02 to $0.05 an instance. | [Can Old Tests Do New Tricks?](https://arxiv.org/abs/2510.18270) | abstract |
| Prompting a model to write and run a failing test moved neither resolution nor regression rate. Running the benchmark's target tests cut accepted patches with a silent regression from 18.8% to 4.8%. A workshop poster. | [Silent Regressions](https://neurips.cc/virtual/2026/171452) | abstract |

What this means for AIRK: information about which tests matter helps;
instructions to test do not. "Surfacing contextual information
outperforms prescribing procedural workflows" is TDAD's conclusion, and it
matches our Badger result, where a skill that told the agent to use Gather
lowered correctness. A code-to-test map is something an index could
produce.

## 5. The cost of offering tools

| Finding | Source | Read |
| --- | --- | --- |
| Bloated tool sets and ambiguous choices are called "one of the most common failure modes". Advice: a minimal set. No threshold or measurement given. | [Effective context engineering for AI agents](https://www.anthropic.com/engineering/effective-context-engineering-for-ai-agents) | full |
| Claude Code has about 20 tools and a high bar for adding one, because each is another option the model must weigh. Qualitative. | [Seeing like an agent](https://www.claude.com/blog/seeing-like-an-agent) | full |
| A five-server setup uses about 55,000 tokens of definitions; loading definitions on demand cuts that by more than 85%; accuracy degrades past 30 to 50 tools. All attributed to Anthropic documents that were not read; the post measured nothing itself. | [WorkOS](https://workos.com/blog/mcp-server-token-cost) | full |

No controlled study of tool count against selection accuracy was found.
Our own figure, about 12,900 tokens for seven tools and a skill, remains
the best evidence we have for AIRK's fixed charge. The harness study in
section 2 adds that a strong model can do as well with fewer tools at half
the cost.

## 6. What the makers of agents advise

From Anthropic's three posts, read in full:

- **Search.** Claude Code replaced a pre-built retrieval index with a grep
  tool so the model builds its own context. The stated reasons are stale
  indexes and letting the agent explore. The stated cost is that exploring
  at run time is slower and can waste context on dead ends.
- **Just-in-time context.** Agents should hold identifiers (paths, queries,
  links) and load content with tools when needed, with a small amount
  loaded up front. A hybrid is recommended.
- **Tool responses.** Return high-signal content; offer a concise and a
  detailed form (their example: 72 tokens against 206); paginate, filter
  and truncate with defaults; say how to get more when truncating.
- **Tool design.** Few tools aimed at whole workflows; consolidate
  multi-step calls into one; clear parameter names; actionable errors.
  Descriptions are called one of the most effective levers.
- **Evaluation.** Many realistic multi-call tasks with verifiers; track
  time, tool calls, tokens and errors; read the transcripts.

These are a vendor's views with little measurement behind them. They bear
on AIRK directly, because the agent AIRK serves was built by people who
chose live search over an index.

## 7. What the sources change in the plan

1. **Finding code is not the bottleneck for a strong agent; over-reading
   is the cost, and wrong changes are the failure.** AIRK's value has to
   come from narrowing what is read and from supporting verification.
2. **Adoption is a first-order problem, seen by others too.** Evidence
   placed inside replies the agent already asks for is more likely to be
   used than a tool it must choose.
3. **Information beats instruction.** Give the agent the test map, the
   dependency, the role of a file. Do not tell it how to work.
4. **Do not cut understanding.** Time before the first edit goes with
   success. Measure correctness in every comparison.
5. **Expect large variance.** Identical runs differ by a factor of two on
   average. Repeats and same-time controls are required.
6. **Candidates for the hand-supplied-fact sessions,** each with outside
   support: the hidden dependencies of the code being changed; the tests
   that cover it; a short build-and-test map of the repository.

## Corrections to the first pass

1. The first pass said recall predicts success and precision does not
   (TRAJEVAL). The paper does not say this. Its title is "Coherence
   Collapse", and its finding is that most failures of capable models come
   after reaching the right code.
2. The 72 to 81 percent of failed runs that found the right files holds on
   SWE-bench Lite. On Verified it is 59 to 67 percent.
3. The first pass gave point gains and a 23 percent cost cut for test
   minimization. The abstract gives relative gains of 8.0 to 12.9 percent
   and no cost reduction for the agent.
4. The dependency-graph gain is 23.2 points in the paper's results and
   "about 20" in its summary; the tool was called in fewer than half the
   trials.
5. RepoGraph's gains are about 2 points absolute, with cost slightly up.

## Still to do

- Read the full text of the three verification papers and LARGER.
- Find primary Anthropic documentation for the tool-count and token
  figures that WorkOS attributes to it.
- Look for measurements of parallel tool calls and of what shortens
  exploration without lowering correctness.
- Look for reports from code-search products for agents, as vendor claims.

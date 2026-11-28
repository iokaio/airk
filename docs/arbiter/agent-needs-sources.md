# What others have measured about coding agents: sources

Part C of [the study](agent-needs-study.md), for
[the back-to-Rust plan](back-to-rust.md#53-part-c-online-research).

**State on 28 November 2026: first pass.** Six web searches. Every figure
below comes from search summaries of the sources. **No primary source has
been opened and read yet**, so each figure is a lead to verify, not an
established fact. The second pass reads the primary sources and corrects
this page.

Evidence marks: *study* (a paper reporting measurements), *vendor* (a
maker's own report), *practitioner* (a blog post or single-author
measurement).

## 1. Where agents spend tokens and turns

| Claim as summarized | Source | Mark |
| --- | --- | --- |
| On SWE-bench trajectories split into five phases, about 30% of tokens go to exploration, 34% to fixing and 17% to validation. Input tokens, mostly cache reads, dominate every phase. Excess spending tracks unproductive exploration. | [How Do AI Agents Spend Your Money?](https://arxiv.org/pdf/2604.22750) | study |
| With Mini-SWE-Agent on SWE-bench Verified, read operations account for 76.1% of token use. | [SWE-Pruner](https://arxiv.org/pdf/2601.16746) | study |
| Many high-token runs spend budget on repeated exploration, noisy search or repair loops. | [BeyondSWE](https://arxiv.org/pdf/2603.03194) | study |

Against our transcripts: our no-test sessions put 73 to 94 percent of cost
before the first edit, and four sessions with tests put 51 percent there.
The published split is lower on exploration and higher on fixing. Their
tasks are bug fixes with tests; ours had no tests in most sessions.

## 2. Why agents fail

| Claim as summarized | Source | Mark |
| --- | --- | --- |
| Most failed runs still located the right files (72 to 81%); success depended on making the right change. | [Understanding Code Agent Behaviour](https://arxiv.org/abs/2511.00197) | study |
| Pipeline tools fail early, usually at localization; agent tools more often loop during repair. | [An Empirical Study on Failures in Automated Issue Solving](https://arxiv.org/html/2509.13941v1) | study |
| For a weaker model more than half of unresolved runs fail at file localization; stronger models reach the file and fail later. | [An Empirical Study of Harness Design for Coding Agents](https://arxiv.org/pdf/2609.20804) | study |
| Splitting trajectories into search, read and edit across 16,758 runs, recall predicts success and precision does not. | [TRAJEVAL](https://arxiv.org/pdf/2603.24631) | study |
| 9,374 trajectories from 19 agents on 500 tasks, on why and how failure unfolds. | [arXiv 2604.02547](https://arxiv.org/pdf/2604.02547) | study |

Implication to check: for a strong model, finding the file is rarely the
failure. That fits our result that a perfect retrieval reply saved little.
Failures sit in the change and its verification.

## 3. Which context helps

| Claim as summarized | Source | Mark |
| --- | --- | --- |
| A dependency-graph server for Claude Code gave about 20 points on hidden-dependency tasks and no benefit on semantic tasks. | [The Navigation Paradox](https://arxiv.org/html/2602.20048v1) | study |
| Agents lack an architecture and test-derived description on entering a repository; a deterministic build and test map is proposed. | [Repository Intelligence Graph](https://arxiv.org/html/2601.10112v1) | study |
| Relevance for agent retrieval should be defined by what the agent needs next, not by query-to-file similarity. | [Agent Retrieval Bench](https://huggingface.co/papers/2607.24882.md) | study |
| Agent search stays mostly lexical; graph evidence is best delivered through the existing search channel. | [LARGER](https://arxiv.org/pdf/2605.16352) | study |
| A code graph added to SWE agents improved results. | [RepoGraph](https://arxiv.org/html/2410.14684v2) | study |

Implication to check: structure (dependencies, build and test layout) is
where outside help has shown measured gains; plain semantic lookup has
not. This matches the direction in the plan's section 4.

## 4. Verification

| Claim as summarized | Source | Mark |
| --- | --- | --- |
| Replacing default regression tests with a minimized relevant set raised resolution by 2.4 to 4.1 points and cut one agent's cost about 23%, partly through earlier feedback. | [Can Old Tests Do New Tricks?](https://arxiv.org/pdf/2510.18270) | study |
| A code-to-test dependency map cut test-level regressions from 6.08% to 1.82%. | [TDAD](https://arxiv.org/pdf/2603.17973) | study |
| Agents often break previously passing tests; asking a model to write and run a failing test did not change outcomes, so execution must be built into the process. | [Silent Regressions](https://neurips.cc/virtual/2026/171452) | study |

Implication to check: telling the agent which tests cover the code it is
changing has measured effects on both correctness and cost. AIRK does not
do this today.

## 5. The cost of offering tools

| Claim as summarized | Source | Mark |
| --- | --- | --- |
| Tool definitions are paid for at session start and carried every turn; measured overheads range from tens of tokens for one tool to tens of thousands for several servers. | [WorkOS](https://workos.com/blog/mcp-server-token-cost), [The New Stack](https://thenewstack.io/how-to-reduce-mcp-token-bloat/) and several single-author posts | practitioner |
| Across 856 tools on 103 servers, fully augmented descriptions added 67% more steps for a 5.85 point accuracy gain. Cited second-hand; the original was not located. | secondary citation | unverified |
| Loading tool definitions on demand cuts the fixed cost sharply. | several posts | practitioner |

No controlled study of tool count against selection accuracy was found.
Our own measurement (about 12,900 extra tokens for seven tools and a
skill) is as solid as anything found here.

## 6. What makers advise

| Source | Mark | Note |
| --- | --- | --- |
| [Writing effective tools for agents](https://anthropic.com/engineering/writing-tools-for-agents) | vendor | Summaries mention few high-impact tools, token-efficient responses, letting the agent choose how much is returned, and improving tools from evaluation transcripts. To be read in full. |
| [Seeing like an agent: how we design tools in Claude Code](https://www.claude.com/blog/seeing-like-an-agent) | vendor | A high bar for adding tools. To be read in full. |
| [Building effective agents](https://anthropic.com/engineering/building-effective-agents) | vendor | To be read in full. |

## Second pass, to do

1. Open and read each study above; correct every figure and note the
   models, tasks and whether tests were available.
2. Find the original of the 856-tool description study.
3. Look for evidence on parallel tool calls and on what shortens
   exploration.
4. Look for reports from code-search products for agents on measured
   benefit, and treat them as vendor claims.
5. Record anything that contradicts our transcripts.

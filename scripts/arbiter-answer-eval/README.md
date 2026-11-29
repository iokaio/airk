# Answer evaluation harness

Evaluation tooling, never product. It runs the agent sessions, coverage,
judging and grading of the Answer evaluation, as set out in
[`docs/arbiter/final-plan-fp16.md`](../../docs/arbiter/final-plan-fp16.md)
(sections 3.3 to 3.6, 4 and 5.2). Reports go in
[`docs/arbiter/answer-evaluation/`](../../docs/arbiter/answer-evaluation/README.md).

**The repository pair.** Since 22 November 2026 (user direction) the
evaluation runs on **munarium** and **bookbuilder**, so the indexes under test
hold nothing about the experiment:

- No lifetime of the loop series holds an airk index. `leak_check.py` and
  `fixture.py leak-probe` fail when one exists.
- `common.REPOS` is the default pair, `("munarium", "bookbuilder")`, and every
  default that names repositories uses it (`run_pass.py`, `run_plan.py`,
  `make_loop_spec.py`, `gate.py`, `replay.py`, `settled.py`, `depth.py`,
  `probe_tools.py`, `search_replay.py`).
- `common.KNOWN_REPOS` also holds `airk`, so the one-turn history of 21 and 22
  November 2026 and the tools that read it still load (`mcp_wrapper.py --repo`,
  `make_cs_spec.py --repo`, `common.load_scenario`).
- The bookbuilder scenarios are served by the `bookbuilder-v2` index through
  the fixture root's `index-aliases.json`; `common.LOOP_INDEXES` names the two
  indexes a loop lifetime holds, in the launcher's order (`bookbuilder-v2`
  first, because it has denies; see [FIXTURE.md](FIXTURE.md)).
- Both repositories are private in reports: locations and note ids only, with
  judges' reasons withheld entirely, verdicts per note id kept
  (`gate_report.PRIVATE_REPOS`; a reason with its quotes removed still
  paraphrased the project, 23 November 2026).

The private evaluation service, its indexes and `handle.json` belong to
`fixture.py` ([FIXTURE.md](FIXTURE.md)). The harness only reads a handle. It
never starts or stops a fixture.

Python 3.13, standard library only. Run every script as
`python -I -B scripts/arbiter-answer-eval/<script>.py`, as the verified human.

## Components

| File | Purpose |
| --- | --- |
| `mcp_wrapper.py` | MCP stdio server for one session. It offers the path's tools only, injects the index id, enforces the first-call rule and the 12-turn cap, and logs every call |
| `run_session.py` | One headless agent session (Claude Code; default `claude-haiku-5-5`, `--effort medium`) in a fresh empty folder, with the wrapper as its only MCP server, followed by the audit |
| `coverage.py` | The formats.md coverage rule over a turn log: notes covered per turn, first-call yield, the turn at which every essential note is covered, bytes and tool time |
| `judge.py` | A blind judging packet per result, and a headless judge (default `claude-sonnet-5-5`, `--effort medium`, no tools) returning JSON. It supports two independent judges (`j1`, `j2`) |
| `grade.py` | Rubric A grades, the case table, the substantial-win and configuration rules, headroom and the per-step model comparisons. Writes `results.csv` and `summary.json` |
| `replay.py` | Re-runs recorded first (or all) Answer calls, or a path's canonical first call, against a live handle. Gives coverage and the evidence digest used for session reuse |
| `run_pass.py` | Runs a pass: sessions with bounded parallelism (default 4), reuse by digest, coverage, judging and grading. It can resume |
| `evidence.py` | Locations and evidence text in tool results, the coverage rule, the evidence digest and the citation audit |
| `common.py` | Handles (readiness, enabled stages), the tools catalog, one CLI process per tool call, scenarios and Claude Code process helpers |
| `tool_names.py` | The one mapping between native (`airk_search`), operation (`search`, the pre-1.9 public name) and 1.9 public (`search_passages`) tool names, read from the Rust-emitted `fixtures/split/catalog/public_tool_names.json`. The harness calls tools by native name, which every image accepts; `public(name, names="legacy")` gives an older image's public names |
| `pass_digests.py` | Computes a pass's canonical first-call digests for named results while their stage configuration is live, and prints which results agree |
| `cuda_pair.py` | Inputs of a CUDA pair lifetime (up to Compact, Large and Focus) (`gpu_fixture.py --model pair`): copied, authenticated asset directories (the fixture refuses hard links) and the pinned roster, review pins and profile rows. See [GPU_FIXTURE.md](GPU_FIXTURE.md) |
| `lg_lifetimes.py` | The LG `--lifetimes` file: one fixture root, pinned pair and measured memory per arm C, L and F (side by side). With `--base` it checks that the base lifetime closed cleanly, is restartable and holds exactly the pair's indexes. See [GPU_FIXTURE.md](GPU_FIXTURE.md) |
| `lg_bases.py` | Watches, probes and summarizes the CPU base lifetimes of the LG arms (one fixture root per arm): `wait` on the lifetimes' own handles, `probe` (settled guard, index counts, leak check, credential probes, the launcher's leak probe) and `summary`. It starts and stops nothing |
| `pass_report.py` | Per-session and per-path figures of a graded pass (turns, bytes, tool and wall time, grades, agent and judge cost) for reports and cost projections |
| `settled.py` | The settled-index guard: semantic readiness `ready`, served mode `hybrid`, no index or vectors job queued or running, and the publication token at start and end (read-only) |
| `leak_check.py` | The leak check of a lifetime, the same for every repository: each scenario's `leak_probe` phrase searched on its own repository's index, every indexed path listed, both checked against that index's exclusion list (empty for munarium, and recorded as such), the credential-like names, and no airk index in the handle, the state files or the service's catalog |
| `credential_probe.py` | Lists every indexed path of one index and names the credential-like ones (`.env*`, `*secret*`, `appsettings*.json`, `*.pfx`, `set-*-key.ps1`, `aikeys.json`), opening no file |
| `prompts_freeze.py` | Writes and verifies `R/design/prompts-freeze.json`: the SHA-256 and text of every agent prompt, the judge prompt and its schema, the default models and efforts, and the hashes of the runtime harness files |
| `depth.py` | The no-agent depth measurement (plan E4). For each essential note it gives the rank at which an `airk_search` of the instruction (limit 100, the tool's maximum; no paging) first covers it |
| `rescore.py` | Re-scores a graded pass under another coverage rule. It writes `coverage-rule<N>.json`, `results-rule<N>.csv` and `summary-rule<N>.json`, and leaves the original results alone |
| `rejudge.py` | Re-judges a pass's identical packets with another judge model and effort, then compares grades, per-fact verdicts and Rubric B with the original verdicts |
| `probe_tools.py` | One real call per tool through the wrapper against a live handle, with the spans `evidence.py` finds in each result |
| `mock_cli.py`, `synthetic.py` | A stand-in CLI serving canned synthetic results, and the invented fixture (the "lantern" repository) used by the tests and the smoke run |
| `loop_reply.py` | Answer /3 (the loop) replies: decisions keyed by stage, part, sub-need and round, sub-needs and their coverage, records, tickets, the reply summary, and the gate arms' identity check |
| `gate.py` | The LG gate tests (plan 12.7): first-reply replays per arm (tests 1 and 2), decision agreement, judged outcomes between two arms (test 3), concurrency and performance (test 4), and the FP32 against FP16 precision check with its escalation rule |
| `gate_report.py` | The gate report for the user's personal review: bars and recommendations, agreement, evidence, outcomes, a per-scenario side by side, precision, performance and receipts |
| `make_loop_spec.py` | The LG series spec and run plan (arms F, C, L and the precision arms), the L7 baseline spec and plan, `l7_plan_template.json`, and shakedown specs for the four switch combinations (arms N, F, A, C; L for LG history) |
| `smoke_summary.py` | One summary row per Answer of `gate.py smoke` receipts (decision sources, Focus and card calls, records and failures, degradations, model work) |
| `lifetime_probe.py` | Read-only probes of a ready lifetime: `airk_help` for a topic, `arbiter status-legacy` and `arbiter status`, and `airk_status` for every index |

### Interrupted Heron Part 2 billing

The disk monitor stopped `servicewire-T1.default-map.r1` before a terminal
billing result. Its actual cost is unknown. The fresh phase budget carries the
original actor's full $1 admission cap separately from settled charges. It
keeps the original $20 ceiling.

To issue the private marker, use the checked human shell and run
`python -B scripts/arbiter-answer-eval/heron_interrupted_billing.py --series <closed-original-series> --issue`.
The command verifies the exact partial stream, original budget and disk-stop
receipt and prints the marker digest. Pin that digest in the signed campaign
ledger. Pass it to `run_heron_pair.ps1 -InterruptedMarkerSha256 <digest>`
alongside the original `-FrozenPredecessor`. The fresh budget scope records the
reservation under `interrupted_reservations`. A later billing result requires
reconciliation before further admission.

The later `munarium-G4.small-map.r2` provider refusal has a settled $0.21175
receipt and no grade. Its terminal stream records a monthly spend refusal and
a weekly allowance reset at 14:00 UTC on 29 November. The reset timestamp is
historical evidence. The signed-in provider usage view shows current allowance.

After allowance returns, use a fresh series with both closed predecessors
(`Heron-part2-r4-product` and `Heron-part2-r4-product-b`) and the original
disk-reservation pin. The budget records the reason for the refusal separately
from its settled charge. The harness revalidates previously completed rows in
their original folders and admits the outstanding G4 repeat with the same task,
model, ordered arms and phase ceiling.

## Paths and tools

| Path (`--path`) | Tools offered, in order | First call |
| --- | --- | --- |
| `answer`, `noModel`, `focus`, `compact`, `large` | `airk_answer`, `airk_read_file`, `airk_context`, `airk_references`, `airk_symbols`, `airk_outline` | `airk_answer`, `question` = the instruction |
| `search` | `airk_search` and the same five reads | `airk_search`, `query` = the instruction |
| `parse` | `airk_parse` | `airk_parse`, `text` = the instruction |

The Answer configurations differ in the service configuration, not in their
tools.

- **Schemas.** These come from `tools-catalog.json` (the CLI's
  `tools list --json`). A 1.9 image lists the renamed public names
  (`gather_context`, `search_passages` and the rest); `common.load_catalog`
  keys every listing by native name through `tool_names`, so pre-1.9 and 1.9
  catalogs load alike. The wrapper removes `index` and `project` from every
  schema. It also removes `schema` and `budget` from `airk_answer`, and
  `schema` from `airk_parse`.
- **`airk_answer`.** The wrapper always sets `schema` and `budget`. Since the
  loop (plan section 12) the schema is `airk.arbiter.context.request/3` and
  the budget is the contract's whole default /3 budget. The harness does not
  hold that budget: `common.ANSWER_BUDGET_DEFAULT` is read at import from the
  Rust-emitted cases file, `fixtures/split/arbiter/answer_loop_cases.json`
  (`default_budget`), in the tree the harness runs from. At `69033135` it is
  300 s, 262,144 bytes, 4 parts, 4 sub-needs, 3 rounds, 132 calls, fanout 8,
  132 candidates, 380,000 input tokens, 32,768 a round, 48 card calls, 24
  Focus calls, 192 Focus pairs; a test fails when this sentence, the plan
  template or any harness file drifts from the cases file. The one-turn
  evaluation's /2 request and budget stay as `ANSWER_SCHEMA_V2` and
  `ANSWER_BUDGET_DEFAULT_V2`, for history only. `--answer-defaults` can change
  budget fields, or add other fields, for a configuration.
- **The budget sent is recorded and frozen.** A copied 131,072-token default
  outlived the product's move to 196,608 on 22 November 2026 and would have
  taken the model away from every gate Answer after round 2 or 3. Since then:
  the prompts freeze pins the cases file's SHA-256 and the budget read from it
  (`answer_budget`), and `--verify` refuses a tree whose default differs;
  each replay row carries `budget_sent`; `replay.json`, a session's
  `session.json` (`answer_budgets_sent`, from the wrapper's turn log) and an
  arm's `arm-replays.json` (`budgets_sent`) list the distinct budgets sent
  with their call counts; and the gate report states the budget, or names the
  arms that were sent different ones.
- **Answer tickets.** A /3 reply queued at admission carries a `ticket`. The
  wrapper, `replay.py` and `gate.py` wait its `retry_after_ms` (at most 30 s a
  wait, at most 16 times) and attach with `continuation` set to the ticket id,
  like a typed retry, so the agent sees the Answer and not the queue. Each
  ticket reply is kept beside the turn and logged as a retry with code
  `ticket`; the time queued counts in the turn's `elapsed_ms`.
- **`airk_parse`.** It defaults to `mode: execute`, which the agent may
  override.
- **The first-call rule.** If a call breaks it, uses a tool outside the path,
  or comes after turn 12, the agent gets a tool error. The call is logged with
  `"turn": null, "rejected": true` and is not counted as a turn.
- **The first call is the harness's (plan 3.5; from 23 November 2026).** The
  first counted call of a session is sent with exactly the arguments of
  `replay.canonical_first_call`: the instruction as written, the default
  budget read from the cases file, and the product's defaults for everything
  else (the default response mode, with `AIRK_MCP_RESPONSE_MODE` stripped as
  for every agent call, and default verification). Any other argument the
  agent put on that call is recorded (`arguments`, and
  `first_call.ignored_arguments` in `turns.jsonl`) and not sent. From the
  second call on, the agent's own arguments are sent. The replays send the
  same first call, so a session's first reply and the gate's replay of it are
  the same request. On 23 November an agent's first call chose
  `"verification": "off"`, while the replays used the default, so the two
  measured different renderings.

## Inputs

- A fixture handle, which must be in the `ready` state:
  `R/fixture-<series>-<arm>/<lifetime>/handle.json` for a loop lifetime, or
  `R/fixture/<lifetime>/handle.json` for the one-turn history root. The harness
  reads `cli`, `control`, `environment` (the client environment) and
  `indexes.<repo>.index_id`, and resolves a scenario repository through the
  root's `index-aliases.json` (`bookbuilder` is served by `bookbuilder-v2`).
- `R/fixture/tools-catalog.json`. This is the default `--catalog`, resolved as
  the handle's grandparent folder. The CLI lists tools without the `airk_`
  prefix (`answer`, `search`, ...). The harness aliases them to the prefixed
  names it uses everywhere, and `tools call` accepts both.
- **Pilot only.** `--accept-queryable` (spec `accept_queryable`) also accepts a
  handle marked `queryable: true` whose vectors are still partial. Every
  session records the handle's state, its enabled stages and the semantic
  progress (`R/fixture/progress.json`) at its start and end.
- **Enabled stages.** These come from `<lifetime>/stages.jsonl`, which
  `fixture.py stage` writes. A spec entry may declare
  `"stages": {"focus": <profile>, "context": <profile>}`. `run_pass.py` and
  `pass_digests.py` then refuse to run that entry when the live stages differ,
  so a noModel run with Focus enabled is impossible.
- Scenarios in `R/scenarios/<repo>/<slot>.json` (formats.md), where `<repo>`
  is `munarium` or `bookbuilder`. The `airk` scenarios are history.
- For `run_pass.py`, a pass spec (JSON) naming the series, the scenarios and
  one entry per result: configuration, path, device, handle and, optionally,
  stages. The spec may also name a scenario subset (`scenario_ids`) and a
  `freeze` file. When it names one, every scenario must match its SHA-256.
  The layout is in the script's docstring.

`R` is
`artifacts/v190/final-plan/exec-20261116T052942Z/answer-eval-r1`, which is
git-ignored. Every output goes under it.

## Outputs

| Path | Content |
| --- | --- |
| `R/sessions/<series>/<repo>-<slot>/<result>[.s2]/` | `work/` (the agent's empty working folder), `mcp-config.json`, `instruction.txt`, `stream.jsonl` (stream-json transcript), `stderr.txt`, `brief.md`, `session.json`, `coverage.json`, and `wrapper/turns.jsonl` with `wrapper/results/turn-NN.stdout.json` (raw CLI output, SHA-256 in the log) |
| `R/passes/<series>/` | `digests.json` and `digests/` (canonical first-call replays), `reuse.json`, `pass-index.json`, `judging/<key>/j1|j2/` (`packet.json`, `output.json`, `verdict.json`), `results.csv`, `summary.json`, `pass-log.jsonl`, and the primary agent's optional `adjudications.json` |
| `--out` of `replay.py` | `replay.json` and the raw replayed results |

Every session and judge record keeps the following:

- the exact command line, with the stdin source
- the `claude --version` output and the executable path
- the model requested and the models the stream reports
- usage tokens and cost
- start and end times

The session record also holds the audit:

- **Discard.** The session is discarded if any tool outside the wrapper was
  offered or used, or if any MCP server other than the wrapper was present.
- **Citation audit.** Every `path:start-end` in the brief must overlap a
  location in a logged result.
- **Tool-call agreement.** The stream's tool calls must match the wrapper's
  log.

### `results.csv` columns (fixed)

`series, repo, slot, kind, configuration, device, session_id, reused_from,
judge1_grade, judge2_grade, adjudicated_grade, correct_finish,
turns_to_finish, first_call_yield, essential_covered, essential_total,
bytes, elapsed_ms, rubric_b_j1, rubric_b_j2, cost_usd`

`bytes` and `elapsed_ms` are what the tool calls returned and took over the
session. `cost_usd` is the agent session's cost. Judge costs are totalled in
`summary.json`.

## Use

```text
# one session
python -I -B scripts/arbiter-answer-eval/run_session.py --scenario R/scenarios/munarium/C1.json \
    --path focus --configuration focus --device gpu --handle R/fixture-<series>-F/<lifetime>/handle.json --series <series>
# coverage and judging of that session
python -I -B scripts/arbiter-answer-eval/coverage.py --scenario ... --session-dir ...
python -I -B scripts/arbiter-answer-eval/judge.py --scenario ... --session-dir ... --key munarium-C1/focus-gpu \
    --out-dir R/passes/<series>/judging/munarium-C1/focus-gpu
# a whole pass (resumable); --only follows fixture lifetimes
python -I -B scripts/arbiter-answer-eval/run_pass.py --spec <spec.json> [--stage sessions --only focus-cpu]
python -I -B scripts/arbiter-answer-eval/run_pass.py --spec <spec.json> --stage second   # close calls
# replay recorded Answer calls with a change set's defaults
python -I -B scripts/arbiter-answer-eval/replay.py --handle ... --sessions R/sessions/01-baseline --out R/replays/cs1-a
# leak check of a lifetime (every repository of the pair; fails on an airk index)
python -I -B scripts/arbiter-answer-eval/leak_check.py --handle R/fixture-<series>-<arm>/<lifetime>/handle.json \
    --out R/fixture-<series>-<arm>/leak-check.json
```

Use `--session-path compact` to restrict a recorded-session replay to
the combined Focus and Arbiter path. Combine it with
`--slots A1,A2,A3 --all-calls` to examine later Answer calls in the
architecture cases. The replay retains recorded arguments and reports
whether each reply matches its recorded evidence.

### Initial Search depth for Answer change set 1

Use a retained L7 pass and a settled, pinned live Search control with Focus
and Arbiter off. The control must serve the same index and publication token
as the first Answer reply.

```powershell
python -I -B scripts/arbiter-answer-eval/initial_search_depth.py --pass-dir $passDir --source canonical --handle $handle --handle-sha256 $handleSha --catalog $catalog --catalog-sha256 $catalogSha --repo bookbuilder --slot C1 --arm F --out $freshCheckedPrivateDir
```

Repeat `--repo`, `--slot` and `--arm` to select other retained rows. Use
`--source actual` for the verified first session tool turn. The diagnostic
sends only public Search reads. It preserves the retained request's query,
chunk mode and narrow limits while requesting a full transport response
and disabling saved-source verification. The widened replay changes only
the hit and byte limits, with a bounded step-down on the typed reply cap.

`initial-search-depth.json` lists note ranks and placements for the Answer
projection and the two Search observations. `queries.private.json` retains
exact request arguments and attempt hashes. Keep both in the checked
private output directory. The diagnostic covers only first-round Search
arguments still present in the Answer reply. Widening is a separate Search
request and cannot recover the internal pre-fusion pool or establish an
original Answer rank.

## The loop: gates (LG) and the new baseline (L7)

For a graded L7 pass, print the supplementary sample-one table with the
command below.

~~~powershell
python -I -B scripts/arbiter-answer-eval/baseline_summary.py --pass-dir <graded-pass-directory> --l7-metrics
~~~

Each repository/configuration row reports cumulative essential and supporting
coverage, reply text bytes, rereads of truncated and whole rows, failed tool
calls, wrapper refusals, typed retries, queue ticket attachments, deadline
partials disclosed by Answer, and native decision sources when present.
Mean wall and tool time use observed sessions. Totals include sessions reused
across passes. Dashes indicate unavailable observations. The final column
shows how many sessions supplied coverage, reread, and wrapper receipts.
The view prints only aggregate metrics and leaves all receipts unchanged.


Answer /3 is read by `loop_reply.py` against the Core contract
(`crates/airk-core/src/arbiter/CONTRACT.md`, "Answer loop wire contract
version 3"), the generated schema
(`packages/contracts-gen/arbiter.schema.json`) and the Rust-emitted cases
(`fixtures/split/arbiter/answer_loop_cases.json`), which the tests use.
`evidence.py` takes spans from the records' canonical results and from compact
per-sub-need spans (`{path, lines, excerpt}`). It skips the v3 bookkeeping
(decisions, decision log, record uses, Union, partial, ticket, degradations,
model work, omitted ids, rounds, follow-ups and unrun reads), so the evidence
digest ignores decisions and timings.

**Arms** (`make_loop_spec.py gate`, one series on both repositories of the
pair, munarium and bookbuilder):

| Arm | Result name | Focus | Context | Judged |
| --- | --- | --- | --- | --- |
| F | `focus-gpu` | the gate's Focus route (`focus-static1024-cpu` until the CUDA Focus seam closes) | none | yes (12.7.2) |
| C | `compact-gpu` | the gate's Focus route | Compact FP16 CUDA, top score | yes (12.7.1, 12.7.2) |
| L | `large-gpu` | the gate's Focus route | Large FP16 CUDA, top score | yes (12.7.1) |
| C32, L32 | `compactFp32-gpu`, `largeFp32-gpu` | the gate's Focus route | Compact or Large FP32 CUDA | replays; sessions only if escalated |
| CF16, CF32 | `compactFocusFp16-gpu`, `compactFocusFp32-gpu` | Focus FP16 or FP32 CUDA | Compact FP16 CUDA | replays; sessions only if escalated |
| A (after LG, not a gate arm) | `arbiter-gpu` | none: Focus off | Arbiter (the former Compact) FP16 CUDA, top score | L7 |

- **Arm identity.** Each entry's `arm_check` is checked on every gate replay
  and on the digest call before any session; `run_pass.py` refuses a session
  whose live reply is not the arm's. Focus only means no decision names a
  Context model and `context_absent` is disclosed. C and L mean every model
  decision is the arm's model on CUDA at its precision by `top_score`, with no
  abstention. Focus's own precision is not visible in a reply; the lifetime
  receipts record which profile was enabled.
- **A model that was present and not reached is not Focus only.** The reply
  sets `context_absent` when no Context model was present, and also when one
  was present and every call was not dispatched. The harness tells the two
  apart from the decision log's counts by source, where a decision that was
  due to a model names it (`loop_reply.context_presence`): the model took
  decisions; it was present and no call was dispatched; it was present and
  took none for other reasons (unavailable, at compile time or later, or
  abstained); or no decision was due to a model. In arm C or L the check
  fails when the model took no decision in the whole reply, and says which
  case it is. In arm F it fails when any decision was due to a model. A reply
  in which the model took decisions in one stage and none of those due in
  another passes and is flagged (`arm_flags`; `arm_flagged` in
  `arm-replays.json`): the gate report lists the flagged scenarios.
- **Arms side by side.** Each arm runs in its own fixture lifetime, with its
  own fixture root (`R/fixture-<series>-<arm>`), service and control root (the
  service's runtime directory, so the lifetimes share no port or socket). Each
  arm entry names its own lifetime's handle. `run_plan.py`'s `lifetimes` step
  first checks that the declared device and host memory of every listed
  lifetime, plus a 4 GiB device and 16 GiB host reserve, is free now. It then
  launches them together, waits until each is queryable and settled, and
  enables each one's stages. `stop_lifetimes` disables the CUDA Context stage
  before each stop (GPU_FIXTURE.md). The judged arms C, L and F run together
  (10 + 20 + 0 GiB device). The precision arms follow in phases that fit
  48 GiB: C32, then L32, then CF16 and CF32 (last, because the CUDA Focus
  seam is an open gap), each phase followed by its precision comparisons; the
  performance step runs before them. The start options of
  each lifetime come from L5C through `make_loop_spec.py gate --lifetimes
  <file>` (`{arm: {start_args, device_gib, host_gib, fixtures, lifetime,
  launcher}}`). A launch with placeholder `<...>` options is refused. The
  settled-index guard keys each lifetime's tokens by its fixture root
  (`settle_per_root`). It checks the scenario repositories (munarium and
  bookbuilder, through the root's aliases). The stage commands name no
  repository, so the launcher enrols every index of the lifetime
  (`bookbuilder-v2` and `munarium`); a row may name index names in
  `stage_repositories` instead.
- **Parallel sessions.** The judged arms' sessions run at once in one
  `run_pass.py` process (`parallel_entries`): 4 sessions an arm (12 in all),
  interleaved so every arm starts together, and 12 judges. The harness knows
  of no account rate limit for headless Haiku agents or Sonnet judges. An
  overload shows as failed sessions, which the pass records and resumes; lower
  `ARM_SESSIONS` and `JUDGE_SESSIONS` in `make_loop_spec.py` if it appears.
- **The in-lifetime Context switch** stays available as the named hook
  `switch_context` of `run_plan.py` (plan 12.5.2 item 4), for single-lifetime
  use; the gate plan does not use it. It disables the live CUDA Context (the
  release) before it enables the next profile (the warm), through
  `gpu_fixture.py stage`, and writes a receipt with release and warm time and
  device memory. Sessions groups with `"stager": "cuda"` stage through it. A
  resumed plan names the live stages with `--live-cuda`.
- **Tests.** `gate.py replays` (tests 1 and 2), `agreement` (test 1),
  `outcomes` (test 3, with the close calls written as a jobs file for
  `run_pass.py --stage second --second-jobs`), `concurrency` and
  `performance` (test 4), and `precision` (12.7.3). Gate sessions are never
  reused across arms. The concurrency test (2 and 4 concurrent Answers,
  tickets attached) runs one arm at a time before the sessions, so the arms do
  not share the device while it measures throughput. It needs L2b's job table
  on the live Answer path. If it does not run, the report says "not run, so
  not passed".
- **Conventions (stated so they can be overruled).** A Rubric A win is the
  higher adjudicated grade, then fewer turns to a correct finish. A gate close
  call is two finishes within one turn, or one finish against one essential
  fact short. Where a second session exists and its winner differs, the
  scenario is `undecided`. Decisions are compared like for like only: equal
  `roster_digest` gives `agree` or `differ`, otherwise `diverged`. Where they
  differ, the reference notes favour the arm whose evidence for that sub-need
  covers more essential, then supporting, notes. For Focus, a changed
  presented basis counts as a different choice, because Focus's ranking is in
  the decision log, not in the reply.
- **Precision escalation (12.7.3).** An FP32 arm gets judged sessions only if
  more than 5% of its stage's decisions flip, or the essential notes covered
  differ on any scenario.
- **The report.** `gate_report.py` builds the Markdown report for
  `docs/arbiter/answer-evaluation/` from `gate-report-inputs.json`. It shows
  evidence by location only, and removes quoted and code text from judges'
  reasons on bookbuilder and munarium scenarios, so no source of either
  repository is quoted. It
  applies the 12.7.1 and 12.7.2 bars and states what they indicate as
  recommendations; the user decides (plan 12.9). Since the user's direction
  of 23 November 2026 work does not stop at the gate (plan section 2, "after
  LG"). The generated file is the series' detail report
  (`<NN>-gate-lg-detail.md`); the series report beside it (`<NN>-gate-lg.md`)
  is written by hand in the form the reports README asks for. The report
  lists its evidence limits: sample size, close calls and second sessions,
  undecided and pending scenarios, arms whose identity was not met, and tests
  that did not run.
  - **Coverage rule.** The report's opening states which coverage rule
    counted the reference notes, from each arm's `arm-replays.json`. Arms
    scored under different rules are named, and their coverage figures are
    said not to compare.
  - **Decisions by source.** For each arm and stage the report counts, each
    in its own column: the decisions the model took (`model`); those that fell
    back to the deterministic order after the model was asked (`abstained`,
    `unavailable`); those never sent to the model (`not_dispatched`: no token
    budget, no time or no model for that call); and those taken without a
    model (`deterministic`) (`gate.decision_sources`, also in
    `performance.json`). A slower model can be shed more often. The counts are each reply's `decision_log.counts`,
    which cover every logged decision. The typed fallback reasons come from
    the decisions a reply includes, so they can cover fewer decisions; the
    report says how many. A second table counts each arm's replies by whether
    the Context model took part: took decisions; present, no call dispatched;
    present, took none; no model. It names the scenarios of the two middle
    columns and, per stage, the replies where the model took none of the
    decisions due to it.
  - **Budget sent.** The report states the exact budget every Answer was
    sent, from the arms' `budgets_sent`, or names the arms that were sent
    different budgets and says their figures do not compare.
- **L7.** `make_loop_spec.py l7 --handle <ready handle.json> --claude <pinned executable>`
  binds the pass to the current fixture and evaluation runner. The CUDA
  stage switches and the sessions use the same bound lifetime. The
  baseline spec and plan cover:
  Search, Parse, and the loop as Focus only (F), Arbiter with Focus (C) and
  Arbiter only (A, `arbiter-gpu`), with no CPU cells. Large was dropped after
  LG and is not in the L7 plan; the `gate` command still builds the LG series
  as it ran. Arm A's check refuses any Focus work (a Focus call, a Focus
  profile in `model_work`, or evidence without `focus_absent`); its stage
  switch releases Focus and is refused as a plan's first switch, when the live
  Focus is not known. `lg_lifetimes.py` lays out arm A with a Context-only
  pair and `--seed-cpu none`. `l7_plan_template.json` is the same plan with
  placeholders, regenerated by `make_loop_spec.py template`; a test keeps it
  current.
- **Prompts freeze.** `loop_reply.py` and `gate.py` are runtime harness files
  in `prompts_freeze.HARNESS_FILES`. The freeze written for the one-turn
  evaluation no longer verifies, because the Answer request and budget
  changed. It is re-frozen with `prompts_freeze.py --refreeze` before the first
  judged loop pass. That re-freeze is the operator's first step at LG, once
  the harness is final.
- **Scenario freeze.** `R/scenario-freeze.json` is the loop freeze of
  22 November 2026: 30 files (munarium development, bookbuilder development
  and sealed), with no airk file. The one-turn freeze is kept as
  `R/scenario-freeze.oneturn-20261121.json`, for history only. Every reader
  uses the freeze's `files` map alone (`run_pass.py`, `gate.py`, `depth.py`,
  `leak_check.py`, `fixture.py leak-probe`). The prompts freeze records the
  scenario freeze's SHA-256, and `prompts_freeze.verify` refuses a prompts
  freeze made against another scenario freeze.

```text
# LG, after L5 and its short trial (R is the private root)
python -I -B scripts/arbiter-answer-eval/prompts_freeze.py --refreeze R/design/prompts-freeze.json --reason "loop harness (Answer /3) for LG"
python -I -B scripts/arbiter-answer-eval/make_loop_spec.py gate --series <NN>-gate-lg --lifetimes <L5C lifetimes.json>
python -I -B scripts/arbiter-answer-eval/run_plan.py --plan R/passes/<NN>-gate-lg/plan.json --log R/passes/<NN>-gate-lg/plan-log.jsonl
python -I -B scripts/arbiter-answer-eval/gate_report.py --inputs R/passes/<NN>-gate-lg/gate-report-inputs.json --out docs/arbiter/answer-evaluation/<NN>-gate-lg-detail.md
```

### The four switch combinations on one lifetime (LH acceptance)

**Purpose.** The LH acceptance run (23 November 2026) switched one CUDA lifetime
through neither switch, Focus only, Arbiter only and both, and ran a smoke
Answer on a real service after each. These tools are its harness, moved here
from a one-off folder. They are evaluation tooling, never product, and a
shakedown's results are a pipeline test, never a result.

**Inputs.** A ready lifetime's `handle.json` (and its fixture root), the
private root R with the frozen scenarios, and the shakedown's own output root
(nothing of a shakedown lands in `R/passes`).

**Outputs.** One spec per arm under `<out-root>/passes/<series>/` (`spec.json`
and `gate-report-inputs.json`), `gate.py smoke` receipts, the summary rows of
`smoke_summary.py` on stdout, and the probes' receipts in `--out`. Receipts stay
in the private root; none is committed.

**Use.**

```text
# one spec per combination: N neither, F Focus only, A Arbiter only, C both
python -I -B scripts/arbiter-answer-eval/make_loop_spec.py --r-root R shakedown --series lh-accept-N --out-root <shakedown root> --handle <lifetime>/handle.json --scenarios munarium-A1,bookbuilder-A1 --arm N
# switch the lifetime to the arm's stages (gpu_fixture.py ensure/stage), then:
python -I -B scripts/arbiter-answer-eval/gate.py --r-root <shakedown root> smoke --spec <shakedown root>/passes/lh-accept-N/spec.json --arm N --out <dir>
python -I -B scripts/arbiter-answer-eval/smoke_summary.py <dir>/smoke.json [<dir2>/smoke.json ...]
python -I -B scripts/arbiter-answer-eval/lifetime_probe.py --fixtures <fixture root> --lifetime <name> --out <dir> help
python -I -B scripts/arbiter-answer-eval/lifetime_probe.py --fixtures <fixture root> --lifetime <name> --out <dir> arbiter-status --label after-switch
python -I -B scripts/arbiter-answer-eval/lifetime_probe.py --fixtures <fixture root> --lifetime <name> --out <dir> index-status
```

`--arm` takes `F`, `C`, `L`, `A` and `N`. `N` (neither: no Focus, no Context
model; path `noModel`) and `A` (Arbiter only) are shakedown arms: the LG
series still builds exactly F, C and L, and the L7 plan runs F, C and A. `L`
stays because the LG series, `gate_report.py` and the `lg_*.py` tools still
build and read it.

`fixture.py` waits for the service's `ready.json` to be a complete, parseable
file (`complete_json_observer`): while the service is still writing it, a
sharing violation (`PermissionError`) or a JSON parse error means "not ready
yet", not a failure. A file that stays unreadable for 60 s after it appears
(checked at each directory change) fails with its last error, and the
readiness deadline still bounds the wait.

### How Claude Code is started

The harness uses the newest installed VS Code extension binary
(`~/.vscode/extensions/anthropic.claude-code-*/resources/native-binary/claude.exe`).
Pass `--claude` or the spec's `claude` field to pin another. On 21 November
2026 the npm install (2.1.118) refused `claude-opus-5-5` and asked for 2.1.280
or newer. The harness updates nothing.

An agent session is started like this:

```text
claude.exe -p --model claude-haiku-5-5 --effort medium --setting-sources "" --strict-mcp-config
  --mcp-config <session>/mcp-config.json --tools <the path's mcp__airk__ tools>
  --allowedTools <same> --disallowedTools Bash,PowerShell,Read,... --permission-mode dontAsk
  --disable-slash-commands --no-session-persistence --system-prompt <harness prompt>
  --output-format stream-json --verbose        (stdin: the instruction; cwd: <session>/work)
```

- **`--setting-sources ""`.** This is what keeps the repository's `CLAUDE.md`
  and the user's memory out, even though the working folder is inside the
  repository. With it, a probe saw no instruction files. Without it, the same
  probe quoted both.
- **`--tools`.** Naming only the wrapper's tools leaves no built-in tool
  offered. `--tools ""` also hides MCP tools, so the harness does not use it.
- **Environment.** The child environment drops `AIRK_*` and the parent
  session's markers. It sets `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`,
  `ENABLE_TOOL_SEARCH=false`, `ENABLE_CLAUDEAI_MCP_SERVERS=false` and
  `DISABLE_AUTOUPDATER=1`.

The judge is started the same way, on `claude-sonnet-5-5` with `--effort medium`, with these
differences:

- `--tools ""` and no MCP configuration
- `--output-format json`, with `--json-schema` for the verdict
- the packet on stdin

## Decisions of 21 November 2026 (primary agent and user)

1. **Settled index.**
   - A judged pass runs only when every index it reads reports semantic
     readiness `ready` and served mode `hybrid`, with no index or vectors job
     queued or running.
   - `run_pass.py` snapshots each index at every sessions or digest
     invocation, at the start and at the end (`settled.jsonl`,
     `settled-start.json`).
   - A publication token that differs from the pass's first start writes
     `INVALID.json`, and the summary carries it.
   - `accept_queryable` is refused in a spec unless `"pilot": true`.
2. **Default response mode.** Agent tool calls, canonical digest replays and
   depth searches drop `AIRK_MCP_RESPONSE_MODE` from the handle's environment.
   Every turn records its effective `response_mode` and `env_stripped`.
3. **Coverage rule 2.**
   - A text span covers a note only if it overlaps at least
     min(5, the note's line count) lines of the note's range. An alternative is
     measured on its own path and range.
   - A path without a line span still covers only by symbol.
   - Rule 1 (any overlap) stays available as `rule=1` for comparison.

   **Coverage rule 3** (coordinator, 22 November 2026, before the first loop
   pass) is the current rule, `evidence.COVERAGE_RULE`:
   - Line overlap is rule 2's.
   - A path without a line span covers a note only when its text names the
     note's symbol as a whole identifier: no letter, digit or underscore
     directly before or after it. Rules 1 and 2 matched the symbol as a
     substring, so a short symbol (`run`, `main`, `turn`, `Spec`, `budgets`)
     matched almost any text of its file.
   - For a symbol qualified with `.` or `::` whose segments are all
     identifiers, the qualified form or its last segment counts
     (`Schedule::add` is named by `add`, not by `address`). A heading or other
     free text counts only as written.
   - A note without a symbol is never covered by a path alone, as before.
   - Rules 1 and 2 keep their substring match (`rule=1`, `rule=2`), because
     the one-turn passes are history and are not rescored. Every coverage
     record, arm replay and gate report states the rule it used.
4. **Parse is unchanged.** Every report states that its first call has a
   structural zero yield: the prose instruction prepares a plan that needs an
   identifier, and the call returns no evidence.
5. **Prompt freeze.** Every non-pilot spec names `prompts_freeze`, and
   `run_pass.py` refuses any difference in a prompt, the schema, the default
   models and efforts, or a runtime harness file.
6. **Models (user decision).**
   - Agents run on `claude-haiku-5-5` and judges on `claude-sonnet-5-5`, both
     at `--effort medium`.
   - A spec sets `agent_model`, `agent_effort`, `judge_model`, `judge_effort`
     and `judges`, and an entry may set its own `model` and `effort`. Both are
     recorded in every session and judge record.
   - **Reference arm.** It has its own configuration name (for example
     `reference-sonnet-noModel`) and `arm`.
   - **No reuse across agents.** A session is never reused across a different
     agent model or effort.
   - **`@better-of-search-parse`.** This path resolves, per scenario, from the
     pass's graded `results.csv`.
7. **Stages.** These are read live from `arbiter status-legacy`, because a
   fixture smoke run can change stages without logging them. When the service
   cannot answer, the harness falls back to `stages.jsonl`.

8. **The better of Parse and Search** (primary agent, 22 Nov 2026). One rule is used everywhere: grading,
   the model-step comparisons, the Rubric B summaries and the reference-sonnet-best choice.
   1. A correct finish at fewer turns.
   2. If neither finishes, more essential notes covered over the session.
   3. Then fewer session turns.
   4. Then Search.
9. **Images.** A spec may name `require_images` (image labels). `run_pass.py` then refuses to start
   sessions on any other image. An index with denies needs an image with the `filtered_paths` fix
   (o2-fix3 or later), and `images.json` cannot show that by itself.

## Conventions the plan leaves open

These are recorded in the code, so a report can state them or the primary
agent can overrule them.

- **Evidence text.** A note is covered by line overlap (rules 2 and 3: at
  least min(5, its line count) lines) only through evidence text (`hits[].text`,
  parse evidence that carries a hit). An outline or
  symbol row is a name at a place, not evidence text, so it does not count.
  `coverage.py --count-fact-rows` makes it count. Definition hints without
  text never count. Paths match after normalizing slashes and accept a
  directory-prefix suffix (`D:/x/src/a.rs` matches `src/a.rs`).
- **Grades.**
  - A brief that is "missing" a fact counts like one that is "wrong".
  - Grade 1 means exactly one essential note is a deficit: uncovered, or not
    stated correctly.
  - Misleading evidence that the agent followed gives grade 0.
- **Adjudication.**
  - Equal judge grades stand.
  - Grades one apart take the lower grade, and that judge's verdict.
  - Grades further apart stay pending until `adjudications.json` settles them
    (`{"<key>": {"grade": n, "correct_finish": bool, "reason": "..."}}`).
- **"Worse".** This also covers Answer reaching no correct finish when the
  better of Parse and Search does.
- **"Not worse on average in a kind".** This compares mean adjudicated grades.
- **Close calls.** A close call is a turn difference of -1, 0, 1 or 2 between
  two correct finishes. The L7 plan freezes the eligible Answer and stronger
  Search or Parse pairs from the first grade before any second session.
  Search and Parse run with both stages off in both samples. The plan
  refreshes the report after all requested second samples. Samples that
  differ give "undecided".
- **Reuse.** The evidence digest covers each span's path, lines, a hash of
  its text and its kind, in order, plus Answer's paragraph texts. Timings,
  receipts and publication tokens are excluded. A session is reused when the
  canonical first call gives an identical digest to an earlier completed
  session with the same tool set.
- **Failed digests.** A canonical first call that fails is not cached as a
  digest. It goes to `digest-failures.jsonl` and blocks reuse for that
  session.
- **Bare line references.** The citation audit checks `path:start-end`
  citations. Bare references such as "lines 14-26" cannot be audited, so they
  are counted (`unaudited_bare_refs`). From the pilot on, the system prompt
  asks for the full path with every range.
- **Discarded sessions.** A discarded session is rerun once. The discarded
  attempt is kept as `<result>.attempt-1`. Failures and timeouts are results,
  and the harness never retries them.

## Tests

```text
python -I -B -m unittest discover -s scripts/arbiter-answer-eval
```

`test_loop.py` covers Answer /3 parsing on the Rust-emitted cases (every
refusal case parses), the arm checks, v3 evidence, coverage and attribution,
ticket attach in the wrapper and in replays, the gate tests, the escalation
rule, the report's bars and redaction, the LG and L7 specs and plans, the
switch hook and the template's currency. `test_harness.py` covers the wrapper over real stdio (newline and
`Content-Length` framing), the tool lists, the first-call rule, the turn cap,
argument injection, the log format, the coverage edge cases, the grade and
case tables, the configuration rule, headroom, the CSV columns, the audit,
judge packets and verdict validation, and a resumable pass with reuse. It
uses synthetic data only and starts no model or service. Its synthetic
repository is named `airk`, as in the one-turn history, and its specs name it
with `"repos": ["airk"]`. `test_pair.py` covers the loop pair: the defaults,
the munarium scenarios in the loaders, the per-repository win count, the
gate report's privacy for munarium, the generic leak check (a repository with
an empty exclusion list is still probed and records it) and the no-airk check.
`test_lh_tools.py` covers `smoke_summary.py` and `lifetime_probe.py` over
canned replies and a stub command runner. `test_fixture.py` belongs to `fixture.py`
(including the `ready.json` wait, with an injected clock and reader and one
real directory-change wait), `test_lg_lifetimes.py` to
`lg_lifetimes.py` and `test_lg_bases.py` to `lg_bases.py`.

### Matched CS1 Search with Focus off and on

`search_focus_ab.py` freezes the exact first canonical Search requests from
the 20 judged CS1 Search sessions in `08-windows-cuda-cs1-r2`. Use a fresh
private output under the checked human-owned campaign root. The cohort holds
private queries and essential notes. Its inputs are the judged pass index, the
private grades CSV, and their frozen scenarios and retained first-call receipts.

- Run `freeze --pass-dir DIR --pass-index-sha256 SHA --results-sha256 SHA --output cohort.json`.
- With both optional stages disabled, run
  `collect --cohort cohort.json --cohort-sha256 SHA --handle HANDLE --handle-sha256 SHA --arm off --output off.json`.
- After enabling the admitted CUDA Focus profile alone on the same fixture, run
  the same command with `--arm focus --focus-profile MANIFEST_SHA --output focus.json`.
- Run `compare --off off.json --off-sha256 SHA --focus focus.json --focus-sha256 SHA --output comparison.json`.

Use `python -I -B scripts/arbiter-answer-eval/search_focus_ab.py` for each
command. Collection reads the live configuration and the two settled
publications before and after; the operator owns all stage changes. The
requests retain sent arguments and response mode, including the current
default 10-result and 8,192-byte limits when omitted. The comparison reports
coverage and one-based essential citation ranks under the existing rule 2,
returned counts, and elapsed CLI time. Focus receipts bind CUDA execution to
the selected profile, source publication and configuration revision and
show whether any unscored tail was preserved. Missing applications or failed
reads remain visible and cause the comparison to exit 2. This measures the
first retained Search reply, with no widening or follow-up sessions. The
result says nothing about candidates outside the returned pool. The guard
probes precede measured requests, and cache and run order can affect latency.

#### Cumulative Search milestones

Retain the original complete Focus pair comparison once. Produce a new
`compare` receipt for each milestone on the same frozen cohort. Then run:

```text
python -I -B scripts/arbiter-answer-eval/search_focus_ab.py cumulative --step N --original ORIGINAL.json --original-sha256 SHA --prior PRIOR.json --prior-sha256 SHA --current CURRENT.json --current-sha256 SHA --output CUMULATIVE.json
```

For step 1, supply the original comparison as the prior too. The original
CS1 comparison predates the embedded Focus profile, so also supply
`--original-focus-arm ORIGINAL-FOCUS.json`. Its SHA-256 comes from the pinned
original pair receipt. Later milestones use the immediately preceding pair
as the prior. Request identity, count and byte limits, response mode, note
IDs, source revisions, index identity and exact Focus manifest must match.
Step 6 alone accepts `--experimental-index` to compare changed publication
tokens against the original source revisions, with the changed fields
recorded explicitly.

The report gives matched essential gains and losses, shared-note rank
movement, top-three coverage, inverse rank, and paired CLI time deltas both
overall and by repository. The Focus interaction is the change with Focus
enabled minus the change with Focus disabled. Read it alongside cache and
fixed-arm-order limits, and for an experimental index, the changed
publications. The report does not contain query text or excerpts.

### Private Focus shortlist inputs

For the wider Focus diagnostic, a test-support service can set
`AIRK_PRIVATE_FOCUS_SHORTLIST=1` with `wide_shortlist`. This adds an
`AIRK_FOCUS_SHORTLIST_INPUTS` record to the private service log whenever the
40-candidate shortlist is formed. It binds the SHA-256 of the exact query
text, the publication, the 1024-token pair width, the ordered candidate
citations, and the selected zero-based ordinals. Each candidate contains
its zero-based ordinal, full hit-text hash, and the exact bounded Focus
window text with its UTF-8 byte range. The window uses the native bounded
Focus rule. The ordinary shortlist trace remains available.

Use this capture only in the isolated evaluation service with the pinned
development scope, query cohort, and CUDA Focus profile. The log contains
private source excerpts. Keep it and any input extracts under checked
private campaign storage, outside staging, packaging, and judged sessions.
Record its hash in diagnostic receipts. This capture establishes the
input to the proposed wider scoring experiment. A separate execution
receipt must establish actual model work, device, and timing.

### Committed vector passage coverage

`search_vector_audit.py` takes the SHA-256-pinned Search cohort and a
verified receipt for detached index databases. Its `prepare` command writes
the exact collection-relative paths, publication sequences, pipeline
digests, committed row counts and database hashes for the native probe.
Prepare copies while the fixture is settled, verify that each original WAL
is empty, and verify the copied bytes against the unchanged original.
Place each database at `db/<repository>/index.sqlite3` beside the generated
input under the ignored audit directory.

Set `AIRK_SEARCH_VECTOR_AUDIT_INPUT` and `AIRK_SEARCH_VECTOR_AUDIT_SHA256`
to the prepared input and its digest, then capture stdout and stderr from
the scoped native command.

```text
cargo nextest run --profile ci -p airk-store --lib --features test-support --locked --offline --timings --run-ignored ignored-only --no-capture -E 'test(=index::coverage_audit::committed_vector_coverage_audit)'
```

The ignored test emits one `AIRK_COMMITTED_VECTOR_CITATIONS` JSON record
per requested path, with no evidence text. Pass the log, frozen cohort,
original and current Focus comparisons, snapshot receipt and prepared
input with their hashes to `summarize`. An optional pinned service trace
can show where the same qualifying occurrence ranked inside a recorded
candidate list. Its rank does not establish position in the full vector
matrix. Keep inputs, logs and reports under the private campaign root.

The summary also reports the first covering rank in each retained semantic
branch. A note classified as union-only uses the earliest prefix with enough
distinct lines at a single accepted location. A null element means coverage
was absent in that bounded branch. A null list means the query was untraced.

### Full vector rank census

Stage a test-support CUDA image and reopen the authenticated settled
evaluation pair with both optional stages off. Pass
`--search semantic_subqueries --vector-census-input <audit-input.json>
--vector-census-sha256 <sha256>` to `gpu_fixture.py start` alongside
the settled reuse arguments. The launcher admits only the pinned two-repo
audit roster. The native service keeps the ordinary Search budget and
writes sparse exact ranks to the private service log.

Run `python -I -B scripts/arbiter-answer-eval/vector_rank_replay.py` with
the frozen cohort, snapshots, audit input, native audit log, Ready handle,
and their SHA-256 pins. Give it an unused `--output` under the private
campaign root. It sends the frozen instructions and the fact sentences
only to the isolated evaluation service. It reports instruction and
focused vector ranks, fact-derived vector ranks, and delivered ranks for the semantic-subquery
arm. Empty focused lists mean no auxiliary embedding was available for
the native request. Treat the labeled fact queries only as
diagnostics. The report covers the vector component of the rank census.
Recover exact ranks from a stopped partial replay with
`--closed-trace`, `--closed-trace-sha256` and a verified startup event
count. The report records the skipped query digests and requires an
ordered match for every other event. Run missing queries with `--case`
and `--facts-only` or `--instruction-only` on the same pinned inputs.

For the ranked lexical and fusion measurement, start a matched image
with the same roster and profile plus `--branch-census-only`. Run
`branch_rank_replay.py` with the same pin arguments and a fresh result
path. The collector sends the exact native-focused UTF-8 task fragments
as standalone queries. It records the ranked keyword/identifier stages
before their native branch limits, the deduplicated fusion order before
packing, and coverage in the delivered hits. Missing ranked branches and
dropped term groups are explicit. The branch-only mode leaves the already
measured complete vector scan out of this pass. Use `--case` for a targeted
probe and `--omit-case` to preserve that independently pinned result when
collecting the rest of its cohort.

For source custody, `source_fidelity_audit.py` reads the frozen exported
paths and closed databases named in a SHA-256-pinned fixture handle. Its
private report lists path counts, explicit denies, unclassified omissions
and stored source-hash comparisons. `compare_census_postings.py` compares
canonical FTS term, stable chunk, column and offset identities and vector
matrix hashes from two pinned closed handles. It keeps their publication
tokens separate. Run both from the checked Windows shell with fresh
`--output` paths under the private campaign root. Neither changes a
database or Git export. `corpus_path_classes.py` adds reproducible
heuristic path classes to the closed index file and vector-unit rosters
and the retained Step 7 top-40 candidate trace. Its inputs are the pinned
closed handle, frozen cohort, Focus-off receipt and paired native trace.

### Synthetic Codex tool-offer preflight

`codex_isolation_probe.py` sends a synthetic request to a separate
loopback Responses endpoint and records the outbound model, effort and
tool-schema digests. It deliberately returns a terminal HTTP error after
capture. It records no headers or raw prompt. Run it with a checked
scratch directory containing `workspace`, `logs`, `state` and `tmp`.
The workspace can contain an instruction canary. This probe does not
qualify hosted admission, verdict generation or the wrapper's call cap.

The probe reads both top-level tool definitions and Responses Lite
`additional_tools` input items. It compares namespace-qualified tool names
including duplicates and rejects built-ins outside the expected catalog.
A pinned `--model-catalog` and its SHA-256 can test a local metadata override.
The loopback-only `--app-server` variant reads the effective MCP configuration
before opening a model thread. It submits the wrapper schemas as explicit
dynamic tools. Use `--disable-mcp-server` to account for inherited servers
when diagnosing the original configuration path.

For a clean profile, use `--built-in-provider --app-server
--clean-app-server-home --codex-sha256 <digest>` with the pinned
model catalog and an empty `scratch/codex-home`. The process checks that the
MCP configuration is empty and the loopback request carries no authorization.
This uses a child-only home and a synthetic endpoint on 127.0.0.1.

Add `--round-trip` to exercise the stock Codex dynamic call bridge or a
tool-free judge's strict schema. The synthetic agent round trip verifies the
exact tool offer on every request and reconciles all attempts and returned
outputs with the wrapper log, including a wrong first call and an over-cap
refusal. The judge fixture returns a synthetic verdict under a small
schema. These checks qualify the loopback transport. Hosted model access,
production verdict generation and measured sessions remain separate.

### Pinned Codex actor and judge adapters

A new judged pass can select `"provider": "codex"` explicitly. Its
`codex_config` supplies an absolute executable and model catalog, their
SHA-256s, a dedicated signed-in ChatGPT home and the verified prompt
freeze SHA-256. The provider requires medium effort, Sol or Astra for
the actor, and two separately completed Astra judge threads. The
pass compares actual frozen file digests and rejects reuse of earlier
sessions or verdicts. Both standalone grading and pass grading revalidate
the original blinded judge packet, strict verdict and distinct thread IDs.

The ordinary actor uses the existing tool wrapper and counts every
attempted call in its reconciliation. Its strict call cap applies to the
twelve admitted calls. The judge receives no tools. Both roles retain
actual Codex thread and turn identity, observed model and effort, and
reported token usage. Cost stays unavailable unless supported by a
separate receipt. The historical runner remains available for its archived
specs.

The dedicated home must be provisioned separately. The adapters keep the
global Codex home and settings outside the production launch and use the
built-in OpenAI provider. Synthetic loopback qualifies the exact tool
offers and transport only. Hosted model admission, the fresh pass
manifests and complete-evidence qualification are separate gates.

### Windows Stage A freezes

`prompts_freeze.py --write-codex <new-manifest> --codex-inputs <json>`
pins the actual scenario freeze, stock runner and model catalog, exact
Search, Parse and Answer catalogs, maintained harness sources and strict
judge schema. Use purpose `windows-stage-a` for Sol or
`windows-stage-a-capable-panel` for Astra. The latter runs only at baseline
and change set 3. The runtime auth home remains a separately supplied
private directory.

`make_loop_spec.py l7` accepts `--codex-freeze`, `--codex-home`,
`--codex-stage` and an explicit Windows fixture `--handle`. Its Codex
spec requires the complete 20-scenario roster, a CUDA Answer arm and
fresh controls at the prescribed stages. Sol runs five arms and Astra
three. Historical specs retain their original generation and verification.

### Complete-evidence gate

`prepare_complete_evidence.py --preflight` authenticates the exact
development-case freeze, exported source custody, closed audit
database and each accepted UTF-8 line span. Its output is aggregate
coverage. Manifest generation needs explicit target publication tokens
from the admitted Answer lifetime. The custody tokens never stand in
for the target tokens.

The ceiling prompt freeze uses purpose
`windows-stage-a-complete-evidence` and pins all twenty private
manifests. `complete_evidence_pass.py` produces the separate Sol
Answer-only spec from that freeze, the matching runtime handle and
the dedicated Codex home. The actor's first canonical Answer sends
only verified cited text. Its dispatch receipt binds the actual
delivered bytes and rejects clipping before judging. The ordinary
native Answer remains available in the private run. Follow-ups use
the standard wrapper and turn cap.

Two distinct Astra sessions score the same blinded packet. The
separate tool-free Sol receipt contributes agreement diagnostics.
Normal Windows baseline admission uses
`--ceiling-disposition <receipt>` and revalidates the matched retained
actor, dispatch and scoring evidence. It requires at least 12
correct finishes overall and five per repository. Preserve an
incomplete or below-threshold disposition with its own receipts.

### Matched Window Search latency

The Windows-only, ignored `window_search_external_latency_observer` selector
in `crates/airk-cli/tests/tools.rs` measures a ready matched fixture through
standalone native Window Search. It grants the exact index and query project
from the authenticated catalog, verifies the published worktree and observed
scope, and closes the Window after serving the bounded request roster.

Set `AIRK_WINDOW_SEARCH_OBSERVER_INPUT` to the absolute private input and
`AIRK_WINDOW_SEARCH_OBSERVER_INPUT_SHA256` to its lowercase SHA-256. The input
has schema `airk.private.window-search-observer-input/1`, the absolute
`control` directory, a `repetitions` count, and `repositories`. Each repository
pins `repo`, `index_id`, `project_id`, the absolute `worktree`,
`publication_token`, and `requests`. Each request has an `id` and an exact
UTF-8 `arguments_json` string. Run the already built integration test binary
once with `--exact --ignored --nocapture window_search_external_latency_observer`
for each admitted image and input. Prepare the immutable publications, stage
settings and request bytes before timing. Warm both arms on the identical
request sequence and keep those rows separate from the measured samples.

The selector emits one `AIRK_WINDOW_SEARCH_OBSERVER_RECEIPT` line with private
per-call timings, request and result digests, projected scope and Search
execution. Check complete matched samples, pinned publications and execution
route before aggregating nearest-rank p95 per repository. The frozen whole-repo
default Search workload can measure ordinary latency. Its requests cannot
nominate the path-qualified explicit lexical repair. The injected Windows
`window_search_synthetic_repair_latency_stress` selector measures triggering
calls separately.

### Wider Search shortlist coverage

Run the paired Search collector with a fixture launched under the private
`wide_shortlist` profile. After the lifetime closes, authenticate the
retained service log and pass its `AIRK_SEARCH_SHORTLIST` events to
`search_shortlist_audit.py` using `--trace` and `--trace-sha256`.
Pass the frozen cohort, off arm and focus arm with their pins and name
a fresh private `--output` JSON file. The audit matches every query to
its publication and verifies the selected citations against both
actual responses and the ordinary Focus permutation. It reports
coverage and ranks in the full shortlist, the semantic part and each
returned arm. Keep the trace and reports under the private run root.

The private `wide_cutoff` profile uses the same paired collector with
the `AIRK_SEARCH_CUTOFF` service trace. It requires one new event from
each frozen query and exact publication, eight unchanged held hits,
and four candidate hashes. The collector validates the full native
Focus receipt on those four and checks the final two returned positions
against the permitted projection. The comparison reports accepted
CUDA applications and cutoff replacements. A failed or partial score
keeps the deterministic picks and cannot count as an accepted trial.

### Adaptive Search result count

Launch the private `adaptive_results` profile and use the same
`search_focus_ab.py collect`, `compare`, and `cumulative --step 8`
commands. The frozen 20 wire requests already omit `limit`; the
ten-hit compatibility field is the baseline cutoff. The harness admits
up to 20 hits only for a verified adaptive lifetime and an omitted limit.
It checks the returned text bytes, unique paths and complete ordinary
Focus permutation. The cumulative report keeps separate measures at
rank three, rank ten and across the full response. The original cohort
and accepted Step 5 pair keep their original identities.

### Recorded follow-up Search and indexed reads

Use `followup_search_replay.py` with the pinned development cohort, archived
pass index, settled control handle and ready matched arm handle. Supply the
SHA-256 of each input and choose the service's matching `--profile`.
The collector replays the archived sent arguments for Search and indexed
reads and writes a fresh private JSON report. It preserves archived order,
response mode and failure status, and rechecks the ready publication and
scope after replay. Run the original and adaptive profiles on the same
service image and frozen publications. Compare labeled coverage per
repository, keeping Search and indexed reads separate. Use `--target` to
reduce a loss to an exact repository, scenario and Search call ordinal
under an intermediate profile.

### Matched native embedding query routes

Use embedding_route_search_ab.py only on a private, idle, settled
Windows CUDA fixture. Pass the pinned development cohort, the closed
reference handle, and the reopened Ready handle. Name one frozen
repository/slot with --case. The script requires a live CUDA route at
admission, observes a transition to CPU and back to CUDA around the same
vector-only request, then restores the original resource configuration.
It checks the full admitted citation order and publication. The result
does not supply independent vector coordinates or per-row writer-route
provenance.

### Query-time path prior

Run path_prior_pilot.py collect on the same settled pair and test image
under none and baseline_path_prior, with optional model stages off in
both. Supply the pinned cohort, private held-out freeze manifest, closed
reference and live handle. The collector checks the explicit CPU route,
replays each ordinary request three times for p95 latency, and issues one
separate top-40 request under the same scope. The held-out cases are never
queried by this development collector.

Use path_prior_pilot.py compare with the two pinned results and their closed handles and reuse receipts. Require a net
gain of at least six top-40 essentials, preservation of every original
top-ten essential, and query p95 within 1.10x for each repository. The
pilot reuses the same writer and publications, so it runs no builds of
the corpus and produces no new index bytes. Do not open held-out probes
without a qualifying development finalist.

### Independent source anchors and closed matrix ranking

Run docx_source_anchor_audit.py with the pinned native capture input,
binding, Focus-off report, fidelity report and closed source handle.
It checks source-file hashes and independent OOXML paragraph and table
anchors for the captured DOCX text. Keep the output private.

Run closed_matrix_cross_route.py prepare with the pinned development
cohort and one frozen repository/slot. Give its exact UTF-8 query file
and SHA-256 to the ignored native MiniLM smoke through
AIRK_MINILM_FP16_PROBE_QUERY and AIRK_MINILM_FP16_PROBE_QUERY_SHA256.
The optional receipt holds exact CPU and CUDA query coordinates under
the strict original model, placement and runtime pins. Then run
closed_matrix_cross_route.py compare with the same case, the native
probe receipt hash, the closed writer handle and its matrix SHA-256.
The comparator uses independent double-precision dots over live
committed rows. Its rank agreement describes the selected closed matrix.

For a single-member stored vector, audit_committed_vector.py authenticates
its source span, committed key and physical row in the closed publication.
Use prepare to write only the exact query input, keep original bytes and
newlines, and run the same native probe. Use compare to report actual
coordinate agreement under the retained numeric tolerance for both routes.


### Gather Context development comparator

The Gather Context tools freeze an evaluator-only reference from the Windows
complete-evidence disposition, the two versioned walkthroughs and the scenario
freeze. They reopen the archived source ranges and check their exact bytes.
Author step counts keep each author's recorded units. The reference retains the
original trace text and marks its coverage limits. A source-authenticated wider excerpt covers a required range it contains. Annotated alternative
locations require independent source review.

Use the checked Windows shell from the repository root. With the archived
campaign in `$campaign`, run the following read-only preflight.

~~~powershell
$runner = 'scripts/arbiter-answer-eval/gather_context_replay.py'
$disposition = '4e0e6eedd013e5db5972804e37a20195ba141f9a46d6fbd6f184a77cc23fd0ec'
python -B $runner prepare-spec --campaign-root $campaign --disposition-sha256 $disposition --verify-presentations
~~~

Append `--output $spec` to preserve the derived spec. Preflight all output paths
and their parents with the checked execution procedure before writing, and
audit the new outputs afterward. Use fresh paths in the private campaign.
Neither command overwrites an existing result.

~~~powershell
python -B $runner freeze-reference --campaign-root $campaign --spec $spec --output $reference
python -B $runner compare --reference $reference --control $control --candidate $candidate --output $comparison
python -B $runner report --comparison $comparison --unjudged --output $diagnostic
~~~

The comparison accepts captures with the same spec SHA-256, the exact frozen
case roster, the observed scope and each case's disposition. Keep actual
actions, delivered source witnesses and metrics with their units. Use null for
an unavailable measurement. Provisional routing and byte coverage can be
reported with `--unjudged`. A report using `--judged $judged` requires the same
spec digest and a verdict for every expected case and arm.

The ordinary source adapter exposes bounded list, literal and range reads
over one authenticated export. Its matching algorithm reports scan scope and
distinguishes an incomplete scan from a complete scan with clipped output.
The presentation module verifies the original archived delivery against the
successful actor's recorded dispatch. It can reorder the same passages using
the ordinary reply's part citations. The controller supplies one approved arm
to the isolated Codex actor and retains the observed calls and replies. It
must preflight the executable, scope and fresh owned directories, then audit
child and cache outputs before consuming the receipts. The exact tool offer
requested by the driver is recorded. Historical trace annotations and
independent reference obligations stay with the evaluator.

The offline preflight makes no hosted calls. A fresh native capture and the
matched hosted comparison require their own verified runtime and session
setup. Product qualification remains subject to the Windows review criteria.

For a full ordinary-tools export check, add
`--verify-exports-with-git (Get-Command git).Source` to the preflight. This
compares every exported file to the archived Git stream and checks the
original archive digest and path roster. A missing retained tar can be
regenerated in memory from the receipt's checkout and pinned commit.



The native capture command reads a live, settled control or candidate with
both optional stages disabled. Use the same frozen spec for both arms. Pass
the current admitted handle and the paired service image SHA-256. Prepare a
fresh private capture directory and check its receipt parents and files.
The command retains an exact reply and a normalized case record for each
task, then writes `capture.json` after the final publication and stage check.
Use that file as the arm input to `compare`.

~~~powershell
python -B $runner capture --campaign-root $campaign --spec $spec --arm control --output $controlDir --handle $handle --handle-sha256 $handleSha --native-sha256 $serviceSha
~~~

The fresh diagnostic actor uses GPT-6.2 Sol medium for ordinary source-tool
reads, original archived evidence, and regrouped archived evidence. A
private source snapshot and run specification bind the actor inputs. It
runs one app-server writer at a time in the approved isolated home based on
the observed cache race. It defaults to 24 external tool calls. Use
`--tool-call-limit 12` to reproduce the original limit. An over-limit
attempt is refused and the controller retains the case and its refusal in
the roster. The verified tool evidence byte budget and deadline apply at
either call limit. Use `--case bookbuilder-C2` for a representative case.
Omit the case selector and use `--arm ordinary --tool-call-limit 24` for an
all-20 comparison against the recorded 12-call ordinary arm. Compare
original and grouped delivery using the frozen 12-call archived arms.
The dedicated judging command
reopens the completed actor captures and runs two fresh masked Astra medium
sessions per eligible result with the existing rubric. Set `--jobs 4` for guarded cohorts after the actor run settles.

~~~powershell
$pwshExe = (Get-Command pwsh).Source
$gitExe = (Get-Command git).Source
python -B scripts/arbiter-answer-eval/gather_context_diagnostic.py --campaign-root $campaign --run-root $actorDir --disposition-sha256 $disposition --expected-sid $sid --pwsh $pwshExe --git $gitExe --case bookbuilder-C2
python -B scripts/arbiter-answer-eval/gather_context_judge.py --campaign-root $campaign --actor-root $actorDir --run-root $judgeDir --actor-spec-sha256 $actorSpecSha --disposition-sha256 $disposition --expected-sid $sid --pwsh $pwshExe
~~~

The caller creates and audits fresh run directories before either command.
The diagnostic compares evidence use. Native release qualification uses the
separate frozen product comparison and review criteria.

### Gather Context loss stages

`gather_context_loss_stage.py` reads delivered Gather Context replies and
reports, for each essential note, the furthest stage its location reached:
opened by a source read, listed by another read and never opened, present in
the reply at other lines, or absent from the reply. It uses the harness's
line-overlap rule and needs no service and no model. The stages describe what
a reply shows. They do not prove why a read was or was not chosen.

Inputs are the private scenario folder (`<repository>/<slot>.json`) and a
folder of `<repository>-<slot>.reply.json` MCP results. The output is a table
on standard output and, with `--output`, a new JSON file that is never
overwritten.

~~~powershell
python -B scripts/arbiter-answer-eval/gather_context_loss_stage.py --scenarios (Join-Path $campaign 'scenarios') --replies (Join-Path $campaign 'passes/gather-context-native-candidate-final-r1')
python -B -m unittest discover -s scripts/arbiter-answer-eval -p 'test_gather_context_loss_stage.py'
~~~

### Arbiter pair probe

`arbiter_probe_cases.py` and `arbiter_pair_probe.py` test a Qwen3 reranker
checkpoint outside AIRK, before any export. The first builds evaluator-side
pair groups from the private scenarios, the pinned source exports and
delivered replies. The second scores them with PyTorch and Transformers and
reports, per use, how often the right candidate ranks first.

| Use | Query | Right candidate | Wrong candidates |
| --- | --- | --- | --- |
| `passage` | The task | An essential note's own lines | Delivered passages that overlap no note |
| `action` | The task | A path, range and first lines of a note's location | The same description of an unrelated delivered passage |
| `coverage` | One essential fact | The note's whole range | The first part of that range, and another note's range |

The reference notes locate the right candidates. They are evaluator
knowledge and never reach a product prompt. The probe uses the publisher's
prompt and reads the `yes` against `no` probability at the last position.
It needs CUDA and does not fall back to CPU. It is not the product runtime
and says nothing about an AIRK export. `--precision 4bit` loads the weights
through bitsandbytes NF4, which approximates a 4-bit build and is not the
delivered quantization.

Variants. `arbiter_probe_cases.py --query-mode clauses` cuts the task into
clauses by a fixed rule and scores each candidate against every clause,
keeping the highest score. `--query-mode fact` uses the evaluator's own
statement of each need and is an upper bound that no product prompt may
use. `--head-lines` sets how many lines describe a read,
`--publisher-instruction` uses the publisher's default instruction for
passages, and `--roster` builds AIRK's one-pass choice among eight options
together with the same options as pairs. `arbiter_pair_probe.py --precision
block` rounds every linear weight in blocks (`--bits`, `--block`,
`--clip-search`) and expands it to FP16 before the run, which stands in for
block-wise weight storage expanded at load. It accepts several `--pairs`
files with one `--output` each on a single model load.
`arbiter_pair_report.py --result <file> --other <file>` reports recall in
the first places, a separation measure and the agreement of two results.

Run it from a private virtual environment that holds `torch`, `transformers`,
`accelerate` and `bitsandbytes`. Keep that environment, the downloaded
checkpoint, the pairs and the results in the private campaign folder. Both
commands refuse to overwrite an output.

~~~powershell
python -B scripts/arbiter-answer-eval/arbiter_probe_cases.py --scenarios (Join-Path $campaign 'scenarios') --sources "munarium=$munarium" "bookbuilder=$bookbuilder" --replies $replies --output $pairs
& $venvPython -B scripts/arbiter-answer-eval/arbiter_pair_probe.py --model $model --pairs $pairs --output $result --precision fp16
python -B -m unittest discover -s scripts/arbiter-answer-eval -p 'test_arbiter_pair_probe.py'
~~~

### Caller needs on real indexes

`gather_context_needs_run.py` sends each chosen task to a ready fixture
lifetime twice through the native Answer tool: alone, and with the `needs`
and `anchors` a calling agent wrote. It keeps each reply as
`<arm>/<case>.reply.json`, the shape the loss-stage script reads, and a
`run.json` with the requests, the model stages observed, whether each job
was reused and how many sub-needs the caller stated. A reused job means the
request was not gathered for, so that arm is void. It is a development
diagnostic, not a judged pass.

~~~powershell
python -B scripts/arbiter-answer-eval/gather_context_needs_run.py --handle $handle --scenarios (Join-Path $campaign 'scenarios') --needs $needs --budget-from $settledCase --output $out --cases munarium-C3 bookbuilder-T2
python -B -m unittest discover -s scripts/arbiter-answer-eval -p 'test_gather_context_needs_run.py'
~~~

### Single-stage Arbiter loop prototype

`arbiter_loop_prototype.py` runs the single-stage loop outside the AIRK
runtime, to settle the design before it is built in the kernel. One model,
Qwen3-Reranker-4B in FP16 through PyTorch, does every model job. For each
task it takes the caller's needs and anchors and, through a ready fixture
lifetime's own read tools:

1. fetches candidates with one search per need, per anchor and for the task;
2. judges every need against its candidates;
3. reads the project's guidance files and the files beside each need's best
   passages, reads around those passages, and looks up the names the model
   chooses from them;
4. delivers each need's best passages inside one byte budget.

Its switches are the experiment: `--second-pass` adds a stricter judgment
that breaks ties among relevant passages, `--relative` keeps a passage by
its share of the need's best score, `--settled` stops fetching for a need
that has strong evidence, `--shares` gives each need its own part of the
budget, and `--floor` and `--keep` are the fixed alternatives. It never
reads a scenario's notes. It writes `<case>.reply.json` for the loss-stage
script and `<case>.trace.json` with every judged candidate.

`arbiter_loop_misses.py` is evaluator-side: for each essential note it
reports whether the passage was delivered, fetched and judged (with its
score and rank), found only in the same file, or never fetched.

The prototype needs the private environment with PyTorch and the downloaded
checkpoint. It is a development diagnostic, not product code and not a
judged pass.

~~~powershell
& $venvPython -B scripts/arbiter-answer-eval/arbiter_loop_prototype.py --handle $handle --scenarios (Join-Path $campaign 'scenarios') --needs $needs --model $model --output $out --second-pass 30 --relative 0.5 --settled 0.6 --shares --cases munarium-C3 bookbuilder-T2
python -B scripts/arbiter-answer-eval/gather_context_loss_stage.py --scenarios (Join-Path $campaign 'scenarios') --replies $out
python -B scripts/arbiter-answer-eval/arbiter_loop_misses.py --scenarios (Join-Path $campaign 'scenarios') --traces $out
python -B -m unittest discover -s scripts/arbiter-answer-eval -p 'test_arbiter_loop_prototype.py'
~~~

### Agent cost comparison

`agent_cost_run.py` runs one acting agent on one task and records what the
session cost. It is the measure of the Gather Context strategy of
27 November 2026: the result is the percentage lower model cost with the
tool, guarded by a result that is no less correct.
[Strategy](../../docs/arbiter/retrieval-strategy-combined.md#strategy-from-27-november-2026) · [Measure](../../docs/arbiter/answer-evaluation/rubrics.md#gather-context-comparison-from-27-november-2026)

- A session is headless Claude Code in a fresh private copy of the
  repository snapshot, with Read, Grep, Glob, Edit and Write and nothing
  else. It has no shell.
- `--arm plain` offers those tools only. `--arm tool` also offers the one
  Gather Context tool through `gather_context_mcp.py`, with the name,
  description and input schema the build under test lists, and the server
  guidance given in `--instructions-file`. No first call is prescribed and
  no argument is forced.
- Tool calls reach the evaluation fixture by native name in the service's
  default response mode.
- The session folder holds `session.json` (the agent's own reported cost
  and four token counts, round trips as distinct model requests, times,
  tool uses by name, and each Gather Context call's seconds and reply
  bytes), `stream.jsonl`, `answer.md`, `changes.patch` and, in the tool
  arm, `gather/` with every call's arguments and raw reply. The private
  copy of the snapshot is removed after the patch is taken.
- It does not judge. Correctness is judged afterwards against the task's
  frozen truth.

~~~powershell
python -B scripts/arbiter-answer-eval/agent_cost_run.py --task $task --snapshot $snapshot --arm plain --model claude-sonnet-5-5 --output $plainOut
python -B scripts/arbiter-answer-eval/agent_cost_run.py --task $task --snapshot $snapshot --arm tool --model claude-sonnet-5-5 --handle $handle --repo munarium --instructions-file $guidance --output $toolOut
python -B -m unittest discover -s scripts/arbiter-answer-eval -p 'test_agent_cost_run.py'
~~~

`session.json` also records the bytes each tool returned to the agent
(`tool_result_bytes`) and the share that came from its own file tools
(`own_read_bytes`). A reply the client refuses as too large shows as a
small error notice here, not as the reply's size.

`narrow_scenarios.py` checks and freezes the 7 narrow tasks of each
repository (4 coding, 2 architecture, 1 writing). Input: the private
`scenarios-narrow/<repository>/N-*.json` files of schema
`airk.private.narrow-scenario/1` and the repository snapshot. `check`
verifies that every truth item names a file and lines present in the
snapshot; `freeze` runs the same check and writes `freeze.json` with the SHA-256
of every task file.

`agent_cost_batch.py` runs a whole series and reports it. Input: the
campaign folder, a series name, a model and the arms. Output:
`<campaign>/agent-cost/<series>/<task>.<arm>.r<k>/` per session and
`report.json`. `run` skips a session whose folder exists, so an
interrupted series resumes. `report` prints the median cost and round
trips per task and arm and the percentage lower cost with the tool; the
combined figure counts a narrow task four times a broad one.

~~~powershell
python -B scripts/arbiter-answer-eval/narrow_scenarios.py check --tasks $campaign\scenarios-narrow\munarium --snapshot $snapshot
python -B scripts/arbiter-answer-eval/agent_cost_batch.py run --campaign $campaign --series baseline-sonnet-r1 --model claude-sonnet-5-5 --arms plain --repeats 3 --workers 3
python -B scripts/arbiter-answer-eval/agent_cost_batch.py report --campaign $campaign --series baseline-sonnet-r1
~~~

`agent_cost_judge.py` lays a series' sessions beside each task's frozen
truth and stores the reviewer's verdicts in the series'
`verdicts.json`. It does not judge.

### Cheap checks between kernel changes

A cost series is the measure and is dear. Three scripts answer narrower
questions for little or nothing.

- `gather_context_call_replay.py` replays the Gather Context calls that
  acting agents wrote, with no agent. `collect` takes each task's first
  call from a series; `run` sends them to a lifetime in the default and
  the full mode and places every located essential truth item: carried as
  a passage, named, named nearby, file named, gathered only, or missed.
  Output: both replies per task and `replay.json`.
- `index_recall_probe.py` looks each truth item up by its own name through
  the index's definition lookup, exact lexical search and semantic
  search. It separates "the index cannot find the place" from "the kernel
  never asks for it".
- `gather_context_oracle.py` builds the brief a perfect retrieval would
  return, from a task's truth and the snapshot: locations, source text and
  searched absences, never the truth's own analysis. `agent_cost_run.py
  --arm oracle` serves it to the agent in place of the service, which
  measures the most any reply could save.

~~~powershell
python -B scripts/arbiter-answer-eval/gather_context_call_replay.py collect --campaign $campaign --series tool-firstcall-r1 --output $calls
python -B scripts/arbiter-answer-eval/gather_context_call_replay.py run --campaign $campaign --calls $calls --handle $handle --output $replayOut
python -B scripts/arbiter-answer-eval/index_recall_probe.py --campaign $campaign --handle $handle --output $recallOut
python -B scripts/arbiter-answer-eval/agent_cost_batch.py run --campaign $campaign --series oracle-sonnet-r1 --model claude-sonnet-5-5 --arms oracle --handle $handle --instructions-file $guidance
python -B scripts/arbiter-answer-eval/agent_cost_batch.py report --campaign $campaign --series oracle-sonnet-r1 --baseline baseline-sonnet-r1
~~~

### Topical index prototype

Research tooling for
[topical-index-research.md](../../docs/arbiter/topical-index-research.md):
whether a small map of files plus reads of the live files serves an agent
better than an index of file contents. It is a prototype for measurement
and not product code.

- `topical_index.py build` makes the map of one repository folder: per text
  file its role, the names it defines with their lines and its area words,
  and inverted tables from word to names and to files. No embeddings and
  no file text. Output: `<snapshot>.map.json`.
- `live_gather.py` answers a Gather Context call from the live files and
  the map, in the brief layout with a census section first. `replay`
  scores it on recorded agent calls with the same placement as
  `gather_context_call_replay.py`.
- `agent_cost_run.py --arm live --live-map <map>` serves that reply to an
  acting agent; `agent_cost_batch.py --arms live --maps <folder>` runs a
  series.

~~~powershell
python -B scripts/arbiter-answer-eval/topical_index.py build --source $snapshot --output $maps\$snapshotName.map.json
python -B scripts/arbiter-answer-eval/live_gather.py replay --campaign $campaign --calls $calls --maps $maps --output $liveOut
python -B scripts/arbiter-answer-eval/agent_cost_batch.py run --campaign $campaign --series live-sonnet-r1 --model claude-sonnet-5-5 --arms live --handle $handle --maps $maps --instructions-file $guidance
python -B -m unittest discover -s scripts/arbiter-answer-eval -p 'test_live_gather.py'
~~~

### Model-dose experiment

How much local inference the cost reduction needs is measured before the
4B model is put in the runtime. The model's choice is applied between the
service and the acting agent, and the result is the agent's cost. Timing
in this tooling is not a measure.
[Plan](../../docs/arbiter/retrieval-strategy-combined.md#strategy-from-27-november-2026)

- `arbiter_judge_service.py` loads Qwen3-Reranker-4B once (FP16;
  `--bits 8` rounds the weights to 8 bits and expands them to FP16) and
  scores pairs for every session over 127.0.0.1. Input: the checkpoint
  folder. Output: a state file with its address; `GET /stats` gives the
  judgments made, seconds and peak GPU memory.
- `gather_context_dose.py` replaces the `passages` and `omitted` of a
  brief reply with the model's choice among the passages the full reply
  records for each need, spending `dose` judgments a call. Nothing else in
  the brief changes.
- `gather_context_mcp.py --judge <state.json> --dose N` applies it to each
  call; `agent_cost_run.py` and `agent_cost_batch.py` pass both through. A
  fault in the step leaves the service's own brief in place and is logged.
  `session.json` records the dose, the judgments made and the calls it
  was applied to.

~~~powershell
python -B scripts/arbiter-answer-eval/arbiter_judge_service.py --model $checkpoint --bits 8 --state $judgeState
python -B scripts/arbiter-answer-eval/agent_cost_batch.py run --campaign $campaign --series dose150-sonnet-r1 --model claude-sonnet-5-5 --arms tool --handle $handle --instructions-file $guidance --judge $judgeState --dose 150
python -B -m unittest discover -s scripts/arbiter-answer-eval -p 'test_gather_context_dose.py'
~~~

### Comparing topical ranking experiments

Run `python -B focus_rank_trial.py <campaign> baseline score-only sibling-test project direct-doc direct-passage spread all-locations all-spread short-spread` from this folder.
The runner reads the two frozen source snapshots, topical maps, recorded first calls and scenario notes under the campaign directory. Redirect stdout to a fresh private JSONL receipt. Each row gives one task and rule, ranks for the located reference files, the first six files, and the focused replay classification for each located essential note. Every condition starts from the same retained language rule. Scores use the same classifier and census treatment as `live_gather.py replay --layout focus`. Multiple conditions share exact term scans within a task, so use separate single-condition runs for timing.

The score-only trial gives extra second-hop terms a weight of 0.15. Sibling-test and project links use 0.15 of the strongest reached source score and introduce no lines. The document trial multiplies a matched document's score by the reciprocal of its usual role weight when an explicit anchor, quote or named identifier matched. Direct-passage uses the number of those terms in a range as its primary sort key. Spread gives each of the first six files one opportunity to supply a passage under the existing byte budget. All-locations presents the original ranked ranges to focus before the full reply trims them. All-spread combines that input with spread. Short-spread then limits each candidate range and merge to the existing 14-line passage size. Run `python -B -m unittest test_focus_rank_trial` for the synthetic controls.

### Tracing passage losses

Run `python -B passage_stage_trial.py <campaign>` for the control. Add `--nominate-files` to alternate original file leaders with each recorded need's best lexical match. This experimental ordering uses the relative rarity of words in accepted search terms and path words. It runs after the second hop and before the sixteen-file cutoff. The focused candidate uses the existing four ranges per file, six-file layout and 14,000-byte passage budget.

Redirect each invocation to a fresh private JSONL receipt. Each task row contains first-six paths, reference-file ranks and a stage trace for each located essential note. The raw and accepted fields indicate a literal hit inside a primary or alternative reference interval before and after term filtering. Expanded and merged use all qualifying candidates in the top sixteen. The six-file fields restrict those pools to the first six ranked files. Cut, trim, baseline and all_spread use the same placement classifier as the frozen replay. A range can reach the reference from a nearby hit, so raw-hit counts and range coverage are distinct measures. Run `python -B -m unittest test_passage_stage_trial` for synthetic controls.

### Measuring passage coverage headroom

Run `python -B passage_budget_oracle.py <campaign>` from this directory. Redirect stdout to a fresh private JSONL file. The runner verifies the retained all-spread reply on each frozen call, then applies the same range builder to the first 40 ranked files. Every comparison uses up to six files, four ranges per file and 14,000 UTF-8 bytes of exact passage text, including newlines. The first-six and first-40 pools each have a version restricted to the usual first four ranked ranges per file and a version offering every merged range. Only the offline scorer and optimizer see the reference notes.

The solver optimizes distinct fully qualifying notes and, separately, distinct notes with any qualifying or partial overlap. It retains the cheapest witness for each attainable note set at each quota, first inside one file, then across files. Each receipt includes selected ranges, their bytes and covered note IDs. The replay classifier checks each witness. `python -B -m unittest test_passage_budget_oracle` compares the solver with exhaustive enumeration.

### Local Qwen file reranking

The candidate uses Qwen3-Reranker-4B to score each of up to 40 files. Its fixed instruction is:

> Given a coding agent's task, determine whether this repository file contains evidence needed to complete it.

The exact [chat template and pair format](arbiter_pair_probe.py) wrap this instruction with a system request for a yes/no judgment. [The file scorer](qwen_file_trial.py) supplies the entire task, each need, and each anchor on separate lines as the query. The document starts with the repository-relative path and adds a labeled block per candidate range with up to 480 characters from that range. A file without a selected range contributes its path alone. The [scoring implementation](arbiter_loop_prototype.py) compares the next-token logits for lowercase yes and no and sorts files by the resulting yes score. No answer generation is required. The agent-facing AIRK skill guides the calling agent and is separate from this input.

The loopback service collects aggregate judgment and clipping counts. Its ordinary request handler does not persist every rendered per-file prompt. A source-based reconstruction should identify the exact call arguments, source bytes and scorer revision, and be labeled as a reconstruction.

Run `python -B qwen_file_trial.py <campaign> <local-checkpoint>` with the provisioned CUDA Python environment, offline model settings and an owner-checked private JSONL destination. The first record identifies the GPU, load time and quantization. Each task record includes the pre-rerank file pool with model scores, paired reference ranks and note classifications, exact passage bytes, model scoring seconds, control gather seconds and token-clipped pair count.

The model sees the recorded task, needs and anchors. Its file input contains the path and the first 480 characters from each of the existing four strongest ranges, with source locations. Qwen3-Reranker-4B scores one pair per file with a 1,024-token limit, batches of eight, and 8-bit block-rounded linear weights expanded to FP16 on CUDA. Score ties preserve original file order. Files below the candidate pool retain their order. Both arms use the all-spread selector and original byte limit. Per-task control results must match the frozen all-spread receipt. Scoring time includes tokenization and GPU inference. The replay shares deterministic scans between arms, so control and model times are recorded separately.

For a passage-budget comparison, run `python -B qwen_budget_replay.py <campaign> <candidate-bytes>`. The script reuses the file scores in `replay/qwen-file-top40-r1.jsonl`, verifies the original file pool and 14,000-byte control on every call, then reuses the same candidate ranges at the requested cap. Stdout contains per-task note changes, actual passage bytes at each cap and aggregate classifications. No model is loaded.

### Paired per-need prompt and citation replay

Run `python -B qwen_need_trial.py <campaign> <local-checkpoint> --output <fresh-private-jsonl>` for the 20 historical development requests. The replay pins each request's 40 original file IDs and the 6-file, 14,000-byte passage budget. Bookbuilder uses the sanitized snapshot, rejects the two excluded file paths before loading source and verifies that every eligible pooled file matches the original bytes. Raw sanitized deterministic ordering and historical differences are included alongside the paired control. `qwen_replay_conformance.py` authenticates 11 checkpoint files, the CUDA FP16 model with 252 block-32 rounded layers, and the tokenizer and prompt wrappers. The runner records historical score and order differences alongside the current joined control.

To continue the two-task pilot, run `python -B qwen_need_resume.py <campaign> <checkpoint> --resume <original-paired-jsonl> --preflight-only`. Replace the last option with `--output <fresh-merged-jsonl>` for the actual continuation. The runner verifies the pinned hash and identities of the two original rows, the original launcher source hashes, both frozen input receipts, all twenty scenario and map digests, the pilot model inputs, and the model receipt after loading. It copies the original bytes into a fresh output before scoring the remaining eighteen tasks.

- `control` uses the original joined query, file instruction and 480-character range excerpts.
- `per-need` scores the same 40 files for each need. Stable descending score orders feed a round-robin selector. Each need nominates its highest-ranked remaining file in every round.
- `fixed40` assigns original file position modulo need count and keeps one real judgment per file. Exact input matches reuse previously computed model scores. Fresh independent timing controls on Bookbuilder A1 and Munarium A1 report score and order agreement.
- `labeled` adds Task, Need and Exact strings labels to the fixed allocation. `direct-wording` changes only the instruction to ask about direct or partial evidence. `direct` changes the document to one short, line-complete source excerpt with path, lines and an indexed declaration if its name is present on the indexed line. Its response links each need only to delivered original ranges enclosing the scored excerpts. Other full-file nominations carry no per-need passage claim.
- `no-anchors` removes the explicit anchors from the ordinary fixed-allocation file query. Two of the twenty frozen calls supply no anchors.

Each task row records the actual file pool, card and source digests, per-pair scores and wrapped-input digests, a decoded model input per arm, scoring time, pair and token-clipping counts, delivered citations and historical reference-note classifications. Model time for a cached arm covers its actual incremental work. `prompt_need_audit.py` independently grades the normalized, delivered lines using its frozen mapping. Run `python -B qwen_need_costs.py <raw-jsonl> --output <fresh-summary-json>` to total logical pairs, actual scorer executions, clipping, wall and model times, historical drift and both independent timing controls. After scoring, `python -B qwen_need_opportunity.py <campaign> <frozen-need-references> <paired-jsonl> --output <fresh-json>` compares reference availability across the full pool, modulo-assigned files, nominated ranges, model-visible short excerpts and delivered need links. All development calls are retrospective.

### Expanding source ranges without displacing original evidence

Run `python -B bundled_range_extension.py CAMPAIGN SCORED_JSONL REFERENCES FREEZE FRESH_OUTCOMES` to compare exact bundled delivery, zero-padding merge-only, eagerly merged ±8/±16 source lines, and spare-only expansion. Run `python -B bundled_range_report.py OUTCOMES FRESH_SUMMARY` for exact gained and lost need/note IDs by task, byte limit and stratum. Both read the original frozen development sources. The preliminary wire comparison uses its historical thin envelope. The postselection development sensitivity `python -B bundled_postselection_headroom.py CAMPAIGN FRESH_OUTPUT` authenticates the selected 14k bundled-plus-spare reply under each full-frame cap, retains its complete passage list, then tries whole skipped ranges in scored file order under a 20k passage allowance. It excludes transfer data and records source ranges, paired reference gains, bytes and original/final frame hashes.

For the provenance-bearing finalist envelope use `python -B finalist_envelope_replay.py CAMPAIGN FROZEN_STUDY_DIRECTORY FRESH_OUTCOMES`. The two admitted manifests select the preregistered explicit caps or the genuine no-override default. The runner rebuilds the 14,000/20,000-byte pre-wire candidate lists from the preserved scores, authenticates the 14,000-byte rows against original citations, and fits each through the same Gather transport renderer. It reuses earlier repository-bound grant metadata for offline frame measurement. Each outcome records complete-wire SHA, passage SHA, actual support links, full-source reference coverage, bytes and render time.

`finalist_spare_context.render` is the opt-in normal-path wrapper. It keeps all originally delivered ranges and all prior model-supported need links, then tries one neighboring complete line on each side in original order for up to sixteen rounds. It accounts for both JSON escaping layers, Unicode, line-number digit changes, per-need citation copies and stdio framing. A second pass through the authoritative renderer verifies the final size and original passage count. Run `python -B -m unittest test_finalist_spare_context test_finalist_gather_contract test_finalist_route` from this folder.

For the protected-leader replay, run `python -B qwen_leader_replay.py <campaign>`. It reuses the 800 saved scores, verifies the plain-Qwen controls and reports the range-cut and unrestricted-byte classifications for the five lost notes. The protected leader was rejected in Round 1.

For the live trial, start `arbiter_judge_service.py --model <local-checkpoint> --bits 8 --state <private-state.json>` in the provisioned CUDA environment. Pass `--live-layout qwen-focus --judge <private-state.json>` through the cost batch or single-session runner. The live MCP backend scores the current request and uses the retained all-spread selector. `qwen_live_parity.py <campaign> <state> <task-id> <private-log-dir>` checks the complete file order and compares the stdio reply with the frozen-score replay, excluding only elapsed time.

On Windows, `--checked-windows` enables the same-human fixture preparation, Edit/Write preflight and post-write hooks, and the pre-diff ownership audit in `checked_cost_fixture.ps1`. The checked runner needs a new session folder beneath an existing verified campaign series directory. The user authorizes external dataset transfer before paid sessions.

## Gather Context skill experiment

The evaluation-only airk-eval plugin contains the portable gather-evidence SKILL.md. Pass --skill-mode explicit or --skill-mode natural to agent_cost_run.py to load it. Explicit mode asks the agent to invoke the skill. Omitting the option preserves the original control. Verify skill discovery, invocation and successful tool results in stream.jsonl. Compare patches on the frozen source with matched controls.

Run `python -B skill_session_evidence.py <series-directory>` to measure located essential notes shown by Gather and numbered Read results before the first edit. The report also counts subsequent Read calls and successful skill results. The all_notes measure also includes numbered matching and context lines from Grep. File listings and unnumbered snippets provide no line-coverage credit.
## Testing the shipping AIRK skill

Use `agent_cost_run.py --product-tools --skill-mode natural` with the normal task,
snapshot, repository, output and live fixture handle arguments. Use `--arm tool`
for native Gather Context, `live` for the retrieval prototype or `oracle` for
source selected by the evaluator. Omit `--skill-mode` for the matched control.
On Windows use `--checked-windows`. The handle must index the supplied snapshot
and advertise the current seven public names. The harness copies the shipping
`crates/airkctl/skills/airk-tools/SKILL.md` into a session-local Claude plugin
outside the working checkout, then verifies its bytes. It uses the unified Rust MCP initialization guidance and leaves the task prompt
alone. Inspect `session.json` for client-visible tools, skill digest, actual
calls and completion, then grade the patch independently. The synthetic CLI
double in `product_skill_smoke_cli.py` supports a wiring check only. It returns
one canned definition and cannot measure retrieval quality or patch correctness.

For matched live versus oracle sessions, add `--product-http` to both commands.
The adapter obtains initialization guidance and all seven tool definitions from
the running fixture's scoped loopback MCP endpoint. Each session records the
catalog digest, fixture handle digest and selected index. Six tools forward
their calls to that endpoint. Gather Context uses the selected experimental
backend. Keep the same snapshot, agent model and skill mode in both arms.

For a reviewed Munarium test-only patch, run `check_munarium_patch.ps1` with
`-Session`, `-Snapshot`, `-Python` (the frozen client's pytest environment)
and a fresh `-Output` directory. It applies the patch to isolated test files
and retains pytest output, exit status and hashes. Review the resulting test
coverage against the task independently. If a test depends on the repository
layout or changes files outside the supported test tree, verify it in a full
copy of the same snapshot before assigning a verdict.

### Verifying generated tests and attributing failures

Grade the original generated patch in a fresh checkout with the frozen
dependencies. Run the full changed test module with its sibling cases. Record
collection errors, selected counts, failures and the patch digest. A passing
single case is useful diagnostic evidence. The full-module result determines
the execution verdict. Review what the tests assert separately from whether
they run.

For tests that exercise multiple clients or modes, share immutable scenario
data. Construct resources that a consumer can mutate, bind or exhaust inside
the case or handler that owns them. For example, a mock HTTP transport can
store status codes and construct a response for each request:

```python
def scripted_transport(status_codes):
    remaining = iter(status_codes)

    def respond(request):
        return httpx.Response(next(remaining))

    return httpx.MockTransport(respond)
```

Create a new scripted transport for each test case. The same principle applies
to iterators, readers, streams and other consumable test inputs. If a case
passes alone and fails with another case, run each separately and run the pair
in both orders. The checked Munarium grader accepts `-ProbeA` and `-ProbeB`
with exact pytest node IDs from changed modules. Each probe records the actual
nodes, order and exit status alongside the primary full-module result.
Preserve both traces and investigate which object survives
between cases. Re-run the full module after a repair.

For a retrieval comparison, retain the first-pass patch and independent
correctness score even when the failure is in a generated test. Record the
failure mechanism separately from tool exposure. Check which passages the
solver actually saw before editing and whether relevant evidence was missing,
misapplied, or never requested. Use an independently working reference patch
and a known failing patch when validating a new grader.

For a repair experiment, give both arms the same verification opportunity.
Send the failing test IDs and traceback, keep the task and assertions fixed,
and allow one repair turn. Run the entire changed module again and check the
behavioral assertions. Report first-pass and repaired outcomes, additional
round trips and cost separately. A first-pass-only benchmark remains a
first-pass measurement; an offline hand repair establishes a cause, not a
model's ability to fix it.

The checked paired repair workflow uses one archived patch per case and two
fresh sessions. Freeze the case IDs and original session, patch and pytest log
digests in the series design. Run `prepare_repair_case.ps1 -Mode Stage` on
each case and `-Mode Verify` to compare its complete snapshot with the frozen
source manifest. Run the original changed modules with
`check_munarium_patch.ps1 -TraceFirstFailure` to capture the first failing
short traceback without changing test order. Use the preparation script's
`-Mode Prompts` with that diagnostic log. The generated `blind.json` and
`feedback.json` share the original task and neutral repair instructions.

Run `agent_cost_run.py --arm plain --checked-windows` with each task file and
its case snapshot. Grade each result with `check_munarium_patch.ps1`, passing
the original frozen snapshot and the archived `-ParentSession` alongside the
new session and a fresh output directory. The grader applies both deltas in
sequence and records the combined patch, a test inventory before repair,
changed assertions or parametrizations, and the full pytest result.
Independently review changed expectations or coverage before declaring a
repair correct. An empty repair delta leaves the first-pass patch in place.
After final verification, `prepare_repair_case.ps1 -Mode Cleanup` removes the
case's disposable source copy and retains the design, digests, prompts and
results.

## End-to-end workspace verification

Prepare a fresh checked session with `checked_cost_fixture.ps1 -Mode Prepare`.
For a source-editing comparison, give all arms copies of the same immutable
baseline with the same source exclusions. Register each AIRK session's actual
`work` directory as its own watched index. Keep the index data and the session
handle outside `work`. The handle records that checkout, the index ID, native
service identity and its source-deny rules. Use `agent_cost_run.py
--prepared-work --checked-windows` with the immutable baseline as `--snapshot`.
The runner checks its contents against the fresh work directory and leaves
externally prepared work in place for the owner to retire the index and clean up.

Use `--arm tool --product-tools --product-http` to forward all seven tools to
the scoped native HTTP endpoint. Use `--arm live --product-tools --product-http
--live-layout qwen-focus --judge <state>` for the candidate. Give both AIRK arms
`--skill-mode natural` when testing the shipping skill. The candidate handles
Gather Context and forwards the six other calls. Before each Gather call it
checks the native index's eligible paths at a ready publication. Reuse of the
complete path inventory requires a matching fresh first page. It hashes the
current eligible text files, reparses changed bytes, and omits deleted files.
A new file enters the inventory when its native publication includes it. File
reads across concurrent edits do not form an atomic multi-file snapshot. The
private Gather receipts include inventory and capture measurements. Use
`--arm plain` for the comparison with ordinary file tools.

For coding tasks pass the same private `--verification <profile.json>` to
each arm. This adds `mcp__verification__run_tests` and lets the acting agent
select tests, inspect their output, edit and verify again. A `pytest` profile
contains the existing Python `runtime` and an array of public client test
`modules`. Agents can select an entire configured module or exact pytest
node IDs. The reviewed options run offline client tests with the session's
edited source and the installed pytest-asyncio plugin. A `node-cases` profile
contains the installed Node `runtime`, one dependency-free TypeScript
`module`, its named `export` and public `cases` with `name`, `args` and
`expected`. These checks execute the public examples using native TypeScript
stripping. A module's complete Vitest suite and independent grading require
separate evidence. Omitting selectors runs every configured public check.

The test worker uses fixed executable arguments and a session-local temporary
directory. Its Python audit hook controls ordinary offline file access,
network calls and process creation. It is designed for trusted benchmark code
and does not provide OS isolation for hostile native extensions. The Node
worker uses filesystem permissions and a dependency-free VM context. Each
call has a 120-second deadline and a 2 MiB raw output ceiling. The agent sees
up to 48 KiB with explicit truncation. Inspect `verification/<n>/output.log`,
`result.json` and the session's `verification` summary for selectors, raw
output hashes, duration and process status. The transcript includes each tool
call in the agent's ordinary token, cost and round-trip totals. Private grading
and correctness checks remain outside the verifier.


## Comparing the six-task end-to-end panel

The historical panel stopped after 14 of the 18 planned actor sessions. Use `--historical-spend` with the same design, series and a fresh output path to audit incurred costs and observed tool exposure. Four engineering product cells are missing. The historical service baselines prevent a three-arm product comparison.

After all 18 sessions finish, generate a private performance and correctness
report from the frozen design, agent transcripts, local verification receipts
and independently scored answers:

```text
python -B panel_performance.py --design <frozen-design> --series <private-series> --output <new-report.json>
```

Run from this directory. Use `--without-grades` for a performance-only report
while final grades are pending. The report verifies the six tasks and three
arms, task bytes, agent-visible tool and skill configuration, verifier profile
and observed model usage. Each task has separate dollars and round trips for
ordinary tools, native AIRK and candidate AIRK. Paired comparisons include
candidate versus native, both weighted mean per-task savings and the ratio of
weighted costs, and grades gained or lost on the same task. Broad and narrow
means have weights 1 and 4. Actor wall time includes any in-session verifier
execution. Model API time and local verifier time are reported separately;
parallel sessions overlap. Setup, indexing and independent grading lie outside
the reported actor cost and runtime.

For the four frozen final-text E2E-r1 research tasks, add
`--research-frozen-index <E2E-r1/native-state/frozen-eligible-r3.json>` to
the checked prepared-work native HTTP command. Use the repository key from the
freeze (e.g. `bookbuilder-v2`). Preserve the common verification profile and
natural product skill in both arms. The native registration remains bound to
the qualified archive. The candidate builds its map from the separate work
copy. Before and after the actor, the runner opens a new scoped native read,
checks every eligible path and source file digest against the receipt in the
registered source, baseline and work copy, and compares the entire sanitized
baseline and work tree. All pages of one inventory must carry the same grant
fingerprint. Across fresh sessions, compare the publication and every public
scope field except the grant-specific fingerprint, retaining both originals.
A changed scope, write tool call, workspace change or
empty answer invalidates the research result. See `session.json` under
`research_frozen_index` for both observations and the validity flag. Coding
tasks continue to require a native registration bound to their own work copy.

### Qualifying a writable Windows workspace

Stage each editable case from the authenticated diff base with the checked Windows fixture procedure. Use `checked_cost_fixture.ps1 -Mode CopySnapshot -ExcludeExact <paths>` when the archived repository has exact source-policy exclusions. This filters each excluded name before copying its bytes. Register the resulting case worktree as a separate native index, apply the corpus source policy, complete semantic indexing, and enable its native watcher. The solver and native source must resolve to the same directory.

Run `native_workspace_handle.py --handle <live-parent-handle> --setup <case-setup.jsonl> --work <session/work> --frozen <eligible-manifest.json> --repo <repo-alias> --output <new-case-handle.json>` in the checked environment. It reads the actual native registration, watch, source policy and semantic discovery state. It hashes every eligible working file through a complete scoped path inventory and requires its manifest to match the immutable benchmark. A hybrid or vector probe must use that same publication. The output contains only the case registration and records the qualification observations. Keep this handle and its source trees in private campaign artifacts.

For a CUDA lifetime that also hosts registered writable worktrees, pass `--reuse-settled --mutable-workspaces <roster.json> --mutable-workspaces-sha256 <digest>`. Each roster entry pins the setup receipt for its distinct editable checkout. The native catalog must identify that checkout and its separate data directory. The fixture records the startup job identities and permits subsequent indexing only for those registrations. Native retirement must be acknowledged before earlier job receipts for an owned workspace may disappear. A frozen-only lifetime continues to require an unchanged source-job history.

### Need-specific range nominations

Run the local GPU evaluation with `python -B qwen_range_choice_trial.py CAMPAIGN CHECKPOINT --paired MERGED_JSONL --output NEW_JSONL`. The driver requires a complete, unique twenty-task paired receipt, the original caller freeze, eligible source bytes and the authenticated Qwen3-Reranker-4B checkpoint. It reuses the frozen forty-file pool and its source ranges.

For each need, the selector ranks ranges by shared identifier and natural-language terms weighted by inverse document frequency. Reciprocal-rank fusion combines this ranking with the original file rank. One range per file gets a first nomination before additional ranges from the same file. Need rosters take turns offering a range. The 40-judgment condition is a prefix of the 80-judgment condition. A scorer card contains a line-complete excerpt of up to 480 characters chosen for its lexical evidence, while the caller receives its full original range when the six-file and 14,000-passage-byte limits permit. Each returned range cites its source and preserves every need that nominated it. A nomination is candidate evidence. It does not certify that the need is answered.

The private JSONL records the actual 80-pair batch time, model identities, both delivery conditions, score and input hashes, a decoded example, omitted range reasons and exact scored/returned intervals. The 40-pair result reuses the first 40 scores; this run provides no independent latency measurement for that condition. Independent source and reference grading is separate.

To test generation beyond the existing nominated ranges, add `--generate-ranges` and use a fresh output. This arm checks up to 4,096 seed lines per file at evenly spaced positions, using five-line neighborhoods to rank need-specific matches outside original ranges. At most two nonoverlapping source units per file per need proceed to ranking. Each unit follows declaration or heading boundaries when available, with a 60-line window for longer units. Old and generated ranges take turns in each need's roster; the scorer, number of judgments, evidence budget and assembler remain matched. The receipt records all generated unit and seed locations, including units never scored, for separate candidate-availability and delivered-evidence grading.

### Finalist Gather request and reply checks

The live finalist adapter in `finalist_gather_contract.py` accepts a task, caller
needs, anchors and deliverable. Call `reply_cap(arguments)` before map refresh or
scoring. It uses Core's emitted Answer fixtures to admit the default budget or a
complete budget with a different `max_bytes`. An unsupported job control,
verification override, projection or work-limit override raises
`UnsupportedRequest` for the experimental bridge to report as a tool error.
The other six tools continue to use their native routes.

Pass the selected complete ranges, their scored subranges, caller need numbers,
actual native path-inventory publication and scope fingerprint, the current
workspace repository, JSON-RPC request ID and stdio framing to `render`. Its
whole-frame limit is the smaller of the caller's byte limit and 131,072 bytes.
Every returned citation identifies the current file's raw hash and its displayed
LF-normalized passage hash. The publication identifies path eligibility. Native
indexed-blob verification requires a separate native observation. Need status
describes delivered candidate evidence, and the omission count includes the
ranges dropped during selection and framing. If even a bounded refusal cannot
fit, the adapter returns no frame. Exercise the two codecs locally with
`python -B -m unittest test_finalist_gather_contract test_passage_reply_budget`.

### Single-stage companion qualification

Run `python -B single_stage_companion_probe.py HANDLE PRIVATE_OUTPUT.json` in the checked Windows evaluation shell with a ready model-free companion service. It exercises all six native companion tools on a development Munarium file, leaves the Gather route unused, and saves complete local replies plus the dispatch and warm observer counts before and after. Inspect the default search reply's `execution.served_mode` and record the search/embedding resources separately from the Arbiter model. Cross-check service identity, disabled model policies and lease with the fixture's admission receipt. Use a fresh output path for each invocation.

### Blinded CLI regression matrix

`blind_json_command_cases.ps1 -Work <checked-fixture> -Plan <private-json>
-Python <verified-python.exe> -Output <fresh-receipt>` runs a frozen input matrix
against a reviewed Python command in an isolated copy. The checked artifact
directory must contain a `.blind-cli-disposable` marker. The plan identifies
the relative entry point, JSON data path, baseline data SHA-256 and an array
of case names, input records and expected exits. The runner restores and
hashes the original data in a finally block and retains actual output,
tracebacks, exit codes and executable identity. Grade diagnostic content
against the predeclared rubric. Keep actor identity and condition outside the
grading packet, and use the same frozen case matrix for every submission.

### Combined file and need scoring

`joint_evidence_replay.py CAMPAIGN PAIRED RANGE_SCORES WIRE_BASELINE OUTPUT` replays the bundled 40 file judgments and the original 40 need-and-range judgments. Use `paired-complete.jsonl`, `range-choice-v1.jsonl`, and `finalist-range-envelope-r1/outcomes.json` from the same frozen working set. For the native no-override sensitivity, use the matching `finalist-range-default-r1/outcomes.json` baseline and pass `--native-default`. The output path must be new. This study uses cached Qwen scores from two independently constructed input batches. It measures no new inference latency.

At whole-reply caps of 8,192, 14,000, and 20,000 bytes, the replay checks the byte identity of the bundled reply with up to 16 lines of spare context. It then tests attaching at most one individually scored lead per need. The strict policy protects every widened incumbent range. The reserve policy protects the initial incumbent ranges and subsequently widens into remaining space. Both try an existing range containing the scored excerpt first, then a distinct source range for an unrepresented need. A yes-token preference above one half merely makes a candidate eligible. Each JSONL row retains the exact wire frame and positive scored links for independent grading. Run `python -B -m unittest test_finalist_joint_evidence` from this directory for the protection, budgeting and link checks.

`session_first_attempt.py SESSION NEW_PATCH` reconstructs the first saved patch submitted to public verification after edits. Successful Edit/Write receipts must reproduce the final archived diff exactly. It returns first-attempt token counts only when streamed per-message usage reconciles to the final invoice. Preserve the per-session invoice and common-price recalculation separately.

### Frozen bundled finalist

`range_choice_live.propose(repository, arguments, score)` runs the deterministic pool and scores at most 40 file cards in one batch. It nominates complete ranges from the first 16 ranked files, fits a six-file, 14,000-byte passage budget, and returns candidates for `finalist_spare_context.render`. That renderer fits the complete reply to the caller's actual limit before using spare bytes for up to 16 neighboring lines on each side. All caller needs remain individually unscored. The source ranges and scores for each card are retained in the private audit.

`verify_bundled_finalist.py CAMPAIGN PAIRED DEFAULT_ENVELOPE OUTPUT` checks every original prompt digest, selected range and default whole-frame digest using the original deterministic candidate lists. `python -B -m unittest test_range_choice_live` separately exercises real extraction with a 250-file in-memory repository.

### Prospective single-Arbiter session

Use a fresh, checked `SESSION/work` copied from the authenticated baseline. For coding it must be the actual native registration root and published before launch. The local preflight binds the companion service instance, disabled Focus and Context stages, empty native model observers, and a verified Qwen3-Reranker-4B scorer instance. The selected policy runs one bundled query over up to 40 eligible file cards, preserves separate task-level evidence attribution, and widens retained passages by up to 16 neighbor lines per side under the real frame cap and 14,000 passage-text bytes.

```text
python -B agent_cost_run.py --arm live --model claude-sonnet-5-5 --max-round-trips 80 --checked-windows --prepared-work --skill-mode natural --product-tools --product-http --live-layout qwen-finalist --finalist-freeze POLICY_FREEZE.json --judge VERIFIED_SCORER.json --companion-admission COMPANION_ADMISSION.json --handle SESSION_HANDLE.json --repo REPOSITORY --task FROZEN_SOLVER.json --snapshot IMMUTABLE_BASELINE --output SESSION
```

For coding append `--verification FROZEN_PUBLIC_PROFILE.json` on both matched arms. For read-only research append `--research-frozen-index ELIGIBLE_RECEIPT.json` on the AIRK arm; an authenticated before/after scope, unchanged checked tree and no edits are required. The matched ordinary arm uses `--arm plain` with the same actor, limits, working copy and task-specific verifier. Independent graders receive anonymous patches and source-cited answers. The private release record lists exact scenario and profile hashes, eligibility, source snapshots, service and scorer identities.

`single_stage_live_probe.py --handle SESSION_HANDLE.json --freeze POLICY_FREEZE.json --judge VERIFIED_SCORER.json --admission COMPANION_ADMISSION.json --work DISPOSABLE_MUNARIUM_CANDIDATE/work --baseline IMMUTABLE_BASELINE --output CHECKED_NEW_PROBE_DIR` runs the model-bearing local stdio path without Sonnet. Prepare an empty checked output directory and `gather` subdirectory, preflight the output files and dispose of the controlled source change only after verifying restoration and native publication. The probe uses a previously exercised development symbol, validates typed unsupported and malformed calls, saves exact wire frames and measures source freshness across the edit.

After a settled prospective session, use `stage_blind_session.ps1 -Session SESSION` to stage anonymous first and final submissions from the archived patch and tool events. The script keeps the phase mapping private and reuses a packet when both submissions are identical. After independent grading, run `python -B single_stage_panel.py DESIGN SERIES NEW_REPORT.json` to authenticate the freeze, graded inputs and invoices, recover tool order and compare raw and common-price costs under equal-task and fourfold-narrow weighting. Run both commands through the checked same-human procedure.

### Coding sessions turn by turn (agent study)

`session_study.py` supports the study in `docs/arbiter/back-to-rust.md` section 5 and its record in `docs/arbiter/agent-needs-study.md`. Input: one or more session folders, or folders that hold them (each session has a `stream.jsonl`). Output: one line a session, a totals line, and with `--json FILE` the full records. It classes each round trip by the tools used, prices it at one price from its own token usage, splits the session into discovery, writing, verification and final answer, and counts read waves, files first read late (newly found or already shown), repeated reads and files first read after editing began. It runs no model and judges no correctness.

```text
python -B session_study.py CAMPAIGN/agent-cost/baseline-sonnet-r1 --json NEW_RECORDS.json [--detail]
```

### Session tests for .NET and Rust, and task candidates (agent study)

`session_verify.py` profiles of kind `dotnet-test` and `cargo-test` give a study session a `run_tests` tool over a repository's own tests. A profile is JSON: `{"kind": "dotnet-test", "runtime": "<dotnet.exe>", "projects": ["src/Tests/Unit/X.Tests.csproj"], "timeout": 600}` or `{"kind": "cargo-test", "runtime": "<cargo.exe>", "packages": ["api_types"], "manifest": "server/Cargo.toml", "target_dir": "<absolute folder outside the session>", "timeout": 900}`. The agent selects a listed project or package, optionally followed by `::` and a test-name filter; it never supplies command text. .NET packages are restored from the machine's cache only and Cargo runs offline. These two kinds build and run the edited checkout under the launching account and are not a sandbox, unlike the `pytest` and `node-cases` kinds. Pass the profile with `agent_cost_run.py --verification PROFILE.json`.

`study_task_candidates.py --repo FOLDER [--limit 400] [--max-files 25] [--json FILE]` lists non-merge commits that changed source together with tests, newest first, with the files touched and a narrow or broad label. A study task's snapshot is such a commit's parent and its independent check is the commit's own tests. The script reads Git history only; tasks are chosen and written by hand. Plan and record: `docs/arbiter/agent-needs-sessions.md`.

`study_task_check.py --task TASK.json --repo FOLDER --work NEW_FOLDER` proves a study task's check before the task is used. A task file (`airk.private.study-task/1`, private, under the campaign folder) names a base commit, a solution commit, hand-written check files to lay over the checkout, the selectors to run and a test profile. The script makes clean copies of both commits with `git archive`, lays the check files over each, runs the selectors through `session_verify.py` in its unguarded mode, and requires the base to fail and the solution to pass. It writes `TASK.check-proof.json` beside the task and exits non-zero when the check is not sound.

A study task may also start from a newer commit with one change taken back out, for history whose own dependencies are no longer installed: give `"revert": {"commit": "<sha>", "paths": [...]}` and `solution_commit` (usually the head), and omit `base_commit`. `study_task_check.py` then builds the base copy from `solution_commit` with that commit's changes to those paths applied in reverse (`starting_tree`), and the solution copy is `solution_commit` itself.

A build-kind profile may carry `"env": {"NAME": "value"}` (up to eight upper-case names) for settings a repository's tests need, such as the address of its own local test database. The profile's author sets them; the acting agent cannot. Names that steer the tool chain (`PATH`, `NUGET_PACKAGES`, `CARGO_HOME` and similar) are refused.

Two more ways to form a study task's starting copy, both applied to `solution_commit`: `"start_edits": [{"path", "find", "replace"}]` (each `find` must occur exactly once; the file's own line endings are kept) and `"start_delete": [paths]`. They take one behavior out of the newest commit by hand, with the repository's existing tests as the check. A test-writing task uses `"check": {"kind": "mutation", "selectors": [...], "mutants": [{"id", "path", "find", "replace"}], "profile": {...}}`; `study_task_check.py` then proves the task is fair, meaning the existing tests named by the selectors pass on the starting copy and under every mutant.

Run `pwsh -File stage_heron_tracing.ps1 -Series SERIES -Roster ROSTER_JSON -Judging BLIND_DIRECTORY` under the verified Windows user. Each output path is a new anonymous tracing packet containing an answer, its frozen rubric and the snapshot for checking citations. Give only that packet to the independent judge. The adjacent private mapping and verdict directories stay with the coordinator. Repeating staging verifies and skips packets already queued.

Use `python -B heron_report.py SERIES --match SERIES_NAME=plain,cover-only --judging BLIND_DIRECTORY` to report settled Heron sessions. It reads local series journals, receipts and transcripts. The JSON on stdout separates billed spend from the common token price, coding from tracing, and completed test subprocesses from returned tool results. Supply one `--match` per series. Billed spend includes sessions the delivery check rejected. Effectiveness includes only fully graded task/repeat groups with all requested arms present in the admitted journal. Optional tracing verdicts are matched to the exact blinded packet and answer.

Windows projects that reference the xUnit Visual Studio adapter run with shadow copying disabled inside their isolated session checkout. Both configured target frameworks still execute. Zero discovered tests cause a failing exit. Heron reports retain historical net48 adapter discovery failures and their original grades outside matched effectiveness totals.

An actor-only .NET verification profile may set `allowed_selectors` to exact `project.csproj::Namespace.Class.Method` entries from one project. Omitting selectors runs that list. Explicit selectors must belong to it. Hidden grading continues to use the frozen task's own profile and selectors.

`study_session.py prepare --task TASK.json --repo FOLDER --snapshots FOLDER` builds what every session of a study task starts from: `tree/` (the starting copy), `solver.json` (the instruction, nothing about the check), `profile.json` (tests the agent may run) and the repository's guidance file, and prints the `agent_cost_run.py` arguments that use them. `study_session.py grade --task TASK.json --repo FOLDER --session SESSION --out NEW_FOLDER` copies a finished session's `work`, lays the hidden check over the copy and runs it through `session_verify.py`; a test-writing task must also leave the product code unchanged and catch every planted fault; a research answer is written beside its rubric for a person to judge. `agent_cost_run.py --guidance-file FILE` (repeatable) places project guidance before the task and records its digest in the session receipt. A `cargo-test` profile always builds in the session's own folder (`"target_dir": "session"`) and may name Cargo `features`.

For Heron, start one private `heron_fixture` and freeze the task snapshots before launching the series. Keep the series and fixture under `artifacts/`; only one runner may spend against a given ceiling. Each native treatment uses a separate checked working copy. The fixture's response must identify that root, its successful publication revision, and the resolved settings digest and values for the selected profile. `cover-only` disables the map; `small-map` and `default-map` use scales of 0.5 and 1. All three enable covering tests and disable related-code additions. The child process selects its profile with `AIRK_ASSIST_PROFILE`. Each paid actor receipt correlates the init and result session IDs with the service’s private summary trace, checks the profile, digest and shadow state, and retains counts, reasons, bytes and maximum elapsed time by event. A map arm requires a nonempty native addition at the coordinator’s session start. Cover-only requires a disabled map at that event and can finish with no additions. Missing treatment evidence invalidates the session while retaining its billed cost. Use a directory of reviewed, visible verification profiles for the checked ServiceWire tasks. Name each override `<task-id>.json`. This changes only the actor's verification surface. The grader continues to use the original task specification.

```powershell
python -B scripts/arbiter-answer-eval/study_series.py --series $part1 --snapshots $snapshots --repos $repos --tasks $tasks --heron-part 1 --arms plain cover-only --heron-fixture $fixture --airkctl $airkctl --actor-profiles $profiles --repeats 1 --ceiling 25 --reserve-per-session 1
python -B scripts/arbiter-answer-eval/study_series.py --series $part2 --snapshots $snapshots --repos $repos --tasks $tasks --heron-part 2 --arms small-map default-map --heron-fixture $fixture --airkctl $airkctl --actor-profiles $profiles --repeats 1 --ceiling 20 --reserve-per-session 1
```

On Windows, checked arms pin Git for Windows `bin/bash.exe` and request hook lifecycle events. Hook command paths use the ordinary drive form (for example, `D:/...`). The first ServiceWire pilot treatment passed a verbatim Windows path through Git Bash. Its native start timed out and produced no service trace. This billed pilot remains in the phase spending total and is excluded from cost-effectiveness comparisons; the corrected comparison uses a fresh matched pair.

For the G1 timing comparison, first run the deterministic paired replay on the sealed candidate against the same registered root and revision with fresh sessions. Its `cover-only` profile enables `hooks.covering.onRead`; `edit-only` disables that setting, keeping the map and related additions off and covering facts enabled. All four fixture profiles report the effective value as `covering_on_read`. Once the renewed standard Part 1 G1 pair is graded, run `run_heron_pair.ps1` with the **same Part 1 series, task servicewire-G1, repeat, roster, fixture, runtime, reservations and frozen predecessors**, adding `-G1TimingReplay $passedPairedReplay`. This runs one additional edit-only actor under the same $25 ledger and $1 actor cap. Its receipt references the exact early receipt, grade, replay and seal. The report separates `g1_same_binary_timing` from the primary plain-versus-covering totals and includes the extra actor in spending. One independent actor per condition is descriptive evidence; the free replay holds the event sequence fixed. For exact hook text in the two timing conditions, pass `--arms cover-only edit-only --task servicewire-G1 --repeat N` to the text exporter.

Export the exact text captured in the Heron client transcript after Part 2. Run from the repository root in the checked human shell with `$part2` pointing to the settled series, `$roster` to its frozen matched task roster, and `$freshPrivateReport` to a new directory under `artifacts/` with an existing parent. Repeat `--repeat` for additional paired repeats.

```powershell
python -B scripts/arbiter-answer-eval/heron_hook_text.py --series $part2 --roster $roster --repeat 2 --out $freshPrivateReport
```

For Part 2, `heron_hook_text.py --series SERIES --out FRESH_PRIVATE_DIRECTORY --arms small-map default-map` exports both exact startup payloads, one-based stream references, and a line diff. The manifest records each arm's first successful explicit Read result for a source file in its own working tree. Shell commands and searches remain available in the transcript. Missing receipts or startup responses are reported separately; matching bytes establish that the actor received the same map under both settings.

Refresh the private cross-series dashboard after new settlement or independent grading. Pass the original and replacement series in order and each scheduled repeat. The dashboard includes unsettled cells, failed hook records, exact downloadable text, the first subsequent assistant decision, grades, billed cost and separately reserved spend.

```powershell
python -B scripts/arbiter-answer-eval/heron_map_dashboard.py $original $replacement --roster $roster --judging $judging --repeat 1 --out "$study/part2-map-review"
```

Add `--pilot PRIOR_PILOT_SERIES --ranking QUALIFIED_4B_SERIES` to place the earlier task-level results below the map comparison. The report identifies unadmitted partial actors and includes their observed hook text and receipt cost outside matched outcomes. Missing partners retain unknown exposure.

For Part 1, pass the ordinary series and add `--covering`, using the output folder `part1-hook-review`. The early versus edit-only G1 actor has its own timing section. A settled plain receipt is checked for unexpected context additions and compared to the cover-only actor's exact texts.

The [ServiceWire hook replay](heron_g1_hook_replay.md) replays the frozen read, search and edit sequence without a model call. The [hook ranking comparisons](heron_ranking.md) cover the fresh native Focus controls and the separate source-bound 4B trial.

For the predeclared a17 pair, use the frozen roster from `prepare_heron_4b_actor.ps1` and the qualified study service. Both actors start with the same prompt and source. Start the pair while the study broker is serving and the private fixture is ready.

~~~powershell
./scripts/arbiter-answer-eval/run_heron_pair.ps1 -Roster $a17Roster -Task servicewire-rank-a17 -Part 1 -Repeat 1 -Series $studySeries -FrozenPredecessor $closedPart1 -Study4BProof $proof -Fixture $fixture -Airkctl $cli -Repositories D:/code/Github -SourceVolumeReservation 2GB -CacheVolumeReservation 2GB
~~~

The $25 Part 1 ceiling includes the closed predecessor and both actors. The paired report uses `--match Heron-part1-4b-r1=study-no4b,study-4b`. Keep `proof.json`, its sibling receipts and the two actor streams together when reviewing which intervention reached each actor.

Open `index.html` for the small-map and default-map columns by task/repeat. Navigation links each block to its exact UTF-8 text file and client transcript line. The manifest records source hashes, native session IDs, hook IDs, byte and line counts, empty responses, incomplete/failed calls, ambiguous overlapping observers and missing arms. Text comes only from decoded `hookSpecificOutput.additionalContext` in successful client stdout. A service count alone supplies no text. No final concatenated model prompt is visible in this transcript. For a single old pilot use `--arms cover-only --task servicewire-G1 --repeat 2` with a fresh destination. The owner-audited writer creates new files and verifies their byte hashes. Model-free controls: `python -B -m unittest test_heron_hook_text` in this directory.

When changing candidate builds, close the previous series with `stop-after-pair` and wait for its writer to exit. Use separate fresh series directories for renewed Parts 1 and 2. Pass `-FrozenPredecessor $oldPart1` on **every** Part 1 invocation of `run_heron_pair.ps1`. For direct study runs use `--frozen-predecessor $oldPart1`, repeating the option for each closed series charged to the same phase. A phase with no predecessors needs no carryover argument. The new series pins the native fixture receipt, phase ceiling and every predecessor session’s identity and charge in private `budget-scope.json`. Each actor admission rechecks these inputs and includes all settled calls, including invalid treatments. An unsettled stream or changed predecessor stops admission. The Windows runner holds a per-series lock throughout a pair.

To launch a freshly built matched native fixture, use the checked human shell, approved private output locations, reserved disk and the verified `agent_hooks` test executable staged with the matched `airk.exe` and `airkctl.exe`. Keep the originating Cargo target and its exact `airk.exe` intact: the test harness checks the compiled-in binary path. Set `AIRK_HERON_FIXTURE` to a fresh empty private fixture directory and the child temporary directories to the approved private temp path. The native entry point is `& $verifiedAgentHooksTest heron_fixture --exact --ignored --nocapture`. Retain its PID, stdout/stderr, candidate file hashes and the ready publication; the pair wrapper verifies the matching `native-receipt.json` and live PID before charging an actor. The integration owner creates the fixture's `stop` file to shut it down.

Each Heron invocation passes the lesser of the remaining phase funds and the per-session reserve to the actor's `--max-budget-usd`. `run_heron_pair.ps1 -CeilingUsd N` overrides the plan's default phase ceiling ($25 for Part 1, $20 for Part 2) when the user has raised it, passing `--user-raised-ceiling` to `study_series.py`, which accepts only a ceiling above the default and at most $200; use it only on a fresh continuation series whose `-FrozenPredecessor` list carries every earlier series charged to the phase. Use disjoint part folders for independent phase ceilings. The runner stops on an unsettled stream, invalid publication, failed actor or missing grade. A completed incorrect answer retains its measured grade. Tracing answers retain the rubric for human review. Tests for these admission rules are in `test_agent_cost_run.HeronAdmissionTest`.

`study_series.py --series FOLDER --snapshots FOLDER --repos FOLDER --tasks TASK.json ... --repeats 2 --ceiling USD [--count-spend FOLDER ...]` runs a study series one session at a time: it prepares each task's starting copy if needed, runs a plain-arm session, grades it and appends a line to `FOLDER/series.jsonl`. It skips sessions already logged, and stops before a session when the summed `cost_usd` of the counted series plus `--reserve-per-session` would pass the ceiling. `agent_cost_run.py --keep-work` leaves a session's checkout for grading.

`session_measures.py --series FOLDER [--json FILE]` applies the study's six transcript measurements (late facts by kind, waste, finding against understanding, carried context, repeats, verification) to every logged session, by the rules in `docs/arbiter/agent-needs-sessions.md` section 12. It prints one line a session and totals by repository, task kind and width.

## Back to Rust: Phase 0 and Phase 1 study tools (28 November 2026)

For [back-to-rust.md](../../docs/arbiter/back-to-rust.md) sections 5.8 and 5.9.

- `hook_probe.py measure --output <new folder> --event SessionStart|PostToolUse --text-file <exact addition>` runs a no-addition control and the exact addition at one event, each twice in a row (cold, then cached), and writes every request's provider usage and the treatment-minus-control deltas to `measurement.json` (section 4.6). A control hook still fires and logs, adding nothing.
- `hook_probe.py run --output <new folder> [--calls A B C D]` probes Claude Code hook delivery in a synthetic folder with harmless markers: flag-level and project-level hooks, context at each event, sub-agents, a deliberate timeout and the prompt cache. `hook_probe.py hook ...` is the hook command the client runs.
- `study_reversible_sources.py --repo <folder>` lists candidate commits whose source changes alone reverse at head (task drawing).
- `study_task_check.py` now records, in each proof, the lines that say which tests failed (`summary`).
- `session_verify.py`: an unselected pytest run runs the listed modules present in the checkout, so a task may list a hidden check module that only grading lays back.
- `study_hook.py --config <file>` is the Gecko hook: a hand-written map at session start (with `[[path|name]]` entries rendered only when the file exists in the working folder) and, after an edit, the test files that use the names the edited file defines, with the `run_tests` selectors that run only those. It never adds a fact twice and fails open. `agent_cost_run.py --study-hooks <config>` installs it as SessionStart and PostToolUse hooks; `study_series.py --arms plain map map-tests --maps <folder>` runs the three Gecko arms back to back and writes each session's hook config, state and log beside it. Tests: `test_study_hook.py`.
- `covering_tests_accuracy.py cases|measure|score --out <folder>` measures the native code-to-test map against the tests that fail when a proven task's change is taken out (step 1.7). `measure` runs the ignored kernel test `measure_covering_tests_on_a_repository_copy` (`crates/airk-kernel/tests/covering_tests_measure.rs`) once per repository export; `score --clean` writes `score.json` and removes the exports.
- `catalog_verify.py clone|measure|evidence|clean --out <folder>` checks the test-run catalog by reading one public repository per language family (step 1.8): shallow clones (nothing from them is built or run), the native recognition report (`measure_test_recognition_on_a_repository_copy`), and the repository's own CI and documentation lines that run tests, for a reader to compare with the catalog's commands.

For the Phase 6 client delivery probes, run `python -B client_hook_probe.py run --client codex --work-root <new synthetic folder outside any repository> --output <new private receipt folder>` from this directory. Use `--client copilot` for the Copilot CLI or `--calls A B` to select calls. The collector resolves the client on PATH or uses `AIRK_PROBE_CODEX` or `AIRK_PROBE_COPILOT`. Each call retains hook inputs, client output, exit status and the synthetic workspace under the private receipt folder.

On Windows, `run_heron_pair.ps1 -Roster <roster.json> -Task <id> -Part 1 -Repeat 1 -Series <part-one-private-folder> -Fixture <live-fixture-folder> -Airkctl <matched-airkctl.exe> -Repositories <checkouts-folder> -SourceVolumeReservation <bytes> -CacheVolumeReservation <bytes>` runs one matched pair, checks its frozen task and prepared receipt, samples both volumes once a second and saves the observed minima beside the series receipts. Part 2 uses its own series folder. Run one pair at a time and choose reservations from measured task sizes and active build reservations.

For the ServiceWire passage ablation, run `heron_source_window_ablation.py --frozen <frozen-score-inputs.json> --tree <authenticated-ServiceWire-tree> --parser <pinned-CSharp-probe.dll> --output <new-score-inputs.json> --evidence <new-source-audit.json>` with Python -B. The Windows diagnostic DLL exports the tree-sitter C API and tree_sitter_c_sharp from the pinned 0.25.10 core and 0.23.5 grammar. The model-free script preserves the four original case prompts and candidate order, and appends up to 1,536 bytes of assertion and neighboring source lines from the same enclosing method. Its inputs exclude the grade keys. Use heron_score_intents.py to score the new passages.

The source-grounding study is a test-only Rust module in the core prompt
extractor. Run `cargo test -p airk-core --lib source_grounding_ -- --include-ignored --nocapture`
with `AIRK_GROUNDING_STUDY_ADMISSION` pointing to the private signed r4b
`four-case-literal-r2/admission.json`. It compares current bounded clues with
up to eight terms found in verified candidate method names, using two fresh,
process-local keyed fingerprints per eligible prompt word. It reports source
terms and unrelated-scenario match counts. It also exercises independent
CamelCase, credential, quotation, session-isolation and input-bound controls.
Neither the ordinary hook nor the paid actor fixture uses this study.

Run `heron_pause_settled.py --fixture FIXTURE --series SERIES [SERIES ...]` from the verified human shell to list completed Heron scopes with dispensable vector work. Add `--apply` to pause each eligible private project and request native cancellation for vectors already running. Capture its JSON lines in the private campaign receipt. Eligibility requires a terminal successful actor stream, matching journal and grade, an authenticated private service binding and vector-only outstanding work. Native project resume remains available for later maintenance.

[Surface token measurement protocol](surface_token_measurement.md) covers the three advertised tool definitions and each hook addition under cold and cached provider requests.

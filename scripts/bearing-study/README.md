# Bearing actor study tooling

The legacy actor and replay commands target retired native surfaces and are kept as a study record.

These scripts prepare and assess the [integrated actor comparison](../../docs/history/campaigns/bearing/actor-study-design.md). The [agent-study harness](../arbiter-answer-eval/README.md) runs the actors. Only the actor and judge commands make paid model calls. The arm probe runs the installed `airkctl hook claude-code` locally.

The task book, keys and every output are private. Pass their paths as arguments and write outputs outside any checkout. No tool here prints a task text or key content.

Python 3.13, standard library only. Run each script as the verified human with `python -I -B scripts/bearing-study/<script>.py`.

## Pieces

| Script | Input | Output |
| --- | --- | --- |
| `bearing_arms.py` | Current `agent-settings.json`, the frozen S1 switch list and settings catalog, the candidate's `airkctl` and control folder | A settings file with profiles `bearing-s0` and `bearing-s1`; a probe of each arm's digest; `arms.json` and `product-hooks-S0.json`/`-S1.json` for `agent_cost_run.py --product-hooks`; a per-session check |
| `bearing_tasks.py` | The sealed task book and keys folder | One `solver.json` per task with a `manifest.json` (no task text), the seeded counterbalanced `schedule.json`, and `freeze.json` with the hashes of every frozen input |
| `bearing_exposure.py` | A finished session folder and a frozen class file | `exposure.json`: each client-visible addition with its class (a Bearing case, ordinary or unclassified), size, hash and the first newly issued action |
| `bearing_replay.py` | Finished S1 session folders, their private indexes, the arm pins, the class file and a running candidate pair | Counts by task, arm and S1 case switch, with ordinary additions and native hook outcomes |
| `bearing_harms.py` | A finished session folder, the pinned checkout and an optional scope file | `harms.json` and a blind Markdown sheet of candidate harms; grader verdicts; attribution after unblinding; the S1 stop rule |
| `bearing_judge.py` | An actor's `session.json`, its sealed key and a hidden-check result where applicable | One blind packet, charge and verdict in a fresh private judge folder |
| `bearing_opportunities.py` | Retained Arbiter streams, verifier receipts and starting snapshots | Phase 1 failure-link counts by task, repository and runner |

| `bearing_pilot_prove.py` | A private folder of pilot tasks (a `task.json`, patches and hidden check files each) and a clone of each repository | One `<task>.proof.json` per task: for every variant and state, the expected and observed check outcome, exit code, duration and hashes |
| `bearing_pilot_check.py` | A test project or pytest selectors on a prepared tree | Exit 0 only when enough hidden tests ran and passed; a filter that selects nothing fails |

## Arms and the settings digest

Both arms run the same installed candidate. `AIRK_ASSIST_PROFILE` selects the arm's profile from its product-hooks file. The S0 settings file sets summary tracing and its arm label. The S1 file also enables the reviewed switches from `s1-switches.json`. It places profile-scoped facts in `bearing-s1` and global-only facts at the top level. The hook trace records the active profile and digest for each session.

Trace settings enter the settings digest. S0's digest therefore cannot equal the compiled-default digest while tracing is on. `write` enforces the intended property instead: S0 differs from the defaults only in `trace.level` and `trace.label`. It refuses any other global value, any repository section and an active profile.

`list-switches` reads `crates/airk-core/src/agent_assist/settings.rs` and lists the hook fact switches whose default is off. The checked-in S1 list is the candidate selection. Review it against the landed catalog and the code-liveness sweep before the first probe. `write` refuses keys absent from the candidate catalog, including pending cases until they land.

## Order of use

1. **Freeze inputs.**
   - Generate separate files with `bearing_arms.py write --arm S0 --current <clean-settings> --output <S0-settings>` and the same command with `--arm S1` and a distinct output. Use the same clean input for both.
   - Apply each file to the private study installation and probe its arm against an indexed folder. Keep its digest with the file.
   - `bearing_arms.py pin`.
   - `bearing_tasks.py tasks`, then `schedule --seed <n>`.
   - Run `prompts_freeze.py --write-bearing <new-file>` and verify the result with `--verify <file>`. This records the Sonnet actor at default effort, the judge prompt and schema, the client identity and the harness hashes.
   - Pass `--prompts-freeze <file>`, `--classes <exposure-class-file>` and `--checks <hidden-check-folder>` to `bearing_tasks.py freeze`. Keep each sound `<task>.check-proof.json` beside its key. When a task proceeds with judges only, pass `--check-dispositions <file>` with its reason and available failed proof receipt. The freeze records hashes for these inputs and the check scripts.
2. **Run each scheduled session** with `agent_cost_run.py`. Apply the scheduled settings and verify the digest before launch. Prepare a fresh session copy with the checked fixture and index its `work` folder so both the native hooks and MCP can resolve it. Pass the task's `solver.json`, the arm's `--product-hooks` file, `--checked-windows --prepared-work --output-root <private-study-folder>` and `--max-budget-usd 2.00`. Give both arms the native MCP catalog with `--arm plain --native-mcp-index <index-id>`. This checks that the index contains only the session checkout and forwards calls to the installed service within that scope. Run `bearing_arms.py verify` after the session.
3. **After each session:**
   - `bearing_exposure.py`;
   - `bearing_harms.py scan`, with the grader sheet from `sheet`.
4. **Grading.**
   - After the counted series finishes or stops, run the hidden checks and pass the actor's `session.json` to `bearing_judge.py --receipt`. Supply the study `--freeze`, the sealed `--key` and, for a frozen hidden check, `--hidden-result` with `passed` and `session_sha256`. Pass the study directory as `--output-root` and a fresh anonymous child of its `judges` directory as `--output` for each judge. The command checks the remaining balance before admitting each call at USD 2.00.
   - Graders record decisions with `bearing_harms.py verdict`.
   - After unblinding, the coordinator runs `attribute`, naming the harms that used a Bearing addition (`--uses`).
   - The coordinator runs `limit` over S1's attributions in schedule order. Exit code 1 means stop S1.

## File formats

- **Task book.** Sections `## Main sample`, `## Confirmation reserve` and `## Shakedown`, with main-sample categories as `### Category <letter>: ...`. An entry is `**<id>** · <cases> · <repository> · <reason>` (cases and reason optional), followed by the task text as `>` lines. A pins row is `` | <repository> | `<40-hex commit>` | ``. Text after the quoted lines is never given to the actor.
- **Class file.** `{"bearing": [{"case": "N4", "pattern": "<regex>"}], "ordinary": [{"kind": "map", "pattern": "<regex>"}]}`, frozen from the candidate's renderers. An addition matching no pattern is `unclassified`, and one matching several is `ambiguous`. Both are reported, never dropped.
- **Scope file.** `{"edits": "none"}` for a read-only task, or `{"edits": ["src/*", ...]}` with globs relative to the checkout, taken from the sealed key.

## Replay recorded hooks

Start the candidate service in a dedicated, owner-controlled root with a ready
index over each recorded session's `work` directory. Keep those directories
and indexes from the same source snapshot for each candidate. Prepare a
private JSON object mapping S1 session directory names to their index IDs.
List exactly the sessions to compare, for example all counted S1 sessions.

```powershell
python -I -B scripts/bearing-study/bearing_replay.py `
  --airkctl <candidate-airkctl> --service <candidate-airk> --private-control <replay-control> `
  --sessions <session-parent> --indexes <session-index-map.json> `
  --arms <arms.json> --classes <exposure-classes.json> --output <new-private-report.json>
```

Run one replay owner at a time per private service. It checks the running
service image and each index's source. It applies the ordinary S0 settings
then the planned S1 switches with summary tracing, verifies their pinned
digests on every hook response, and restores the previous settings. The tool
refuses the original study's control root. Keep the original actor folders,
receipts and solver inputs in place. The replay reads the recorded solver
file after verifying its hash. It sends prompt text and tool responses only
to the local hook over stdin. The report holds counts, task IDs and switch
names.

Both arms use the same recorded S1 input sequence and a fresh hook session.
The tool submits every recorded hook invocation in source order, including
ordinary hooks, through `airkctl hook claude-code`. It preserves the prompt
and session budget boundaries. The native service allocates both the budget
ordinary context consumed and the budget available to Bearing. `budget_spent`
counts measure these refusals. A task with a failed or incomplete replay is
marked unavailable, outside the measured denominator. The command writes the
remaining counts and exits with status 1 when any task is unavailable.
Replay runs serially, placing PreToolUse at the
recorded tool request and successful PostToolUse at the recorded result. It
checks those counts against the original native session receipt. Parallel
live arrival timing can differ. Replay executes only hooks and uses the
already retained source files. It exercises no actor, judge, tool command
or edit. Treat the report as exposure on recorded actions, while a new actor
study measures how the actions and outcomes change with exposure.

Keep the number of indexes per control root fixed when comparing candidates.
The prompt detector probe has a native deadline and large catalogs can consume
it before the detectors are returned. For a small-catalog experiment, use
disjoint index maps in separate private controls and combine counts by task.
Record the catalog layout with the experiment.

## Count retained failure links

Use Python 3.13 and the .NET 10 SDK. The companion analyzer uses the Roslyn
assemblies in the installed SDK. Its build needs no NuGet packages or test
repository build. Use the verified human shell and a private output directory
with `TEMP`, `TMP`, `DOTNET_CLI_HOME` and `NUGET_PACKAGES` inside it.

```powershell
dotnet build scripts/bearing-study/opportunity-dotnet/Opportunity.csproj `
  --artifacts-path <private-output> -p:RestoreSources=<private-output> --disable-build-servers

python -I -B scripts/bearing-study/bearing_opportunities.py `
  --agent-cost <arbiter-agent-cost> --snapshots <egret-starting-snapshots> `
  --gecko-snapshots <gecko-starting-snapshots> `
  --dotnet-analyzer <private-output>/bin/Opportunity/debug/Opportunity.dll
```

Use the Egret snapshots for Egret and Firefly, and the Gecko snapshots for
Gecko, Heron Part 1 (r5 and r6) and Ibis. Each task snapshot contains the
recorded solver identity and a `tree` directory. Keep the original verifier
log timestamps. The counter uses them to order edits that Claude requested
alongside a test. A copied log with a new timestamp cannot support that proof.

The counter consumes successful edit results in stream order. It checks the
frozen verification profile, the log digest and the transcript response
against the recorded run. It uses the selectors the verifier actually ran.
Only test definitions in the selected target are eligible. The .NET analyzer
uses exact qualified names and requires a matching source-located frame for
custom test attributes. It resolves references with Roslyn over the event's
local SDK project sources. Pytest uses path-qualified nodes, Python ASTs,
static import bindings and direct receivers. Cargo failures enter the event
count. Rust reference binding is outside this counter's coverage.

Both exposure rules use successful Read and content Grep results returned
before the failure response. The line rule matches the replayed file and line
and tracks that line across edits. The stricter text rule also treats a
complete witness line returned at another location as shown. It matches
nonblank text after trimming leading and trailing whitespace.

A run counts once as linked and once per rule under which at least one
qualified witness is unseen. The JSON fields `unseen`, `opening_sessions`
and `opening_tasks` give the line counts. The text counts are `text_unseen`,
`text_opening_sessions` and `text_opening_tasks`. The gate uses distinct
sessions, and task identity is the repository plus its task slot.

The JSON output contains aggregate counts and reason codes. Append
`--audit-sample` in a private terminal to select 20 sessions with zero
verified links. The sample selection uses seed 20261201. Report only aggregate
audit findings. The count issues no actor calls, executes no retained tests
and reads the retained inputs in place. See the
[Phase 1 count](../../docs/history/campaigns/bearing/analysis/phase1-opportunity-count.md).

## Phase 2 Cargo route

Copy the [fixture crate](phase2-fixture/README.md) under the checked private workspace. Keep the Cargo build target (`target`), fixture test target (`fixture-target`), `temp`, `claude-home` and `evidence` in separate, guard-verified directories. Use a private service and catalog for the fixture. The global installed service and the user's Claude settings are outside this run.

`run-bearing-route.ps1` runs one capped Haiku session using the existing authorized Claude authentication. `-Runtime` names the private workspace and `-Control` selects its service control directory. The runner snapshots the stock registration in the private Claude home, and `-StockRelative` uses it unchanged. The other runs put the installed adapter's absolute path in every hook and add a Bash hook input collector. Use `-Case final`, `next-tool`, `parallel` or `background`. Each invocation reserves USD 0.08 and counts earlier receipts or unfinished reservations toward the USD 2 ceiling. Run one session at a time. Keep diagnostic logs and transcripts private.

`bearing_route_probe.py` runs the installed adapter against a private Windows pipe that answers the capability read immediately, then after 150 ms. Point `--control` at an existing guard-verified directory with no AIRK service listening. It launches the real fixture via Cargo and constructs the Claude failure envelope, then records whether a typed receipt reaches the listener. This isolates the adapter's timeout decision from service admission and client delivery.

For the fixed note, run the probe with `--upstream` naming the private stock service's control directory and `--control` naming a separate checked pipe directory. The probe forwards the existing A21 wire request and uses the stock service's admitted reply as its test seam. `--fixed-note` relabels an admitted A21 reply for the intentional fixture failure before passing it to the installed adapter. With the flag omitted, the proxy forwards the stock reply unchanged. Enable the global `hooks.facts.commandReceipts` setting in the fixture service. The fixture request names the Rust test explicitly so it can use A21's existing prompt gate. `bearing_route_transcript.py` inspects Claude's persisted JSONL, correlates a post-tool note with its tool-call ID, and checks its order against a later assistant request.

## Live A73 Cargo route

The [A73 Rust fixture](failure-link-fixture/README.md) uses the signed
installed adapter and service. For the gate, enable
`hooks.facts.failureLink`, edit the referenced function with Claude Code,
and wait for the fixture-only index hook to publish that edit before Cargo
starts. Correlate the rendered note with the failed Bash tool result in the
persisted transcript and the same actor in `failure-link-trace.jsonl`.

Run `python -I -B bearing_a73_gate_order.py MODE TRANSCRIPT` on a private
Claude JSONL from this fixture. MODE is `restart`, `parallel`, or
`next-bash`. The checker verifies the edit, required Bash calls, and
attachment order, then emits their transcript rows and the transcript hash
as JSON. The restart receipt and native failure-link trace establish the
service instance and rendering separately.

## Prove pilot tasks

The [pilot task set](../../docs/history/campaigns/bearing/analysis/pilot-task-set.md) is built for phase 5 of the [revised plan](../../docs/history/campaigns/bearing/revised-impl-plan.md#4-phases). Task texts, patches and hidden checks are private and stay outside every checkout. The prover shows that each hidden check separates the states it must separate.

```powershell
python -I -B scripts/bearing-study/bearing_pilot_prove.py `
  --tasks <private-tasks> --repos <private-clones> --work <private-scratch> `
  --output <private-proof> --env-root <private-tool-environments> [--task T01] [--variant hazard] [--state start]
```

A task folder holds `task.json` and the files it names:

- `id`, `repository` (a folder under `--repos`) and `base` (the pinned commit);
- `variants`: usually `hazard` and `twin`. Each has an optional `setup` patch and its `states`. A state has an optional `patch` and an `expect` of `pass` or `fail`;
- `check`, on the task or on a variant: an optional `overlay` folder laid over the tree, the `command`, and optional `cwd`, `env` and `timeout_seconds`;
- `public`, optional: a command an actor could run, with the outcome expected in the states it lists. It runs before the hidden files are laid over the tree.

For each state the prover adds a detached worktree at `base`, applies the setup patch, commits that as the start state, applies the state patch, runs the public probe if one is declared, lays the hidden files over the tree and runs the check. Exit code 0 is a pass. A patch that does not apply is recorded as an error and never as a pass. A proof file's `proved` is true only when every declared state has a result and each matches its expectation, so a run filtered to one state updates that state and leaves the rest as they were. Command parts may use `{tree}`, `{task}`, `{python}`, `{checker}` and `{env_root}`. The check process also receives `PILOT_TREE` and `PILOT_TASK`.

The proof file and the console output hold identifiers, outcomes, exit codes, durations and hashes. They hold no task text, patch content or check output. Check logs stay in the private output folder.

Use `bearing_pilot_check.py` inside a check command when the check is a test run. `dotnet test` and `pytest` exit 0 when a filter selects nothing, so the checker reads the runner's result file and requires `--min-passed` passing tests and no failure. It stops the runner's whole process tree after `--timeout` seconds.

```powershell
python -I -B scripts/bearing-study/bearing_pilot_check.py dotnet-test --project <test.csproj> --filter <expression> --min-passed 5
python -I -B scripts/bearing-study/bearing_pilot_check.py pytest --python <interpreter> --pythonpath <src> --min-passed 5 --selectors <file>
```

Passing proofs show that a check fails on the start state, passes on the reference solution and fails on one plausible incomplete patch. They do not show how often an agent takes the incomplete path. The pilot measures that.

## Tests

```powershell
python -I -B -m unittest discover -s scripts/bearing-study
```

The tests use synthetic books, transcripts and stub hook processes only.
Point `TMP` and `TEMP` at a private folder. Set
`BEARING_OPPORTUNITY_DOTNET` to the built analyzer DLL to include the Roslyn
tests. The study freeze checklist is in the design.

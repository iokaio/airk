# Bearing study records and independent tools

Bearing closed on 1 December 2026. The retired actor, arm, and replay
harness can be inspected with `git show 609d3ae1e:scripts/bearing-study/README.md`.
The tools below read retained study outputs or exercise the independent pilot
and routing fixtures. Use private input and output paths as described in the
[closure record](../../docs/Bearing/FAILURE.md).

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
[Phase 1 count](../../docs/Bearing/analysis/phase1-opportunity-count.md).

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

The [pilot task set](../../docs/Bearing/analysis/pilot-task-set.md) is built for phase 5 of the [revised plan](../../docs/Bearing/revised-impl-plan.md#4-phases). Task texts, patches and hidden checks are private and stay outside every checkout. The prover shows that each hidden check separates the states it must separate.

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

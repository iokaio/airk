# Bearing actor study tooling

These are the four pieces of the [integrated actor comparison](../../docs/Bearing/actor-study-design.md) that the agent-study harness in [`arbiter-answer-eval`](../arbiter-answer-eval/README.md) lacked. Sessions, judging and grading still run through that harness. Evaluation tooling only, never product. Nothing here starts a model or contacts a network service; `bearing_arms.py probe` runs the local `airkctl hook claude-code` once.

The task book, keys and every output are private. Pass their paths as arguments and write outputs outside any checkout. No tool here prints a task text or key content.

Python 3.13, standard library only. Run each script as the verified human with `python -I -B scripts/bearing-study/<script>.py`.

## Pieces

| Script | Input | Output |
| --- | --- | --- |
| `bearing_arms.py` | Current `agent-settings.json`, the frozen S1 switch list, the candidate's `airkctl` and control folder | A settings file with profiles `bearing-s0` and `bearing-s1`; a probe of each arm's digest; `arms.json` and `product-hooks-S0.json`/`-S1.json` for `agent_cost_run.py --product-hooks`; a per-session check |
| `bearing_tasks.py` | The sealed task book and keys folder | One `solver.json` per task with a `manifest.json` (no task text), the seeded counterbalanced `schedule.json`, and `freeze.json` with the hashes of every frozen input |
| `bearing_exposure.py` | A finished session folder and a frozen class file | `exposure.json`: each client-visible addition with its class (a Bearing case, ordinary or unclassified), size, hash and the first newly issued action |
| `bearing_harms.py` | A finished session folder, the pinned checkout and an optional scope file | `harms.json` and a blind Markdown sheet of candidate harms; grader verdicts; attribution after unblinding; the S1 stop rule |

## Arms and the settings digest

Both arms run the same installed candidate. `AIRK_ASSIST_PROFILE` selects the arm's profile, and `agent_cost_run.py` already sets it from the product-hooks file. `bearing-s0` sets only `trace.label`. `bearing-s1` also turns on every switch in the frozen list. The global part sets `trace.level` to `summary`, so each hook event records its profile and digest in `agent-trace.jsonl`, which `agent_cost_run.py` verifies for every session.

Trace settings enter the settings digest. S0's digest therefore cannot equal the compiled-default digest while tracing is on. `write` enforces the intended property instead: S0 differs from the defaults only in `trace.level` and `trace.label`. It refuses any other global value, any repository section and an active profile.

`list-switches` reads `crates/airk-core/src/agent_assist/settings.rs` and lists the hook fact switches whose default is off. It is a reading aid. The coordinator reviews the list and freezes it as the S1 switch file.

## Order of use

1. **Freeze inputs.**
   - `bearing_arms.py write`: install the written settings file in the candidate's control folder.
   - `bearing_arms.py probe` for S0 and S1 against an indexed folder.
   - `bearing_arms.py pin`.
   - `bearing_tasks.py tasks`, then `schedule --seed <n>`.
   - `prompts_freeze.py` from the harness.
   - `bearing_tasks.py freeze`. It refuses a missing key or a book changed since the manifest was written.
2. **Run each scheduled session** with `agent_cost_run.py`. Pass the task's `solver.json`, the arm's product-hooks file and the per-session admission cap (`--max-budget-usd`). Then run `bearing_arms.py verify`.
3. **After each session:**
   - `bearing_exposure.py`;
   - `bearing_harms.py scan`, with the grader sheet from `sheet`.
4. **Grading.**
   - Graders record decisions with `bearing_harms.py verdict`.
   - After unblinding, the coordinator runs `attribute`, naming the harms that used a Bearing addition (`--uses`).
   - The coordinator runs `limit` over S1's attributions in schedule order. Exit code 1 means stop S1.

## File formats

- **Task book.** Sections `## Main sample`, `## Confirmation reserve` and `## Shakedown`, with main-sample categories as `### Category <letter>: ...`. An entry is `**<id>** · <cases> · <repository> · <reason>` (cases and reason optional), followed by the task text as `>` lines. A pins row is `` | <repository> | `<40-hex commit>` | ``. Text after the quoted lines is never given to the actor.
- **Class file.** `{"bearing": [{"case": "N4", "pattern": "<regex>"}], "ordinary": [{"kind": "map", "pattern": "<regex>"}]}`, frozen from the candidate's renderers. An addition matching no pattern is `unclassified`, and one matching several is `ambiguous`. Both are reported, never dropped.
- **Scope file.** `{"edits": "none"}` for a read-only task, or `{"edits": ["src/*", ...]}` with globs relative to the checkout, taken from the sealed key.

## Tests

```powershell
python -I -B -m unittest discover -s scripts/bearing-study
```

The tests use synthetic books, transcripts and stub hook processes only. Point `TMP` and `TEMP` at a private folder. Passing tests do not establish a valid study: the freeze checklist in the design does that.

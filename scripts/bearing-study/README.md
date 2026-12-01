# Bearing actor study tooling

These scripts prepare and assess the [integrated actor comparison](../../docs/Bearing/actor-study-design.md). The [agent-study harness](../arbiter-answer-eval/README.md) runs the actors. Only the actor and judge commands make paid model calls. The arm probe runs the installed `airkctl hook claude-code` locally.

The task book, keys and every output are private. Pass their paths as arguments and write outputs outside any checkout. No tool here prints a task text or key content.

Python 3.13, standard library only. Run each script as the verified human with `python -I -B scripts/bearing-study/<script>.py`.

## Pieces

| Script | Input | Output |
| --- | --- | --- |
| `bearing_arms.py` | Current `agent-settings.json`, the frozen S1 switch list and settings catalog, the candidate's `airkctl` and control folder | A settings file with profiles `bearing-s0` and `bearing-s1`; a probe of each arm's digest; `arms.json` and `product-hooks-S0.json`/`-S1.json` for `agent_cost_run.py --product-hooks`; a per-session check |
| `bearing_tasks.py` | The sealed task book and keys folder | One `solver.json` per task with a `manifest.json` (no task text), the seeded counterbalanced `schedule.json`, and `freeze.json` with the hashes of every frozen input |
| `bearing_exposure.py` | A finished session folder and a frozen class file | `exposure.json`: each client-visible addition with its class (a Bearing case, ordinary or unclassified), size, hash and the first newly issued action |
| `bearing_harms.py` | A finished session folder, the pinned checkout and an optional scope file | `harms.json` and a blind Markdown sheet of candidate harms; grader verdicts; attribution after unblinding; the S1 stop rule |
| `bearing_judge.py` | An actor's `session.json`, its sealed key and a hidden-check result where applicable | One blind packet, charge and verdict in a fresh private judge folder |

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

## Tests

```powershell
python -I -B -m unittest discover -s scripts/bearing-study
```

The tests use synthetic books, transcripts and stub hook processes only. Point `TMP` and `TEMP` at a private folder. Passing tests do not establish a valid study: the freeze checklist in the design does that.

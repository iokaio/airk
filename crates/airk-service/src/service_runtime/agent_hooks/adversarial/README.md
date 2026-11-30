# Bearing adversarial regression suite (Phase 6A)

This folder holds the synthetic negative scenarios harvested from the Bearing deep-review reports. Each scenario reproduces one finding's failure mode on a small synthetic tree. The suite runs every case with only its own switch on, as a permanent regression net, and measures which recorded exceptions later changes close.

## Files

- **`scenarios/<case>.toml`**: the scenarios for one case (`C1` to `C10`, `N1` to `N42`).
- **`known_failures.toml`**: scenarios that still fail, each with the exception recorded in the case's decision or the finding still open.
- **`../adversarial/tests.rs`** (this crate): checks the files on every build. It confirms that each file parses, the IDs are unique and prefixed by the case, returned ranges fall inside their files, the expectations are well formed, the known-failure list names existing scenarios, and no evaluation-repository name appears.
- **`airk-cli/tests/adversarial/mod.rs`**: the runner, in its own integration-test target `bearing_adversarial` (`airk-cli/tests/bearing_adversarial.rs`). It runs each scenario through the real private service and hook dispatcher. It needs the native build (`--features local-inference`), because the reviewed fixture indexes with the embedded model. There is one test per case (`adversarial::c7` and so on), so nextest runs the cases in parallel.

## Running

Each scenario starts and indexes its own service (about 15 seconds), so the suite stays out of the native hook gate (`--test agent_hooks --test bearing_replay`). Run it as its own target when a case or a shared primitive changes:

```powershell
cargo nextest run -p airk-cli --features local-inference --locked --test bearing_adversarial
cargo nextest run -p airk-cli --features local-inference --locked --test bearing_adversarial -E 'test(adversarial::c7)'
```

Each case prints `adversarial <case>: <n> scenarios (<c> positive controls), <p> passing, <k> known failures`, or says that the case was skipped and why.

## Scenario file

```toml
case = "C7"
switch = "hooks.facts.diagnosticBranches"   # the case's own switch
# skip = "reason"                           # optional: the case's code is not on this branch

[[scenario]]
id = "C7-B1-unseen-same-message-site"       # unique, starts with the case ID
finding = "target-claude3/reviews/C7-ca0706eb.md B1"
prompt = "..."                              # the user prompt
events = [
    { tool = "read", paths = ["src/Channel.cs"], returned = [{ path = "src/Channel.cs", first = 1, last = 14 }] },
]
expect = { silent = [] }                    # see Requirements

[scenario.files]                            # the synthetic tree
"src/Channel.cs" = """
...
"""
```

A TOML multi-line string drops the newline right after its opening `"""`, so line 1 is the first line written after it.

### Events

The prompt is always the first event. The runner asks the service which prompt detectors are enabled, as the client does, and sends the clues those detectors extract. Each later event is one of the following:

- `read`, `search` or `other`: a completed tool call (post-tool-use), with `paths` and the `returned` line ranges. The runner fingerprints each range from the current tree.
- `edit`: a pending edit (pre-tool-use) of `paths`.
- `command`: a completed Bash call carrying a typed A21 Cargo receipt. It takes `argv`, `stdout`, `stderr`, `exit` and `roster` (`[{ package, target, executable }]`, the attributed executables in run order). The runner parses it with the pinned libtest parser and sends it fenced to the running service instance, as the host capture does.
- `mutate`: no hook event. It rewrites `files` and removes the `remove` paths after the index and before the next event, so the index and the live tree disagree.

### Shaping the tree and the index

- **`history`**: commits made before `files` is written, oldest first. Each commit has a `message`, `files` and an optional annotated `tag`. Use this for history-based cases. The repository is built in the scenario's temporary root, under the test's own temporary directory.
  An optional `label` names a synthetic commit. Write `{{commit:<label>}}` in the prompt or a later commit message to insert that commit's full SHA. The schema rejects unknown, duplicate and forward labels. Labels use up to 32 lowercase ASCII letters, digits, underscores or hyphens. A scenario can label up to 32 commits and use up to 16 references in each expanded prompt or message.
- **`generate`**: numbered copies of one file (`pattern` contains `{n}`, `count` from 1 to 200, and `text` may contain `{n}`). Use this to shape the real index into a full page of results, or into more matches than a case's search cap.
- **`index = false`**: leaves the folder unindexed, so every index search reports it as not indexed.

The service runs as a separate process, so the runner cannot replace a find reply directly. Shape the real index instead:
- a full page or truncation: generated copies;
- not indexed: `index = false`;
- stale or dropped results: a `mutate` step after the index.

A reply that is dropped or limited by time cannot be forced deterministically. Skip such a scenario by giving it no events, or leave it out with a note in the case file.

A rewrite *during* one hook call (between the case's read and its delivery) cannot be timed without a production seam. A `mutate` step between two events covers the stale-read class instead.

### Requirements

`expect` is one or more of the following:
- **`silent = [reasons]`**: every reply has no addition, and its reason is in the list. An empty list means the standard set: `nothing_to_add`, `already_supplied`, `observed` and `disabled`. `disabled` is included because a read the case declines then reaches the ordinary path, which the runner switches off.
- **`forbidden = [literals]`**: no addition contains any of them.
- **`required = [literals]`**: one addition contains all of them. This is a positive control. **Every case file must have at least one.** The schema test enforces this. A failing control fails the suite and cannot be listed as a known failure, because it means the case's switch never applied, which would make the silent scenarios vacuous.

## Diagnosing a scenario

- `AIRK_ADVERSARIAL_ONLY=<id>[,<id>]` runs only those scenarios. It also runs a case file that is skipped, so a skipped control can be checked.
- `AIRK_ADVERSARIAL_DEBUG=1` prints each scenario's enabled prompt detectors, extracted clues and replies.
- `AIRK_ADVERSARIAL_PROBE="find --kind uses name|search --mode lexical --language csharp word"` runs those `airkctl` evidence reads on the scenario's index before the events and prints the raw replies.

## Switch isolation

Before the events, the runner sets every boolean `hooks.facts.*` setting off except the case's switch, including the default-on covering, related and sub-agent map facts. It also raises `hooks.deadlineMs.afterTool` and `hooks.deadlineMs.afterToolWithModel` to their 60-second limit. A fresh service's first index lookups can otherwise exceed the default 3-second window, and the outcome would depend on timing. If the switch is not in this build's settings catalog, the case's code has not landed, and the case is skipped with that reason instead of failing.

The runner then waits for the prompt probe to confirm the switch. On a fresh service, the adapter's 50 ms prompt probe (`AgentHookPromptContext`) can return no detectors before the catalog is warm. The first prompt then falls back to ordinary clues; this is the probe's A64-W fail-open behaviour, not a configuration. The runner resolves the detectors that the isolated settings enable, from a private settings file given the same changes. It then repeats the probe under a 30-second deadline until the service reports exactly that set, and extracts the scenario's prompt with the confirmed answer. No sleep is involved. The suite therefore tests case logic, not cold start. If the probe never confirms by the deadline, the scenario fails and the message names the last answer. The `harness_*` self-tests cover the expected set and the wait.

## Known failures

A scenario that fails is listed in `known_failures.toml`:

```toml
[[failure]]
id = "C7-B1-unseen-same-message-site"
reason = "A19 records ... (the exception or open finding)"
```

The suite passes when every scenario meets its requirement or is listed. A listed scenario that passes fails the suite until its entry is removed, so the list measures Phase 6C's progress.

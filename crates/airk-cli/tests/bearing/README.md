<!-- SPDX-License-Identifier: Apache-2.0 -->
# Bearing replay

The commands below apply to a preserved Bearing checkout, where hook additions were active. Workbench retired the live replay targets under decisions 9 and 10. The scenario inputs in this directory remain available.

The `bearing_replay` integration test sends neutral hook events over the control
transport to a private AIRK service. The installed fixture, indexing command,
and service are the ones used by the hook integration tests. Replay grades
the rendered addition returned by `AgentHook` and its reason code.
[Hook contract](../../../airk-core/src/agent_assist/CONTRACT.md#decision-a4-the-neutral-hook-event-and-reply-airkagenthook1)

## Run the suite

Run this from the repository root with the approved model inputs and static
ONNX Runtime prepared for the native build. The shared reviewed fixture
requires embedded inference to pass the installed runtime self-test.
[Native development preflight](../../../../CONTRIBUTING.md)

```text
cargo nextest run --profile ci -p airk-cli --no-default-features --features local-inference --locked --timings --test bearing_replay -E 'test(=bearing_replay) | test(a_conditional_addition_must_qualify_the_fact_before_the_deadline)' --no-capture
```

Run the whole suite on changes to hook routing, resolvers, rendering,
deduplication, or the hook contract. It selects C1–C10 and N1–N42 by default.
Set `AIRK_BEARING_SELECT` to a comma-delimited list of IDs, ID and subset pairs,
or full scenario keys such as `N2.covering-test-link.repeat-edit`.
Unknown selectors and empty selections fail. A filtered run reports the
selected IDs and scenarios.

The Windows failure-link replay uses the same private service and sends
Claude Code edit, command-start and result events through the native adapter.
It checks the visible fact, the shadow trace, the off mode and four
misleading fixtures. A second replay runs Cargo and checks both forms of the
rerun footer, a cached executable from an earlier revision and genuine rebuilds.

```text
cargo nextest run --profile ci -p airk-cli --no-default-features --features local-inference --locked --test bearing_failure_link
```

| Status | Meaning |
| --- | --- |
| `pass` | The scenario met its rule within the recorded window. An ID's status covers the selected scenarios for that ID. |
| `fail` | The hook, fixture setup, or grade failed. The command exits unsuccessfully. A failed scenario marked `previously_passing` is reported as a regression. |
| `open` | The register has no scenario for the ID, or the scenario is waiting for resolver support. |
| `unavailable` | A required source, observation, or scenario label is unavailable. |

Read the status counts with the exit code. Open and unavailable inputs are
reported as gaps. A build without `local-inference` can exercise selection
and grading rules and reports the reviewed runtime as unavailable. The N2
covering-test-link subset specifies a rendered test
relationship, exact commands and same-session silence after a repeat edit.
The other N2 requirements remain in the coverage register. C2 and C3 have pinned
public scenarios that remain open for evaluator evidence. C3 names the required
switch and carries only public source observations.
[Coverage register](../../../../docs/history/campaigns/bearing/coverage.md)

## Describe a scenario

[`cases.toml`](cases.toml) uses schema `airk.bearing.replay-cases/1`. A
scenario has a unique `ID.subset.variant` key, a client, a user purpose, a named
source, and a role of `positive`, `misleading_control`, or `silence_control`.
Record the independent grading rule alongside the observed events.

- Supply up to 32 named events per scenario. Use the existing neutral
  `HookEventKind` objects in order. For `user_prompt_submit`, supply captured
  `names` and `clues`, or leave them empty to extract clues from `purpose`.
  Replay assigns each scenario its own session.
- A completed read or search may delimit returned lines under `observations`.
  Use an observed path from that event and inclusive, one-based bounds. Replay
  fingerprints exactly those lines from the fixture. An unavailable range
  is reported as a missing input.
- Set `grade_from` to the first eligible event and `deadline` to the first
  event after the allowed delivery window. Replay sends the deadline event
  too. Only replies from the eligible start through the event before the
  deadline count toward the expectation. Prerequisite checks can grade
  individual earlier replies.
- Use `open = true` while the resolver is pending. A scenario can instead
  name the resolver's registered A14 key in `requires_setting` to report
  open on a build that lacks that key. The availability check uses the settings
  catalog. The scenario still grades the actual hook response once eligible.

The synthetic source uses the maintained Notebook fixture shared with
`agent_hooks`. For evaluator-only sources, set `AIRK_BEARING_REPOSITORIES`
to the parent directory of `munarium`, `askthefiles` and `ServiceWire`
such as `D:\code\Github`. Each external source declares a full commit hash
and a list of relative file paths. The runner reads the pinned blobs with
`git show` and indexes an isolated temporary copy of those bytes. It uses
up to 64 files, at most 2 MiB per blob and 8 MiB per fixture. Working tree
changes in the evaluation repositories have no effect. With no external
root configured, only synthetic fixture bytes are available.

An external source may also declare a `composed` table that maps up to eight
extra fixture paths to public text, at most 64 KiB each. Use it only for
composed inputs that a public row specifies byte for byte, such as N24's
incident logs. The runner writes them beside the pinned blobs. They must not
repeat a pinned path.

### Git history sources

Use `kind = "external_history"` for history-group scenarios such as N32
and N12. Keep the ordinary `repository`, `commit` and `files` fields.
Add a `history` table with `depth` and at least one pin in `refs` or
`tags`. Keys are names relative to `refs/heads/` or `refs/tags/`.
Values are full SHA-1 commit IDs. For annotated tags, pin the commit
the tag peels to.

```toml
[sources.release-history]
kind = "external_history"
repository = "munarium"
commit = "0123456789abcdef0123456789abcdef01234567"
files = ["CHANGELOG.md", "Cargo.toml"]
history = { depth = 256, refs = { "release/example" = "0123456789abcdef0123456789abcdef01234567" }, tags = { "example-v1" = "abcdef0123456789abcdef0123456789abcdef01" } }
```

Replace the illustrative pins and paths with the scenario's commit,
actual refs and observed files. The runner verifies each named ref at
the source and again in the fixture. It copies only the Git objects
reachable from the pinned checkout and declared refs, including tag
objects. The fixture has a detached HEAD at `commit` and complete
ancestry. `depth` limits the total number of reachable commits across
the pins, so a larger history fails without producing a shallow clone.
Only the declared blobs are written into the fixture worktree. Other
files remain accessible through Git history.

The caps are 16 pins, 1,024 commits, 16,384 objects, 256 MiB of
expanded objects, and 32 MiB of packed data. Set `history.max_objects`
or `history.max_bytes` to impose a lower count or expanded-byte limit.
The same per-blob and fixture-worktree caps apply. A missing evaluation
repository is unavailable. A named ref that is missing, a mismatching
pin, or a limit failure fails the scenario. Git reads the source without
fetching from the network. Each history scenario has a private fixture
under the test target, removed when the case finishes.

Run the runner self-tests without embedded inference or access to the
evaluation repositories.

```text
cargo nextest run --profile ci -p airk-cli --no-default-features --locked --timings --test bearing_replay -E 'test(bearing::)'
```

## Evaluator-only case books

Set `AIRK_BEARING_HELDOUT_CASES` to one or more TOML files using the same
case-book schema as `cases.toml`. Keep every file outside the checkout.
Separate files with the platform path-list separator (`;` on Windows,
`:` on Unix). The runner merges them in memory. It accepts up to 128
files, 1 MiB per file and 16 MiB per batch for each evaluator variable. The runner
checks the resolved path and refuses a source name or case ID/variant
pair already present in the public or any other held-out book. A held-out
case can reference a source from either book without redeclaring it.

Selection and grading cover both books. Use the original scenario key
in a selector or expectation, or use the stable `ID.heldout.<digest>`
alias printed by the runner. The alias stays the same when the scenario's
purpose, observations or labels change. Held-out rows report only the ID,
alias and status. The runner suppresses private runtime diagnostics,
including panic text, purpose, observations, paths, additions and labels.
Keep the case book and label files under evaluator control.
Use a Cargo target outside the checkout for evaluator runs so temporary
fixture files also stay outside the checkout.

## Grade replies

Public expectations belong beside the case and support local development.
An authorized evaluator can set `AIRK_BEARING_EXPECTATIONS` to one or more
JSON files outside the checkout, using the same path-list separator. The
runner refuses duplicate scenario labels across files or aliases. Use schema
`airk.bearing.replay-expectations/1` with an `expectations` object keyed by
scenario. An evaluator run grades only those labels. Missing or unreadable
expectation files fail the run. A missing label on an eligible scenario is
reported as unavailable. With an external expectation file, all scenario
reports use the same ID, key and status format, including public rows.
Failure diagnostics and regression markers stay out of this output.
Limit access to external labels to the evaluator.

An expectation has a `result`, optional `prerequisite` rules keyed by
earlier event name, and an optional `previously_passing` baseline marker.

| Rule | Check |
| --- | --- |
| `{"kind":"cites","facts":["literal"]}` | One eligible addition contains all the named case-sensitive facts. Optional `forbidden` literals must be absent from every eligible addition. |
| `{"kind":"conditional","facts":["literal"],"qualification":"condition"}` | The same addition states the required facts and qualification. Optional `forbidden` literals work as in `cites`. |
| `{"kind":"silent","reasons":["already_supplied"]}` | Every eligible reply carries no addition and has one of the explicitly allowed reasons. A failed hook always fails the scenario. |

Choose literals against pinned facts, exact command selectors, or cited
locations so the checker can distinguish a correct witness from a plausible
one. Actual client delivery timing, regenerated behavior, and independent
grading of the actor's edits are separate study steps.
[Replay and integration plan](../../../../docs/history/campaigns/bearing/product-roadmap.md#replay-integration-and-actor-evaluation)


## Run a native evaluator batch

Use the approved native model and ORT inputs. Set `CARGO_TARGET_DIR` to
an existing evaluator-owned directory outside the checkout, and set
`CARGO_HOME` to a populated cache inside that target. The script uses
that cache offline and keeps build outputs, temporary fixtures, and the
report under the target. This command is for the evaluator's PowerShell
7 session. [Native preflight](../../../../CONTRIBUTING.md)

```powershell
$heldOut = Get-ChildItem -LiteralPath $heldOutDirectory -Filter '*.toml' -File
$labels = Get-ChildItem -LiteralPath $expectationDirectory -Filter '*.json' -File
./scripts/dev/bearing-grade.ps1 -ExpectedSid $humanSid -Repositories $repositories `
  -HeldOutCases $heldOut.FullName -Expectations $labels.FullName
```

`$repositories` is the parent of the evaluation repositories. Omit the
file arguments to use `AIRK_BEARING_HELDOUT_CASES` and
`AIRK_BEARING_EXPECTATIONS` from the environment. Use `-Select 'C2,N2'`
for a subset or omit it to use `AIRK_BEARING_SELECT`. With no selector
the run includes every registered case. An external expectation batch is
required.

In grading mode, an external label makes an `open` scenario eligible when
its switch is available. The fixture enables that switch and disables
the other hook fact switches in its own service. It negotiates prompt
clues with that service when the scenario leaves them unspecified.
Set `requires_setting` on a held-out row when its case ID has several
switches or no public switch. Otherwise the runner can inherit a unique
switch from that case. C2's generated-owner rows and N2's
covering-test-link subset have built-in switch names. An unknown or
ambiguous switch leaves the scenario open. A row marked `open` without
an external label stays open.

The script writes a fresh `bearing-grade-*.json` and prints its path.
Each case has its scenario count, counts for the four statuses, and
failed scenario keys. The overall case status is the most severe
scenario status in the order fail, unavailable, open, pass. A case with
zero scenarios is open. A grading failure writes the report and exits 1.
An incomplete native run exits unsuccessfully without a grade report.
The report contains no scenario purposes, observations, labels, rendered
additions, or runtime diagnostics. Keep the private inputs out of the
checkout, including when diagnosing an incomplete run.

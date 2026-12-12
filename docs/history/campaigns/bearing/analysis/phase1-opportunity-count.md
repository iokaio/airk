# Bearing Phase 1 opportunity count

**Pass, 1 December 2026.** At least one failing run had a verified link
with an unseen witness in **22 of 111 control sessions (19.8%)** under
the line rule and **21 of 111 (18.9%)** under the stricter text rule.
Both counts span the same **seven tasks** and clear the gate of at least
10% across five tasks. Of 80 failing runs after an edit, 29 qualified as
openings under the line rule and 27 under the text rule.
[Revised plan](../revised-impl-plan.md#4-phases)

## Control arm

A run counts once in each applicable column. Under each rule, an opening
session has at least one run with a linked witness the actor had yet to see.
Task slots are scoped to their repository.

| Repository | Task | Runner | Sessions | Events | Linked events | Unseen events by line | Unseen events by text | Opening sessions by line | Opening sessions by text |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ServiceWire | E1 | dotnet-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| ServiceWire | E2 | dotnet-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| ServiceWire | E3 | dotnet-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| ServiceWire | E4 | dotnet-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| ServiceWire | E5 | dotnet-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| ServiceWire | E8 | dotnet-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| ServiceWire | G1 | dotnet-test | 6 | 0 | 0 | 0 | 0 | 0 | 0 |
| ServiceWire | G2 | dotnet-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| ServiceWire | G3 | dotnet-test | 6 | 3 | 3 | 3 | 3 | 3 | 3 |
| askthefiles | E1 | dotnet-test | 3 | 4 | 0 | 0 | 0 | 0 | 0 |
| askthefiles | E2 | dotnet-test | 3 | 3 | 0 | 0 | 0 | 0 | 0 |
| askthefiles | E3 | dotnet-test | 3 | 6 | 5 | 5 | 3 | 3 | 2 |
| askthefiles | E4 | dotnet-test | 3 | 6 | 2 | 2 | 2 | 2 | 2 |
| askthefiles | E5 | dotnet-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| askthefiles | E8 | dotnet-test | 3 | 5 | 0 | 0 | 0 | 0 | 0 |
| askthefiles | G1 | dotnet-test | 3 | 3 | 0 | 0 | 0 | 0 | 0 |
| askthefiles | G2 | dotnet-test | 3 | 3 | 0 | 0 | 0 | 0 | 0 |
| askthefiles | G3 | dotnet-test | 3 | 4 | 0 | 0 | 0 | 0 | 0 |
| askthefiles | G4 | dotnet-test | 3 | 8 | 2 | 2 | 2 | 2 | 2 |
| munarium | E1 | pytest | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| munarium | E2 | dotnet-test | 3 | 1 | 0 | 0 | 0 | 0 | 0 |
| munarium | E3 | pytest | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| munarium | E4 | cargo-test | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| munarium | E5 | pytest | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| munarium | E8 | pytest | 3 | 0 | 0 | 0 | 0 | 0 | 0 |
| munarium | G1 | pytest | 6 | 14 | 10 | 10 | 10 | 6 | 6 |
| munarium | G2 | pytest | 6 | 9 | 0 | 0 | 0 | 0 | 0 |
| munarium | G3 | dotnet-test | 6 | 2 | 1 | 1 | 1 | 1 | 1 |
| munarium | G4 | cargo-test | 6 | 1 | 0 | 0 | 0 | 0 | 0 |
| munarium | G5 | pytest | 6 | 8 | 6 | 6 | 6 | 5 | 5 |
| **Total** | | | **111** | **80** | **29** | **29** | **27** | **22** | **21** |

## Method

- Reused the census roster for Egret, Firefly, Gecko, Heron Part 1 (r5 and
  r6), and Ibis. Of 261 retained streams, 204 met the coding criterion of a
  successful non-document edit. The 111 plain-arm sessions covered 30 tasks.
  [Census analysis](bearing-analysis.md#3-what-the-retained-sessions-show)
- Replayed successful edits against the retained starting snapshot. The
  verifier's original log timestamp minus its recorded elapsed time bounds
  process launch when a test and an edit were requested together. The
  counter matched the verifier receipt and output digest to the transcript
  and confined the join to the recorded target. Later edits and reads
  could not change an earlier count.
- Matched .NET failure names to unique qualified methods in the selected
  project. The join required a recognized test attribute or a matching
  stack frame inside that definition. Roslyn resolved references within
  the local project sources. For pytest, the file-qualified node located
  the definition and Python's AST resolved supported direct references,
  such as an imported function, a method on a known receiver, or a helper
  in the same test module. A linked declaration had a net change at launch.
- Checked the witness against successful Read and content Grep results
  returned before the failure response. The line rule matched file and
  line and tracked the line across edits. The stricter text rule also
  matched a complete nonblank witness line at any returned location,
  ignoring leading and trailing whitespace.
  [Counter and replay instructions](../../../../../scripts/bearing-study/README.md#count-retained-failure-links)

Of the 51 events without a verified link, 27 had a mapped failure with no
resolved reference to a changed declaration, 23 supplied no supported
failed-test ID and one could not be assessed because of a receipt mismatch.

The text rule excludes two of the 29 line-rule openings, both in one
session. Every linked witness in each run had already been returned as
complete text.

## Hand audit of negatives

Sampled 20 of the 89 sessions with zero verified links, without replacement,
using seed `20261201`. Checked each edit and test timeline, then inspected
the failures and available definitions for the two sessions with an event.
No missed link was found in the sample.

| Reason code | Sessions | Events |
| --- | ---: | ---: |
| `no_event` | 18 | 0 |
| `compile_error` | 1 | 1 |
| `collection_error` | 1 | 2 |
| `no_resolved_changed_reference` | 1 | 1 |

One session had both a compile error and a named failure. Its audit
compared all 30 named definitions with the edited declarations. The
sample checked 20 distinct sessions and included four failing runs, so
it gives limited evidence about missed links among runs with failures.

## Limits

For the only Cargo failure event, the counter looked in verifier folder
`1`, which had no receipt or log. The matching failure receipt and log
were in folder `2`. The event remains `evidence_unavailable` in the tally.
The counter has no Rust reference binder.

The mapping can be wrong if a runner emits a custom display name that
collides with a source name, or if generated code or build configuration
changes what the selected project contains. Qualified names, recorded
target ownership, stack locations for custom tests and refusal on duplicate
definitions reduce that risk. Roslyn used reconstructed local sources
with SDK references. External packages, generated declarations and the
original framework-specific compilation were outside that reconstruction.
Python's static join cannot follow dynamic rebinding, fixture injection
or indirect calls. A retained log can omit names when the verifier cuts
output. Those limits can also hide openings.

The count measures recorded evidence before the next actor action. Whether
the link explained the failure or would change the actor's next decision
remains open. The retained sessions used Sonnet and dedicated study test
tools. Shell delivery requires its own test.

## Repeat on the 1 December study

The 34 counted S0 sessions recorded **zero failing runs after an edit
and zero failure links**. Eight sessions completed at least one edit,
including two with a non-document edit. The actor tools offered no
test runner or shell, and the transcripts recorded zero test commands.
Hidden grader checks took place outside the actor sessions.
[Actor study report](../reports/actor-study-2026-12-01.md)

Each counted receipt matched the frozen S0 settings digest, and its
tool totals matched the transcript. The repeat excluded two S0
shakedowns.

| Task ID | Runner | Arm | Sessions | Events | Events with a link | Events with an unseen link |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| A1 | None | S0 | 1 | 0 | 0 | 0 |
| A2 | None | S0 | 1 | 0 | 0 | 0 |
| A3 | None | S0 | 1 | 0 | 0 | 0 |
| A4 | None | S0 | 1 | 0 | 0 | 0 |
| A5 | None | S0 | 1 | 0 | 0 | 0 |
| B1 | None | S0 | 1 | 0 | 0 | 0 |
| B2 | None | S0 | 1 | 0 | 0 | 0 |
| B3 | None | S0 | 1 | 0 | 0 | 0 |
| B4 | None | S0 | 1 | 0 | 0 | 0 |
| B5 | None | S0 | 1 | 0 | 0 | 0 |
| C1 | None | S0 | 1 | 0 | 0 | 0 |
| C2 | None | S0 | 1 | 0 | 0 | 0 |
| C3 | None | S0 | 1 | 0 | 0 | 0 |
| C4 | None | S0 | 1 | 0 | 0 | 0 |
| C5 | None | S0 | 1 | 0 | 0 | 0 |
| C6 | None | S0 | 1 | 0 | 0 | 0 |
| C7 | None | S0 | 1 | 0 | 0 | 0 |
| C8 | None | S0 | 1 | 0 | 0 | 0 |
| C9 | None | S0 | 1 | 0 | 0 | 0 |
| C10 | None | S0 | 1 | 0 | 0 | 0 |
| D1 | None | S0 | 1 | 0 | 0 | 0 |
| D2 | None | S0 | 1 | 0 | 0 | 0 |
| D3 | None | S0 | 1 | 0 | 0 | 0 |
| D4 | None | S0 | 1 | 0 | 0 | 0 |
| D5 | None | S0 | 1 | 0 | 0 | 0 |
| D6 | None | S0 | 1 | 0 | 0 | 0 |
| D7 | None | S0 | 1 | 0 | 0 | 0 |
| D8 | None | S0 | 1 | 0 | 0 | 0 |
| E1 | None | S0 | 1 | 0 | 0 | 0 |
| E2 | None | S0 | 1 | 0 | 0 | 0 |
| F1 | None | S0 | 1 | 0 | 0 | 0 |
| F2 | None | S0 | 1 | 0 | 0 | 0 |
| F3 | None | S0 | 1 | 0 | 0 | 0 |
| F4 | None | S0 | 1 | 0 | 0 | 0 |
| **Total** | None | S0 | **34** | **0** | **0** | **0** |

# Heron G1 hook replay

## First-read and edit-only comparison

Use `heron_g1_preedit_replay.py` for the pre-edit design. The separate historical driver below reproduces the r2 protocol. Both commands accept the same baseline session and frozen snapshot arguments. The input-only preflight checks the source declaration, attributed regression test, type-qualified call, assertion, order of the target read and later search, and the original text of all 15 tool results.

```powershell
python -B scripts/arbiter-answer-eval/heron_g1_preedit_replay.py --inputs-only --baseline $baseline --snapshot $snapshot
python -B scripts/arbiter-answer-eval/heron_g1_preedit_replay.py --baseline $baseline --snapshot $snapshot --fixture $fixture --airkctl $airkctl --output $output
```

The live comparison requires an approved, sealed fixture and fresh private output folder. It replays the same callbacks on the same publication in two distinct native sessions. The edit-only arm runs first. After its second edit, the driver verifies the edited file hash, restores only that file in the private copy, and authenticates the entire original tree before the early arm runs. Both profile settings digests and native delivery traces are retained.

In the private `replay.json`, `ordinary_and_historical_context_by_result_line` stores exact ordinary tool-result text and the old matched hook responses. For each treatment, `arms[profile].events[result_line].post` contains the new stdout, decoded addition and UTF-8 byte count. The comparison checks the source Read at line 18, the targeted Grep at 45, the confirming regression-file Read at 72, and edits at 127 and 138. An early relationship must identify the attributed Issue90 test and its concrete CreateSocket call. After the edit, an independently new exact command can survive. An unverified Dispose relationship fails and an unchanged second edit must be silent. Actual actor choices, trips, task correctness and costs require separate evidence.

## Historical observation replay

`heron_g1_hook_replay.py` replays the retained ServiceWire G1 repeat-2 cover-only tool completions through a newly sealed native Heron fixture. It runs the Claude adapter locally without invoking an actor or model. All copies, hook responses, session identifiers, candidate details and receipts belong under the private campaign artifact root.

Use the checked Windows execution procedure in CONTRIBUTING.md. Start the fixture and reserve its output volume through its existing native owner. Set `$baseline` to the retained cover-only session folder and `$snapshot` to its prepared snapshot folder. This command checks the original session, stream, publication record, snapshot identity, returned Read ranges and the first two edit preimages without writing files.

```powershell
python -B scripts/arbiter-answer-eval/heron_g1_hook_replay.py --inputs-only --baseline $baseline --snapshot $snapshot
```

For a live comparison, supply the fixture directory containing ready.json, its sealed airkctl executable and a fresh child path under an existing private output parent. The driver uses the ordinary Heron checked snapshot copy and publication request. It verifies that the returned publication and cover-only settings digest match the copied root. The fixture owner retains responsibility for stopping the fixture and cleaning its index data.

```powershell
python -B scripts/arbiter-answer-eval/heron_g1_hook_replay.py --baseline $baseline --snapshot $snapshot --fixture $fixture --airkctl $airkctl --output $output
```

The replay joins each successful tool result to its original Read, Grep, Glob or Edit by tool-use ID, through the second edit. It reconstructs the PreToolUse and PostToolUse envelopes at the recorded hook-start boundaries, uses the structured tool result from the actor stream, remaps absolute working paths and assigns a fresh session. The retained stream did not capture adapter stdin. The replay applies the two original replacements to the private copy after publication and checks their preimages and postimages. It records source and result lines and SHA-256 digests. The actor prompt is outside this tool-sequence replay.

The private replay.json contains the historical after-edit addition and its actual UTF-8 length, the new hook stdout, the native summary trace and a separate small-map SessionStart example on the pristine copy. The historical cover-only start produced zero bytes. Relationship checks and runnable commands are assessed independently. An exact command for a method the actor read can still supply a new fact. The command check compares the advertised method and fully qualified filter with xUnit-attributed definitions in this frozen source. The source verifier tracks enclosing namespace and class braces after masking comments and literals. Its frozen control accepts the method in PipeliningTests at line 172 and rejects the same method name under the earlier ConcurrencyTester class. It does not run framework discovery. A repeated edit must show no additional context. A failed comparison leaves its checks and both payloads in the receipt. Running the comparison measures hook behavior only.

## Cross-build startup map parity

Run `heron_product_map_parity.py --snapshots <frozen-snapshots> --reference <previous-product-parity.json> --heron-fixture <live-fixture> --airkctl <sealed-cli> --output <fresh-private-folder>` for the small and default map profiles on ServiceWire G1 and Munarium T1. It authenticates the previous receipt against the original paid stream and compares exact UTF-8 startup additions in four fresh native sessions. The fixture owner handles shutdown and disposal of the two work trees and index copies.

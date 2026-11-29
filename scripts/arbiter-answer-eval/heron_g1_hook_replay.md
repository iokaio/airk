# Heron G1 hook replay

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

The private replay.json contains the historical after-edit addition and its actual UTF-8 length, the new hook stdout, the native summary trace and a separate small-map SessionStart example on the pristine copy. The historical cover-only start produced zero bytes. Relationship checks and runnable commands are assessed independently. An exact command for a method the actor read can still supply a new fact. The command check compares the advertised method and fully qualified filter with xUnit-attributed definitions in this frozen source. It does not run framework discovery. A repeated edit must show no additional context. A failed comparison leaves its checks and both payloads in the receipt. Running the comparison measures hook behavior only.

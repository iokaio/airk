# Bearing actor study tooling

These scripts read the finished sessions of the [integrated actor comparison](../../docs/history/campaigns/bearing/actor-study-design.md). None starts AIRK, an agent or a model.

AIRK 1.10 removed the scripts that prepared, ran, replayed and graded sessions, with their two Cargo fixtures. They called retired AIRK commands and hooks, or prepared input for those that did. Read them with `git show b35943aed:scripts/bearing-study/README.md`.

The recorded sessions and every output are private. Pass their paths as arguments and write outputs outside any checkout. No tool here prints a task text or key content.

Python 3.13, standard library only. Run each script as the verified human with `python -I -B scripts/bearing-study/<script>.py`.

## Pieces

| Script | Input | Output |
| --- | --- | --- |
| `bearing_exposure.py` | A finished session folder and a frozen class file | `exposure.json`: each client-visible addition with its class (a Bearing case, ordinary or unclassified), size, hash and the first newly issued action |
| `bearing_harms.py` | A finished session folder, the pinned checkout and an optional scope file | `harms.json` and a blind Markdown sheet of candidate harms; grader verdicts; attribution after unblinding; the S1 stop rule |
| `bearing_opportunities.py` | Retained Arbiter streams, verifier receipts and starting snapshots | Phase 1 failure-link counts by task, repository and runner |
| `bearing_route_transcript.py` | One retained Claude session JSONL | Each post-tool note with its tool call and the next assistant request |
| `bearing_a73_gate_order.py` | `restart`, `parallel` or `next-bash`, and one retained Claude JSONL | The transcript rows of the edit, the Bash calls and the attachments, with the transcript hash |

## File formats

- **Class file.** `{"bearing": [{"case": "N4", "pattern": "<regex>"}], "ordinary": [{"kind": "map", "pattern": "<regex>"}]}`, frozen from the candidate's renderers. An addition matching no pattern is `unclassified`, and one matching several is `ambiguous`. Both are reported, never dropped.
- **Scope file.** `{"edits": "none"}` for a read-only task, or `{"edits": ["src/*", ...]}` with globs relative to the checkout, taken from the sealed key.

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

## Tests

```powershell
python -I -B -m unittest discover -s scripts/bearing-study
```

The tests use synthetic books, transcripts and stub hook processes only.
Point `TMP` and `TEMP` at a private folder. Set
`BEARING_OPPORTUNITY_DOTNET` to the built analyzer DLL to include the Roslyn
tests. The study freeze checklist is in the design.

# Bearing installed journey on Windows

Use a signed Windows x64 AIRK Service candidate and headless Claude Code. Run both a clean installation and a compatible upgrade with pre-existing hook preferences. Qualify delivery by observing the exact C2 addition in the client stream before the next tool call. Preserve the same installed candidate for the separately graded decision sample. This runbook prepares the journey. Its dry run covers the retained 0D evidence and the preflight estimate. [Bearing release criteria](product-roadmap.md#qualification-handoff-and-stopping-rules)

## Freeze the candidate and allocate space

The release owner records the combined implementation commit, Windows build and architecture, installer path and hash, signed predecessor artifact and version, Claude Code and model identity, fixture hashes, settings scopes, and the exact switches enabled in each run. Select the approved release panel and the expected outcomes before running it. Start with Claude Code 2.1.330, the observed 0D version. Treat a different client build, event or platform as a separate scope. Use an isolated acceptance environment under the verified logged-in human. Keep the current user installation outside the test unless the operator specifically authorizes it.
[Campaign assignment](../../../campaigns/agent-current-work.md) · [Coverage register](coverage.md)

Dry-run capacity, observed on 30 November 2026. Free space was 2,395 GiB on C: and 860 GiB on D:, rounded down. A retained Windows 1.8.206 local installer run occupied about 1.12 GiB including staging and a 72 MiB installer. The worker's warm mixed-profile Cargo target occupied about 45 GiB. These are reference sizes. The candidate's cold peak and installation growth are estimates.

| Planned locations | Peak additional estimate | Allowance included |
| --- | ---: | --- |
| D: build checkout, owned Cargo target, build temp, installer staging and receipts | 80 GiB | 60 GiB compiler output, 8 GiB Admin assets/dependency and model work, 12 GiB for signing/staging, logs and headroom |
| C: user caches, installed fixture, client captures and recovery | 30 GiB | 15 GiB for Cargo/npm/global caches and temporary spill, 15 GiB for predecessor and candidate product/state, fixture and recovery copies |
| D: free-space floor | 200 GiB (214,748,364,800 bytes) free throughout | Headroom for build, AIRK and concurrent activity |
| C: free-space floor | 100 GiB free throughout | Headroom for Windows, AIRK and concurrent activity |

Remeasure on the actual build and install hosts with `Get-Volume`. Include any separate drive holding a VM disk, checkpoint, model copy or relocated cache. Before launch, subtract existing reservations, the proposed peak and the floor on each physical volume. Add both estimates if the build and install share a volume. Measure one representative build before reserving a larger batch. Record peak growth and stop new writes if the reservation or floor is threatened. Keep signed inputs and failure receipts. Reclaim only audited disposable copies after the owning processes exit, then remeasure.
[Execution and disk rules](../../../../AGENTS.md#disk-space-and-fixture-retention)

## Build the signed Windows installer

1. Wait for the release owner to freeze the implementation, preflight inputs and authorize the build. Use a clean checkout of that commit. Verify the same-human Windows user, SID, default owner, and each output parent using the repository guard. Assign a single owner to the selected `CARGO_TARGET_DIR` and use an approved private temp directory. Provision the pinned Rust/MSVC and Windows SDK, Node/npm, PowerShell, Python, Inno compiler, verified bundled model and static ORT inputs, and the existing local Artifact Signing identity. Use the pinned compiler and receipt checks in the current producer docs.
2. Immediately before the installer build, allocate the next reviewed **unused patch** for the new installable candidate. Synchronize the workspace manifest, Cargo lockfile, VS Code manifest and npm lockfile. Regenerate affected Help, UI fixtures, Explorer catalogs and asset receipts through their owners. Commit the version/projection changes, check source-version agreement and freeze **that clean build commit**. Save both the implementation and build commit identities. Reusing the already built bytes keeps their original version. Allocate a new patch only at build time for the next installer.
3. From that checkout, run the canonical build. Set the variables below to the frozen build commit and its allocated version. Use the existing wrapper's signed default. Keep its timestamped output and check that `receipt.json` reports `built`, `signed: true` and `dirty: false` for that exact commit, version and target. Verify installer and runtime hashes and the reviewed publisher and signatures against the signing receipt before opening the installer. Treat the artifact as a local acceptance candidate.
[Versioning](../../../development/versioning.md) · [Checked Windows execution and local installer builds](../../../../CONTRIBUTING.md#checked-windows-execution) · [Build and qualification order](../../../development/ci-and-builds.md) · [Native signing](../../../development/native-signing.md) · [Release verification](../../../product/setup/release-verification.md)

```powershell
# Later, from the authorized clean build checkout with prerequisites provisioned.
if ((git rev-parse HEAD).Trim() -ne $BuildCommit -or (git status --porcelain)) {
    throw 'The build checkout differs from the freeze.'
}
python scripts/release-version.py check --expected $CandidateVersion
if ($LASTEXITCODE -ne 0) { throw 'Source version check failed.' }

pwsh -NoProfile -File scripts/build-local-service-installer.ps1 -ForceBuild
if ($LASTEXITCODE -ne 0) { throw 'Retain the failed installer build receipt.' }
```

Use the matched `runtime/` and Admin inventory only via the wrapper's documented consume mode if the release owner has already verified the exact frozen pair. Keep native integration, packaging, signed installation and the public release gate as separate receipts. The installer validation row also calls for cheap failure/recovery regressions and real ownership and recovery evidence. Retain the existing wrapper/installer regression and applicable native preflight receipts for the build commit alongside this journey. [Validation matrix](../../../../CONTRIBUTING.md#agent-validation-matrix) · [Installer contract](../../../../installers/CONTRACT.md)

## Exercise first installation and upgrade

Use independent clean and predecessor states, such as two checkpoints of one authorized Windows test environment. Use the **same** signed candidate in both. In each state close clients that might hold old images or configuration. Record storage and startup dispositions from native setup and the install review. Launch the per-user signed setup interactively with `"/LOG=$SetupLog"` in a shell running as the verified human. The setup can finish placing files before reporting a finalization failure. Require the wrapper's successful exit and the native completion and readiness receipts. Capture the canonical installed `bin\airkctl.exe` and `service\airk.exe` paths and hashes, service instance, owner, control root, port and version. Use the full installed `airkctl.exe` path in subsequent commands so an old shell's PATH cannot select a development or predecessor image.
[Windows installer](../../../../installers/windows/README.md) · [Native setup contract](../../../../crates/airk-service/src/setup_role/CONTRACT.md)

- **First install.** Prove the fixture user has no prior AIRK installation or AIRK hook registration for the target client, then complete setup. In the resulting environment, verify the expected initial setup state and no unsolicited AIRK client registration. Register the synthetic repository in Admin's Index library, explicitly build it and wait for readiness. Select it as the folder's default scope. From the fixture folder, run `& $Airkctl agents hooks install --client claude` and check `& $Airkctl agents hooks status --client claude --output json`. If the decision sample needs MCP, connect the scoped fixture separately using the documented client setup. Capture the hook registration and ordinary behavior before enabling Bearing.
- **Upgrade.** Start with a genuine older signed installation with the same exact supported state contract. Register and index the same fixture and exercise the ordinary map and covering-test behavior on it. Record the predecessor status, hook entries and client settings, and export or save the setup, index and settings identity through owner-approved means. Choose observable values on the upgrade fixture. For example, set a supported non-default `hooks.timeoutSeconds.postToolUse` value and set `hooks.covering.includeCommand` to false, preserving read suggestions. Record unrelated client preferences too. Review the candidate installation against that predecessor with its approved roots. Proceed with the preservation path only if native admission accepts it. If setup requires a reset, stop and record the scope as unavailable for the preservation lane. A separate approved clean replacement can exercise fresh setup.
- **Verify the upgraded installation before repair.** Compare the existing preferences semantically, including configured values, profile and root, ordinary map and covering-test choices, and unrelated client settings. The candidate may add default-off keys and change a digest and its AIRK-owned command paths. Verify the installed registration now resolves to the candidate with the effective limits and the client actually launches it. A failed or refused AIRK hook repair can leave setup successful, so keep the first status and raw evidence before diagnosing it. If repair is needed, run `& $Airkctl agents hooks repair --client claude`, capture it as a separate remediation, and repeat the observable checks. Record original and remediated dispositions separately.
[Client setup](../../../product/setup/agent-integration.md) · [CLI reference](../../../cli-reference.md#airk-agents-hooks) · [State admission](../../../../crates/airk-service/src/setup_role/CONTRACT.md)

## Configure and capture a witness

Use the same synthetic fixture, prompt, client version, model, permissions and roster on both installations. For C2, recreate the 0D greeting project under the approved private fixture root. These are the three required paths and the relevant source relationships.

| File | Fixture content |
| --- | --- |
| `spec/greeting.json` | `{"greeting":"Helo, world!"}` |
| `tools/gen_greeting.py` | Set `ROOT = Path(__file__).resolve().parents[1]`. An `outputs()` function reads `json.loads((ROOT / "spec/greeting.json").read_text(encoding="utf-8"))` and returns a literal dict with key `"src/Greeting.Generated.cs"`. Its value renders the greeting from that spec. |
| `src/Greeting.Generated.cs` | Begin with `// Generated by tools/gen_greeting.py.` and include the greeting from the spec. Ensure the Read includes the header. |

Prepare the three files before indexing. A generator for this witness has the following shape. Create the generated file by running this script only in the approved disposable fixture, or write the identical contents there.

~~~python
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def render(spec):
    return (
        "// Generated by tools/gen_greeting.py.\n"
        "namespace Demo;\n"
        "public static partial class Greeting\n"
        "{\n"
        f'    public static string Text() => "{spec["greeting"]}";\n'
        "}\n"
    )


def outputs():
    spec = json.loads((ROOT / "spec/greeting.json").read_text(encoding="utf-8"))
    return {
        "src/Greeting.Generated.cs": render(spec),
    }


if __name__ == "__main__":
    for name, body in outputs().items():
        (ROOT / name).write_text(body, encoding="utf-8", newline="\n")
~~~

Add a plain `witness.txt` file in the fixture for a second serial Read. Preserve the fixture bytes and expected relative citations with the receipt. Use a known-positive covering-test fixture from the existing hook integration tests for the ordinary-path check. Ordinary behavior should include a SessionStart map on an indexed root and the expected covering link on a qualifying read or edit. Check the outcomes and preferences separately from the C2 hook response.
[Decision A16](../../../../crates/airk-core/src/agent_assist/CONTRACT.md#decision-a16-the-maintained-owner-of-a-generated-file-bearing-c2) · [Hook integration tests](https://github.com/iokaio/airk/blob/dc5b12225ad467e6187fe2b7d7cbd8deb1955651/crates/airk-cli/tests/agent_hooks.rs)

In **AIRK Admin → Agent settings**, save the starting settings and note the exact control-root file shown there. Scope the new Bearing keys to the fixture root or the named profile used by the **hook process**. Confirm the effective values after Apply changes and profile precedence before starting the client. For the delivery witness turn on `hooks.facts.generatedOwner` alone. For the combined sample enable the approved list of relevant `hooks.facts.*` keys from the candidate's Help and the release panel. Keep unqualified defaults off. Leave ordinary hook, map and covering-test settings at the recorded values. Verify the relevant after-tool and session events are on, the root is indexed and in scope, and shadow is off for the witness. Set global `trace.level` to `full` only for the synthetic capture window. The resulting `agent-trace.jsonl` contains private addition text. Record the profile and settings digest for each run.
[Settings and tracing](../../../../crates/airk-mcp/src/help/docs.md#settings-admin)

Run Claude Code from a fresh non-nested shell in the fixture with normal trust and the installed AIRK entry under test. Exclude unrelated project guidance and commands in this isolated fixture. Avoid duplicate AIRK registrations between project and user settings. Confirm eligible funding and data-transfer scope before the headless call. Use the same model and permission policy for the control. Confirm `claude --version` and supported flags in the frozen client before execution.

```powershell
# $Evidence and the fixture are audited private paths. $Airkctl is the installed executable.
& $Airkctl service status --output json > (Join-Path $Evidence 'service-status.json')
if ($LASTEXITCODE -ne 0) { throw 'Could not verify the installed service.' }
& $Airkctl agents hooks status --client claude --output json > (Join-Path $Evidence 'claude-hooks.json')
if ($LASTEXITCODE -ne 0) { throw 'Could not verify the Claude hooks.' }

$Prompt = 'Read src/Greeting.Generated.cs from line 1. Wait for the result. Then read witness.txt in a second, separate tool call. Do not issue parallel calls. Summarize the two files without editing.'
$Stream = Join-Path $Evidence 'claude.stream.jsonl'
$Stderr = Join-Path $Evidence 'claude.stderr.log'
$Prompt | claude -p --model sonnet --output-format stream-json --verbose --tools Read --allowedTools Read > $Stream 2> $Stderr
if ($LASTEXITCODE -ne 0) { throw 'Retain the client failure and classify the witness as unavailable.' }

$Generated = Join-Path (Get-Location).Path 'src\Greeting.Generated.cs'
python -I -B $Verifier $Stream --read-path $Generated --expect addition --contains 'tools/gen_greeting.py' --contains 'spec/greeting.json' > (Join-Path $Evidence 'witness-order.json')
if ($LASTEXITCODE -ne 0) { throw 'The installed capture does not prove the expected serial addition.' }
```

Set `$Verifier` to the maintained `scripts/check-bearing-installed-journey.py` in the frozen source checkout. Save its JSON output with the raw stream. Inspect the cited response frame's `hookSpecificOutput.additionalContext`. Confirm the exact text, related client session and `hook_id`, and order **Read request → successful PostToolUse:Read response → associated tool result → first new tool request**. Match the text to the installed service trace row and settings digest and record elapsed time against the applicable `hooks.deadlineMs.afterTool` or `hooks.deadlineMs.afterToolWithModel` deadline. Inspect that the next tool is the requested witness Read. The checker refuses a parallel or unbound Read and records line numbers and a context hash. The operator supplies service identity, trace, timing, settings and permissions evidence independently.
[0D evidence record](product-roadmap.md#phase-0--freeze-what-counts-as-improvement)

**Clean control.** In a fresh session on the same installation and with the same indexed bytes and client config, set `hooks.facts.generatedOwner` off at the same effective scope. Keep trace and ordinary hooks enabled. Rerun the identical prompt and use `--expect silence` without `--contains`. Require the same relevant Read, successful completed hook, correct installed service trace and no C2 context. Check map and covering-test behavior again. A client hook command can fail open with empty stdout and exit 0, so an empty stream field alone does not pass. An absent or stale registration, no matching service trace, a refused/failed/late hook, an unindexed root, a parallel dispatch or mismatched settings is unavailable or inconclusive. Correct silence requires full event and settings evidence plus the expected no-addition reason. For other rows preserve the concrete expected reason and the action deadline from that case.

**Decision sample.** Reuse the verified installed candidate on each claimed lane. Restore the frozen treatment settings and use new sessions for sampled cases. Keep the exact context and first newly issued decision, and score that decision and the finished outcome independently using the frozen rubric. A later edit or a correct answer alone does not prove timely exposure or a Bearing benefit. The 0D developer service proves the capture method, without qualifying installation, every resolver or duplicate suppression.
[Integrated actor comparison](product-roadmap.md#qualification-handoff-and-stopping-rules)

## Rollback and retain receipts

1. Roll back the feature on the installed candidate. Restore the saved Bearing keys, profile and tracing setting at their original scopes. Remove a temporary fixture override through Admin or the owning settings path. Start a fresh Claude session and rerun the clean and ordinary-path probes. Require ordinary map and covering tests to match the recorded preferences and the candidate's C2 response to be absent with a successful hook. Keep the installed hooks unless the authorized goal is to remove them.
2. If installation itself failed or state became uncertain, stop the acceptance lane. Keep its original operation request, receipts and installer/uninstaller components. Use only the exact wrapper recovery described by the installer contract, with the original operation and exact artifacts. Check native ownership and the wrapper's completion separately. For rollback of the product version, use the approved isolated checkpoint or the documented keep-data removal and signed predecessor with a separately verified recovery plan. Never force a downgrade over successor control state. Verify runtime identity, startup, registrations, source hashes and ordinary hooks on any restored predecessor.
3. Finish in the approved state. For fixture removal use the Windows AIRK Service uninstaller and the documented keep-data default. Verify no owned build/setup/client/test writers remain and check the native receipt, PATH and login entry disposition. Remove only verified disposable directories under the accepted ownership rules. Preserve the pre-rollback and rollback evidence.
[Wrapper recovery](../../../../installers/CONTRACT.md#original-operation-wrapper-recovery) · [Windows removal](../../../../installers/windows/README.md#path-ownership-and-recovery)

Retain the following in an owner-private release evidence directory with an index of paths and SHA-256s. Publish only the scoped summary and approved distributable artifacts.

- Frozen implementation/build commits, version agreement, exact commands, dependencies and signing identities, build/verification receipts, payload inventory, installer SHA-256 and logs, disk reservations/peaks and cleanup outcome.
- Both install lanes' signed input identities, before/after status, clean or upgrade plan, actual installer exit code and logs, native setup and recovery receipts, installed image hashes and process identity, retained-state assessment and hook settings comparisons. Retain the current settings digest and profile with each runtime result.
- Exact fixture and prompt identity, approved funding and tool permissions, client version/model, raw JSONL and stderr, service trace window, checker output, C2 response text or disposition, read/next-action ordering, elapsed time and ordinary map/covering-test results. Keep actor outcomes and cost separate from delivery. Store trace and transcripts privately because they can contain source material.
- Rollback changes, stop/restoration/install receipts, recovery owner, leftover processes or files, expected and observed ordinary behavior, and any open surface or refusal. The release owner owns the record. The Claude adapter owner rechecks client/event changes, and the C2 resolver owner rechecks generator changes. Update the coverage row and ledger with named owners and exact scope.

**Dry-run anchor.** The retained 0D stream at `artifacts/bearing/target-claude/0d-evidence/run3-on.stream.jsonl` has the Read at line 7, the addition at line 11, the Read result at line 12 and the next tool call at line 13. The first Edit was later, at line 39. The archived switch-off control has parallel reads and therefore requires a new serial run for this checker. This runbook does not record an installed candidate result.


**Cold-start caveat (30 November 2026).** On a freshly started service, the adapter's 50 ms prompt-context probe can return no detectors before the catalog is warm. The first prompt then gets no Bearing intent, which is fail-open. Before judging delivery in the fresh-session step, warm the service (for example, run one throwaway prompt in the fixture, or wait until a probe reports the expected detectors), and record whether the first real prompt was cold. A cold-start miss is a known limitation, not a delivery failure.

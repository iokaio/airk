# Workbench Windows CLI probes

These scripts exercise a disposable CLI connection and its Windows Job Object.
They take an executable and arguments, optional short stdin frames, and a
deadline. They record argv, stdout and stderr lines, the exit outcome, elapsed
time, and whether each observed job member exited. The fixture performs no
network calls. The probe contains processes and their descendants in its job.
The adapters' file access and provider use are separate observations.

Run from the repository root in the checked same-user PowerShell environment.
Use Python 3.13 and the installed client versions. The example creates the
ignored probe directories and runs two fixture checks. Supply the logged-in
human SID for this host.

```powershell
. ./scripts/dev/assert-human-execution.ps1
$root = $PWD.Path
$sid = '<verified human SID>'
$null = Assert-AirkHumanExecution $sid
foreach ($relative in 'temp', 'temp/wb-host-probe', 'temp/wb-host-probe/fake') {
    $dir = Join-Path $root $relative
    $null = Assert-AirkOutputParent $dir $root $sid
    if (-not (Test-Path -LiteralPath $dir)) { $null = New-Item -Path $dir -ItemType Directory }
    $null = Assert-AirkCreatedOutput $dir $root $sid
}
python -B scripts/dev/workbench-probes/probe.py --cwd temp/wb-host-probe/fake --self-test
```

A successful fixture reports `checks` equal to 2. The first case must decode the
fixture's accented attachment across separate writes and receive a terminal
result. The second waits for the fake CLI, its child and its grandchild to
announce readiness, closes the job, and waits on the retained kernel handles
for all observed members.

Use `Invoke-Probe.ps1` for a protected real-client throwaway directory. It
checks the Windows identity, verifies Git discovery stops before the checkout,
redirects process temporary files, and audits the new run directory and its
outputs. Use a fresh name for each attempt. Audit any vendor profile or cache
outputs the chosen CLI can produce outside the run directory.

```powershell
./scripts/dev/workbench-probes/Invoke-Probe.ps1 -Client claude -Name claude-version -ExpectedSid $sid -ClientArguments @('--version')
```

The receipt is `temp/wb-host-probe/<name>/receipt.json`. Use
`-ReceiptKind ClaudeAuth` or `-ReceiptKind GrokModels` for those status
commands so the receipt contains only selected billing-route fields. For a
protocol exchange, pass `-ProtocolArguments` with `--input <line>`,
optional `--keep-stdin`, and repeated `--send <selector> <line>`. Selectors
match a literal fragment or the JSON top-level `id=`, `method=`, or `type=`
field. Payload templates resolve `{probeDir}` to the escaped working directory
and reuse the ACP `{sessionId}` from an earlier matched reply. Use the unquoted
`{rpcId}` placeholder to answer an ACP request with its original numeric or
string ID. `{threadId}` and `{requestId}` come from the matching frame.
`--stop-on <selector>` closes the job when that line is seen and
retains the member exit observations. A transport stop is separate from the
provider's terminal result. Use small frames and inert fixtures. ACP receipts
keep mode, action counts, usage, terminal and process outcomes. They drop raw
frames, profile data, paths, session IDs and model messages. Other diagnostic
receipts stay private under ignored `temp/`. To replace old raw receipts,
preflight each input and its .projected sibling, then run
`python -B scripts/dev/workbench-probes/acp_receipt.py RECEIPT...`. Audit the replaced files and record their new digests.

The `fake_client.py --mcp-discovery` mode serves one inert MCP tool. Use it
with a synthetic ACP session/new stdio descriptor to verify that the installed
vendor connects and requests tools/list before a model prompt. The probe
directory contains only readiness markers and the projected ACP receipt.
The installed Workbench test independently observes the exact AIRK bridge.

The `fake_client.py --codex-fixture` mode covers the Codex app-server
handshake, account check, thread and turn exchange, approval, interruption and
startup import failure. It prints protocol frames on stdout and fixture startup
diagnostics on stderr. It reuses the descendant fixture for the guarded Stop case.

One user click per test prompt and a recorded paid-batch ceiling apply to any
model-backed rerun. Use the
[probe matrix](../../../docs/campaigns/workbench-v2/phase0/client-matrix.md) for the
client arguments, effective routes and observed results.

## Copilot ACP timing

`copilot_lifecycle.py <native-copilot.exe> <disposable-folder> direct|tool-first`
runs one owner-authorized subscription turn over the read-only ACP route.
Use a fresh checked directory under `artifacts/copilot-stop` and a fictional
`finch.txt` for the tool-first case. Use the existing normal Copilot home
only when the owner authorizes it. Check the hashes of `config.json`,
`settings.json` and `permissions-config.json` before and after each launch.
Stop on a folder-trust, sign-in or billing request.

The probe contains the CLI in a Windows job and emits only frame types,
relative timings, process exit status, and drain evidence as JSON. It
closes input on the correlated prompt result and measures the natural
exit. It sends no production evidence-server descriptor and records no
frame bodies, account data, or credentials.

## Workbench lifecycle fixtures

The Rust host tests launch the fake client through the same Windows Job
Object and stream reader used by the Claude Code adapter. The fixture speaks
Claude stream-json and supports a held stream, active fake descendants,
an edit approval and a dropped acknowledgment. It sends no model prompts.
The tests start the Rust test binary as the fake CLI. Run the focused tests
after scoped Clippy in the checked PowerShell shell.

~~~powershell
cargo nextest run --profile ci -p airkctl --lib --test workbench_lifecycle_cases --locked --offline --timings -E 'test(workbench::host::tests::) | binary(workbench_lifecycle_cases)'
~~~

For the Grok and Antigravity candidate transports, set
`AIRK_WORKBENCH_PROBE_PYTHON` to the audited absolute Python executable.
Run the ignored deterministic ACP cases explicitly. These cases launch
`fake_client.py` in the production job and exercise signed-out startup,
ordered packet text, owner-only approval, repeated vendor request IDs and
Stop with active descendants. The fake keeps the production admission
gate closed. It does not use either installed vendor CLI or profile.

~~~powershell
cargo nextest run --profile ci -p airkctl --lib --locked --offline --timings --run-ignored only -E 'test(workbench::host::tests::adapters::vendor_)'
~~~

The ignored paid Haiku canary uses the framed Rust host with an injected
native admission owner. Set AIRK_WORKBENCH_CANARY_ROOT to a new verified
throwaway directory under the worktree's temp folder. Set
AIRK_WORKBENCH_CANARY_PROFILE to the verified Claude configuration
directory. The throwaway directory permits one attempt. The test projects
usage and compares the attachment at the
native stdin writer with the approved 1B preview. Run the paid case only
under an explicit operator authorization and recorded ceiling.

~~~powershell
cargo nextest run --profile ci -p airkctl --lib --locked --offline --timings --run-ignored ignored-only --retries 0 --no-capture -E 'test(=workbench::host::tests::paid_haiku_canary_through_framed_host)'
~~~

## Codex app-server startup

Run the same transport probe in a Codex worker and in a plain Orca
PowerShell terminal. Compare the actual process ancestry as well as the
timings. Rerun with -IsolatedHome to store the entire Codex profile in the
fresh throwaway directory.

~~~powershell
./scripts/dev/workbench-probes/Probe-CodexStdio.ps1 -Context worker -ExpectedSid $sid
./scripts/dev/workbench-probes/Probe-CodexStdio.ps1 -Context terminal -ExpectedSid $sid
./scripts/dev/workbench-probes/Probe-CodexStdio.ps1 -Context terminal -ExpectedSid $sid -IsolatedHome
~~~

The probe sends only the app-server initialize request. It uses no
authentication commands and opens no model turn. Its summary shows the
process ancestry and names of Codex environment variables without their
values. The private receipt contains the raw frames and job exit witnesses.

On 2 December 2026, Codex 0.171.0 timed out under both the worker and
plain terminal with the default profile. With a fresh CODEX_HOME it
acknowledged initialization in both contexts.

| Profile | Codex worker | Plain Orca terminal |
| --- | --- | --- |
| Default | Timeout at 20.050 s, three observed members exited | Timeout at 20.054 s, three observed members exited |
| Isolated | Acknowledged in 0.335 s, five observed members exited | Acknowledged in 0.356 s, five observed members exited |

This historical probe isolated the import delay. The Workbench adapter uses
the normal profile. Deterministic fixtures cover the account handshake using
both ChatGPT and API key accounts, permission relay and interruption.
Live qualification remains a separate task.

`workbench_picker_status_job_supplies_eof_on_stdin` checks that the native job
closes stdin before collecting status. Windows uses `--status-fixture`. On
POSIX the integration test invokes `airk workbench clients` with a fake Codex
executable in an isolated PATH, so the actual CLI supplies the private reaper.
The fixed-argument test also asserts that Copilot, Grok and Antigravity start
no status command.

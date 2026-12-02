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
and can take `{sessionId}`, `{threadId}`, or `{requestId}` from the matching
reply. `--stop-on <selector>` closes the job when that line is seen and
retains the member exit observations. A transport stop is separate from the
provider's terminal result. Use small frames and inert fixtures. Receipts can
contain exact arguments, model output and provider session identifiers. Keep
them under ignored `temp/`.

One user click per test prompt and a recorded paid-batch ceiling apply to any
model-backed rerun. Use the
[probe matrix](../../../docs/Workbench-v2/phase0/client-matrix.md) for the
client arguments, effective routes and observed results.
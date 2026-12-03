# SPDX-License-Identifier: Apache-2.0
param([switch]$BudgetOnly)

$ErrorActionPreference = 'Stop'

function Assert-AirkScoringJob([hashtable]$Observed, [hashtable]$Approved) {
    if ($Approved.Job -cnotin @('scoring-windows-build', 'scoring-windows-qualify') -or $Approved.Commit -cnotmatch '^[0-9a-f]{40}$' -or
        $Approved.Run -cnotmatch '^[1-9][0-9]*$' -or $Approved.Attempt -cnotmatch '^[1-9][0-9]*$') {
        throw 'Approved scoring run identity is incomplete'
    }
    if ($Observed.Repository -cne 'iokaio/airk' -or $Observed.RepositoryId -cne '1418150478' -or
        $Observed.OwnerId -cne '152147161' -or $Observed.Runner -cne 'self-hosted' -or
        $Observed.Event -cne 'workflow_dispatch' -or $Observed.Ref -cne 'refs/heads/staging' -or
        $Observed.Workflow -cne 'iokaio/airk/.github/workflows/github-release.yml@refs/heads/staging' -or
        $Observed.Job -cne $Approved.Job -or $Observed.Commit -cne $Approved.Commit -or
        $Observed.WorkflowCommit -cne $Approved.Commit -or $Observed.Run -cne $Approved.Run -or
        $Observed.Attempt -cne $Approved.Attempt) {
        throw 'A6000 runner refused an unapproved scoring job'
    }
}

function Get-AirkScoringReservation([uint64]$FreeBytes, [string]$Peak, [string]$Outstanding) {
    [uint64]$peakBytes = 0
    [uint64]$reservedBytes = 0
    if ($Peak -cnotmatch '^[1-9][0-9]*$' -or $Outstanding -cnotmatch '^(0|[1-9][0-9]*)$' -or
        -not [uint64]::TryParse($Peak, [ref]$peakBytes) -or
        -not [uint64]::TryParse($Outstanding, [ref]$reservedBytes)) {
        throw 'A6000 job requires measured peak and outstanding D volume reservations'
    }
    [uint64]$floor = 214748364800
    if ([decimal]$FreeBytes -lt ([decimal]$floor + $peakBytes + $reservedBytes)) {
        throw 'A6000 job would encroach on the D volume floor or outstanding reservations'
    }
    return [ordered]@{
        volume = 'D:'
        observed_free_bytes = $FreeBytes
        outstanding_reserved_bytes = $reservedBytes
        peak_additional_bytes = $peakBytes
        required_floor_bytes = $floor
    }
}

$approved = @{
    Job = $env:AIRK_SCORING_RUNNER_JOB
    Commit = $env:AIRK_SCORING_RUNNER_COMMIT
    Run = $env:AIRK_SCORING_RUNNER_RUN
    Attempt = $env:AIRK_SCORING_RUNNER_ATTEMPT
}
if (-not $BudgetOnly) {
    Assert-AirkScoringJob @{
        Repository = $env:GITHUB_REPOSITORY
        RepositoryId = $env:GITHUB_REPOSITORY_ID
        OwnerId = $env:GITHUB_REPOSITORY_OWNER_ID
        Runner = $env:RUNNER_ENVIRONMENT
        Event = $env:GITHUB_EVENT_NAME
        Ref = $env:GITHUB_REF
        Workflow = $env:GITHUB_WORKFLOW_REF
        WorkflowCommit = $env:GITHUB_WORKFLOW_SHA
        Job = $env:GITHUB_JOB
        Commit = $env:GITHUB_SHA
        Run = $env:GITHUB_RUN_ID
        Attempt = $env:GITHUB_RUN_ATTEMPT
    } $approved
}

if ($PSVersionTable.PSVersion.Major -lt 7 -or -not $IsWindows) {
    throw 'The A6000 job requires PowerShell 7 on the approved Windows host'
}
$token = [Security.Principal.WindowsIdentity]::GetCurrent()
try {
    $sessionId = (Get-Process -Id $PID).SessionId
    $expectedOwner = $env:AIRK_SCORING_NATIVE_OWNER_SID
    if ($sessionId -le 0 -or -not $expectedOwner -or
        $token.User.Value -ne $expectedOwner -or $token.Owner.Value -ne $expectedOwner) {
        throw 'The A6000 hook did not inherit the approved interactive human'
    }
    $explorers = @(Get-CimInstance Win32_Process -Filter "Name='explorer.exe' AND SessionId=$sessionId")
    $owners = @($explorers | ForEach-Object {
        $owner = Invoke-CimMethod -InputObject $_ -MethodName GetOwnerSid
        if ($owner.ReturnValue -ne 0) { throw 'Cannot verify the interactive A6000 owner' }
        $owner.Sid
    } | Sort-Object -Unique)
    if ($owners.Count -ne 1 -or $owners[0] -ne $expectedOwner) { throw 'Unexpected A6000 interactive owner' }
    $identity = [pscustomobject]@{
        UserName = $token.Name
        UserSid = $token.User.Value
        OwnerSid = $token.Owner.Value
        SessionId = $sessionId
        InteractiveOwnerSids = $owners
        TokenSids = @($token.User.Value) + @($token.Groups | ForEach-Object Value)
    }
} finally { $token.Dispose() }


$session = [IO.Path]::GetFullPath($env:AIRK_SCORING_RUNNER_SESSION)
$expectedSession = 'D:\code\Github\airk\artifacts\workbench-v2\a6000-qualification-runner\sessions\' +
    "$($approved.Run)-$($approved.Attempt)"
if ($approved.Job -ceq 'scoring-windows-build') { $expectedSession += '-build' }
if ($approved.Job -cnotin @('scoring-windows-build', 'scoring-windows-qualify')) { throw 'Select exactly one scoring job' }
if ($approved.Run -cnotmatch '^[1-9][0-9]*$' -or $approved.Attempt -cnotmatch '^[1-9][0-9]*$' -or
    $session -ine $expectedSession -or $PSScriptRoot -ine (Join-Path $session 'control')) {
    throw 'A6000 runner control path differs from the approved D volume session'
}
$guard = Join-Path $PSScriptRoot 'assert-human-execution.ps1'
if ($env:AIRK_SCORING_RUNNER_GUARD_SHA256 -cnotmatch '^[0-9a-f]{64}$' -or
    (Get-Item -LiteralPath $guard -Force).Attributes -band [IO.FileAttributes]::ReparsePoint -or
    (Get-FileHash -Algorithm SHA256 -LiteralPath $guard).Hash.ToLowerInvariant() -cne
        $env:AIRK_SCORING_RUNNER_GUARD_SHA256) {
    throw 'A6000 runner execution guard differs from the reviewed copy'
}
. $guard
Assert-AirkIdentityObservation $identity $expectedOwner
if (-not $env:AIRK_SCORING_NATIVE_OWNER_NAME -or $identity.UserName -ine $env:AIRK_SCORING_NATIVE_OWNER_NAME) { throw 'A6000 runner identity name differs' }
$null = Assert-AirkOutputPathObservation -Path $guard -Root $session -Identity $identity

$budgetInputs = @(([IO.DriveInfo]::new('D').AvailableFreeSpace), $env:AIRK_SCORING_D_PEAK_BYTES,
    $env:AIRK_SCORING_D_RESERVED_BYTES)
$budget = Get-AirkScoringReservation @budgetInputs
$record = [ordered]@{
    run = $approved.Run
    attempt = $approved.Attempt
    commit = $approved.Commit
    job = $approved.Job
    observed_utc = [DateTime]::UtcNow.ToString('o')
    budget = $budget
}
if ($BudgetOnly) {
    $record | ConvertTo-Json -Depth 4
    return
}

$work = Join-Path $session 'work'
$paths = @{
    GITHUB_WORKSPACE = $work
    RUNNER_TEMP = $work
    RUNNER_TOOL_CACHE = Join-Path $session 'toolchain'
    TEMP = Join-Path $session 'temp'
    TMP = Join-Path $session 'temp'
    CARGO_HOME = Join-Path $session 'cache'
    RUSTUP_HOME = Join-Path $session 'toolchain'
    CARGO_TARGET_DIR = $work
    PIP_CACHE_DIR = Join-Path $session 'cache'
    HF_HOME = Join-Path $session 'cache'
}
foreach ($name in $paths.Keys) {
    $value = [Environment]::GetEnvironmentVariable($name)
    $checked = Get-AirkCheckedPath -Path $value -Root $paths[$name]
    $null = Assert-AirkOutputPathObservation -Path $checked -Root $session -Identity $identity
}
$output = Join-Path $PSScriptRoot 'job-admission.json'
$null = Assert-AirkOutputPathObservation -Path $output -Root $session -Identity $identity
$stream = [IO.File]::Open($output, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
try {
    $data = [Text.Encoding]::UTF8.GetBytes(($record | ConvertTo-Json -Depth 4) + [Environment]::NewLine)
    $stream.Write($data, 0, $data.Length)
} finally {
    $stream.Dispose()
}
$null = Assert-AirkCreatedOutput -Path $output -Root $session -ExpectedSid $identity.UserSid
Write-Output "A6000 $($approved.Job) admitted for this staging attempt"

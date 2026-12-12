# SPDX-License-Identifier: Apache-2.0
param([Alias("Airk")][string]$BindingCli, [Alias("DisposableInstallId")][string]$BindingId)
function Assert-DisposableVersion($Version, [string]$InstallId) {
    if ($Version.installation.pair -cne 'exact' -or $Version.installation.install_id -cne $InstallId) {
        throw 'disposable_install_id_mismatch: version did not identify the reviewed fixture pair.'
    }
}

function Get-DisposableProgram([string]$Airk, [string]$InstallId, $pointer, [string]$local) {
    $program = [IO.Path]::GetFullPath($pointer.program)
    $default = Join-Path $local 'AIRK Service'
    if ($pointer.schema -cne 'airk-install-pointer/1' -or $pointer.install_id -cne $InstallId -or
        $pointer.record -cne 'install-record.json' -or $program -ieq $default -or
        $program.StartsWith($default + '\', [StringComparison]::OrdinalIgnoreCase) -or
        [IO.Path]::GetFullPath($Airk) -ine (Join-Path $program 'bin/airk.exe')) {
        throw 'disposable_install_pointer_mismatch: the active per-user slot must belong to the named non-default fixture.'
    }
    return $program
}

function Assert-DisposableLocations($Record, [string]$Program, [string]$InstallId) {
    $root = Split-Path $Program
    if ($Record.install_id -cne $InstallId -or (Split-Path $Program -Leaf) -ine 'program') {
        throw 'disposable_layout_mismatch: the record must name the seed ID and its program directory.'
    }
    $expected = @{program='program'; data='data/indexes'; state='state/service'; cache='cache/service'; logs='logs/service'}
    foreach ($key in $expected.Keys) {
        $place = $Record.locations.$key
        if (!$place -or ![IO.Path]::IsPathFullyQualified($place) -or
            [IO.Path]::GetFullPath($place) -ine [IO.Path]::GetFullPath((Join-Path $root $expected[$key]))) {
            throw "disposable_layout_mismatch: $key is outside the seed layout."
        }
    }
}

function Resolve-DisposableInstallation([string]$Airk, [string]$InstallId, $Identity) {
    if (![IO.Path]::IsPathFullyQualified($Airk) -or $InstallId -cnotmatch '^[a-f0-9]{32}$') {
        throw 'disposable_install_input_required: supply the absolute fixture CLI and setup receipt ID.'
    }
    $local = [Environment]::GetFolderPath('LocalApplicationData')
    $pointerFile = Join-Path $local 'AIRK/install-pointer/current.json'
    $null = Assert-AirkOutputPathObservation $pointerFile $local $Identity
    $pointer = Get-Content -Raw -LiteralPath $pointerFile | ConvertFrom-Json
    $program = Get-DisposableProgram $Airk $InstallId $pointer $local
    $cli = Get-AirkCheckedPath $Airk $program
    $record = Get-AirkCheckedPath (Join-Path $program 'install-record.json') $program
    if ((Get-FileHash -LiteralPath $record).Hash -ine $pointer.record_sha256) { throw 'disposable_install_record_changed' }
    $descriptor = Get-Content -Raw -LiteralPath $record | ConvertFrom-Json
    Assert-DisposableLocations $descriptor $program $InstallId
    foreach ($key in 'program','data','state','cache','logs') {
        $null = Assert-AirkOutputPathObservation $descriptor.locations.$key (Split-Path $program) $Identity
    }
    $info = [Diagnostics.ProcessStartInfo]::new($cli)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($argument in 'version','--output','json') { $info.ArgumentList.Add($argument) }
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        if (!$process.WaitForExit(15000)) { $process.Kill(); throw 'disposable_version_deadline' }
        if ($process.ExitCode -ne 0) { throw "disposable_version_failed: $($stderr.GetAwaiter().GetResult())" }
        $version = $stdout.GetAwaiter().GetResult() | ConvertFrom-Json
        Assert-DisposableVersion $version $InstallId
        if ($version.executable_sha256 -ine (Get-FileHash -LiteralPath $cli).Hash) { throw 'disposable_cli_digest_mismatch' }
        return $cli
    } finally { $process.Dispose() }
}

function Assert-ModelSmoke($Step) {
    if ($Step.exit_code -ne 0 -or !$Step.stdout) { throw "model_smoke_failed: exit $($Step.exit_code). See stdout and stderr." }
    $validation = $Step.stdout | python -I -B (Join-Path $PSScriptRoot '../split_receipts.py') --verify-model-smoke 2>&1
    if ($LASTEXITCODE -ne 0) { throw "model_smoke_failed: $validation" }
}

function Assert-CpuProcessBinding($Program, $ProcessId) {
    if (!$Program -or !($ProcessId -as [uint32]) -or $ProcessId -le 0) {
        throw 'installed_process_binding_missing: a program path and positive service PID are required.'
    }
}

function Assert-SelectedCpuResults($Results) {
    foreach ($id in '1.8-modules','1.9-gte','1.10-minilm') {
        if (@($Results | Where-Object { $_.id -ceq $id -and $_.verdict -ceq 'PASS' }).Count -ne 1) {
            throw "selected_cpu_case_missing: $id requires one passing receipt."
        }
    }
}

if ($MyInvocation.InvocationName -ne '.') {
    $ErrorActionPreference = 'Stop'
    . (Join-Path $PSScriptRoot '../dev/assert-human-execution.ps1')
    $boundIdentity = Assert-AirkHumanExecution 'S-1-5-21-3678370870-3858642417-826968105-1002'
    Resolve-DisposableInstallation $BindingCli $BindingId $boundIdentity | Out-Null
}

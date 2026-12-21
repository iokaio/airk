# SPDX-License-Identifier: Apache-2.0
#Requires -Version 7.0
[CmdletBinding()]
param(
    [switch]$SkipChecks,
    [switch]$OpenReview,
    [switch]$RunEditorTests,
    [string]$Airk,
    [ValidatePattern('^[a-f0-9]{32}$')][string]$DisposableInstallId,
    [string]$Journey
)
$ErrorActionPreference = 'Stop'
# The cases setup and update need no AIRK. The others need all three inputs.
$airkEditorInputs = @($Airk, $DisposableInstallId, $Journey | Where-Object { $_ }).Count
if ($airkEditorInputs -and ($airkEditorInputs -ne 3 -or !$RunEditorTests)) {
    throw 'disposable_install_input_required: -Airk, -DisposableInstallId and -Journey belong together with -RunEditorTests.'
}
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') { throw 'This script builds Windows x64. Use hosted CI for the other native platforms.' }
$airkRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$airkTarget = 'x86_64-pc-windows-msvc'
$airkRun = (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0, 8)
$airkOutput = Join-Path $airkRoot "artifacts/local/$airkRun"
New-Item -ItemType Directory -Path $airkOutput | Out-Null
function Invoke-AirkTool {
    param([string]$Tool, [string[]]$Arguments)
    & $Tool @Arguments
    if ($LASTEXITCODE -ne 0) { throw "$Tool failed with exit code $LASTEXITCODE" }
}
$airkPython = if (Get-Command py -ErrorAction SilentlyContinue) { 'py' } else { 'python' }
foreach ($airkTool in @('git', 'cargo', 'rustup', 'node', 'npm.cmd', $airkPython)) { Get-Command $airkTool -ErrorAction Stop | Out-Null }
Push-Location $airkRoot
$airkPreviousBinary = $env:AIRK_TEST_BINARY
try {
    Start-Transcript -LiteralPath (Join-Path $airkOutput 'build.log') | Out-Null
    Invoke-AirkTool rustup @('show')
    Invoke-AirkTool node @('--version')
    Invoke-AirkTool npm.cmd @('ci', '--ignore-scripts', '--no-audit', '--no-fund', '--prefix', 'packages/vscode')
    if (-not $SkipChecks) {
        Invoke-AirkTool cargo @('fmt', '--all', '--check')
        Invoke-AirkTool cargo @('clippy', '--timings', '--workspace', '--all-targets', '--all-features', '--locked', '--target', $airkTarget, '--', '-D', 'warnings')
        Invoke-AirkTool cargo @('test', '--timings', '--workspace', '--all-features', '--locked', '--target', $airkTarget)
        Invoke-AirkTool cargo @('test', '--timings', '--doc', '--workspace', '--locked', '--target', $airkTarget)
    }
    $airkRuntime = Join-Path $airkOutput 'runtime'
    $airkInventory = Join-Path $airkOutput 'admin-assets.json'
    Invoke-AirkTool $airkPython @('scripts/build-admin-assets.py', '--output', $airkInventory)
    Invoke-AirkTool $airkPython @('scripts/build-service-runtime.py', '--profile', 'release', '--destination', $airkRuntime, '--admin-inventory', $airkInventory)
    $env:AIRK_TEST_BINARY = Join-Path $airkRuntime 'airk.exe'
    $airkClientReport = Join-Path $airkOutput 'client-check.json'
    Invoke-AirkTool $airkPython @('scripts/check-service-clients.py', '--runtime-dir', $airkRuntime, '--files', '16', '--preserve-pair-metadata', '--report', $airkClientReport)
    if (-not $SkipChecks) {
        Invoke-AirkTool $airkPython @('scripts/benchmark-code.py', '--binary', $env:AIRK_TEST_BINARY, '--files', '64', '--output', (Join-Path $airkOutput 'code-benchmark.json'))
        Invoke-AirkTool $airkPython @('scripts/check-document-tables.py', '--binary', (Join-Path $airkRuntime 'airksvc.exe'))
        Invoke-AirkTool $airkPython @('scripts/check-storage-lifecycle.py', '--binary', $env:AIRK_TEST_BINARY)
        Invoke-AirkTool $airkPython @('scripts/check-usage-inputs.py', '--binary', $env:AIRK_TEST_BINARY)
    }
    if ($SkipChecks) { Invoke-AirkTool npm.cmd @('run', 'compile', '--prefix', 'packages/vscode') }
    else { Invoke-AirkTool npm.cmd @('test', '--prefix', 'packages/vscode') }
    if (-not $SkipChecks) {
        # Packaging contracts inspect out/. Build the current closure through
        # npm test first; an old extension.js must not hide missing new modules.
        Invoke-AirkTool $airkPython @('-m', 'unittest', 'discover', '-s', 'scripts/tests', '-v')
        & (Join-Path $PSScriptRoot 'check-repo.ps1')
        Invoke-AirkTool git @('diff', '--check')
    }
    Invoke-AirkTool $airkPython @('scripts/package-native.py', '--target', $airkTarget, '--runtime-dir', $airkRuntime, '--output', (Join-Path $airkOutput 'native'))
    # The VSIX is universal and UI-only (split U29): it takes no native input.
    Invoke-AirkTool $airkPython @('scripts/package-extension.py', '--output', (Join-Path $airkOutput 'vscode'))
    $airkReceipt = Get-Content (Join-Path $airkOutput 'vscode/publish/manifest.json') -Raw | ConvertFrom-Json
    $airkVsix = Join-Path $airkOutput "vscode/publish/$($airkReceipt.archive)"
    if ($RunEditorTests) {
        $airkEditorCases = @{ Vsix = $airkVsix; VsixSha256 = $airkReceipt.archive_sha256; Case = @('setup', 'update') }
        if ($airkEditorInputs) {
            $airkEditorCases += @{ Airk = $Airk; DisposableInstallId = $DisposableInstallId; Journey = $Journey }
            $airkEditorCases.Case += 'views', 'investigation', 'map-change'
        }
        & (Join-Path $PSScriptRoot 'integrated-suite/Invoke-ExtensionSuite.ps1') @airkEditorCases
        if ($LASTEXITCODE -ne 0) { throw "Installed editor checks failed with exit code $LASTEXITCODE" }
    }
    if ($OpenReview) {
        $airkCode = (Get-Command code.cmd -ErrorAction Stop).Source
        $airkProfile = Join-Path $airkOutput 'review-profile'
        $airkExtensions = Join-Path $airkOutput 'review-extensions'
        $airkWorkspace = Join-Path $airkOutput 'review-workspace'
        Copy-Item -LiteralPath (Join-Path $airkRoot 'examples/workspaces/project-a') -Destination $airkWorkspace -Recurse
        Invoke-AirkTool $airkCode @('--user-data-dir', $airkProfile, '--extensions-dir', $airkExtensions, '--install-extension', $airkVsix, '--force')
        Invoke-AirkTool $airkCode @('--user-data-dir', $airkProfile, '--extensions-dir', $airkExtensions, '--new-window', $airkWorkspace)
    }
    @{ schema = 'airk-local-build/1'; target = $airkTarget; native = $env:AIRK_TEST_BINARY; vsix = $airkVsix;
        checksSkipped = [bool]$SkipChecks; editorTests = [bool]$RunEditorTests; output = $airkOutput;
        vectorCheck = $airkVectorReport } |
        ConvertTo-Json | Set-Content -LiteralPath (Join-Path $airkOutput 'result.json') -Encoding utf8NoBOM
    Write-Output "Windows executable: $env:AIRK_TEST_BINARY"
    Write-Output "Review VSIX: $airkVsix"
    Write-Output "Build record: $airkOutput"
} finally {
    $env:AIRK_TEST_BINARY = $airkPreviousBinary
    Stop-Transcript -ErrorAction SilentlyContinue | Out-Null
    Pop-Location
}

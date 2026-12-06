# SPDX-License-Identifier: Apache-2.0
#requires -Version 7.0
# Dry-run and static harness checks. No executable from a fixture or install is used.
$ErrorActionPreference = 'Stop'
$runner = Join-Path $PSScriptRoot 'Invoke-KeepDataSuite.ps1'
$priorRunner = Join-Path $PSScriptRoot 'Invoke-IntegratedSuite.ps1'
$checks = 0

function Assert-Check([bool]$Condition, [string]$Message) {
    if (!$Condition) { throw $Message }
    $script:checks++
}

function Assert-Rejected([scriptblock]$Call, [string]$Text) {
    try { & $Call | Out-Null } catch {
        Assert-Check ($_.Exception.Message -like "*$Text*") "Expected refusal containing '$Text' but got '$($_.Exception.Message)'."
        return
    }
    throw "Expected refusal containing '$Text'."
}

# A dry run should return before reaching process, registry or mutation commands.
function Start-Process { throw 'Dry run tried to start a process.' }
function Get-ItemPropertyValue { throw 'Dry run tried to read the registry.' }
function New-Item { throw 'Dry run tried to write.' }
function Set-Content { throw 'Dry run tried to write.' }

Assert-Rejected { & $runner -WhatIf } '-DisplaceWorkingInstall'
Assert-Rejected { & $runner -DisplaceWorkingInstall -WhatIf -Section 15 -Case 9.2 } 'Unknown case'
Assert-Rejected { & $priorRunner -Section 9 -WhatIf } 'Invoke-KeepDataSuite.ps1'

$actual = @(& $runner -DisplaceWorkingInstall -WhatIf)
$expected = @('9.1','9.3','15.1','15.2','15.3','15.4-gui','15.4-silent','15.5','15.6','15.7','15.8','15.9','15.10-inno','15.10-portable')
Assert-Check (($actual.Case -join ',') -ceq ($expected -join ',')) 'The full dry run changed its documented case inventory.'
Assert-Check ((@(& $runner -DisplaceWorkingInstall -WhatIf -Section 9 -Case 9.2).AlsoCovers -join ',') -ceq '9.1,9.2') '9.2 must run after 9.1 on the same fixture.'
Assert-Check ((@(& $runner -DisplaceWorkingInstall -WhatIf -Section 9 -Case 9.4).AlsoCovers -join ',') -ceq '9.3,9.4') '9.4 must run after 9.3 on the same fixture.'
Assert-Check ((@(& $runner -DisplaceWorkingInstall -WhatIf -Section 15 -Case 15.10).Case -join ',') -ceq '15.10-inno,15.10-portable') 'Both setup modes must refuse unreadable data.'

$digest = 'a' * 64
Assert-Rejected { & $runner -DisplaceWorkingInstall -WhatIf -EmptySlotVsix 'candidate.vsix' } 'together'
$withEmptySlot = @(& $runner -DisplaceWorkingInstall -WhatIf -Section 15 -EmptySlotVsix 'candidate.vsix' -EmptySlotVsixSha256 $digest)
Assert-Check ($withEmptySlot[0].Case -ceq '12.4' -and $withEmptySlot[0].Transition -ceq 'empty-slot' -and
    $withEmptySlot.Count -eq 13) '12.4 must run first, in the working keep-data window, before the section 15 rows.'
$keepSource = Get-Content -LiteralPath $runner -Raw
Assert-Check ($keepSource.IndexOf("Capture-Removed 'working-kept'") -lt $keepSource.IndexOf('if ($EmptySlotVsix) { Invoke-EmptySlotExtensionCase }') -and
    $keepSource.Contains('-Case 12.4 -AllowServiceRemoval')) '12.4 must start only after the verified working keep-data removal.'

$matrix = ($actual | Where-Object Case -eq '15.3').UninstallFlags
$expectedFlags = @(
    '/VERYSILENT,/SUPPRESSMSGBOXES,/NORESTART,/PURGE=1'
    '/VERYSILENT,/SUPPRESSMSGBOXES,/NORESTART,/ACKNOWLEDGE-RESET=1'
    '/VERYSILENT,/SUPPRESSMSGBOXES,/NORESTART,/PURGE=1,/ACKNOWLEDGE-RESET=1'
)
Assert-Check ($matrix.Count -eq 3) 'The purge flag matrix is incomplete.'
for ($n = 0; $n -lt 3; $n++) {
    Assert-Check (($matrix[$n].flags -join ',') -ceq $expectedFlags[$n] -and
        $matrix[$n].removes -eq ($n -eq 2)) "Wrong purge flags or expectation at matrix row $n."
}
$default = ($actual | Where-Object Case -eq '15.2').UninstallFlags
Assert-Check (($default -join ',') -ceq '/VERYSILENT,/SUPPRESSMSGBOXES,/NORESTART') 'Silent keep must use only transport flags.'
Assert-Check (($actual | Where-Object Case -eq '15.4-gui').Successor -ceq 'gui') '15.4 must exercise GUI setup.'
Assert-Check (($actual | Where-Object Case -eq '15.4-silent').Successor -ceq 'inno') '15.4 must exercise silent setup.'
foreach ($row in @(
    @{ id = '15.6'; seed = 'inno'; next = 'portable' }
    @{ id = '15.7'; seed = 'portable'; next = 'portable' }
    @{ id = '15.8'; seed = 'portable'; next = 'inno' }
)) {
    $actualRow = $actual | Where-Object Case -eq $row.id
    Assert-Check ($actualRow.Seed -ceq $row.seed -and $actualRow.Successor -ceq $row.next) "Incorrect adoption direction for $($row.id)."
}

$tokens = $null
foreach ($file in Get-ChildItem -LiteralPath $PSScriptRoot -Filter '*.ps1') {
    $parseErrors = $null
    [System.Management.Automation.Language.Parser]::ParseFile($file.FullName, [ref]$tokens, [ref]$parseErrors) | Out-Null
    Assert-Check ($parseErrors.Count -eq 0) "$($file.Name) failed to parse: $parseErrors"
}
$support = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'KeepDataSuite.Support.ps1') -Raw
Assert-Check ($support.Contains('PassThru = $true') -and $support.Contains('.WaitForExit(') -and
    $support -notmatch '(^|\s)-Wait(\s|$)') 'Installer waits must be bounded to the launched process.'
$runnerSource = Get-Content -LiteralPath $runner -Raw
Assert-Check ($support.Contains('$Flags.Count -eq 0 -and !$Gui') -and
    $runnerSource.Contains("Remove-Inno 'working-keep' " + '$working @() -ExpectedDat $WorkingUninstallerDatSha256')) 'Working removal must be bounded to default keep.'
$caseSource = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'KeepDataSuite.Cases.ps1') -Raw
Assert-Check ($caseSource.Contains('setup-history/') -and
    $caseSource.IndexOf('Assert-AirkCreatedOutput $history') -lt $caseSource.IndexOf('Remove-OwnedTree $pending.root')) 'A fixture must keep its pinned roots until the native owner is archived.'
$extension = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'Invoke-ExtensionSuite.ps1') -Raw
Assert-Check ($extension.Contains('node_modules/@vscode/test-electron/package.json') -and
    $extension.Contains('Run npm ci --ignore-scripts in scripts/integrated-suite')) 'The extension dependency preflight must name the install command.'
Write-Host "$checks keep-data harness checks passed."

# SPDX-License-Identifier: Apache-2.0
# Run from a verified same-human PowerShell 7 session on Windows.
param([Parameter(Mandatory)][string]$ExpectedSid, [string[]]$Views)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
Assert-AirkHumanExecution -ExpectedSid $ExpectedSid | Out-Null
$generator = Join-Path $PSScriptRoot 'trim.py'
$folder = Join-Path $root 'docs/drastically-simplify'
$names = (python -B $generator --list) -split ' '
if ($LASTEXITCODE -or !$names) { throw 'Cannot list views' }
if (!$Views) { $Views = $names }
foreach ($name in $Views) {
    if ($name -cnotin $names -or $name -cnotmatch '^[a-z-]+$') { throw "Unknown view $name" }
    $svg = Join-Path $folder "$name.svg"
    $png = Join-Path $folder "$name.png"
    $inputs = @{Root=$root; ExpectedSid=$ExpectedSid}
    Assert-AirkOutputParent @inputs -Path $svg | Out-Null
    $lines = python -B $generator $name
    if ($LASTEXITCODE) { throw "Cannot draw $name" }
    $source = ($lines -join [char]10) + [char]10
    [void][xml]$source
    [IO.File]::WriteAllText($svg, $source, [Text.UTF8Encoding]::new($false))
    Assert-AirkCreatedOutput @inputs -Path $svg | Out-Null
    Assert-AirkOutputParent @inputs -Path $png | Out-Null
    magick -limit disk 0 -density 144 "RSVG:$svg" -strip "PNG24:$png"
    if ($LASTEXITCODE) { throw "Cannot rasterize $name" }
    Assert-AirkCreatedOutput @inputs -Path $png | Out-Null
    $geometry = magick identify -format '%wx%h' $png
    if ($LASTEXITCODE -or $geometry -ne '2160x1440') { throw "Unexpected size for $name" }
    Write-Output "$name $geometry"
}

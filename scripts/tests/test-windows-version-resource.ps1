# SPDX-License-Identifier: Apache-2.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$RuntimeDir,
    [Parameter(Mandatory)][string]$Version
)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows) {
    throw 'This check reads executable version resources through Windows FileVersionInfo.'
}
$numeric = [regex]::Match($Version, '^(\d+)\.(\d+)\.(\d+)(?:[-+].+)?$')
if (-not $numeric.Success) {
    throw "Expected a Cargo package version, got '$Version'."
}

$descriptions = [ordered]@{
    'airk.exe' = 'AIRK command-line client'
    'airksvc.exe' = 'AIRK Service'
}
foreach ($name in $descriptions.Keys) {
    $file = Get-Item -LiteralPath (Join-Path $RuntimeDir $name)
    $info = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($file.FullName)
    $expected = [ordered]@{
        CompanyName = 'Ioka LLC'
        FileDescription = $descriptions[$name]
        FileVersion = $Version
        InternalName = $name
        LegalCopyright = 'Copyright Ioka LLC. Licensed under Apache-2.0.'
        OriginalFilename = $name
        ProductName = 'AIRK'
        ProductVersion = $Version
        FileMajorPart = [int]$numeric.Groups[1].Value
        FileMinorPart = [int]$numeric.Groups[2].Value
        FileBuildPart = [int]$numeric.Groups[3].Value
        FilePrivatePart = 0
        ProductMajorPart = [int]$numeric.Groups[1].Value
        ProductMinorPart = [int]$numeric.Groups[2].Value
        ProductBuildPart = [int]$numeric.Groups[3].Value
        ProductPrivatePart = 0
    }
    foreach ($field in $expected.Keys) {
        if ($info.$field -cne $expected[$field]) {
            throw "$name has $field '$($info.$field)', expected '$($expected[$field])'."
        }
    }
    Write-Output "$name has the expected Windows version resource for $Version."
}

# SPDX-License-Identifier: Apache-2.0
# Create the native test roots before any cache restore or compile can populate them.
$ErrorActionPreference = 'Stop'

$runnerSid = [Security.Principal.WindowsIdentity]::GetCurrent().User
$allowedSids = @(
    $runnerSid
    [Security.Principal.SecurityIdentifier]::new('S-1-5-18')
    [Security.Principal.SecurityIdentifier]::new('S-1-5-32-544')
)
$inherit = [Security.AccessControl.InheritanceFlags]'ContainerInherit, ObjectInherit'

function New-PrivateTestDirectory([string] $Path) {
    if (Test-Path -LiteralPath $Path) {
        throw "The test directory must be new: $Path"
    }

    $security = [Security.AccessControl.DirectorySecurity]::new()
    $security.SetOwner($runnerSid)
    $security.SetAccessRuleProtection($true, $false)
    foreach ($sid in $allowedSids) {
        $security.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new(
            $sid, 'FullControl', $inherit, 'None', 'Allow'
        ))
    }

    $directory = [IO.FileSystemAclExtensions]::CreateDirectory($security, $Path)
    $acl = Get-Acl -LiteralPath $directory.FullName
    $rules = @($acl.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier]))
    if (($directory.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
        -not $acl.AreAccessRulesProtected -or
        $acl.GetOwner([Security.Principal.SecurityIdentifier]) -ne $runnerSid -or
        (Compare-Object $allowedSids.Value $rules.IdentityReference.Value)) {
        throw "Unexpected owner or ACL on the test directory: $Path"
    }
    foreach ($rule in $rules) {
        if ($rule.IsInherited -or $rule.AccessControlType -ne 'Allow' -or
            $rule.FileSystemRights -ne 'FullControl' -or $rule.InheritanceFlags -ne $inherit -or
            $rule.PropagationFlags -ne 'None') {
            throw "Unexpected access rule on the test directory: $Path"
        }
    }
    Write-Host "Verified private test directory $($directory.FullName) for $runnerSid"
    $directory.FullName
}

# Native fixtures also check every ancestor. The hosted workspace and RUNNER_TEMP
# share the agent drive's ancestry, even when their leaf ACLs are protected.
$scratch = New-PrivateTestDirectory (Join-Path $env:LOCALAPPDATA 'airk-test')
$target = New-PrivateTestDirectory (Join-Path $env:GITHUB_WORKSPACE 'target')

Add-Content -LiteralPath $env:GITHUB_ENV -Encoding utf8 -Value @(
    "TEMP=$scratch"
    "TMP=$scratch"
    "TMPDIR=$scratch"
    "AIRK_PRIVATE_CENSUS_BASE=$scratch"
    "CARGO_TARGET_DIR=$target"
)

# SPDX-License-Identifier: Apache-2.0
# Keep clipboard verification temporary. Preserve plain text without logging it.
function Start-AirkFixtureClipboard {
    if ([Threading.Thread]::CurrentThread.GetApartmentState() -ne 'STA') { return }
    Add-Type -AssemblyName System.Windows.Forms
    $held = [Windows.Forms.Clipboard]::GetDataObject()
    $formats = if ($held) { @($held.GetFormats($false)) } else { @() }
    $plain = @('Text', 'UnicodeText', 'OEMText', 'Locale', 'System.String')
    if (@($formats | Where-Object { $_ -notin $plain }).Count) { return }
    [pscustomobject]@{ Before = [Windows.Forms.Clipboard]::GetText(); Enabled = $true }
}

function Restore-AirkFixtureClipboard($State, $Receipt, $Scratch) {
    if (!$State.Enabled) { return 'not used' }
    $after = [Windows.Forms.Clipboard]::GetText()
    if ([String]::Equals($after, $State.Before, [StringComparison]::Ordinal)) { return 'unchanged' }
    $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($after))).ToLowerInvariant()
    $matched = $false
    if (Test-Path -LiteralPath $Receipt) {
        $public = Get-Content -LiteralPath $Receipt -Raw | ConvertFrom-Json
        $matched = @($public.checks | Where-Object {
            ($_.control -like 'Copy * delivers*' -or $_.action -eq 'Browser clipboard matches the native export bytes') -and $_.sha256 -eq $hash
        }).Count -gt 0
    }
    if (!$matched) {
        foreach ($file in Get-ChildItem -LiteralPath $Scratch -Filter 'native-export-*.json' -File -Recurse) {
            $reply = Get-Content -LiteralPath $file.FullName -Raw | ConvertFrom-Json
            if ([String]::Equals($after, $reply.text, [StringComparison]::Ordinal)) { $matched = $true; break }
        }
    }
    if (!$matched) { return 'independent clipboard content kept' }
    if ($State.Before.Length) { [Windows.Forms.Clipboard]::SetText($State.Before) }
    else { [Windows.Forms.Clipboard]::Clear() }
    if (![String]::Equals([Windows.Forms.Clipboard]::GetText(), $State.Before, [StringComparison]::Ordinal)) {
        throw 'The clipboard did not match its original plain-text state after restoration.'
    }
    return 'restored'
}

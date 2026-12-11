# SPDX-License-Identifier: Apache-2.0
param(
    [Parameter(Mandatory)][int]$CodePid,
    [Parameter(Mandatory)][string]$ExpectedSid,
    [Parameter(Mandatory)][string]$Profile,
    [Parameter(Mandatory)][string]$Output,
    [Parameter(Mandatory)][ValidateSet('dark','light')][string]$Palette
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
. (Join-Path $root 'scripts/dev/assert-human-execution.ps1')
$identity = Assert-AirkHumanExecution -ExpectedSid $ExpectedSid
$directory = (Resolve-Path -LiteralPath $Output).Path
$temporary = (Resolve-Path -LiteralPath (Join-Path $root 'temp')).Path
if ([IO.Path]::GetRelativePath($temporary, $directory) -notmatch '^host-visible[a-z0-9-]*$') {
    throw 'The save dialog capture requires a private host-visible output directory.'
}
$proc = Get-CimInstance Win32_Process -Filter "ProcessId=$CodePid"
$owner = (Invoke-CimMethod -InputObject $proc -MethodName GetOwnerSid).Sid
if ($proc.Name -ne 'Code.exe' -or $owner -ne $identity.UserSid -or
    !$proc.CommandLine.Contains($Profile) -or !$proc.CommandLine.Contains('--user-data-dir') -or
    !$proc.CommandLine.Contains('--extensionDevelopmentPath=')) {
    throw 'The save dialog must belong to the private Code development process.'
}
$profilePath = (Resolve-Path -LiteralPath $Profile).Path
Assert-AirkOutputPathObservation -Path $profilePath -Root $directory -Identity $identity | Out-Null
$main = (Get-Process -Id $CodePid).MainWindowHandle
if ($main -eq [IntPtr]::Zero) { throw 'The private Code window is unavailable.' }
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing.Common, System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class SaveDialogWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr window, uint flag);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int max);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr window, uint attribute, out Rect rect, int size);
    [DllImport("dwmapi.dll")] public static extern int DwmFlush();
}
'@
[SaveDialogWindow]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$deadline = [DateTime]::UtcNow.AddSeconds(8)
do {
    $dialog = [SaveDialogWindow]::GetForegroundWindow()
    $identified = [Text.StringBuilder]::new(200)
    [SaveDialogWindow]::GetWindowText($dialog, $identified, $identified.Capacity) | Out-Null
    if ($dialog -ne $main -and $identified.ToString() -eq 'Save AIRK record bundle' -and
        [SaveDialogWindow]::GetAncestor($dialog, 3) -eq $main) { break }
    if ([DateTime]::UtcNow -ge $deadline) { throw 'The private Windows save dialog did not appear.' }
    Start-Sleep -Milliseconds 50
} while ($true)
$dialogPid = [uint32]0
[SaveDialogWindow]::GetWindowThreadProcessId($dialog, [ref]$dialogPid) | Out-Null
if ($dialogPid -ne $CodePid) { throw 'The save dialog belongs to a different process.' }
$native = [Windows.Automation.AutomationElement]::FromHandle($dialog)
$scope = [Windows.Automation.TreeScope]::Descendants
$controlType = [Windows.Automation.AutomationElement]::ControlTypeProperty
$button = [Windows.Automation.PropertyCondition]::new($controlType, [Windows.Automation.ControlType]::Button)
$split = [Windows.Automation.PropertyCondition]::new($controlType, [Windows.Automation.ControlType]::SplitButton)
$buttonTypes = [Windows.Automation.OrCondition]::new($button, $split)
$deadline = [DateTime]::UtcNow.AddSeconds(5)
do {
    $buttons = $native.FindAll($scope, $buttonTypes)
    $save = @($buttons | Where-Object { ($_.Current.Name -replace '&','') -ceq 'Save' })
    $cancel = @($buttons | Where-Object { ($_.Current.Name -replace '&','') -ceq 'Cancel' })
    if ($save.Count -ge 1 -and $cancel.Count -eq 1) { break }
    if ([DateTime]::UtcNow -ge $deadline) {
        $labels = ($buttons | ForEach-Object { $_.Current.Name }) -join ', '
        throw "Native Save and Cancel buttons were not found in the private dialog. Observed controls: $labels"
    }
    Start-Sleep -Milliseconds 50
} while ($true)
$focused = [Windows.Automation.AutomationElement]::FocusedElement
if ($focused.Current.ProcessId -ne $CodePid -or
    $focused.Current.ControlType -ne [Windows.Automation.ControlType]::Edit) {
    $editType = [Windows.Automation.PropertyCondition]::new($controlType, [Windows.Automation.ControlType]::Edit)
    $filename = @($native.FindAll($scope, $editType) | Where-Object { $_.Current.Name -match '^File name:?$' })
    if ($filename.Count -ne 1) { throw 'The private filename input is unavailable.' }
    $focused = $filename[0]
}
$name = 'coastal-atlas-bundle.json'
$value = $focused.GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern)
$value.SetValue($name)
if ($value.Current.Value -ne $name) { throw 'The fictional filename could not be verified.' }
function Bounds([IntPtr]$window) {
    $rect = [SaveDialogWindow+Rect]::new()
    if ([SaveDialogWindow]::DwmGetWindowAttribute($window, 9, [ref]$rect, 16) -ne 0) {
        throw 'The private window bounds could not be read.'
    }
    return [Drawing.Rectangle]::FromLTRB($rect.Left, $rect.Top, $rect.Right, $rect.Bottom)
}
$monitor = [Windows.Forms.Screen]::FromHandle($main).WorkingArea
try {
    foreach ($size in @(@{ Name = 'panel'; Width = 1280; Height = 800 },
                        @{ Name = 'browser'; Width = 1520; Height = 1000 })) {
        $x = $monitor.Left + 8
        $y = $monitor.Top + 8
        $width = [Math]::Min($size.Width, $monitor.Right - $x - 8)
        $height = [Math]::Min($size.Height, $monitor.Bottom - $y - 8)
        if (![SaveDialogWindow]::SetWindowPos($main, [IntPtr]::Zero, $x, $y, $width, $height, 0x14)) {
            throw 'The private Code window could not be resized.'
        }
        $frame = Bounds $main
        $modal = Bounds $dialog
        $left = $frame.Left + [int](($frame.Width - $modal.Width) / 2)
        $top = $frame.Top + [int](($frame.Height - $modal.Height) / 2)
        if (![SaveDialogWindow]::SetWindowPos($dialog, [IntPtr]::Zero, $left, $top, 0, 0, 0x15)) {
            throw 'The native save dialog could not be positioned inside its editor.'
        }
        [SaveDialogWindow]::DwmFlush() | Out-Null
        $frame = Bounds $main
        $modal = Bounds $dialog
        if ([SaveDialogWindow]::GetForegroundWindow() -ne $dialog -or !$frame.Contains($modal) -or !$monitor.Contains($frame)) {
            throw 'The screenshot would include content outside the private editor.'
        }
        $file = Join-Path $directory ('n27-save-recipe-bundle-' + $Palette + '-' + $size.Name + '.png')
        Assert-AirkOutputPathObservation -Path $file -Root $directory -Identity $identity | Out-Null
        if (Test-Path -LiteralPath $file) { throw 'The native screenshot file already exists.' }
        $image = [Drawing.Bitmap]::new($frame.Width, $frame.Height)
        try {
            $graphics = [Drawing.Graphics]::FromImage($image)
            try { $graphics.CopyFromScreen($frame.Location, [Drawing.Point]::Empty, $frame.Size) }
            finally { $graphics.Dispose() }
            $image.Save($file, [Drawing.Imaging.ImageFormat]::Png)
        } finally { $image.Dispose() }
        Assert-AirkOutputPathObservation -Path $file -Root $directory -Identity $identity | Out-Null
        $file
    }
} finally {
    if ([SaveDialogWindow]::GetForegroundWindow() -eq $dialog) {
        $cancel[0].GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    }
}

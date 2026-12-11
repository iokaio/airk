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
Add-Type -AssemblyName System.Drawing.Common, System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SaveDialogWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern IntPtr GetTopWindow(IntPtr window);
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr window, uint command);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr window, out Rect rect);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr window, int command);
    [DllImport("user32.dll")] public static extern IntPtr GetAncestor(IntPtr window, uint flag);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr window, out uint id);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern int GetWindowText(IntPtr window, System.Text.StringBuilder text, int max);
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr parent, int id);
    private delegate bool WindowVisitor(IntPtr window, IntPtr state);
    [DllImport("user32.dll")] private static extern bool EnumWindows(WindowVisitor visit, IntPtr state);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, WindowVisitor visit, IntPtr state);
    [DllImport("user32.dll")] public static extern int GetDlgCtrlID(IntPtr control);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr control, StringBuilder text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr SendMessageTimeout(
        IntPtr window, uint message, IntPtr wparam, StringBuilder text, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW", CharSet = CharSet.Unicode)] private static extern IntPtr SendValue(
        IntPtr window, uint message, IntPtr wparam, string text, uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr wparam, IntPtr lparam);

    public static IntPtr FindDialog(uint process, string title) {
        var found = IntPtr.Zero;
        EnumWindows((window, _) => {
            GetWindowThreadProcessId(window, out uint owner);
            if (owner != process || !IsWindowVisible(window)) return true;
            var name = new StringBuilder(256);
            GetWindowText(window, name, name.Capacity);
            if (name.ToString() != title) return true;
            found = window;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    public static IntPtr FindControl(IntPtr parent, int id, string wantedClass) {
        var found = IntPtr.Zero;
        EnumChildWindows(parent, (child, _) => {
            var name = new StringBuilder(128);
            GetClassName(child, name, name.Capacity);
            if ((id == 0 || GetDlgCtrlID(child) == id) && name.ToString() == wantedClass) {
                found = child;
                return false;
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }
    public static IntPtr FindButton(IntPtr parent, string label) {
        var found = IntPtr.Zero;
        EnumChildWindows(parent, (child, _) => {
            var name = new StringBuilder(128);
            GetClassName(child, name, name.Capacity);
            if (name.ToString() != "Button" || !IsWindowVisible(child)) return true;
            if (ReadText(child).Replace("&", "") != label) return true;
            found = child;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    public static string ReadText(IntPtr window) {
        var buffer = new StringBuilder(1024);
        if (SendMessageTimeout(window, 0x000D, (IntPtr)buffer.Capacity, buffer, 2, 1000, out _) == IntPtr.Zero)
            throw new InvalidOperationException("The private dialog control did not return its text.");
        return buffer.ToString();
    }
    public static bool SetText(IntPtr window, string text) {
        return SendValue(window, 0x000C, IntPtr.Zero, text, 2, 1000, out _) != IntPtr.Zero;
    }

    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
    [DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(IntPtr window, uint attribute, out Rect rect, int size);
    [DllImport("dwmapi.dll", EntryPoint = "DwmGetWindowAttribute")] public static extern int ReadDwmFlag(
        IntPtr window, uint attribute, out int value, int size);
    [DllImport("dwmapi.dll")] public static extern int DwmFlush();
}
'@
[SaveDialogWindow]::SetThreadDpiAwarenessContext([IntPtr](-4)) | Out-Null
$deadline = [DateTime]::UtcNow.AddSeconds(8)
do {
    $dialog = [SaveDialogWindow]::FindDialog([uint32]$CodePid, 'Save AIRK record bundle')
    if ($dialog -ne [IntPtr]::Zero) { break }
    if ([DateTime]::UtcNow -ge $deadline) { throw 'The private Windows save dialog did not appear.' }
    Start-Sleep -Milliseconds 50
} while ($true)
$main = [SaveDialogWindow]::GetAncestor($dialog, 3)
$mainPid = [uint32]0
[SaveDialogWindow]::GetWindowThreadProcessId($main, [ref]$mainPid) | Out-Null
if ($main -eq [IntPtr]::Zero -or $main -eq $dialog -or $mainPid -ne $CodePid) {
    throw 'The save dialog has no private editor owner window.'
}
# The Windows common-file dialog uses IDOK (1), IDCANCEL (2) and the
# filename combo (1148). Resolve only children of the verified dialog.
$deadline = [DateTime]::UtcNow.AddSeconds(5)
do {
    $save = [SaveDialogWindow]::FindControl($dialog, 1, 'Button')
    $cancel = [SaveDialogWindow]::FindControl($dialog, 2, 'Button')
    $combo = [SaveDialogWindow]::GetDlgItem($dialog, 1148)
    if ($combo -eq [IntPtr]::Zero) {
        $combo = [SaveDialogWindow]::FindControl($dialog, 1148, 'ComboBoxEx32')
    }
    $filename = if ($combo -ne [IntPtr]::Zero) { [SaveDialogWindow]::FindControl($combo, 0, 'Edit') }
                else { [SaveDialogWindow]::FindControl($dialog, 1001, 'Edit') }
    if ($save -ne [IntPtr]::Zero -and $cancel -ne [IntPtr]::Zero -and $filename -ne [IntPtr]::Zero) { break }
    if ([DateTime]::UtcNow -ge $deadline) { throw 'The private dialog is missing a Save, Cancel or filename control.' }
    Start-Sleep -Milliseconds 50
} while ($true)
$saveLabel = [SaveDialogWindow]::ReadText($save) -replace '&',''
$cancelLabel = [SaveDialogWindow]::ReadText($cancel) -replace '&',''
if ($saveLabel -ne 'Save' -or $cancelLabel -ne 'Cancel') {
    throw "Unexpected private save and cancel labels: $saveLabel and $cancelLabel"
}
$name = 'coastal-atlas-bundle.json'
if (![SaveDialogWindow]::SetText($filename, $name) -or [SaveDialogWindow]::ReadText($filename) -ne $name) {
    throw 'The fictional filename could not be verified.'
}
function Bounds([IntPtr]$window) {
    $rect = [SaveDialogWindow+Rect]::new()
    if ([SaveDialogWindow]::DwmGetWindowAttribute($window, 9, [ref]$rect, 16) -ne 0) {
        throw 'The private window bounds could not be read.'
    }
    return [Drawing.Rectangle]::FromLTRB($rect.Left, $rect.Top, $rect.Right, $rect.Bottom)
}
function Test-PrivateStack([Drawing.Rectangle]$frame) {
    $sawDialog = $false
    $item = [SaveDialogWindow]::GetTopWindow([IntPtr]::Zero)
    while ($item -ne [IntPtr]::Zero) {
        if ($item -eq $main) { return $sawDialog }
        if ($item -eq $dialog) {
            $sawDialog = $true
        } elseif ([SaveDialogWindow]::IsWindowVisible($item) -and ![SaveDialogWindow]::IsIconic($item)) {
            $cloaked = 0
            [SaveDialogWindow]::ReadDwmFlag($item, 14, [ref]$cloaked, 4) | Out-Null
            if (!$cloaked) {
                $rect = [SaveDialogWindow+Rect]::new()
                if ([SaveDialogWindow]::DwmGetWindowAttribute($item, 9, [ref]$rect, 16) -ne 0 -and
                    ![SaveDialogWindow]::GetWindowRect($item, [ref]$rect)) { return $false }
                if ($frame.IntersectsWith([Drawing.Rectangle]::FromLTRB($rect.Left, $rect.Top, $rect.Right, $rect.Bottom))) {
                    return $false
                }
            }
        }
        $item = [SaveDialogWindow]::GetWindow($item, 2)
    }
    return $false
}
$screen = [Windows.Forms.Screen]::FromHandle($main)
$monitor = $screen.WorkingArea
$expanded = [SaveDialogWindow]::FindButton($dialog, 'Hide Folders')
$collapse = [SaveDialogWindow]::FindButton($dialog, 'Show Folders')
if ($expanded -eq [IntPtr]::Zero -and $collapse -eq [IntPtr]::Zero) {
    throw 'The native folder navigation could not be hidden for private evidence.'
}
$originalDialog = Bounds $dialog
function Invoke-FolderToggle([IntPtr]$control) {
    $buttonId = [SaveDialogWindow]::GetDlgCtrlID($control)
    if ($buttonId -le 0 -or ![SaveDialogWindow]::PostMessage($dialog, 0x0111, [IntPtr]$buttonId, $control)) {
        throw 'The folder navigation button did not accept its private dialog action.'
    }
}
try {
    if ($expanded -ne [IntPtr]::Zero) {
        Invoke-FolderToggle $expanded
        $deadline = [DateTime]::UtcNow.AddSeconds(3)
        do {
            $collapse = [SaveDialogWindow]::FindButton($dialog, 'Show Folders')
            if ($collapse -ne [IntPtr]::Zero) { break }
            if ([DateTime]::UtcNow -ge $deadline) {
                throw 'The private native folder navigation remained visible.'
            }
            Start-Sleep -Milliseconds 50
        } while ($true)
    }
    if ([SaveDialogWindow]::IsZoomed($main)) {
        [SaveDialogWindow]::ShowWindow($main, 9) | Out-Null
    }
    foreach ($size in @(@{ Name = 'panel'; Width = 1280; Height = 800 },
                        @{ Name = 'browser'; Width = 1520; Height = 1000 })) {
        $x = $monitor.Left + 8
        $y = $monitor.Top + 8
        $width = [Math]::Min($size.Width + 16, $monitor.Right - $x - 4)
        $height = [Math]::Min($size.Height + 8, $monitor.Bottom - $y - 4)
        if (![SaveDialogWindow]::SetWindowPos($main, [IntPtr](-1), $x, $y, $width, $height, 0x10)) {
            throw 'The private Code window could not be resized.'
        }
        $deadline = [DateTime]::UtcNow.AddSeconds(3)
        do {
            [SaveDialogWindow]::DwmFlush() | Out-Null
            $frame = Bounds $main
            if ([Math]::Abs($frame.Width - $width) -le 32 -and [Math]::Abs($frame.Height - $height) -le 32) {
                break
            }
            if ([DateTime]::UtcNow -ge $deadline) {
                throw "The private editor did not resize to ${width}x${height}. Observed $frame."
            }
        } while ($true)
        $dialogWidth = [Math]::Min(760, $frame.Width - 80)
        $dialogHeight = [Math]::Min((Bounds $dialog).Height, $frame.Height - 96)
        $left = $frame.Right - $dialogWidth - 24
        $top = $frame.Top + [int](($frame.Height - $dialogHeight) / 2)
        if (![SaveDialogWindow]::SetWindowPos($dialog, [IntPtr](-1), $left, $top, $dialogWidth, $dialogHeight, 0x10)) {
            throw 'The native save dialog could not be positioned inside its editor.'
        }
        $deadline = [DateTime]::UtcNow.AddSeconds(3)
        do {
            [SaveDialogWindow]::DwmFlush() | Out-Null
            $frame = Bounds $main
            $modal = Bounds $dialog
            $uncovered = Test-PrivateStack $frame
            if ($uncovered -and $frame.Contains($modal) -and $screen.Bounds.Contains($frame)) { break }
            if ([DateTime]::UtcNow -ge $deadline) {
                throw "The private editor crop was rejected. Editor $frame. Dialog $modal. Monitor $($screen.Bounds). Private window stack clear: $uncovered."
            }
        } while ($true)
        $file = Join-Path $directory ('n27-save-recipe-bundle-' + $Palette + '-' + $size.Name + '.png')
        Assert-AirkOutputPathObservation -Path $file -Root $directory -Identity $identity | Out-Null
        if (Test-Path -LiteralPath $file) { throw 'The native screenshot file already exists.' }
        $image = [Drawing.Bitmap]::new($frame.Width, $frame.Height)
        try {
            $graphics = [Drawing.Graphics]::FromImage($image)
            try { $graphics.CopyFromScreen($frame.Location, [Drawing.Point]::Empty, $frame.Size) }
            finally { $graphics.Dispose() }
            if (!(Test-PrivateStack $frame)) { throw 'Another window covered the private editor during capture.' }
            $image.Save($file, [Drawing.Imaging.ImageFormat]::Png)
        } finally { $image.Dispose() }
        Assert-AirkOutputPathObservation -Path $file -Root $directory -Identity $identity | Out-Null
        $file
    }
} finally {
    [SaveDialogWindow]::SetWindowPos($dialog, [IntPtr](-2), 0, 0, 0, 0, 0x13) | Out-Null
    [SaveDialogWindow]::SetWindowPos($main, [IntPtr](-2), 0, 0, 0, 0, 0x13) | Out-Null
    if ([SaveDialogWindow]::GetAncestor($dialog, 3) -eq $main) {
        if ($expanded -ne [IntPtr]::Zero -and $collapse -ne [IntPtr]::Zero) { Invoke-FolderToggle $collapse }
        [SaveDialogWindow]::SetWindowPos($dialog, [IntPtr]::Zero, $originalDialog.X, $originalDialog.Y,
            $originalDialog.Width, $originalDialog.Height, 0x14) | Out-Null
        if (![SaveDialogWindow]::PostMessage($dialog, 0x0111, [IntPtr]2, $cancel)) {
            throw 'The private save dialog could not be canceled.'
        }
    }
}

# SPDX-License-Identifier: Apache-2.0
# Size only the private VS Code process started by editor-window.mjs.
param(
    [Parameter(Mandatory)][int]$EditorProcess,
    [Parameter(Mandatory)][ValidateRange(320, 4096)][int]$Width,
    [Parameter(Mandatory)][ValidateRange(240, 4096)][int]$Height
)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class AirkEditorWindow
{
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);

    [DllImport("user32.dll")]
    public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);

    [DllImport("user32.dll", SetLastError = true)]
    public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y,
                                           int width, int height, uint flags);
}
"@

$process = Get-Process -Id $EditorProcess
$window = $process.MainWindowHandle
[uint32]$windowProcess = 0
if ($process.ProcessName -ne 'Code' -or $window -eq [IntPtr]::Zero -or
    [AirkEditorWindow]::GetWindowThreadProcessId($window, [ref]$windowProcess) -eq 0 -or
    $windowProcess -ne $EditorProcess) {
    throw 'The private VS Code process has no editor window.'
}

$context = [AirkEditorWindow]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    # Preserve the position, stacking order and activation of the window.
    if (![AirkEditorWindow]::SetWindowPos($window, [IntPtr]::Zero, 0, 0, $Width, $Height, 0x0016)) {
        throw [ComponentModel.Win32Exception]::new([Runtime.InteropServices.Marshal]::GetLastWin32Error())
    }
} finally {
    if ($context -ne [IntPtr]::Zero) { $null = [AirkEditorWindow]::SetThreadDpiAwarenessContext($context) }
}

# SPDX-License-Identifier: Apache-2.0
"""Capture item-level receipts from the installed console in a disposable conhost."""
from contextlib import redirect_stderr, redirect_stdout
import ctypes
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import traceback

import win32con
import win32console
import win32gui

from console import fixture_client_image, key, wait_for


def capture_image(hwnd, title, output, number, theme, width, frame, *, private_window=False):
    if not private_window and win32gui.GetForegroundWindow() != hwnd:
        win32gui.SetForegroundWindow(hwnd)
    if private_window:
        console_window = ctypes.windll.kernel32.GetConsoleWindow
        console_window.restype = ctypes.c_void_p
        owned = console_window() == hwnd and win32gui.IsWindowVisible(hwnd)
    else:
        owned = win32gui.GetForegroundWindow() == hwnd and win32gui.GetWindowText(hwnd) == title
    if not owned:
        raise RuntimeError("The screenshot would include a window outside the private conhost.")
    stem = output / f"{number}-{theme}-{width}"
    screenshot = stem.with_suffix(".png")
    drawing = r"""
Add-Type -AssemblyName System.Drawing.Common, System.Windows.Forms
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class ReceiptWindow {
    public struct Point {
        public int X, Y;
        public Point(int x, int y) { X=x; Y=y; }
    }
    public struct Rectangle { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rectangle bounds);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr window, ref Point point);
    [DllImport("user32.dll")] public static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] public static extern bool IsChild(IntPtr parent, IntPtr child);
}
'@
$window = [IntPtr]([long]$env:AIRK_SCREEN_WINDOW)
if ([ReceiptWindow]::SetThreadDpiAwarenessContext([IntPtr](-4)) -eq [IntPtr]::Zero) {
    throw "Could not measure the private console in physical pixels."
}
$privateWindow = $env:AIRK_SCREEN_PRIVATE_WINDOW -eq '1'
if (!$privateWindow -and [ReceiptWindow]::GetForegroundWindow() -ne $window) { throw "The private console is not in front." }
$bounds = [ReceiptWindow+Rectangle]::new()
$first = [ReceiptWindow+Point]::new(0,0)
if (![ReceiptWindow]::GetClientRect($window,[ref]$bounds) -or
    ![ReceiptWindow]::ClientToScreen($window,[ref]$first)) { throw "Private console bounds unavailable." }
$last = [ReceiptWindow+Point]::new(($bounds.Right - 1), ($bounds.Bottom - 1))
if (![ReceiptWindow]::ClientToScreen($window,[ref]$last)) { throw "Private console extent unavailable." }
$size = [Drawing.Size]::new(($last.X - $first.X + 1), ($last.Y - $first.Y + 1))
$origin = [Drawing.Point]::new($first.X,$first.Y)
$area = [Drawing.Rectangle]::new($origin,$size)
if (!$privateWindow) {
    if (![System.Windows.Forms.Screen]::FromHandle($window).Bounds.Contains($area)) {
        throw "Part of the private console is outside the monitor."
    }
    $corners = @($first, $last, [ReceiptWindow+Point]::new($first.X,$last.Y), [ReceiptWindow+Point]::new($last.X,$first.Y))
    foreach ($point in $corners) {
        $owner = [ReceiptWindow]::WindowFromPoint($point)
        if ($owner -ne $window -and ![ReceiptWindow]::IsChild($window,$owner)) {
            throw "The requested crop includes another window."
        }
    }
}
if ($size.Width -le 0 -or $size.Height -le 0) { throw "The private console has no drawable client area." }
$image = [Drawing.Bitmap]::new($size.Width, $size.Height)
try {
    $graphics = [Drawing.Graphics]::FromImage($image)
    try {
        if ($privateWindow) {
            $dc = $graphics.GetHdc()
            try {
                if (![ReceiptWindow]::PrintWindow($window,$dc,3)) { throw "The private console did not render." }
            } finally { $graphics.ReleaseHdc($dc) }
        } else { $graphics.CopyFromScreen($origin, [Drawing.Point]::Empty, $size) }
    } finally { $graphics.Dispose() }
    if (!$privateWindow -and [ReceiptWindow]::GetForegroundWindow() -ne $window) { throw "Foreground changed during capture." }
    $stream = [IO.File]::Open($env:AIRK_SCREEN_OUTPUT, [IO.FileMode]::CreateNew)
    try { $image.Save($stream,[Drawing.Imaging.ImageFormat]::Png) }
    finally { $stream.Dispose() }
} finally { $image.Dispose() }
"""
    capture_env = {**os.environ, "AIRK_SCREEN_WINDOW": str(hwnd), "AIRK_SCREEN_OUTPUT": str(screenshot),
                   "AIRK_SCREEN_PRIVATE_WINDOW": "1" if private_window else "0"}
    if Path(os.environ["AIRK_HOST_CAPTURE_POWERSHELL"]).name.lower() != "pwsh.exe":
        raise ValueError("Expected the verified PowerShell executable.")
    result = subprocess.run([os.environ["AIRK_HOST_CAPTURE_POWERSHELL"], "-NoProfile", "-NonInteractive", "-Command", drawing],
                            env=capture_env, creationflags=subprocess.CREATE_NO_WINDOW, capture_output=True, timeout=15)
    if result.returncode or not screenshot.is_file():
        raise RuntimeError("Could not capture the private console: " + result.stderr.decode("utf-8", errors="replace"))
    if not private_window and win32gui.GetForegroundWindow() != hwnd:
        raise RuntimeError("The foreground changed while capturing the private console.")
    with stem.with_suffix(".txt").open("x", encoding="utf-8") as path:
        path.write(frame)

def capture(client, control, source, project, index, session, directory, width, theme):
    output = Path(directory).resolve(strict=True)
    title = "AIRK Private Receipt Review"
    win32console.SetConsoleTitle(title)
    handle = ctypes.windll.kernel32.GetConsoleWindow
    handle.restype = ctypes.c_void_p
    hwnd = handle()
    if not hwnd or win32gui.GetWindowText(hwnd) != title or not win32gui.IsWindowVisible(hwnd):
        raise RuntimeError("The private conhost capture window is unavailable.")
    console = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    console.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    console.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, 36))
    console.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, width - 1, 35))
    environment = {name: value for name, value in os.environ.items()
                   if name.upper() in {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}}
    environment["AIRK_WORKBENCH_THEME"] = theme
    arguments = [client, "--service-runtime-dir", control, "--root", source, "--project", project,
                 "workbench", "--index", index, "--adapter", "claude", "--edit-mode", "ask-before-editing"]
    child = subprocess.Popen(arguments, env=environment)
    try:
        wait_for(child, width, "Intended write folder")

        def run(command, marker):
            for character in command:
                key(0, character)
            wait_for(child, width, command[-32:])
            key(win32con.VK_F2)
            return wait_for(child, width, marker, empty_composer=True)

        def image(number, frame):
            capture_image(hwnd, title, output, number, theme, width, frame)

        activity = run("/trail " + session, "Recording reached its size limit")
        assert "Command completed successfully" in activity and session not in activity
        image("c10", activity)
        bundle = Path(source) / "probe-records.json"
        transfer = run("/transfer import 6 | " + str(bundle), "Record 1")
        assert "Review note" in transfer and "Eligible to import" in transfer
        image("c09a", transfer)
        run("/transfer cancel", "Record transfer cancelled.")
        run("/records --class review-note", "1  Review note")
        citation = run("/record 1", "Citation 1")
        assert "api/probe.rs" in citation and "Selected evidence" in citation
        image("c08a", citation)
        run("/search wb_probe", "Indexed passages")
        run("/evidence add 1", "Included in this packet")
        preview = run("/draft Explain the probe", "Explain the probe")
        assert "api/probe.rs" in preview and "Local omissions: 0" in preview
        image("c14a", preview)
        if (width, theme) == (120, "light"):
            run("/transfer import 6 | " + str(bundle), "Eligible to import: 1")
            applied = run("/transfer confirm", "Imported records: 1")
            assert "Record 1 · Review note · Imported records" in applied
            with (output / "c09-import-application.txt").open("x", encoding="utf-8") as receipt:
                receipt.write(applied)
            already_present = run("/transfer import 6 | " + str(bundle), "Already present: 1")
            assert "Record 1 · Review note · Already present" in already_present
            with (output / "c09-repeated-import-review.txt").open("x", encoding="utf-8") as receipt:
                receipt.write(already_present)
            run("/transfer cancel", "Record transfer cancelled.")
        key(win32con.VK_F10)
        if child.wait(timeout=10):
            raise RuntimeError("The private console did not exit successfully.")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)


AUDIT_SCENES = (
    ("audit-531-accepted", "Case accepted", "Expires: 2027-01-15 (UTC)"),
    ("audit-531-reopened", "Recorded by Morgan Lee", "Retention: Until removed"),
    ("audit-568-activity", "May I read the settlement schedule?", "Load more"),
    ("audit-549-records-guidance", "Choose a record task", "Open /records to browse"),
    ("audit-558-record-saved", "Saved search · Settlement exceptions", "Open /records"),
)
SCREEN_EVIDENCE_SCENES = (
    ("audit-552-553-draft-evidence", "Calls the settlement queue", "Attachment text:"),
    ("audit-sent-screen-evidence", "Turn activity", "Sent with this turn · 1 item · Related code"),
)


def audit_console(image, output, width, theme, screen_evidence):
    handle = ctypes.windll.kernel32.GetConsoleWindow
    handle.restype = ctypes.c_void_p
    hwnd = handle()
    if not hwnd or not win32gui.IsWindowVisible(hwnd):
        raise RuntimeError("Expected the separately opened private console.")
    title = "AIRK Host Review Private"
    win32console.SetConsoleTitle(title)
    console = win32console.GetStdHandle(win32console.STD_ERROR_HANDLE)
    console.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, 39, 15))
    console.SetConsoleScreenBufferSize(win32console.PyCOORDType(width, 36))
    console.SetConsoleWindowInfo(True, win32console.PySMALL_RECTType(0, 0, width - 1, 35))
    environment = {name: value for name, value in os.environ.items()
                   if name.upper() in {"SYSTEMROOT", "WINDIR", "COMSPEC", "TEMP", "TMP"}}
    environment["AIRK_WORKBENCH_THEME"] = theme
    environment["AIRK_HOST_REVIEW_SCREEN_EVIDENCE" if screen_evidence else "AIRK_HOST_REVIEW_AUDIT"] = "1"
    child = subprocess.Popen([
        image, "--ignored", "--exact", "cli::workbench::chat::live::tests::capture_windowed_console_results", "--nocapture",
    ], env=environment)
    try:
        scenes = SCREEN_EVIDENCE_SCENES if screen_evidence else AUDIT_SCENES
        selected = os.environ.get("AIRK_HOST_CONSOLE_CAPTURE_SCENE")
        for index, (number, marker, check) in enumerate(scenes):
            if index:
                key(win32con.VK_F2)
            frame = wait_for(child, width, marker)
            if (check not in frame or "F1" not in frame.splitlines()[-1]
                    or (screen_evidence and ("related_code" in frame or '"arguments"' in frame))):
                raise AssertionError("The private console frame is incomplete: " + number + "\n" + frame)
            if not selected or number == selected:
                capture_image(hwnd, title, output, number, theme, width, frame, private_window=True)
        key(win32con.VK_F10)
        if child.wait(timeout=10):
            raise RuntimeError("The private renderer did not exit successfully.")
    finally:
        if child.poll() is None:
            child.kill()
            child.wait(timeout=10)


def audit(arguments, mode):
    screen_evidence = mode == "--screen-evidence"
    image, digest, directory, *scene = arguments
    image = Path(image).resolve(strict=True)
    target = Path("target/debug").resolve(strict=True)
    output = Path(directory).resolve(strict=True)
    reports = Path("temp/host-console").resolve(strict=True)
    if (not image.is_relative_to(target) or not image.name.startswith("airkctl-")
            or image.suffix != ".exe" or not output.is_relative_to(reports)):
        raise ValueError("Use an owned debug AIRK library test image and private capture directory.")
    with image.open("rb") as file:
        if hashlib.file_digest(file, "sha256").hexdigest() != digest:
            raise ValueError("The private console test image does not match the supplied digest.")
    if scene:
        width, theme = scene
        if width not in {"80", "120"} or theme not in {"dark", "light"}:
            raise ValueError("Unsupported capture palette or width.")
        with (output / f"audit-{theme}-{width}.log").open("x", encoding="utf-8") as receipt:
            with redirect_stdout(receipt), redirect_stderr(receipt):
                try:
                    audit_console(image, output, int(width), theme, screen_evidence)
                except Exception:
                    traceback.print_exc(file=receipt)
                    raise
        return
    if any(output.iterdir()):
        raise ValueError("Use a fresh checked capture directory.")
    conhost = Path(os.environ["WINDIR"]) / "System32" / "conhost.exe"
    for width in (80, 120):
        for theme in ("dark", "light"):
            subprocess.run([str(conhost), sys.executable, "-B", str(Path(__file__).resolve()), mode,
                            str(image), digest, str(output), str(width), theme],
                           creationflags=subprocess.CREATE_NEW_CONSOLE, check=True, timeout=90)
            count = 1 if os.environ.get("AIRK_HOST_CONSOLE_CAPTURE_SCENE") else len(
                SCREEN_EVIDENCE_SCENES if screen_evidence else AUDIT_SCENES
            )
            if len(list(output.glob(f"*-{theme}-{width}.png"))) != count:
                raise RuntimeError("The private console did not produce the expected complete frames.")


def main(arguments):
    if arguments[0] in ("--audit", "--screen-evidence"):
        audit(arguments[1:], arguments[0])
        return
    fixture_client_image(arguments[0], Path(arguments[1]).resolve(strict=True).parent)
    if arguments[-1] == "--console":
        capture(*arguments[:-3], int(arguments[-3]), arguments[-2])
        return
    directory = Path(arguments[-1]).resolve(strict=True)
    reports = Path("temp/host-console").resolve(strict=True)
    if not directory.is_relative_to(reports) or any(directory.iterdir()):
        raise ValueError("Use a fresh checked directory under temp/host-console.")
    conhost = Path(os.environ["WINDIR"]) / "System32" / "conhost.exe"
    for width in (80, 120):
        for theme in ("dark", "light"):
            subprocess.run([str(conhost), sys.executable, "-B", __file__, *arguments,
                            str(width), theme, "--console"],
                           creationflags=subprocess.CREATE_NEW_CONSOLE, check=True, timeout=45)


if __name__ == "__main__":
    main(sys.argv[1:])

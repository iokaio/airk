# SPDX-License-Identifier: Apache-2.0
"""Capture the proposed settings review in an inert compiled Inno wizard."""
import argparse
import ctypes
from ctypes import wintypes as win
from pathlib import Path
import runpy
import struct
import zlib


WRAPPER = runpy.run_path(str(Path(__file__).with_name("check-windows-installer-wrapper.py")))
CASES = {
    "missing": ("Review the installation plan", "missing", False),
    "damaged": ("AIRK settings need your approval", "damaged", True),
}


def pascal(text):
    return "'" + text.replace("'", "''").replace("\n", "' + #13#10 + '") + "'"


def preview_source(work, title, finding, confirmation):
    source = WRAPPER["SOURCE"].read_text(encoding="utf-8")
    page = "  if CurPageID = DataPage.ID then begin\n"
    assert source.count(page) == 1
    contents = (
        "AIRK Service 1.10.3 is installed in C:\\Users\\Sam\\AIRK. This setup updates the AIRK program.\n"
        f"The AIRK settings database is {finding}. Setup will start with new settings.\n"
        "Setup keeps the earlier folders under these new names:\n"
        "  Settings: C:\\Users\\Sam\\AIRK Settings.previous-69a480542ee1\n"
        "  Indexes: C:\\Research\\AIRK Indexes.previous-07ef28d48f03\n"
        "After Setup, add your folders again in AIRK Management. "
        "The earlier folders use disk space until you delete them.\n\n"
        "Program: C:\\Users\\Sam\\AIRK\nIndex data: C:\\Research\\AIRK Indexes\n"
        "Service state: C:\\Users\\Sam\\AIRK Settings\n"
        "Cache: C:\\Users\\Sam\\AIRK Cache\nLogs: C:\\Users\\Sam\\AIRK Logs"
    )
    next_page = "  if CurPageID = AliasPage.ID then begin\n    { Silent setup selects in Prepare"
    assert source.count(next_page) == 1
    source = source.replace(next_page, "  if CurPageID = DisclosurePage.ID then begin\n    Result := False;\n    Exit;\n  end;\n" + next_page)
    source = source.replace(
        page,
        page + f"""
    DisclosurePage.Caption := {pascal(title)};
    WizardForm.Caption := 'Setup - AIRK Service 1.10.4';
    DisclosurePage.Description := {pascal('Read what Setup will do before you continue.' if confirmation else 'Setup has not changed anything yet. Read what it will do, then click Next.')};
    DisclosureMemo.Text := {pascal(contents)};
    NeedsAcknowledgement := False;
    NeedsSettingsConfirmation := {'True' if confirmation else 'False'};
    AcknowledgeBox.Caption := 'I agree to start with new AIRK settings.';
    AcknowledgeBox.Checked := False;
    AcknowledgeBox.Visible := NeedsSettingsConfirmation;
    Result := True;
    Exit;
""",
    )
    guard = "  if CurPageID = DisclosurePage.ID then\n    AcknowledgeClicked(nil);"
    assert source.count(guard) == 1
    source = source.replace(
        guard,
        """  if CurPageID = DisclosurePage.ID then begin
    AcknowledgeClicked(nil);
    SaveStringToFile('""" + str(work / "preview-page.txt") + """', Utf8Encode(IntToStr(CurPageID)), False);
  end;""",
    )
    path = work / "settings-proposal.iss"
    path.write_text(source, encoding="utf-8")
    return WRAPPER["track_retry_wizard"](source, work), path


def api(lib, name, argument_types, result_type):
    method = getattr(lib, name)
    method.argtypes, method.restype = argument_types, result_type
    return method


def screenshot(window, target):
    class BitmapHeader(ctypes.Structure):
        _fields_ = [("size", win.DWORD), ("width", win.LONG), ("height", win.LONG),
                    ("planes", win.WORD), ("bits", win.WORD), ("compression", win.DWORD),
                    ("image_size", win.DWORD), ("x", win.LONG), ("y", win.LONG),
                    ("colors", win.DWORD), ("important", win.DWORD)]

    user = ctypes.WinDLL("user32", use_last_error=True)
    gdi = ctypes.WinDLL("gdi32", use_last_error=True)
    rect = win.RECT()
    if not api(user, "GetWindowRect", (win.HWND, ctypes.POINTER(win.RECT)), win.BOOL)(window, ctypes.byref(rect)):
        raise ctypes.WinError(ctypes.get_last_error())
    width, height = rect.right - rect.left, rect.bottom - rect.top
    if not (400 <= width <= 2000 and 250 <= height <= 2000):
        raise ValueError(f"Unexpected native wizard bounds {width} x {height}")
    memory = api(gdi, "CreateCompatibleDC", (win.HDC,), win.HDC)(None)
    if not memory:
        raise ctypes.WinError(ctypes.get_last_error())
    bitmap = old = None
    try:
        header = BitmapHeader(size=40, width=width, height=-height, planes=1, bits=32)
        pixels = ctypes.c_void_p()
        bitmap = api(gdi, "CreateDIBSection",
                     (win.HDC, ctypes.POINTER(BitmapHeader), win.UINT,
                      ctypes.POINTER(ctypes.c_void_p), win.HANDLE, win.DWORD),
                     win.HBITMAP)(memory, ctypes.byref(header), 0, ctypes.byref(pixels), None, 0)
        if not bitmap:
            raise ctypes.WinError(ctypes.get_last_error())
        select = api(gdi, "SelectObject", (win.HDC, win.HGDIOBJ), win.HGDIOBJ)
        old = select(memory, bitmap)
        if not old or not api(user, "PrintWindow", (win.HWND, win.HDC, win.UINT), win.BOOL)(window, memory, 2):
            raise ctypes.WinError(ctypes.get_last_error())
        data = ctypes.string_at(pixels, width * height * 4)
    finally:
        if old:
            select(memory, old)
        if bitmap:
            api(gdi, "DeleteObject", (win.HGDIOBJ,), win.BOOL)(bitmap)
        api(gdi, "DeleteDC", (win.HDC,), win.BOOL)(memory)
    scanlines = bytearray()
    for row in range(height):
        scanlines.append(0)
        start = row * width * 4
        for offset in range(start, start + width * 4, 4):
            scanlines.extend(data[offset:offset + 3][::-1])
    if len(set(scanlines)) < 8:
        raise ValueError("Windows returned a blank wizard image")

    def chunk(kind, body):
        return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))

    with target.open("xb") as file:
        file.write(b"\x89PNG\r\n\x1a\n")
        file.write(chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)))
        file.write(chunk(b"IDAT", zlib.compress(scanlines)))
        file.write(chunk(b"IEND", b""))


class PreviewCaptured(Exception):
    pass


def capture(output, compiler, case, title, finding, confirmation):
    work = output / case
    source, path = preview_source(output, title, finding, confirmation)
    track = "  SaveStringToFile('" + str(output / "wizard.txt") + "'"
    assert source.count(track) == 1
    source = source.replace(str(output / "wizard.txt"), str(work / "wizard.txt"))
    source = source.replace(str(output / "preview-page.txt"), str(work / "preview-page.txt"))
    path.write_text(source, encoding="utf-8")
    WRAPPER["scenario"](output, case, 0, False, compiler, path, compile_only=True)
    path.unlink()
    arguments = ["/SKIPPATHALIASCHECK", "/DIR=" + str(work / "program"),
                 "/DATA=" + str(work / "data"), "/CACHE=" + str(work / "cache"),
                 "/LOG=" + str(work / "setup.log")]
    image = output / (case + ".png")
    attempts = work / "no-confirmation-attempts.txt"
    attempts.touch()

    def capture_page(page, wizard):
        marker = work / "preview-page.txt"
        if marker.exists() and marker.read_text(encoding="utf-8-sig").strip() == str(page):
            screenshot(wizard, image)
            raise PreviewCaptured

    try:
        WRAPPER["run_installer"](work, work / "fixture.exe", *arguments,
                                 retry_wizard=attempts, observe_page=capture_page)
    except PreviewCaptured:
        return
    raise RuntimeError(f"The {case} preview closed before the review page")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--iscc", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    user = ctypes.WinDLL("user32", use_last_error=True)
    set_dpi = api(user, "SetProcessDpiAwarenessContext", (ctypes.c_void_p,), win.BOOL)
    if not set_dpi(ctypes.c_void_p(-4)):
        raise ctypes.WinError(ctypes.get_last_error())
    WRAPPER["inno_setup"].compiler_identity(args.iscc)
    root = WRAPPER["ROOT"]
    output = WRAPPER["fixture_path"](root / "temp", args.output.absolute())
    if output == root / "temp":
        parser.error("point to a new output directory inside temp")
    output.mkdir()
    for case, text in CASES.items():
        capture(output, args.iscc.absolute(), case, *text)


if __name__ == "__main__":
    main()

# SPDX-License-Identifier: Apache-2.0
"""Package-local shell shortcuts; installed aliases belong to native setup."""
import re


def portable(version, target):
    """Return the Trim package-local launcher's exact name, bytes and mode."""
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Invalid shortcut package version")
    if tuple(map(int, version.split("."))) < (1, 9, 201):
        raise ValueError("Portable shortcut requires a Trim package")
    if target == "x86_64-pc-windows-msvc":
        script = (
            '@REM SPDX-License-Identifier: Apache-2.0\r\n'
            '@echo off\r\n'
            'setlocal EnableExtensions DisableDelayedExpansion\r\n'
            'set "ERRORLEVEL="\r\n'
            '"%~dp0runtime\\airk.exe" --portable-launch %*\r\n'
            'exit /b %errorlevel%\r\n'
        )
        return "rk.cmd", script.encode("ascii"), False
    if target not in ("x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-apple-darwin"):
        raise ValueError("Unsupported shortcut target")
    cli = "runtime/AIRK.app/Contents/MacOS/airk" if target.endswith("apple-darwin") else "runtime/airk"
    script = '#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\ncase "$0" in\n  */*) rk_dir=${0%/*} ;;\n  *) rk_dir=. ;;\nesac\nexec "$rk_dir/' + cli + '" --portable-launch "$@"\n'
    return ("rk", script.encode("utf-8"), True)

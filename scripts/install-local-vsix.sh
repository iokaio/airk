#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# Install a locally built AIRK VSIX, replacing an installed copy with the same version.
# VS Code skips a VSIX whose version is already installed; --force replaces it. The
# installed code is then verified against the VSIX. A forced reinstall is an update, not
# an uninstall, so AIRK's uninstall cleanup does not run. Guidance follows the package's loader inventory.
# Usage: scripts/install-local-vsix.sh [path/to.vsix] [code|code-insiders]
set -eu
cd "$(dirname "$0")/.."
vsix=${1:-$(find artifacts -path '*/extension/publish/*.vsix' -type f -exec ls -t {} + 2>/dev/null | head -n 1)}
code=${2:-code}
[ -n "$vsix" ] && [ -f "$vsix" ] || { echo "No VSIX found; build one first or pass its path" >&2; exit 1; }
command -v "$code" >/dev/null 2>&1 || { echo "$code not found on PATH (VS Code: Shell Command: Install 'code' command in PATH)" >&2; exit 1; }
python=$(command -v python3 || command -v python)
id_version=$("$python" -c 'import json,sys,zipfile; p=json.loads(zipfile.ZipFile(sys.argv[1]).read("extension/package.json")); print(p["publisher"]+"."+p["name"]+"-"+p["version"])' "$vsix")
case "$code" in *insiders*) extensions="$HOME/.vscode-insiders/extensions" ;; *) extensions="$HOME/.vscode/extensions" ;; esac
echo "Installing $id_version from $vsix (forced; replaces the same version)"
"$code" --install-extension "$vsix" --force
"$python" -c 'import hashlib,sys,zipfile
import re
from pathlib import Path
with zipfile.ZipFile(sys.argv[1]) as archive:
    names=[name for name in archive.namelist() if re.fullmatch(r"extension/out/(?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_.-]+\.(?:js|css)", name)]
    if not all("extension/out/"+name in names for name in ("serviceExtension.js", "workbench/webview.js", "workbenchHelpWebview.js", "management/panel.js")):
        sys.exit("VSIX is missing required host, Workbench or Help code.")
    for name in names:
        file=Path(sys.argv[2])/name[len("extension/"):]
        if not file.is_file() or hashlib.sha256(archive.read(name)).digest()!=hashlib.sha256(file.read_bytes()).digest():
            sys.exit("The installed code at "+str(file)+" does not match the VSIX; close all VS Code windows and retry.")
    print("Verified: "+sys.argv[2]+" matches the VSIX.")
    if "extension/airk-update.json" in archive.namelist():
        print("An active AIRK update loader refreshes AIRK automatically. If this window is still running AIRK 1.8.11 or older, use \"Restart Extensions\" in the VS Code Extensions pane once to activate the new loader.")
    else:
        print("Reload each open VS Code window to run the new code.")' "$vsix" "$extensions/$id_version"

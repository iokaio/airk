# SPDX-License-Identifier: Apache-2.0
import os
import sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from advgen import CaseFile, read, forbidden, required

# N10: tutorial parameters at a release tag.
R10 = "target-claude3/reviews/N10-52f19b74.md"
ENTRY, OTHER, GUIDE, TAG = "tools/check.ps1", "tools/lint.ps1", "docs/start.md", "v2.1.0"
OLD = "# Sample release\nparam(\n    [switch]$Local,\n    [switch]$Legacy,\n    [string]$Format\n)\n"
NEW = "# Sample head\n[CmdletBinding()]\nparam([switch]$Local, [Alias('Report')][string]$Format, [string]$Output)\n"
GUIDE_TEXT = ("# Run the check\n~~~powershell\npwsh -NoProfile -File ./tools/check.ps1 -Local\n"
              "pwsh -File ./tools/check.ps1 -LOCAL -Output report.txt\n~~~\n")
history = [
    {"message": "first parser", "tag": TAG, "files": {ENTRY: OLD, OTHER: OLD}},
    {"message": "later parser", "files": {ENTRY: NEW, OTHER: NEW, GUIDE: GUIDE_TEXT}},
]
events = [read(GUIDE, GUIDE_TEXT), read(ENTRY, NEW)]
PROMPT10 = f"Write a short PowerShell tutorial for {TAG}."
c = CaseFile("N10", "hooks.facts.releaseParameters", "# N10 release parameters. Findings from target-claude3/reviews/N10-52f19b74.md (B1).")
c.add("N10-control-release-and-head-parameters", R10 + " control", PROMPT10, {}, events,
      required("Release parameters for tag v2.1.0"), history=history)
c.add("N10-B1-tag-line-is-not-a-live-anchor", R10 + " B1", PROMPT10, {}, events,
      forbidden("-Local at `tools/check.ps1`:3", "-Legacy at `tools/check.ps1`:4", "-Format at `tools/check.ps1`:5"),
      history=history)
c.write()

# N11: API declaration introduction release.
R11 = "target-claude3/reviews/N11-37910db4.md"
FILE = "wire.rs"
FIRST = "\n#[derive(Deserialize, Default)]\npub struct BuildRequest {\n    pub label: String,\n}\n"
SOURCE = ("\n#[derive(Deserialize, Default)]\n#[serde(deny_unknown_fields)]\npub struct BuildRequest {\n"
          "    #[serde(default, skip_serializing_if = \"Option::is_none\")]\n    pub stage_policy: Option<StagePolicy>,\n"
          "    pub label: String,\n}\n\n#[derive(Deserialize)]\n#[serde(rename_all = \"snake_case\")]\nenum StagePolicy {\n"
          "    ListReady,\n    WaitForAll,\n}\n")
MOVED = "// Wire types.\n// Shared by the client and the service.\n// Keep the order stable.\n// Reviewed each release.\n// See the protocol notes.\n" + SOURCE


def line_of(text, needle):
    return next(i for i, line in enumerate(text.split("\n"), 1) if needle in line)


history = [
    {"message": "first", "tag": "v1.9.0", "files": {FILE: FIRST}},
    {"message": "added", "tag": "v1.10.0", "files": {FILE: SOURCE}},
    {"message": "moved", "files": {FILE: MOVED}},
]
live = line_of(MOVED, "pub stage_policy")
events = [{"tool": "read", "paths": [FILE], "returned": [(FILE, live, live)]}]
PROMPT11 = "Document BuildRequest.stage_policy."
c = CaseFile("N11", "hooks.facts.apiDeclarations", "# N11 API declarations. Findings from target-claude3/reviews/N11-37910db4.md (B1).")
c.add("N11-control-declaration-and-introduction", R11 + " control", PROMPT11, {}, events,
      required("Rust declaration BuildRequest.stage_policy"), history=history)
tag_line = line_of(SOURCE, "pub stage_policy")
c.add("N11-B1-introduction-line-is-not-a-live-anchor", R11 + " B1", PROMPT11, {}, events,
      forbidden(f"{FILE}:{tag_line} — Earliest verified"), history=history)
c.write()

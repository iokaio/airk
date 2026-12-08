# SPDX-License-Identifier: Apache-2.0
"""Render the AIRK Workbench v2 screen mocks into ../images as PNG files."""

import argparse
import json
from pathlib import Path

from PIL import Image, ImageDraw

import drawing as ui
import render as cards

HERE = Path(__file__).resolve().parent
DEST = HERE.parent / "images"

W, H = 1680, 1030
NAV = "#18273A"
TEXT = "#202B3D"
SOFT = "#516073"
MIST = "#F2F4F8"
EDGE = "#D8DEE8"
VIOLET = "#5143B1"
LILAC = "#EFEDFF"
WHITE = "#FFFFFF"
GREEN = "#076B56"
MINT = "#E3F3EC"
SAND = "#FFF3D6"
AMBER = "#7A5415"

NAV_GROUPS = (
    ("WORKSPACE", ("Guide", "Search", "Evidence", "Briefs", "Conflicts")),
    ("SUPERVISION", ("Activity", "Reports", "Assignments", "MCP")),
    ("MANAGE", ("Indexes", "Agents", "Service", "Jobs")),
    ("SETTINGS", ("Conversation", "Records", "Hosts", "Retrieval")),
    ("HELP", ("Help",)),
)
LABELS = {"Guide": "Workflow guide", "Search": "Search", "Evidence": "Evidence desk",
          "Briefs": "Briefs", "Conflicts": "Conflicts", "Activity": "Run activity",
          "Reports": "Change reports", "Assignments": "Assignments", "MCP": "Query records",
          "Indexes": "Indexes", "Agents": "Agents", "Service": "Service",
          "Jobs": "Jobs and logs", "Conversation": "Conversation",
          "Records": "Local records", "Hosts": "Workspaces", "Retrieval": "Local model",
          "Help": "Workbench Help"}
VSCODE = {41, 54}
IMPORTER = {3, 9, 10, 13, 20, 27, 28}
CODEX = {5, 6, 8, 9, 13, 17, 18, 20, 27, 31, 32, 35, 36, 44, 45, 46, 58}
# Screens drawn with the optional local Qwen model switched on.
QWEN = {11, 12, 13, 39, 47}
STATE_INK = {"Needs you": ("#7A5415", "#FFF3D6"), "Blocked": ("#8C2F1F", "#FBE9E4"),
             "Idle": ("#516073", "#E7EAEE")}

# Each workspace is a set of roots: (name, branch or kind).
PAYOUT = (("Exporter", "payout-v2"), ("Importer", "parser-trace"), ("Payments spec", "documents"))
MANUSCRIPT = (("Manuscript", "docs-v2"), ("QA exports", "fixtures"), ("Contracts", "documents"))
# Screens whose selected source sits in a root the conversation cannot write to.
SOURCE_ROOT = {2: "Payments spec", 11: "Payments spec", 12: "Payments spec",
               33: "Contracts", 35: "Contracts", 37: "Contracts", 39: "Contracts",
               41: "Contracts", 43: "Contracts", 44: "Contracts", 47: "QA exports"}

# The four MCP tools of the first release. Other reads arrive in the screen context.
TOOLS = {"find_code": "find_code", "related_code": "related_code",
         "covering_tests": "related_code", "read_receipt": "trail_query",
         "trail_query": "trail_query", "airk_help": "airk_help"}
RECORDED = {
    "Claude Code": ("Edits, reads, searches and foreground tests. Not recorded: background command results.",
                    "background results not recorded"),
    "Codex": ("Edits and commands. Reads and searches appear as commands.",
              "reads appear as commands"),
}

# A direct turn: the request, the reply, then recorded rows labelled by witness.
DIRECT = {
    5: ("Implement the v2 writer and run the v1 fixture on the changed tree.",
        "I added a separate v2 writer. The v1 fixture passed on this working tree. The installed importer still needs its own check.",
        [("Client reported", "Edit · Exporter · src/csv.rs · lines 81–124"),
         ("Typed receipt", "v1 fixture · 1 selected, 1 passed · exit 0"),
         ("Agent statement", "“The installed importer still needs its own check.”")]),
    34: ("Narrow the guide’s claim to Manuscript DOCX. Leave Archive open.",
         "I changed the sentence in the compatibility guide. The Archive claim is still open because QA-17 only exercised Manuscript DOCX.",
         [("Client reported", "Edit · Manuscript · docs/compatibility.md · 1 line"),
          ("Workbench", "Review note C17 kept with the turn"),
          ("Agent statement", "“Archive is still open.” No test ran in this turn.")]),
    35: ("Trace the writer change and draft the two remedies for Maya.",
         "The later implementation includes Cut scenes. I found no recorded approval for that change. Maya can restore omission or approve a contract change.",
         [("Workbench", "Context sent · Contract §4 and the writer diff"),
          ("Client reported", "Read · Manuscript · src/docx_writer.rs"),
          ("Agent statement", "“I found no recorded approval for that change.”")]),
    36: ("Run the two-scene export on b83e219 and inspect the resulting DOCX.",
         "BLUE HARBOR and AMBER LANTERN both appear. For this build and fixture, Manuscript DOCX includes the Cut scene. Archive was outside this test.",
         [("Client reported", "Command · two-scene export · exit 0"),
          ("Client reported", "Read · QA exports · out/manuscript.docx"),
          ("Agent statement", "“Both sentinels appear.” No typed receipt.")]),
    40: ("Show me exactly what the agent changed and whether it was tested.",
         "The surviving edit narrows the statement to Manuscript DOCX. The document edit is attributable. A passing release test is still unverified.",
         [("Client reported", "Edit · Manuscript · docs/compatibility.md"),
          ("Workbench", "No release test receipt in the record"),
          ("Agent statement", "“A passing release test is still unverified.”")]),
    55: ("Use three sub-agents: trace the writer, have Codex check the fixture, and Copilot draft the redline.",
         "I started three sub-agents. writer-trace is still reading. fixture-check needs your approval to run the export. guide-redline is done.",
         [("Working", "writer-trace · Claude Code · reading docx_writer.rs"),
          ("Needs you", "fixture-check · Codex · asks to run the export"),
          ("Done", "guide-redline · Copilot · returned a redline")]),
    45: ("Will switching CLI bring the excluded messages back?",
         "No, if you continue in a fresh session. Workbench composes the history it sends, so excluded exchanges stay out. Preview the next turn to confirm.",
         [("Carried", "Curate the next turn · decision and exclusions"),
          ("Added", "Switch CLI with curated history · receiving session"),
          ("Why added", "You asked about switching CLI.")]),
}


def number(s):
    return int(s["id"][:2])


def states_for(s):
    if s.get("kind") == "example":
        return ("search", "edit", "sent")
    return ("quiet", "options", "direct") if number(s) in DIRECT else ("quiet", "options")


def load_screens():
    profiles = json.loads((HERE / "screen-profiles.json").read_text(encoding="utf-8"))
    source = {s["id"]: s for s in cards.screens()}
    if {p["id"] for p in profiles} != set(source):
        raise ValueError("Work-card and profile screen IDs differ")
    items = [dict(source[p["id"]], **{k: v for k, v in p.items() if k != "id"}, comparable=True)
             for p in profiles]
    for s in json.loads((HERE / "new-screens.json").read_text(encoding="utf-8")):
        items.append(dict(s, comparable=False))
    if len({s["id"] for s in items}) != len(items):
        raise ValueError("Duplicate screen ID")
    return sorted(items, key=lambda s: s["id"])


def profile(s):
    n = number(s)
    host = "VS Code" if n in VSCODE else "Localhost browser"
    if n > 32 and n not in (46, 56):
        roots, work = MANUSCRIPT, "Manuscript exports"
        write = "QA exports" if n in (36, 58) else "Manuscript"
    else:
        roots, work = PAYOUT, "Payout CSV"
        write = "Importer" if n in IMPORTER else "Exporter"
    if s["area"] == "Help":
        write = None
    agent = "Codex" if n in CODEX else "Claude Code"
    return host, roots, write, agent, work


class Frame(ui.Canvas):
    def __init__(self):
        self.image = Image.new("RGB", (W, H), MIST)
        self.draw = ImageDraw.Draw(self.image)

    def button(self, x, y, label, style="line", size=15):
        width = int(self.measure(label, size, ui.BOLD)) + 28
        fills = {"solid": (VIOLET, WHITE), "line": (WHITE, VIOLET), "tint": (LILAC, VIOLET)}
        fill, ink = fills[style]
        self.box(x, y, width, 34, fill, 6, EDGE if style == "line" else None)
        self.text(x + 14, y + 9, label, size, ink, ui.BOLD)
        return width

    def tag(self, x, y, label, ink=SOFT, fill="#E7EAEE"):
        width = int(self.measure(label, 13, ui.BOLD)) + 18
        self.box(x, y, width, 25, fill, 5)
        self.text(x + 9, y + 6, label, 13, ink, ui.BOLD)
        return width

    def border(self, x, y, w, h, fill=WHITE):
        self.box(x, y, w, h, fill, 10, EDGE)

    def brand(self, x, y):
        for dx, dy in ((0, 7), (7, 0), (14, 7)):
            self.box(x + dx, y + dy, 10, 11, "#ACB4FF", 2)

    def pencil(self, x, y, colour):
        self.draw.line([(x + 3, y + 12), (x + 12, y + 3)], fill=colour, width=3)
        self.draw.polygon([(x + 1, y + 14), (x + 2, y + 10), (x + 5, y + 13)], fill=colour)

    def lock(self, x, y, colour):
        self.draw.arc((x + 3, y, x + 11, y + 10), 180, 360, fill=colour, width=2)
        self.box(x + 1, y + 6, 13, 9, colour, 2)

    def checkbox(self, x, y, on=True):
        self.box(x, y, 17, 17, VIOLET if on else WHITE, 3, VIOLET)
        if on:
            self.draw.line([(x + 4, y + 9), (x + 7, y + 12), (x + 13, y + 5)], fill=WHITE, width=2)

    def radio(self, x, y, on):
        self.dot(x + 9, y + 9, 9, WHITE, VIOLET if on else "#9AA6B6", 2)
        if on:
            self.dot(x + 9, y + 9, 4, VIOLET)

    def switch(self, x, y, on):
        self.box(x, y, 40, 22, GREEN if on else "#B6BFCC", 11)
        self.dot(x + (29 if on else 11), y + 11, 8, WHITE)

    def hosts(self, s):
        host, roots, write, _, work = profile(s)
        if host == "Localhost browser":
            self.box(0, 0, W, 43, "#E5E8EF")
            for i, colour in enumerate(("#9FA8BA", "#AEB7C5", "#C2C8D2")):
                self.dot(20 + i * 17, 21, 5, colour)
            self.box(88, 7, 183, 35, WHITE, 7)
            self.text(104, 17, "AIRK Workbench", 14, TEXT, ui.BOLD)
            self.box(295, 7, 780, 29, "#F2F4F8", 8)
            self.text(314, 14, "127.0.0.1  /  workbench", 14, SOFT, ui.MONO)
            self.text(1433, 14, "Local service workspace", 14, SOFT)
        else:
            self.box(0, 0, W, 43, "#243446")
            self.text(18, 12, "VS Code", 17, "#D8EAFF", ui.BOLD)
            self.text(124, 14, "File     Edit     Selection     View     Go     Run     Terminal", 14, WHITE)
            self.text(882, 14, "docs/compatibility.md     ●  AIRK Workbench  ×", 14, WHITE)
            self.text(1392, 14, "Same pages, from the local service", 14, "#C9D8EA")

        self.box(0, 43, 177, H - 43, NAV)
        self.brand(18, 62)
        self.text(55, 63, "AIRK", 24, WHITE, ui.BOLD)
        y = 112
        for group, keys in NAV_GROUPS:
            self.text(18, y, group, 11, "#A4B5CB", ui.BOLD)
            y += 20
            for key in keys:
                selected = s["area"] == key
                if selected:
                    self.box(9, y - 4, 159, 27, "#364260", 6)
                    self.box(9, y, 3, 19, "#B9B1FF", 1)
                self.icon(key, 18, y + 1, "#CCD1E0")
                self.text(46, y + 1, LABELS[key], 14, WHITE if selected else "#CBD4DF",
                          ui.BOLD if selected else ui.REG)
                y += 28
            y += 10
        if y > 790:
            raise ValueError("Navigation overflows the rail")
        self.line(16, 796, 160, 796, "#39485C")
        self.text(18, 808, "ACTIVE PROJECT", 11, "#A4B5CB", ui.BOLD)
        self.text(18, 828, work, 15, WHITE, ui.BOLD)
        ry = 860
        for name, _ in roots:
            writable = name == write
            if writable:
                self.pencil(17, ry, "#9BE3BE")
            else:
                self.lock(18, ry, "#8FA0B8")
            self.text(40, ry - 1, name, 13, WHITE if writable else "#CBD4DF",
                      ui.BOLD if writable else ui.REG)
            self.text(40, ry + 16, "writable" if writable else "read-only", 11,
                      "#9BE3BE" if writable else "#8FA0B8", ui.BOLD)
            ry += 40
        self.text(18, 1000, "LOCAL  /  JR", 11, "#A4B5CB", ui.MONO)

        self.text(203, 69, "Workspace", 15, SOFT)
        self.text(284, 69, "/", 15, "#93A3B5")
        self.text(305, 69, work, 15, VIOLET, ui.BOLD)
        # Search is available from every screen.
        self.box(1001, 56, 654, 36, WHITE, 8, EDGE)
        self.icon("Search", 1015, 65, SOFT)
        self.text(1045, 65, "Search code and documents in every root…", 15, SOFT)
        hint = "Ctrl+K"
        self.text(1655 - 14 - self.measure(hint, 13, ui.BOLD), 67, hint, 13, VIOLET, ui.BOLD)
        if self.measure(s["title"], 37, ui.BOLD) > 1230:
            raise ValueError("Title too wide")
        self.text(202, 105, s["title"], 37, TEXT, ui.BOLD)
        self.paragraph(204, 161, 1190, s["subtitle"], 17, SOFT)
        self.button(1458, 106, "Switch workspace")
        self.line(199, 198, 1655, 198, EDGE)


def work_card(s):
    # The task-specific card comes from the card renderer at its native size.
    return cards.render(s).crop((234, 264, 1013, 857))


def rows_card(c, s, x, y, w):
    rows = s["body"]
    notice = s.get("notice")
    space = 300 if notice else 392
    step = min(88, space // len(rows))
    for i, (state, title, desc) in enumerate(rows):
        top = y + 90 + i * step
        c.box(x + 24, top, w - 48, step - 13, "#F5F6FA" if i % 2 else "#EFF3F7", 6)
        if state in ("ON", "OFF"):
            c.switch(x + 40, top + 14, state == "ON")
        elif state in ("YES", "NO"):
            c.radio(x + 50, top + 14, state == "YES")
        else:
            c.tag(x + 38, top + 14, state)
        c.text(x + 146, top + 11, title, 18, TEXT, ui.BOLD)
        lines = c.wrap(desc, w - 202, 15)
        if len(lines) * 20 + 38 > step - 13 + 4:
            raise ValueError(f"Row text too tall: {title}")
        c.paragraph(x + 146, top + 37, w - 202, desc, 15, SOFT, step=20)
    by = y + 494
    if notice:
        top = y + 400
        c.box(x + 24, top, w - 48, 84, SAND, 7)
        c.lock(x + 40, top + 16, AMBER)
        c.paragraph(x + 66, top + 13, w - 120, notice, 16, AMBER, ui.BOLD, 23)
    if s.get("action"):
        width = c.button(x + 24, by, s["action"], "solid")
        if s.get("action2"):
            c.button(x + 24 + width + 12, by, s["action2"])
    if s.get("footnote"):
        c.paragraph(x + 24, by + 46, w - 48, s["footnote"], 15, SOFT, step=20)


def table_card(c, s, x, y, w):
    cols = s["columns"]
    c.box(x + 24, y + 88, w - 48, 38, "#EEF1F6", 5)
    left = x + 24
    for label, width in cols:
        c.text(left + 12, y + 99, label, 13, SOFT, ui.BOLD)
        left += width
    rows = s["body"]
    step = min(74, 350 // len(rows))
    for i, row in enumerate(rows):
        top = y + 132 + i * step
        left = x + 24
        for j, ((_, width), cell) in enumerate(zip(cols, row)):
            if cell.startswith("pill:"):
                c.pill(left + 12, top + 12, cell[5:])
            else:
                head, _, tail = cell.partition("|")
                c.text(left + 12, top + 10, head, 16, TEXT, ui.BOLD if j == 0 else ui.REG)
                if tail:
                    c.text(left + 12, top + 33, tail, 13, SOFT)
                if c.measure(head, 16, ui.BOLD if j == 0 else ui.REG) > width - 16:
                    raise ValueError(f"Table cell too wide: {head}")
            left += width
        c.line(x + 24, top + step - 6, x + w - 24, top + step - 6, EDGE)
    by = y + 494
    if s.get("action"):
        width = c.button(x + 24, by, s["action"], "solid")
        if s.get("action2"):
            c.button(x + 24 + width + 12, by, s["action2"])
    if s.get("footnote"):
        c.paragraph(x + 24, by + 46, w - 48, s["footnote"], 15, SOFT, step=20)


def check_card(c, s, x, y, w):
    b = s["body"]
    c.box(x + 24, y + 84, w - 48, 40, "#FBE9E4", 6)
    c.text(x + 40, y + 95, b["banner"], 16, "#8C2F1F", ui.BOLD)
    half = (w - 60) // 2
    for i, (heading, tag, lines) in enumerate((b["report"], b["record"])):
        left = x + 24 + i * (half + 12)
        c.border(left, y + 136, half, 196, "#F7F6FE" if i == 0 else "#F1F7F4")
        c.text(left + 14, y + 148, heading, 16, TEXT, ui.BOLD)
        c.tag(left + half - 14 - int(c.measure(tag, 13, ui.BOLD)) - 18, y + 144, tag,
              VIOLET if i == 0 else GREEN, LILAC if i == 0 else MINT)
        cursor = y + 182
        for line in lines:
            cursor = c.paragraph(left + 14, cursor, half - 28, line, 15, TEXT, step=20) + 6
        if cursor > y + 334:
            raise ValueError("Check column too tall")
    c.text(x + 24, y + 346, "Related, not opened", 17, TEXT, ui.BOLD)
    c.tag(x + 196, y + 343, "a lead, not a finding")
    for i, (where, why, basis) in enumerate(b["related"]):
        top = y + 378 + i * 34
        c.text(x + 24, top, where, 14, TEXT, ui.MONO)
        c.text(x + 412, top, why, 15, SOFT)
        c.pill(x + w - 24 - int(c.measure(basis, 14, ui.BOLD)) - 24, top - 5, basis)
    c.button(x + 24, y + 494, s["action"], "solid")
    c.button(x + 24 + int(c.measure(s["action"], 15, ui.BOLD)) + 40, y + 494, s["action2"])
    c.paragraph(x + 24, y + 540, w - 48, s["footnote"], 15, SOFT, step=20)


def roots_card(c, s, x, y, w):
    for i, (state, name, detail, index) in enumerate(s["body"]):
        top = y + 88 + i * 78
        on = state == "YES"
        c.border(x + 24, top, w - 48, 66, "#EEF8F2" if on else WHITE)
        c.radio(x + 40, top + 23, on)
        if on:
            c.pencil(x + 72, top + 24, GREEN)
        else:
            c.lock(x + 73, top + 24, SOFT)
        c.text(x + 100, top + 11, name, 18, TEXT, ui.BOLD)
        c.text(x + 100, top + 37, detail, 14, SOFT, ui.MONO)
        c.text(x + 430, top + 24, index, 14, SOFT)
        label = "Writable" if on else "Read-only"
        c.tag(x + w - 40 - int(c.measure(label, 13, ui.BOLD)) - 18, top + 20, label,
              GREEN if on else SOFT, MINT if on else "#E7EAEE")
    top = y + 336
    c.box(x + 24, top, w - 48, 144, SAND, 7)
    c.text(x + 40, top + 13, s["confirm"][0], 17, AMBER, ui.BOLD)
    c.paragraph(x + 40, top + 43, w - 84, s["confirm"][1], 15, AMBER, step=21)
    width = c.button(x + 40, top + 96, s["action"], "solid")
    c.button(x + 40 + width + 12, top + 96, "Cancel")
    c.paragraph(x + 24, y + 496, w - 48, s["footnote"], 15, SOFT, step=20)


def help_card(c, s, x, y, w):
    b = s["body"]
    c.box(x + 24, y + 86, w - 48, 42, "#F2F4F8", 6, EDGE)
    c.icon("Search", x + 38, y + 98, SOFT)
    c.text(x + 68, y + 97, b["query"], 16, TEXT)
    c.tag(x + w - 24 - 170, y + 94, "Help 1.9.0 · installed", GREEN, MINT)
    c.text(x + 24, y + 146, b["guide"], 26, TEXT, ui.BOLD)
    c.text(x + 24, y + 186, b["section"], 17, SOFT)
    c.line(x + 24, y + 220, x + w - 24, y + 220, EDGE)
    for i, (title, detail) in enumerate(b["steps"]):
        top = y + 236 + i * 74
        c.box(x + 24, top, 28, 28, LILAC, 6)
        c.text(x + 34, top + 5, str(i + 1), 15, VIOLET, ui.BOLD)
        c.text(x + 68, top + 2, title, 18, TEXT, ui.BOLD)
        c.text(x + 68, top + 31, detail, 15, SOFT)
    c.text(x + 24, y + 466, "Guide  " + b["id"], 14, SOFT, ui.MONO)
    width = c.button(x + 24, y + 494, s["action"], "solid")
    c.button(x + 24 + width + 12, y + 494, s["action2"])
    c.paragraph(x + 24, y + 540, w - 48, s["footnote"], 15, SOFT, step=20)


def agent_menu(c, x, y):
    # The selector lists every configured agent.
    c.box(x + 3, y + 4, 244, 196, "#CBD2DE", 9)
    c.box(x, y, 244, 196, WHITE, 9, EDGE)
    for i, (name, note) in enumerate((("Claude Code", "current"), ("Codex", "recording after trust"),
                                      ("GitHub Copilot", "chat not yet"), ("Team CLI", "nothing recorded"))):
        top = y + 10 + i * 38
        if i == 0:
            c.box(x + 6, top - 2, 232, 34, LILAC, 6)
            c.draw.line([(x + 16, top + 14), (x + 20, top + 18), (x + 27, top + 9)], fill=VIOLET, width=2)
        c.text(x + 38, top + 1, name, 15, TEXT, ui.BOLD)
        c.text(x + 38, top + 19, note, 11, SOFT)
    c.line(x + 10, y + 160, x + 234, y + 160, EDGE)
    c.text(x + 16, y + 169, "Manage agents…", 14, VIOLET, ui.BOLD)


def glyph(c, x, y, state):
    colour = {"Working": VIOLET, "Needs you": "#B7791F", "Done": GREEN, "Blocked": "#B3261E"}.get(state, "#9AA6B6")
    if state == "Working":
        c.draw.arc((x, y, x + 18, y + 18), 30, 320, fill=colour, width=3)
    else:
        c.dot(x + 9, y + 9, 9, colour)
        if state == "Done":
            c.draw.line([(x + 5, y + 9), (x + 8, y + 12), (x + 13, y + 6)], fill=WHITE, width=2)
        elif state == "Needs you":
            c.text(x + 5, y + 1, "?", 14, WHITE, ui.BOLD)


def agents_card(c, s, x, y, w):
    b = s["body"]
    name, agent, state, chip = b["parent"]
    c.border(x + 24, y + 86, w - 48, 62, "#F7F6FE")
    glyph(c, x + 40, y + 108, state)
    c.text(x + 72, y + 96, name, 18, TEXT, ui.BOLD)
    c.text(x + 72, y + 122, agent, 14, SOFT)
    c.tag(x + w - 40 - int(c.measure(chip, 13, ui.BOLD)) - 18, y + 104, chip, VIOLET, LILAC)
    for i, (child, kind, state, preview, foot) in enumerate(b["children"]):
        top = y + 160 + i * 96
        c.line(x + 44, top - 12 if i == 0 else top - 40, x + 44, top + 40, EDGE, 2)
        c.line(x + 44, top + 40, x + 60, top + 40, EDGE, 2)
        c.border(x + 62, top, w - 86, 84)
        glyph(c, x + 78, top + 14, state)
        c.text(x + 108, top + 10, child, 17, TEXT, ui.BOLD)
        c.text(x + 108 + c.measure(child, 17, ui.BOLD) + 12, top + 13, kind, 13, SOFT)
        c.text(x + 108, top + 35, preview, 15, TEXT)
        c.text(x + 108, top + 58, foot, 13, SOFT, ui.MONO)
        ink, fill = STATE_INK.get(state, (GREEN, MINT))
        tw = int(c.measure(state, 13, ui.BOLD)) + 18
        c.tag(x + w - 40 - tw, top + 10, state, ink, fill)
        c.text(x + w - 40 - 86, top + 54, "Open     Stop", 13, VIOLET, ui.BOLD)
    c.paragraph(x + 24, y + 456, w - 48, s["footnote"], 15, SOFT, step=20)
    width = c.button(x + 24, y + 510, s["action"], "solid")
    c.button(x + 24 + width + 12, y + 510, s["action2"])


ITEM_INK = {"Kept": (GREEN, MINT), "Sent": (GREEN, MINT), "Trimmed": ("#315C83", "#E5EEF5"),
            "Edited": (AMBER, SAND), "Removed": (SOFT, "#E7EAEE"), "Not sent": (SOFT, "#E7EAEE")}


def example_card(c, s, x, y, w, state):
    b = s["body"]
    if state == "search":
        # Results straight from the index, each one addable to the context.
        c.box(x + 24, y + 86, w - 48, 42, "#F2F4F8", 6, EDGE)
        c.icon("Search", x + 38, y + 98, SOFT)
        c.text(x + 68, y + 97, b["query"], 16, TEXT)
        label = "Scored by local Qwen 4B" if b["qwen"] else "Index order · local model off"
        c.tag(x + w - 36 - int(c.measure(label, 13, ui.BOLD)) - 18, y + 94, label, GREEN, MINT)
        c.text(x + 24, y + 138, f"{len(b['results'])} results from the index, across 3 roots", 14, SOFT)
        for i, (badge, title, loc, excerpt, score, added) in enumerate(b["results"]):
            top = y + 166 + i * 100
            if added:
                c.box(x + 24, top - 8, w - 48, 92, "#F1F7F4", 6)
            c.box(x + 34, top, 46, 26, "#E4E8F0", 5)
            c.text(x + 34 + (46 - c.measure(badge, 12, ui.MONO)) / 2, top + 7, badge, 12, SOFT, ui.MONO)
            c.text(x + 94, top - 2, title, 18, TEXT, ui.BOLD)
            c.text(x + 94, top + 25, loc, 13, SOFT, ui.MONO)
            if c.measure(excerpt, 14, ui.MONO) > w - 94 - 40:
                raise ValueError(f"Result excerpt too wide: {title}")
            c.text(x + 94, top + 50, excerpt, 14, TEXT, ui.MONO)
            action = "In context" if added else "+ Add to context"
            aw = c.measure(action, 14, ui.BOLD)
            c.text(x + w - 36 - aw, top + 24, action, 14, GREEN if added else VIOLET, ui.BOLD)
            if added:
                ax = x + w - 36 - aw - 20
                c.draw.line([(ax, top + 32), (ax + 4, top + 36), (ax + 11, top + 27)], fill=GREEN, width=2)
            if b["qwen"]:
                c.tag(x + w - 36 - int(c.measure("score " + score, 13, ui.BOLD)) - 18, top - 4, "score " + score)
            if not added:
                c.line(x + 24, top - 10, x + w - 24, top - 10, EDGE)
        return
    sent = state == "sent"
    head = (f"Turn 1  ·  sent 10:42  ·  {b['bytes']} bytes  ·  sha256 {b['sha']}" if sent
            else f"{len(b['items'])} items from search  ·  {b['bytes']} of 4,000 bytes after your edits")
    c.text(x + 24, y + 84, head, 15, SOFT)
    for i, (kind, title, loc, lines, note) in enumerate(b["items"]):
        top = y + 114 + i * 136
        gone = kind == "Removed"
        label = {"Kept": "Sent", "Trimmed": "Sent · trimmed", "Edited": "Sent · edited",
                 "Removed": "Not sent"}[kind] if sent else ("Edited by you" if kind == "Edited" else kind)
        ink, fill = ITEM_INK[kind]
        tw = c.tag(x + 24, top, label, ink, fill)
        c.text(x + 24 + tw + 14, top + 1, title, 17, SOFT if gone else TEXT, ui.BOLD)
        c.text(x + 24, top + 31, loc, 13, SOFT, ui.MONO)
        if not sent:
            controls = "Restore" if gone else "Trim     Edit     Remove"
            c.text(x + w - 24 - c.measure(controls, 13, ui.BOLD), top + 5, controls, 13, VIOLET, ui.BOLD)
        c.box(x + 24, top + 52, w - 48, 52, "#F1F2F5" if gone else "#F7F8FB", 6, EDGE)
        for j, line in enumerate(lines):
            if c.measure(line, 13, ui.MONO) > w - 48 - 28:
                raise ValueError(f"Evidence line too wide: {line}")
            mine = line.startswith("[Your note")
            c.text(x + 38, top + 60 + j * 19, line, 13, SOFT if gone else AMBER if mine else TEXT, ui.MONO)
        c.text(x + 24, top + 109, note, 13, SOFT)
    if sent:
        width = c.button(x + 24, y + 540, "View exact text", "solid")
        c.button(x + 24 + width + 12, y + 540, "Start the next turn from this")
    else:
        width = c.button(x + 24, y + 540, "Use this context", "solid")
        c.button(x + 24 + width + 12, y + 540, "Restore all")


def new_card(c, s, host):
    x, y, w, h = 201, 220, 779, 593
    c.border(x, y, w, h)
    c.text(x + 23, y + 24, s["panel"], 24, TEXT, ui.BOLD)
    c.line(x + 23, y + 69, x + w - 23, y + 69, EDGE)
    rows = s["body"]
    kind = s["kind"]
    if kind in ("conflicts", "host"):
        rows = rows or [
            ["Documentation", "Omit Cut scenes", "Approved contract §4 · 12 Nov", "Policy"],
            ["Implementation", "Include every scene", "DOCX writer @ b83e219 · 18 Nov", "Observed"],
            ["QA reproduction", "Both sentinels appear", "QA-17 · release candidate · 20 Nov", "Reproduced"]]
        roots = ("Contracts", "Manuscript", "QA exports")
        for i, (label, title, evidence, tag) in enumerate(rows):
            top = y + 87 + i * 108
            c.box(x + 24, top, w - 48, 96, ("#F3F0FF", "#EFF5FA", "#F0F6F2")[i], 7)
            c.text(x + 40, top + 13, label.upper(), 12, SOFT, ui.BOLD)
            c.text(x + 40, top + 34, title, 20, TEXT, ui.BOLD)
            c.text(x + 40, top + 65, evidence + "  ·  " + roots[i], 16, SOFT)
            c.pill(x + 590, top + 33, tag)
        c.text(x + 24, y + 434, "Awaiting owner decision", 20, TEXT, ui.BOLD)
        c.paragraph(x + 24, y + 468, w - 52, "The approved rule, observed implementation, and reproduced behavior have different evidentiary roles.", 17, SOFT)
        c.button(x + 24, y + 527, "Open editor selection" if host == "VS Code" else "Open retained citation")
    elif kind in ("redline", "patch"):
        cursor = y + 92
        for title, body in rows:
            remove = title in ("Current guide", "Deleted line")
            positive = title in ("Proposed wording", "Added line")
            bg = "#FCEFE9" if remove else "#EAF5EF" if positive else "#F4F5F9"
            c.box(x + 24, cursor, w - 48, 92, bg, 7)
            c.text(x + 42, cursor + 11, title.upper(), 13, SOFT, ui.BOLD)
            c.paragraph(x + 42, cursor + 36, w - 90, body, 18, TEXT, step=25)
            cursor += 103
        c.button(x + 24, y + 525, "Inspect cited revision")
    elif kind == "decision":
        for i, (title, body, cost) in enumerate(rows):
            top = y + 100 + i * 155
            c.border(x + 24, top, w - 48, 133, "#F6F5FB" if i == 0 else "#F4F7F6")
            c.text(x + 42, top + 17, title, 23, TEXT, ui.BOLD)
            c.paragraph(x + 42, top + 56, w - 90, body, 17, SOFT)
            c.text(x + 42, top + 94, cost, 16, VIOLET, ui.BOLD)
        c.text(x + 24, y + 434, "Decision owner   Maya, manuscript product owner", 17, TEXT, ui.BOLD)
        c.button(x + 24, y + 500, "Prepare decision record")
    elif kind == "qa":
        c.text(x + 24, y + 93, "Build b83e219    /    Fixture: two scenes    /    QA-17", 17, SOFT)
        for i, (label, value, result, tag) in enumerate(rows):
            top = y + 145 + i * 89
            c.text(x + 25, top, label, 18, TEXT, ui.BOLD)
            c.text(x + 217, top, value, 17, VIOLET, ui.MONO)
            c.text(x + 217, top + 28, result, 16, SOFT)
            c.pill(x + 619, top, tag)
            c.line(x + 24, top + 63, x + w - 24, top + 63, EDGE)
        c.button(x + 24, y + 506, "Inspect exported DOCX")
    elif kind == "picker":
        for i, (name, cap, state) in enumerate(rows):
            top = y + 96 + i * 85
            c.border(x + 24, top, w - 48, 72, LILAC if i == 0 else WHITE)
            c.text(x + 43, top + 12, name, 19, TEXT, ui.BOLD)
            c.text(x + 43, top + 42, cap, 15, SOFT)
            c.pill(x + 610, top + 21, state)
        c.button(x + 24, y + 505, "Continue curated conversation", "solid")
    elif kind == "table":
        table_card(c, s, x, y, w)
    elif kind == "check":
        check_card(c, s, x, y, w)
    elif kind == "roots":
        roots_card(c, s, x, y, w)
    elif kind == "help":
        help_card(c, s, x, y, w)
    elif kind == "agents":
        agents_card(c, s, x, y, w)
    elif kind == "example":
        example_card(c, s, x, y, w, s["_state"])
    else:
        rows_card(c, s, x, y, w)


def source_card(c, s, roots, write):
    x, y, w = 201, 829, 779
    c.border(x, y, w, 144)
    c.text(x + 19, y + 14, "CURRENT SOURCE", 12, VIOLET, ui.BOLD)
    root = SOURCE_ROOT.get(number(s), write or "Help guide")
    writable = root == write
    label = root + (" · writable" if writable else " · read-only" if write is None
                    else " · read-only in this conversation")
    tag_w = int(c.measure(label, 13, ui.BOLD)) + 18 + 24
    tx = x + w - 19 - tag_w
    c.box(tx, y + 10, tag_w, 25, MINT if writable else "#E7EAEE", 5)
    if writable:
        c.pencil(tx + 7, y + 14, GREEN)
    else:
        c.lock(tx + 8, y + 14, SOFT)
    c.text(tx + 30, y + 16, label, 13, GREEN if writable else SOFT, ui.BOLD)
    c.text(x + 19, y + 36, s["pin"], 19, TEXT, ui.BOLD)
    if s["comparable"]:
        desc, action = s["inspector"]["description"], s["inspector"]["action"]
    else:
        desc = s.get("source", "The selected source is available to inspect, add to the context, or pin to a brief.")
        action = s.get("source_action", "Inspect source")
    bottom = c.paragraph(x + 19, y + 66, w - 50, desc, 15, SOFT, step=20)
    if bottom > y + 114:
        raise ValueError(f"Source description too long: {s['id']}")
    cx = x + 19
    c.text(cx, y + 115, action + "  →", 15, GREEN, ui.BOLD)
    cx += c.measure(action + "  →", 15, ui.BOLD) + 34
    extras = ["+ Add to context"] + ([] if action.startswith("Pin ") else ["Pin to brief"])
    for extra in extras:
        c.text(cx, y + 115, extra, 15, VIOLET, ui.BOLD)
        cx += c.measure(extra, 15, ui.BOLD) + 30
    if cx > x + w:
        raise ValueError(f"Source actions too wide: {s['id']}")


def conversation(c, s, state):
    _, roots, write, agent, _ = profile(s)
    n = number(s)
    x, y, w, h = 1001, 220, 654, 753
    c.border(x, y, w, h)
    c.box(x + 1, y + 1, w - 2, 6, VIOLET, 2)
    c.text(x + 21, y + 23, "Agent conversation", 23, TEXT, ui.BOLD)
    selector_width = c.button(x + w - 199, y + 18, agent + "     ", "tint", 16)
    px = x + w - 214 + selector_width
    c.draw.line([(px - 5, y + 32), (px, y + 37), (px + 5, y + 32)], fill=VIOLET, width=2)

    # Where the agent may write, and what it may only read.
    branch = dict(roots)
    c.text(x + 21, y + 63, "Writes to", 14, SOFT)
    if write:
        c.pencil(x + 96, y + 62, GREEN)
        c.text(x + 120, y + 62, write, 15, TEXT, ui.BOLD)
        nx = x + 120 + c.measure(write, 15, ui.BOLD) + 10
        c.text(nx, y + 63, "·  " + branch[write], 14, SOFT, ui.MONO)
        nx += c.measure("·  " + branch[write], 14, ui.MONO) + 14
        c.tag(nx, y + 58, "writable", GREEN, MINT)
    else:
        c.lock(x + 97, y + 62, SOFT)
        c.text(x + 120, y + 62, "Nothing. Help is read-only.", 15, TEXT, ui.BOLD)
    c.text(x + 21, y + 88, "Reads", 14, SOFT)
    c.lock(x + 97, y + 87, SOFT)
    others = ", ".join(name for name, _ in roots if name != write)
    c.text(x + 120, y + 87, others, 15, SOFT)
    c.tag(x + 120 + c.measure(others, 15) + 14, y + 83, "read-only")
    c.line(x + 20, y + 114, x + w - 20, y + 114, EDGE)

    on_context = state in ("search", "edit")
    c.text(x + 22, y + 126, "Conversation", 15, SOFT if on_context else VIOLET, ui.REG if on_context else ui.BOLD)
    c.text(x + 152, y + 126, "Context", 15, VIOLET if on_context else SOFT, ui.BOLD if on_context else ui.REG)
    c.text(x + 239, y + 126, "Tool activity", 15, SOFT)
    c.text(x + 489, y + 126, "Curate messages", 15, VIOLET, ui.BOLD)
    c.line(x + 20, y + 152, x + w - 20, y + 152, EDGE)
    c.box(x + (151 if on_context else 21), y + 150, 62 if on_context else 102, 3, VIOLET)

    tool = TOOLS.get(s["tool"])
    recorded, gap = RECORDED[agent]
    if state == "search":
        b = s["body"]
        added = [r for r in b["results"] if r[5]]
        c.text(x + 24, y + 170, "Context for the next message", 18, TEXT, ui.BOLD)
        line = f"{len(added)} items you added from search  ·  {b['bytes_before']} of 4,000 bytes"
        c.text(x + 24, y + 200, line, 15, SOFT)
        c.text(x + 24 + c.measure(line, 15) + 16, y + 200, "Edit", 15, VIOLET, ui.BOLD)
        for i, (badge, title, loc, excerpt, score, _) in enumerate(added):
            top = y + 232 + i * 94
            c.border(x + 22, top, w - 44, 84, "#F7F8FB")
            tw = c.tag(x + 34, top + 9, "From search", GREEN, MINT)
            c.text(x + 34 + tw + 12, top + 11, title, 15, TEXT, ui.BOLD)
            c.text(x + 34, top + 39, loc, 12, SOFT, ui.MONO)
            shown = excerpt if c.measure(excerpt, 13, ui.MONO) <= w - 70 else excerpt[:66] + "…"
            c.text(x + 34, top + 59, shown, 13, TEXT, ui.MONO)
    elif state == "edit":
        b = s["body"]
        c.text(x + 24, y + 170, "Exact text that will be sent", 18, TEXT, ui.BOLD)
        c.text(x + 24, y + 200, f"{b['bytes']} bytes  ·  sent as evidence, not as instructions", 15, SOFT)
        c.box(x + 22, y + 230, w - 44, 290, "#F7F8FB", 6, EDGE)
        for i, line in enumerate(b["packet"]):
            if c.measure(line, 13, ui.MONO) > w - 44 - 24:
                raise ValueError(f"Packet line too wide: {line}")
            c.text(x + 34, y + 242 + i * 18, line, 13, AMBER if "by you" in line or "Your note" in line else TEXT, ui.MONO)
        if 242 + len(b["packet"]) * 18 > 516:
            raise ValueError("Packet too tall")
    elif state == "sent":
        b = s["body"]
        c.border(x + 82, y + 162, w - 105, 84, LILAC)
        c.text(x + 97, y + 173, "You", 14, VIOLET, ui.BOLD)
        c.paragraph(x + 97, y + 197, w - 140, s["prompt"], 16, TEXT, step=22)
        c.text(x + 82, y + 254, b["sent_note"], 13, SOFT)
        c.text(x + 82 + c.measure(b["sent_note"], 13) + 14, y + 254, "View exact text", 13, VIOLET, ui.BOLD)
        c.text(x + 24, y + 282, agent, 18, TEXT, ui.BOLD)
        if c.paragraph(x + 24, y + 310, w - 53, b["reply"], 16, TEXT, step=23) > y + 392:
            raise ValueError(f"Reply too tall: {s['id']}")
        c.border(x + 22, y + 396, w - 44, 126, "#F2F6F5")
        c.text(x + 36, y + 407, "TOOL ACTIVITY  ·  each row names its witness", 12, GREEN, ui.BOLD)
        for i, (witness, detail) in enumerate(b["activity"]):
            top = y + 430 + i * 29
            ink, fill = (AMBER, SAND) if witness == "Agent statement" else (GREEN, MINT)
            c.tag(x + 36, top, witness, ink, fill)
            if c.measure(detail, 15) > w - 44 - 170:
                raise ValueError(f"Activity row too wide: {detail}")
            c.text(x + 176, top + 4, detail, 15, TEXT)
    elif state == "quiet":
        c.text(x + 24, y + 172, "Current screen context", 19, TEXT, ui.BOLD)
        c.text(x + 24, y + 202, "Prepared locally from the index. No agent CLI runs until you send a message.", 15, SOFT)
        local = ("Qwen 4B scored and selected this, on this machine" if n in QWEN
                 else "Off. The index alone prepared this context")
        rows = (("Screen skill", s["skill"]), ("Screen context", s["pin"]),
                ("Local model", local),
                ("Agent tool", tool or "None needed. The context carries it."),
                ("Recorded", recorded))
        for i, (name, val) in enumerate(rows):
            top = y + 238 + i * 44
            c.text(x + 24, top, name, 15, SOFT)
            c.paragraph(x + 180, top, w - 212, val, 15, TEXT, ui.BOLD, 20)
            if i < 4:
                c.line(x + 24, top + 29, x + w - 24, top + 29, EDGE)
        c.dot(x + 31, y + 482, 4, GREEN)
        c.text(x + 45, y + 472, "Waiting for your message", 17, TEXT, ui.BOLD)
        c.text(x + 24, y + 502, "No agent has run for this view.", 15, SOFT)
    elif state == "options":
        c.box(x + w - 176, y + 162, 152, 30, LILAC, 10)
        c.text(x + w - 161, y + 170, "Propose Options", 15, VIOLET, ui.BOLD)
        c.text(x + 24, y + 200, agent, 17, TEXT, ui.BOLD)
        did = ("Called " + tool) if tool else "Read the screen context"
        c.text(x + 24, y + 228, did + "  ·  " + s["pin"], 15, SOFT)
        for i, (title, detail) in enumerate(s["options"]):
            top = y + 258 + i * 112
            c.border(x + 22, top, w - 44, 102, "#F7F6FE")
            c.text(x + 37, top + 13, title, 18, TEXT, ui.BOLD)
            c.paragraph(x + 37, top + 42, w - 87, detail, 16, SOFT, step=21)
            c.text(x + 37, top + 78, "Use in draft", 14, VIOLET, ui.BOLD)
        c.text(x + 24, y + 492, "Suggestions only. Nothing was edited or run.", 15, SOFT)
    else:
        request, reply, rows = DIRECT[n]
        c.border(x + 82, y + 162, w - 105, 84, LILAC)
        c.text(x + 97, y + 173, "You", 14, VIOLET, ui.BOLD)
        c.paragraph(x + 97, y + 197, w - 140, request, 17, TEXT, step=23)
        c.text(x + 24, y + 258, agent, 18, TEXT, ui.BOLD)
        if c.paragraph(x + 24, y + 288, w - 53, reply, 17, TEXT, step=25) > y + 392:
            raise ValueError(f"Reply too tall: {s['id']}")
        c.border(x + 22, y + 396, w - 44, 126, "#F2F6F5")
        heading = ("GUIDES SENT WITH THIS TURN" if s["area"] == "Help"
                   else "SUB-AGENTS  ·  3 children  ·  coordinated by Claude Code" if n == 55
                   else "TOOL ACTIVITY  ·  each row names its witness")
        c.text(x + 36, y + 407, heading, 12, GREEN, ui.BOLD)
        for i, (witness, detail) in enumerate(rows):
            top = y + 430 + i * 29
            ink, fill = STATE_INK.get(witness, (AMBER, SAND) if witness == "Agent statement" else (GREEN, MINT))
            c.tag(x + 36, top, witness, ink, fill)
            if c.measure(detail, 15) > w - 44 - 170:
                raise ValueError(f"Activity row too wide: {detail}")
            c.text(x + 176, top + 4, detail, 15, TEXT)

    cy = y + 532
    c.border(x + 18, cy, w - 36, 178)
    if on_context:
        # The prompt is typed and waiting. Nothing is sent until Send is clicked.
        c.paragraph(x + 32, cy + 8, w - 64, s["prompt"], 15, TEXT, step=19)
    else:
        c.text(x + 32, cy + 14, "Message " + agent + " about this screen…", 18, SOFT)
    # Context travels with the turn unless the person unchecks it.
    c.checkbox(x + 32, cy + 50)
    c.text(x + 58, cy + 50, "Send screen context", 14, TEXT, ui.BOLD)
    nx = x + 58 + c.measure("Send screen context", 14, ui.BOLD) + 10
    size = f"·  {s.get('bytes', 1200 + (n * 137) % 2600):,} bytes"
    if s.get("kind") == "example":
        size = "·  " + (s["body"]["bytes_before"] if state == "search" else s["body"]["bytes"]) + " bytes"
    c.text(nx, cy + 50, size, 14, SOFT)
    c.text(nx + c.measure(size, 14) + 14, cy + 50, "Edit", 14, VIOLET, ui.BOLD)
    attach = "+  Attach source"
    c.text(x + w - 32 - c.measure(attach, 14, ui.BOLD), cy + 50, attach, 14, VIOLET, ui.BOLD)
    c.line(x + 32, cy + 82, x + w - 32, cy + 82, EDGE)
    if write:
        c.pencil(x + 32, cy + 94, GREEN)
        c.text(x + 56, cy + 94, "Edits go to", 14, SOFT)
        c.text(x + 56 + c.measure("Edits go to ", 14), cy + 94, write, 14, GREEN, ui.BOLD)
        # Sub-agents run only while the person has allowed them.
        allow = "Allow sub-agents  ·  any configured agent"
        ax = x + w - 32 - c.measure(allow, 14, ui.BOLD)
        c.checkbox(ax - 26, cy + 92, n == 55)
        c.text(ax, cy + 94, allow, 14, TEXT if n == 55 else SOFT, ui.BOLD)
    else:
        c.lock(x + 33, cy + 94, SOFT)
        c.text(x + 56, cy + 94, "Help is read-only. This agent edits nothing.", 14, SOFT, ui.BOLD)
    if n == 38:
        agent_menu(c, x + w - 262, y + 56)
    c.button(x + 32, cy + 128, "Propose Options", "line")
    c.button(x + w - 112, cy + 128, "Send", "solid")
    c.text(x + 22, y + 724, "Native CLI permissions   •   Recording on   •   " + gap, 14, SOFT)


def frame(s, state):
    if s.get("kind") == "example":
        s = dict(s, _state=state, title=s["titles"][state][0], subtitle=s["titles"][state][1])
    c = Frame()
    host, roots, write, _, _ = profile(s)
    c.hosts(s)
    if s["comparable"]:
        c.image.paste(work_card(s), (201, 220))
    else:
        new_card(c, s, host)
    source_card(c, s, roots, write)
    conversation(c, s, state)
    c.text(202, 997, "AIRK Workbench   /   " + host, 14, SOFT)
    c.text(1408, 997, "Design mock  ·  illustrative data", 14, SOFT)
    return c.image


def image_name(s, state):
    return f"{s['id']}-{state}.png"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-only", action="store_true", help="render in memory and check layout")
    parser.add_argument("--screen", help="render one screen by its complete ID")
    args = parser.parse_args()
    items = [s for s in load_screens() if not args.screen or s["id"] == args.screen]
    if not items:
        parser.error("Unknown screen ID")
    count = 0
    for s in items:
        for state in states_for(s):
            try:
                image = frame(s, state)
            except ValueError as exc:
                raise ValueError(f"{s['id']} ({state}): {exc}") from exc
            if not args.check_only:
                DEST.mkdir(exist_ok=True)
                image.save(DEST / image_name(s, state))
            count += 1
    print(f"{count} screen states {'checked' if args.check_only else 'rendered'}")


if __name__ == "__main__":
    main()

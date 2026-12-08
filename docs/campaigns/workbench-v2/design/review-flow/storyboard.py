# SPDX-License-Identifier: Apache-2.0
"""Build the numbered four-track gallery from screens.json and the original mocks."""

import argparse
import hashlib
import json
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
DESIGN = HERE.parent
sys.path.insert(0, str(DESIGN / "mockups"))
import build as original
import drawing as ui

from build import AMBER, EDGE, GREEN, LILAC, MINT, MIST, NAV, SAND, SOFT, TEXT, VIOLET, WHITE

# Every line is visible in the preview. LF separates lines; there is no trailing LF.
DEVELOPER_PACKET = "\n".join([
    "[AIRK evidence]",
    "Payments spec · Payments.xlsx · Payouts!D18 · r-22c7",
    "Settlement date: the date the bank posts the payout.",
    "",
    "Exporter · src/csv.rs:88–93 · r-4f2a · trimmed",
    "row.push(payout.id.to_string());",
    "row.push(payout.submitted_at.date().to_string());",
])


def paragraph(c, x, y, width, bottom, words, size=19, ink=TEXT, face=ui.REG):
    end = c.paragraph(x, y, width, words, size, ink, face, step=size + 7)
    if end > bottom:
        raise ValueError(f"Text exceeds its box by {end - bottom}px: {words}")
    return end


def frame(page):
    c = original.Frame()
    screen = {"id": str(page["id"]), "area": page["area"], "title": page["title"],
              "subtitle": page["subtitle"]}
    c.hosts(screen)
    if page["kind"] == "entry":
        c.box(0, 0, 1680, 43, NAV)
        c.text(20, 13, "VS Code", 17, WHITE, ui.BOLD)
        c.text(150, 14, "src/csv.rs     /     AIRK Workbench", 15, "#D8EAFF")
    # Here the illustrative client has no verified filesystem boundary.
    _, roots, _, _, project = original.profile(screen)
    c.box(0, 796, 177, 187, NAV)
    c.text(16, 807, "ACTIVE PROJECT", 12, "#A4B5CB", ui.BOLD)
    c.text(16, 834, project, 15, WHITE, ui.BOLD)
    for index, (name, _) in enumerate(roots):
        c.text(18, 866 + index * 26, name, 14, "#D6DEEC")

    c.border(201, 220, 855, 563)
    c.box(201, 220, 855, 5, VIOLET, 2)
    c.text(227, 245, page["section"].upper(), 14, VIOLET, ui.BOLD)
    paragraph(c, 227, 279, 800, 327, page["subject"], 26, TEXT, ui.BOLD)
    return c


def compare(c, page):
    for i, (heading, label, body) in enumerate(page["panels"]):
        x = 227 + i * 407
        c.border(x, 349, 393, 194, LILAC if i == 0 else "#F4F8F7")
        c.text(x + 17, 370, heading, 22, TEXT, ui.BOLD)
        c.tag(x + 17, 406, label)
        paragraph(c, x + 17, 449, 359, 540, body, 17)
    label, decision, state, detail = page["detail"]
    c.text(228, 566, label.upper(), 14, SOFT, ui.BOLD)
    paragraph(c, 228, 595, 785, 630, decision, 21, TEXT, ui.BOLD)
    c.tag(228, 637, state, AMBER, SAND)
    paragraph(c, 228, 676, 783, 740, detail, 17)


def editor(c):
    c.border(226, 347, 804, 146, "#F6F7FB")
    c.text(245, 363, "Exporter   /   src   /   csv.rs", 15, SOFT, ui.MONO)
    c.box(245, 405, 232, 35, "#DDD8FF", 5)
    c.text(254, 414, "settlement date", 20, TEXT, ui.MONO)
    c.button(626, 405, "Search the editor selection", "solid")
    c.text(245, 461, "Query remains available while indexing completes.", 16, SOFT)
    for i, (root, detail, label, ink, fill) in enumerate([
        ("Exporter", "Code · src/csv.rs:81–97", "Indexed", GREEN, MINT),
        ("Importer", "Tests · tests/payout.rs:23–41", "Indexed", GREEN, MINT),
        ("Payments spec", "Workbook definitions unavailable", "Index needed", AMBER, SAND),
    ]):
        y = 516 + i * 64
        c.text(244, y, root, 19, TEXT, ui.BOLD)
        c.text(428, y + 2, detail, 17, SOFT)
        c.tag(853, y, label, ink, fill)
        c.line(245, y + 37, 1000, y + 37, EDGE)


def packet(c):
    data = DEVELOPER_PACKET.encode("utf-8")
    digest = hashlib.sha256(data).hexdigest()
    c.text(228, 350, "Exact evidence attachment", 21, TEXT, ui.BOLD)
    c.tag(717, 347, f"{len(data)} bytes · UTF-8", GREEN, MINT)
    c.border(227, 393, 802, 247, "#F6F7FB")
    for index, line in enumerate(DEVELOPER_PACKET.split("\n")):
        if c.measure(line, 18, ui.MONO) > 763:
            raise ValueError("Evidence line overflows the preview")
        c.text(246, 412 + 29 * index, line, 18, TEXT, ui.MONO)
    c.text(229, 666, "SHA-256", 14, SOFT, ui.BOLD)
    c.text(229, 689, digest, 15, TEXT, ui.MONO)


def receipt(c):
    c.text(228, 349, "Output inspected", 16, SOFT, ui.BOLD)
    c.text(228, 378, "out/manuscript.docx", 22, TEXT, ui.MONO)
    c.tag(789, 375, "Typed receipt · QA-18", GREEN, MINT)
    for i, (word, expected, observed) in enumerate([
        ("BLUE HARBOR", "Active scene · expected present", "Found"),
        ("AMBER LANTERN", "Cut scene · expected absent", "Absent"),
    ]):
        y = 438 + i * 95
        c.border(228, y, 802, 81, "#F4F8F7")
        c.text(248, y + 15, word, 20, TEXT, ui.MONO)
        c.text(248, y + 47, expected, 16, SOFT)
        c.tag(854, y + 27, observed, GREEN, MINT)
    c.text(228, 647, "Coverage", 15, SOFT, ui.BOLD)
    paragraph(c, 228, 675, 777, 740,
              "Manuscript DOCX on c41d7a0. Archive has a separate exporter and still needs a fixture.", 18)


def conversation(c, p):
    x = 1077
    c.border(x, 220, 578, 748)
    c.box(x, 220, 578, 5, VIOLET, 2)
    c.text(x + 22, 247, "Agent conversation", 24, TEXT, ui.BOLD)
    c.button(x + 396, 240, p["agent"] + "  ▾", "tint")
    c.text(x + 22, 296, "Intended write folder", 15, SOFT)
    c.text(x + 201, 295, p["root"], 17, TEXT, ui.BOLD)
    c.text(x + 22, 327, "This client can write elsewhere.", 16, AMBER, ui.BOLD)
    scope = "Exporter, Importer, Payments spec" if p["role"] == "Developer" else "Manuscript, QA exports, Contracts"
    if p["kind"] == "entry":
        scope = "Exporter, Importer · Payments spec pending"
    c.text(x + 22, 350, "Indexed scope · " + scope, 14, SOFT)
    index = {"packet": "Context", "receipt": "Tool activity"}.get(p["kind"], "Conversation")
    c.line(x + 20, 370, x + 556, 370, EDGE)
    for left, title in [(22, "Conversation"), (162, "Context"), (258, "Tool activity")]:
        selected = title == index
        c.text(x + left, 386, title, 16, VIOLET if selected else SOFT, ui.BOLD if selected else ui.REG)
        if selected:
            c.line(x + left, 412, x + left + c.measure(title, 16, ui.BOLD), 412, VIOLET, 3)
    c.text(x + 422, 387, "Curate messages", 14, VIOLET, ui.BOLD)
    for i, (label, body) in enumerate(p["conversation"]):
        y = 434 + i * 99
        c.text(x + 22, y, label, 15, VIOLET if i == 0 else SOFT, ui.BOLD)
        paragraph(c, x + 22, y + 25, 526, y + 95, body, 17)

    c.border(x + 16, 739, 546, 208, "#FAFAFD")
    active = p["kind"] == "packet"
    paragraph(c, x + 29, 757, 520, 815, p["prompt"], 17, TEXT if active else SOFT)
    if active:
        data = DEVELOPER_PACKET
    else:
        data = "[AIRK evidence]\n" + p["source"][1]
    c.checkbox(x + 29, 818)
    c.text(x + 55, 820, f"Send screen context · {len(data.encode('utf-8'))} bytes   Edit", 14, VIOLET, ui.BOLD)
    c.text(x + 29, 853, f"Intended folder · {p['root']}. This client can write elsewhere.", 14, AMBER, ui.BOLD)
    c.checkbox(x + 29, 880, False)
    c.text(x + 55, 881, "Allow sub-agents", 14, SOFT)
    c.button(x + 29, 906, "Propose Options")
    c.button(x + 451, 906, "Send", "solid")


def draw(page):
    c = frame(page)
    kind = page["kind"]
    if kind == "compare":
        compare(c, page)
    elif kind == "entry":
        editor(c)
    elif kind == "packet":
        packet(c)
    elif kind == "receipt":
        receipt(c)
    else:
        raise ValueError(f"Unknown layout {kind}")

    c.button(228, 737, page["action"], "solid")
    c.tag(732, 741, page["status"])
    c.border(201, 802, 855, 166)
    label, source, action = page["source"]
    c.text(228, 824, label.upper(), 14, VIOLET, ui.BOLD)
    paragraph(c, 228, 861, 797, 900, source, 20, TEXT, ui.BOLD)
    c.button(227, 909, action)
    if kind != "packet":
        c.button(464, 909, "Add to context", "tint")
        c.button(627, 909, "Pin to brief")
    conversation(c, page)
    c.text(202, 996, page["role"] + "  /  " + page["section"], 14, SOFT)
    c.text(1428, 996, "Design mock · illustrative data", 14, SOFT)
    return c.image


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-only", action="store_true", help="Check the full set in memory")
    args = parser.parse_args()
    pages = json.loads((HERE / "screens.json").read_text(encoding="utf-8"))
    for index, page in enumerate(pages, 1):
        stem = page["file"]
        if not stem.startswith(f"{index:02d}-") or Path(stem).name != stem:
            raise ValueError(f"Invalid sequence or filename: {stem}")
        dest = DESIGN / "images2" / (stem + ".png")
        if "copy" in page:
            source = DESIGN / "images" / (page["copy"] + ".png")
            with original.Image.open(source) as im:
                im.verify()
            if not args.check_only:
                shutil.copyfile(source, dest)
        else:
            with draw(page) as im:
                if not args.check_only:
                    im.save(dest)
    print(f"{len(pages)} screens {'checked' if args.check_only else 'written'}")


if __name__ == "__main__":
    main()

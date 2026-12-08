# SPDX-License-Identifier: Apache-2.0
"""Inventory accepted mock elements from their drawing calls, verifying against each PNG."""
import argparse
from collections import Counter
from dataclasses import dataclass
import json
from pathlib import Path
import sys
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
DESIGN = ROOT / "docs/campaigns/workbench-v2/design"
sys.path.insert(0, str(DESIGN / "review-flow"))
import storyboard
from PIL import Image, ImageChops

original = storyboard.original


@dataclass
class Element:
    x: int
    y: int
    w: int
    h: int
    kind: str
    label: str


class TracedFrame(original.Frame):
    def __init__(self):
        super().__init__()
        self.elements = []
        self.inside = False

    def remember(self, kind, label, x, y, w, h):
        if not self.inside and label:
            self.elements.append(Element(round(x), round(y), round(w), round(h), kind, str(label).strip()))

    def box(self, x, y, w, h, fill, radius=0, outline=None, stroke=1):
        if fill is not None:
            # The revised storyboard covers its original host header and root block.
            # Only an entire covered element disappears. Rounded borders stay visible.
            self.elements = [e for e in self.elements if not
                             (x+radius <= e.x and y <= e.y and
                              e.x+e.w <= x+w-radius and e.y+e.h <= y+h)]
        result = super().box(x, y, w, h, fill, radius, outline, stroke)
        if fill is not None:
            self.remember("surface", f"{round(w)} × {round(h)} fill {fill}", x, y, w, h)
        return result

    def line(self, x1, y1, x2, y2, color=storyboard.ui.LIGHT, stroke=1):
        result = super().line(x1, y1, x2, y2, color, stroke)
        self.remember("rule", f"{round(abs(x2-x1) or abs(y2-y1))} px divider", min(x1,x2), min(y1,y2),
                      max(1,abs(x2-x1)), max(1,abs(y2-y1)))
        return result

    def text(self, x, y, value, size=17, color=storyboard.ui.INK, face=storyboard.ui.REG):
        super().text(x, y, value, size, color, face)
        self.remember("text", value, x, y, self.measure(value,size,face), size)

    def paragraph(self, x, y, width, value, size=17, color=storyboard.ui.MUTED, face=storyboard.ui.REG, step=None):
        previous, self.inside = self.inside, True
        try:
            end = super().paragraph(x,y,width,value,size,color,face,step)
        finally:
            self.inside = previous
        self.remember("paragraph", value, x,y,width,end-y)
        return end


def mark_component(name):
    method = getattr(original.Frame, name)

    def record(self, *args, **kwargs):
        previous, self.inside = self.inside, True
        try:
            result = method(self, *args, **kwargs)
        finally:
            self.inside = previous
        if name == "icon":
            label, x, y = args[:3]
            w, h = 18, 18
        else:
            x, y = args[:2]
            if name in ("tag", "button", "pill"):
                label, w, h = args[2], result, 34 if name == "button" else 26
            elif name in ("switch", "radio", "checkbox"):
                on = args[2] if len(args) > 2 else kwargs.get("on", True)
                label, w, h = ("checked" if on else "unchecked"), 17, 17
            elif name == "border":
                w, h = args[2:4]
                label = f"{w} × {h} card"
            elif name == "dot":
                w = h = args[2]*2
                x, y, label = x-w/2, y-h/2, f"{w} px indicator"
            else:
                label, w, h = name, 24, 17
        self.remember(name, label, x, y, w, h)
        return result
    return record


for component in ("icon", "button", "tag", "pill", "border", "pencil", "lock", "brand",
                  "dot", "checkbox", "radio", "switch"):
    setattr(TracedFrame, component, mark_component(component))


def extract(page):
    frames = []
    def frame():
        frames.append(TracedFrame())
        return frames[-1]
    with patch.object(original, "Frame", frame):
        if "copy" in page:
            source, state = page["copy"].rsplit("-", 1)
            screen = next(s for s in original.load_screens() if s["id"] == source)
            if screen["comparable"]:
                raise ValueError("A pasted card needs an independent inventory")
            rendered = original.frame(screen, state)
        else:
            rendered = storyboard.draw(page)
    with Image.open(DESIGN / "images2" / (page["file"] + ".png")) as accepted:
        if rendered.size != accepted.size:
            raise ValueError(f"Canvas size differs for {page['file']}")
        if ImageChops.difference(rendered, accepted.convert("RGB")).getbbox():
            raise ValueError(f"Pixels differ from accepted {page['file']}")
    elements = frames[0].elements
    # Two marks use raw ImageDraw lines rather than named drawing primitives.
    for e in tuple(elements):
        if e.kind == "button" and e.x > 1370 and e.y < 280 and "copy" in page:
            elements.append(Element(e.x+e.w-20,e.y+10,12,8,"picker","Agent selector chevron"))
        if e.label == "In context":
            elements.append(Element(e.x-20,e.y+3,12,12,"selection","Included result check mark"))
    elements.insert(0, Element(201,220,1454,753,"layout","Role and source cards alongside the agent conversation"))
    return elements


def region(e, copied):
    if e.y < 43:
        return "Host chrome"
    if e.x < 177:
        return "Navigation" if e.y < 796 else "Active project"
    if e.y < 215:
        return "Header"
    if e.y > 975:
        return "Footer"
    if e.x < (1001 if copied else 1077):
        return "Current source" if e.y >= (829 if copied else 802) else "Role card"
    if e.y >= (752 if copied else 739):
        return "Composer" if e.y < (940 if copied else 949) else "Agent status"
    return "Agent panel"


def cell(status, ref):
    return f"[{status}][{ref}]"


def assessment(area, e, page):
    value = e.label.casefold()
    web, editor = {"Current source": ("ae","ev"), "Composer": ("ac","vs"),
                   "Agent panel": ("ac","vs"), "Agent status": ("trail","vs"),
                   "Role card": ("ae","ev")}.get(area, ("app","vs"))
    if area == "Host chrome":
        return (cell("not applicable (browser or editor chrome)", "ar"),
                cell("not applicable (browser or editor chrome)", "ex"))
    if "design mock" in value or "local  /  jr" in value:
        return (cell("not applicable (illustrative signature)", web),
                cell("not applicable (illustrative signature)", editor))
    if "allow sub-agents" in value or (e.kind == "checkbox" and "unchecked" in value and area == "Composer"):
        return cell("intentionally changed by decision 26", "dm"), cell("partial", "vp")
    if value in ("writable", "read-only", "writes to", "edits go to") or "read-only in this conversation" in value:
        return cell("partial", "ac"), cell("partial", "vs")
    if "4,000 bytes" in value:
        return cell("intentionally changed by decision 5", "dm"), cell("intentionally changed by decision 5", "dm")
    if e.kind in ("surface","border","rule","icon","brand","lock","pencil","dot","layout","selection","picker") or area == "Footer":
        return cell("missing", web), cell("missing", editor)
    if area == "Role card":
        if "search" in page["file"] or page["file"][:2] in ("05","09","12"):
            web, editor = "aw", "ev"
            status = "partial"
        elif page["file"].startswith("06"):
            return cell("partial" if "exact" not in value else "missing", "ac"), cell("partial", "vs")
        else:
            status = "missing"
    elif area == "Navigation":
        status = "partial" if value in {"search","evidence desk","run activity","change reports","indexes",
                                         "agents","service","jobs and logs","conversation","local records",
                                         "workspaces","local model","workbench help"} else "missing"
    elif area == "Current source":
        status = "partial" if "brief" not in value else "missing"
    elif area == "Header":
        status = "partial" if any(k in value for k in ("workspace","search code","manuscript exports","payout csv")) else "missing"
    elif area == "Active project":
        status = "partial"
    elif area in ("Agent panel", "Composer", "Agent status"):
        status = "partial"
        if "curate messages" in value or "propose options" in value or "screen skill" in value:
            status = "missing"
    else:
        status = "missing"
    return cell(status, web), cell(status, editor)


def table():
    sections = []
    counts = [Counter(), Counter()]
    pages = json.loads((DESIGN / "review-flow/screens.json").read_text(encoding="utf-8"))
    for page in pages:
        name = page["file"]
        sections.extend(["", f"### {name.replace('-', ' ', 1)}", "",
                         f"[Accepted screen](design/images2/{name}.png)", "",
                         "| Region · element | Mock label, state or dimensions | Workbench web | Workbench VS Code |",
                         "| --- | --- | --- | --- |"])
        for e in extract(page):
            area = region(e, "copy" in page)
            cells = assessment(area,e,page)
            for count, result in zip(counts,cells):
                count[result.split(']')[0].lstrip('[').split(' (')[0]] += 1
            label = e.label.replace("|",r"\|").replace("\n"," ").replace("<","&lt;").replace(">","&gt;")
            sections.append(f"| {area} · {e.kind} ({e.x}, {e.y}) | {label} | {cells[0]} | {cells[1]} |")
    summary = ["", "| Surface | Implemented | Partial | Missing | Changed by decision | Not applicable | Elements |",
               "| --- | ---: | ---: | ---: | ---: | ---: | ---: |"]
    for host, count in zip(("Workbench web","Workbench VS Code"), counts):
        summary.append(f"| {host} | " + " | ".join(str(num) for num in (
            count["implemented"],count["partial"],count["missing"],
            sum(v for k,v in count.items() if k.startswith("intentionally")),count["not applicable"],sum(count.values()))) + " |")
    return "\n".join(summary)+"\n", "\n".join(sections)+"\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    inventory = ROOT / "docs/campaigns/workbench-v2/ui-review-inventory.md"
    marker = "<!-- images2 element counts and tables -->\n"
    text = inventory.read_text(encoding="utf-8")
    before, found, existing = text.partition(marker)
    if not found:
        raise SystemExit("Missing inventory marker")
    summary, details = table()
    generated_file = inventory.with_name("ui-review-images2.md")
    references = "\n".join(line for line in before.splitlines() if line.startswith("[") and "]: " in line)
    generated = ("<!-- Generated by scripts/ui-review/images2_inventory.py. -->\n"
                 "# Accepted Workbench screens by element\n\n"
                 "Each table describes the dated baseline in the [UI review inventory](ui-review-inventory.md). "
                 "Visual acceptance requires review of the paired captures.\n" + details + "\n" + references + "\n")
    link = "[Per-image element tables](ui-review-images2.md)\n"
    _, found_link, later_sections = existing.partition(link)
    if existing.strip() and not found_link:
        raise SystemExit("Missing end of generated inventory summary")
    overview = before + marker + summary + "\n" + link + later_sections
    outputs = [(inventory, overview), (generated_file, generated)]
    for path, content in outputs:
        if args.check:
            if not path.exists() or path.read_text(encoding="utf-8") != content:
                raise SystemExit(f"Regenerate {path.name} from the accepted frames")
        else:
            path.write_text(content, encoding="utf-8", newline="\n")

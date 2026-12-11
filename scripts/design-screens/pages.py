# SPDX-License-Identifier: Apache-2.0
"""Repository-relative HTML and Markdown for the 1.9 gallery."""
from collections import Counter
from html import escape
from posixpath import relpath

SURFACES = {"Admin": "Browser Admin", "Help": "Help", "Workbench": "Workbench",
            "Host": "VS Code panels and console", "Management": "Management"}
FIXTURE = "fixture only, not reachable in 1.9"
CSS = """
:root{color-scheme:light dark;font:16px/1.5 system-ui,sans-serif;--bg:#f8f9fc;--fg:#17243a;--muted:#455670;--line:#c9d1de;--link:#46389d;--card:#fff}
@media(prefers-color-scheme:dark){:root{--bg:#101824;--fg:#edf1fa;--muted:#bcc6d8;--line:#425168;--link:#c2b2ff;--card:#192434}}
*{box-sizing:border-box}body{margin:auto;max-width:100rem;padding:1rem clamp(1rem,4vw,4rem) 4rem;background:var(--bg);color:var(--fg)}
a{color:var(--link);text-underline-offset:.15em}a:focus-visible,summary:focus-visible{outline:3px solid currentColor;outline-offset:3px}
nav{display:flex;gap:.5rem 1.3rem;flex-wrap:wrap;padding:.8rem 0;border-bottom:1px solid var(--line)}nav [aria-current]{font-weight:700}
h1,h2,h3{line-height:1.2}h1{font-size:clamp(1.9rem,4vw,3rem);margin-bottom:.45em}h2{font-size:1.5rem}
p{max-width:80ch}small,.note{color:var(--muted)}ul.catalog{display:grid;grid-template-columns:repeat(auto-fit,minmax(15rem,1fr));padding:0;gap:.8rem;list-style:none}
.catalog li,article{border:1px solid var(--line);border-radius:.5rem;background:var(--card);padding:1rem}
.catalog a{font-weight:650}.catalog small{display:block}article{margin:1.3rem 0;scroll-margin:1rem}article h2{margin:.1rem 0 .4rem}
.shots{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:1rem}figure{margin:0}img{display:block;width:100%;height:auto;border:1px solid var(--line);background:var(--bg)}
figcaption{display:flex;gap:.5rem 1rem;flex-wrap:wrap;margin:.35rem 0}.jump{columns:3 18rem}.jump li{break-inside:avoid}summary{cursor:pointer;font-weight:650}
table{border-collapse:collapse}th,td{padding:.4rem .7rem;text-align:left;border-bottom:1px solid var(--line);vertical-align:top}
@media(max-width:52rem){.shots{grid-template-columns:1fr}.jump{columns:1}}
"""


def link(path, label):
    return f'<a href="{escape(path, quote=True)}">{escape(label)}</a>'


def document(title, body, current="", nested=False):
    prefix = "../" if nested else ""
    tabs = [("index.html", "All screens"), *((s.lower() + "/index.html", label) for s, label in SURFACES.items()),
            ("significant-changes.html", "Significant changes")]
    nav = " ".join(f'<a href="{prefix}{url}"' + (' aria-current="page"' if label == current else "") +
                   f'>{escape(label)}</a>' for url, label in tabs)
    return (f'<!doctype html>\n<html lang="en"><head><meta charset="utf-8"><meta name="viewport" '
            f'content="width=device-width, initial-scale=1"><title>{escape(title)} · AIRK 1.9</title>'
            f'<style>{CSS}</style></head><body><nav aria-label="Gallery">{nav}</nav><main>'
            f'<h1>{escape(title)}</h1>{body}</main></body></html>\n')


def anchor(row):
    return "screen-" + row.number.lower()


def variants(row):
    return [(label, f"{row.folder}/{v}.png") for label, v in zip(
        ("Dark · 80 columns", "Light · 80 columns", "Dark · 120 columns", "Light · 120 columns")
        if row.number.startswith("C") else ("Dark panel", "Light panel", "Dark wide", "Light wide"), row.variants)]


def surface_page(section, rows, changes):
    title = SURFACES[section]
    choices, cards = [], []
    for r in rows:
        key, heading = anchor(r), f"{r.number} · {r.title}"
        choices.append("<li>" + link("#" + key, heading + " · " + r.state) + "</li>")
        links = [(label, relpath(path, section.lower())) for label, path in variants(r)]
        figures = []
        for i in (0, 1):
            label, path = links[i]
            alt = escape(f"{r.host}, {r.title}, {r.state}, {label}", quote=True)
            large_label, large_path = links[i + 2]
            figures.append(f'<figure><a href="{path}"><img loading="lazy" decoding="async" src="{path}" alt="{alt}"></a>'
                           f'<figcaption>{link(path,label)} {link(large_path,large_label)}</figcaption></figure>')
        notes = []
        if r.fixture:
            notes.append(link("../../../roadmap/cleanup.md", FIXTURE))
        if r.key in changes:
            notes.append(link("../significant-changes.html#change-" + r.section.lower() + "-" + r.number.lower(),
                              "Significant layout change approved by the owner"))
        status = '<p class="note">' + " · ".join(notes) + '</p>' if notes else ""
        cards.append(f'<article id="{key}"><h2>{escape(heading)}</h2><p>{escape(r.state)} · {escape(r.host)}</p>'
                     + status + '<div class="shots">' + "".join(figures) + '</div></article>')
    return document(title, f'<p>{len(rows)} states. Select a screenshot for the full-size image.</p>'
                    + '<details><summary>Jump to a screen</summary><ul class="jump">' + "".join(choices)
                    + '</ul></details>' + "".join(cards), title, True)


def pages(rows, changes, evidence):
    count = Counter(r.section for r in rows.values())
    result = {}
    cards = []
    source_total = sum(e["original_bytes"] for e in evidence.values())
    accepted_total = sum(e["accepted_bytes"] for e in evidence.values())
    final_total = sum(e["output_bytes"] for e in evidence.values())
    modified = [key for key, e in evidence.items() if e["action"] != "retained"]
    redacted = [key for key in modified if evidence[key]["action"] == "redacted"]
    for section, label in SURFACES.items():
        url = section.lower() + "/index.html"
        result[url] = surface_page(section, [r for r in rows.values() if r.section == section], changes)
        cards.append("<li>" + link(url, label) + f"<small>{count[section]} states · {count[section]*4} images</small></li>")
    result["index.html"] = document("AIRK 1.9 screen gallery",
        f"<p>{len(rows)} numbered states across five surfaces, in Dark and Light at two sizes.</p>"
        + '<ul class="catalog">' + "".join(cards) + '</ul><h2>Review records</h2><ul>'
        + "<li>" + link("screens.md", "Master screen list") + "</li><li>"
        + link("significant-changes.html", f"{len(changes)} significant layout changes approved by the owner")
        + "</li><li>" + link("privacy-review.md", "Image privacy review") + "</li><li>"
        + link("README.md", "Provenance and regeneration") + "</li></ul>", "All screens")
    changes_md = ["# Significant layout changes", "", f"The owner approved all {len(changes)} changes on 11 December 2026.", "",
                  "| Surface and screen number | Change | Captures |", "| --- | --- | --- |"]
    change_html = []
    for key, description in changes.items():
        r = rows[key]
        url = r.section.lower() + "/index.html#" + anchor(r)
        name = f"{r.section} {r.number}"
        changes_md.append(f"| {name} | {description} | [See captures]({url}) |")
        change_html.append(f'<tr id="change-{r.section.lower()}-{r.number.lower()}"><th>{link(url,name)}</th>'
                           f'<td>{escape(description)}</td></tr>')
    result["significant-changes.md"] = "\n".join(changes_md) + "\n"
    result["significant-changes.html"] = document("Significant layout changes",
        f"<p>All {len(changes)} changes were approved by the owner on 11 December 2026. Screen numbers link to the four captures.</p>"
        + "<table><thead><tr><th>Screen</th><th>Change</th></tr></thead><tbody>" + "".join(change_html) +
        "</tbody></table>", "Significant changes")
    master = ["# AIRK 1.9 master screen list", "", "Numbers are stable within each surface. [Browse the gallery](index.html)."]
    for section in SURFACES:
        master.extend(["", f"## {section}", "", "| Number | Surface | Screen | State | Approval or reachability | Dark panel or 80 columns | Light panel or 80 columns | Dark wide or 120 columns | Light wide or 120 columns |",
                       "| --- | --- | --- | --- | --- | --- | --- | --- | --- |"])
        for r in rows.values():
            if r.section == section:
                master.append("| " + " | ".join([r.number, r.host, r.title, r.state, FIXTURE if r.fixture else "approved by the owner"] +
                    [f"[{label}]({path})" for label, path in variants(r)]) + " |")
    master.extend(["", "## Significant layout changes", "", *changes_md[4:], "", "## Review status", "",
                   "Every surface and all 70 significant layout changes are approved by the owner. "
                   "Browser Admin 22–80 and 86 are fixture only, not reachable in 1.9. See [the cleanup roadmap](../../roadmap/cleanup.md)."])
    result["screens.md"] = "\n".join(master) + "\n"
    audit = ["# Image privacy review", "", "Each entry links the exact published variant and records the review decision. "
             "Ordinary workspace controls, fictional paths, token usage measurements and repeated test digests can trigger the text search. "
             "The capture revision identifies the source of each replacement.", "",
             "| Surface and state | Variant | Review trigger | Disposition | Replacement provenance |", "| --- | --- | --- | --- | --- |"]
    for r in rows.values():
        for (label, path), variant in zip(variants(r), r.variants):
            e = evidence[f"{r.key}/{variant}"]
            if e["flags"] or e["action"] != "retained":
                audit.append(f"| {r.section} {r.number} | [{label}]({path}) | {', '.join(e['flags']) or 'Companion capture'} | {e['reason']} | {e['replacement_source'] or '—'} |")
    result["privacy-review.md"] = "\n".join(audit) + "\n"
    result["README.md"] = f"""# AIRK 1.9 screen gallery

[Open the gallery](index.html) or [browse the master list](screens.md). In a local checkout, open `index.html` directly. Each surface page links to every numbered state and its four PNGs. In GitHub's repository viewer, use the Markdown list to open images. The HTML pages also work on GitHub Pages.

| Surface | States |
| --- | ---: |
""" + "\n".join(f"| [{label}]({s.lower()}/index.html) | {count[s]} |" for s, label in SURFACES.items()) + f"""

## Review status and provenance

- **Approved by the owner** covers all five surfaces and the [70 significant layout changes](significant-changes.md), approved on 11 December 2026. Numbers match the design review correspondence.
- **Fixture only, not reachable in 1.9** covers the 60 Browser Admin bridge states numbered 22–80 and 86. Their fixtures mount a component outside the released browser entry. The released Investigate routes open the scoped project Workbench. See [the cleanup roadmap](../../roadmap/cleanup.md).
- Graphical pages show full product layouts in Dark and Light. Panel and wide usually refer to 1280 × 800 and 1520 × 1000. Native VS Code controls were captured in private editor windows. Terminal frames show the real console at 80 and 120 columns. Host chrome and terminal metrics can affect pixel dimensions.
- The captures include scoped fictional service responses and selected private-service journeys. A screenshot records one visible state. The [source audit](../../campaigns/workbench-v2/ui-redesign-final-audit.md) records the released routes and findings. The design lead reviewed captures, the owner approved the design, and technical corrections retained their screen numbers.

## Privacy and image sizes

All 1,612 original PNGs went through local English OCR at native and double size. The review checked for account and machine names, home and build paths, email addresses and credential-shaped text. Native path fields received separate visual inspection. {len(modified) - len(redacted)} frames were recaptured with fictional locations. {len(redacted)} frames required a redaction bar. Replacement pixels were checked before publication. [The review by image](privacy-review.md) lists keyword matches, companion replacements and their dispositions.

The original captures total **{source_total:,} bytes**. The selected publication inputs total **{accepted_total:,} bytes**. The losslessly optimized PNGs total **{final_total:,} bytes**. Compression preserves each selected image's decoded samples and rendering chunks. The generator removes incidental text metadata.

## Regeneration

The [generator and instructions](../../../scripts/design-screens/README.md) describe the master list, reviewed input fingerprints and replacement mapping. To rebuild from a checkout with Python 3, run `python -B scripts/design-screens/gallery.py build docs/design/screens/screens.md` from the repository root. The pages use relative links, system fonts and inline CSS.
"""
    return result

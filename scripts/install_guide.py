# SPDX-License-Identifier: Apache-2.0
"""Render the one installation guide for every package that ships it."""
import html
from pathlib import Path
import re
import textwrap

ROOT = Path(__file__).resolve().parent.parent
SOURCES = ("installers/guide/installation.md", "installers/guide/upgrades.md")
WIDTH = 78


def paths():
    return tuple(ROOT / name for name in SOURCES)


def blocks(version):
    """Parse the guide's small markup into (kind, text) rows; refuse anything else."""
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Invalid guide version")
    rows, code = [], None
    for path in paths():
        for line in path.read_text(encoding="utf-8").replace("@VERSION@", version).splitlines():
            if line == "```":
                if code is None:
                    code = []
                else:
                    rows.append(("code", "\n".join(code)))
                    code = None
            elif code is not None:
                code.append(line)
            elif match := re.fullmatch(r"(#{1,2}) (.+)", line):
                rows.append((f"h{len(match[1])}", match[2]))
            elif match := re.fullmatch(r"- (.+)", line):
                rows.append(("bullet", match[1]))
            elif match := re.fullmatch(r"([0-9]+\. )(.+)", line):
                rows.append(("step", match[1] + match[2]))
            elif line:
                rows.append(("text", line))
        if code is not None:
            raise ValueError("Unclosed command in " + path.name)
    # The Windows installer shows this text as it is, so it stays ASCII.
    if any(not text.isascii() or "@" in text or "`" in text or kind != "code" and re.search(r"[*_\[\]]{2}|\]\(", text) for kind, text in rows):
        raise ValueError("Unsupported guide markup")
    return rows


def markdown(version):
    """The sources joined unchanged, for readers that show Markdown."""
    blocks(version)
    return "\n".join(path.read_text(encoding="utf-8").replace("@VERSION@", version) for path in paths())


def plain(version):
    lines, previous = [], None
    for kind, text in blocks(version):
        if previous is not None and not (kind == previous and kind in ("bullet", "step")):
            lines.append("")
        if kind in ("h1", "h2"):
            lines += [text, ("=" if kind == "h1" else "-") * len(text)]
        elif kind == "code":
            lines += ["  " + line for line in text.splitlines()]
        else:
            marker = {"bullet": "- ", "step": ""}.get(kind, "")
            indent = {"bullet": "  ", "step": "   "}.get(kind, "")
            lines += textwrap.wrap(marker + text, WIDTH, subsequent_indent=indent,
                                   break_long_words=False, break_on_hyphens=False)
        previous = kind
    return "\n".join(lines) + "\n"


def body_html(version):
    parts, listing = [], None
    for kind, text in [*blocks(version), (None, "")]:
        wanted = {"bullet": "ul", "step": "ol"}.get(kind)
        if listing and listing != wanted:
            parts.append(f"</{listing}>")
        if wanted and listing != wanted:
            parts.append(f"<{wanted}>")
        listing = wanted
        if wanted:
            parts.append("<li>" + html.escape(re.sub(r"^[0-9]+\. ", "", text) if kind == "step" else text) + "</li>")
        elif kind == "code":
            parts.append("<pre>" + html.escape(text) + "</pre>")
        elif kind:
            tag = "p" if kind == "text" else kind
            parts.append(f"<{tag}>{html.escape(text)}</{tag}>")
    return "\n".join(parts)


def page(version, title):
    """A self-contained offline page: no script, no remote reference."""
    return ('<!doctype html>\n<html lang="en">\n<meta charset="utf-8">\n'
            '<meta name="viewport" content="width=device-width">\n'
            f"<title>{html.escape(title)}</title>\n"
            "<style>body{font:16px/1.5 system-ui,sans-serif;max-width:46rem;margin:2rem auto;padding:0 1rem}"
            "pre{white-space:pre-wrap;padding:.5rem;border:1px solid}</style>\n"
            f"<main>\n{body_html(version)}\n</main>\n</html>\n")

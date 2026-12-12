# SPDX-License-Identifier: Apache-2.0
"""Reject the retired version suffix in public labels and product text."""

import argparse
from functools import cache
from pathlib import Path
import re
import runpy
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
PRODUCT_PATHS = (
    "packages/vscode/package.json",
    "packages/vscode/src",
    "packages/admin/src",
    "packages/ui/src",
    "packages/ui/generated",
    "crates/airk-cli/admin-assets",
    "crates/airk-mcp/src/help",
    "crates/airkctl/src/cli",
    "crates/airk-cli/src",
    "docs/product",
    "docs/cli-reference.md",
    "README.md",
    "site",
)
SUFFIX = "(v2)"
SCRIPT_EXTENSIONS = {".js", ".cjs", ".mjs", ".jsx", ".ts", ".tsx"}
TEXT_EXTENSIONS = {".css", ".html", ".json", ".md", ".svg", ".txt"}
DOUBLE = r'"(?:\\[\s\S]|[^"\\])*"'
SINGLE = r"'(?:\\[\s\S]|[^'\\])*'"
TEMPLATE = r"\x60(?:\\[\s\S]|[^\x60\\])*\x60"
JS_STRING = re.compile("|".join((DOUBLE, SINGLE, TEMPLATE)))
RUST_STRING = re.compile(r'\b[bc]?r(?P<hash>#{0,255})"[\s\S]*?"(?P=hash)|' + DOUBLE)
RUST_CONCAT = re.compile(r'\bconcat!\s*\(\s*((?:' + DOUBLE + r'\s*,\s*)*' + DOUBLE + r')\s*,?\s*\)')
TEST_ATTRIBUTE = re.compile(r"#\[\s*(?:cfg\(\s*test\s*\)|test)\s*\]")
HTML_COMMENT = re.compile(r"<!--[\s\S]*?(?:-->|$)")
TEST_DIRECTORIES = {"test", "tests", "__tests__", "__snapshots__"}
TEST_FILE = re.compile(r"(?:^tests?$|^test_|[._-](?:test|tests|spec)$)", re.IGNORECASE)
HTML_CODE = re.compile(r"<(script|style)\b[^>]*>([\s\S]*?)</\1\s*>", re.IGNORECASE)


def erase(text):
    return re.sub(r"[^\n]", " ", text)


def product_files(root):
    listed = subprocess.check_output(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--", *PRODUCT_PATHS],
        cwd=root,
    ).decode("utf-8")
    for filename in sorted(set(listed.rstrip("\0").split("\0")) - {""}):
        path = Path(filename)
        if path.suffix.lower() not in SCRIPT_EXTENSIONS | TEXT_EXTENSIONS | {".rs"}:
            continue
        if TEST_DIRECTORIES.intersection(path.parts[:-1]):
            continue
        if path.suffix.lower() in SCRIPT_EXTENSIONS | {".rs"} and TEST_FILE.search(path.stem):
            continue
        if (root / path).is_file():
            yield path


def without_comments(text, tokens, nested=False):
    scanner = re.compile(tokens.pattern + r"|(?P<comment>//[^\n]*|/\*)")
    pieces = []
    last = cursor = 0
    while match := scanner.search(text, cursor):
        cursor = match.end()
        if not match.group("comment"):
            continue
        if match.group() == "/*":
            depth = 1
            for marker in re.finditer(r"/\*|\*/", text[cursor:]):
                if marker.group() == "*/":
                    depth -= 1
                elif nested:
                    depth += 1
                if depth == 0:
                    cursor += marker.end()
                    break
            else:
                cursor = len(text)
        pieces.extend((text[last:match.start()], erase(text[match.start():cursor])))
        last = cursor
    return "".join((*pieces, text[last:]))


@cache
def rust_item_scanner():
    return runpy.run_path(str(ROOT / "scripts/check-self-spawn.py"))


def rust_production(text):
    # Use the repository's Rust item scanner for attribute and item boundaries.
    scanner = rust_item_scanner()
    syntax = scanner["strip"](text)
    if re.search(r"#!\[\s*cfg\(\s*test\s*\)\s*\]", syntax):
        return ""
    last = 0
    pieces = []
    for attribute in TEST_ATTRIBUTE.finditer(syntax):
        if attribute.start() < last:
            continue
        end = scanner["item_end"](syntax, attribute.end())
        pieces.extend((text[last:attribute.start()], erase(text[attribute.start():end])))
        last = end
    return "".join((*pieces, text[last:]))


def source_offsets(path, text):
    suffix = path.suffix.lower()
    if suffix == ".rs":
        text = without_comments(text, RUST_STRING, nested=True)
        if SUFFIX in text or "concat!" in text:
            text = rust_production(text)
        for token in RUST_STRING.finditer(text):
            if SUFFIX in token.group():
                yield token.start() + token.group().index(SUFFIX)
        for concat in RUST_CONCAT.finditer(text):
            strings = [token[1:-1] for token in re.findall(DOUBLE, concat.group(1))]
            if SUFFIX in "".join(strings) and all(SUFFIX not in part for part in strings):
                yield concat.start()
    elif suffix in SCRIPT_EXTENSIONS:
        text = without_comments(HTML_COMMENT.sub(lambda match: erase(match.group()), text), JS_STRING)
        start = previous_end = 0
        previous_tail = ""
        for token in JS_STRING.finditer(text):
            if not re.fullmatch(r"\s*\+\s*", text[previous_end:token.start()]):
                start, previous_tail = token.start(), ""
            value = token.group()[1:-1]
            if SUFFIX in value:
                yield token.start() + token.group().index(SUFFIX)
            elif SUFFIX in previous_tail + value:
                yield start
            previous_tail = (previous_tail + value)[-(len(SUFFIX) - 1):]
            previous_end = token.end()
        if suffix in {".jsx", ".tsx"}:
            for match in re.finditer(r">[^<>{}]*\(v2\)[^<>{}]*<", text):
                yield match.start() + match.group().index(SUFFIX)
    else:
        text = HTML_COMMENT.sub(lambda match: erase(match.group()), text)
        if suffix == ".css":
            text = without_comments(text, JS_STRING)
        if suffix == ".html":
            text = HTML_CODE.sub(
                lambda match: match.group()[:match.start(2) - match.start()]
                + without_comments(match.group(2), JS_STRING)
                + match.group()[match.end(2) - match.start():],
                text,
            )
        for match in re.finditer(re.escape(SUFFIX), text):
            yield match.start()


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    root = parser.parse_args(argv).root
    violations = False
    for path in product_files(root):
        text = (root / path).read_text(encoding="utf-8-sig")
        lines = {text.count("\n", 0, offset) + 1 for offset in source_offsets(path, text)}
        for line in sorted(lines):
            print(f"{path.as_posix()}:{line}: remove the retired {SUFFIX} label suffix", file=sys.stderr)
            violations = True
    return int(violations)


if __name__ == "__main__":
    sys.exit(main())

# SPDX-License-Identifier: Apache-2.0
"""Freeze synthetic and Apache-2.0 AIRK excerpts from the pre-migration Git tree."""
import argparse
import hashlib
import itertools
import json
from pathlib import Path
import subprocess

BASE = "239da52e9def5407b79b49013605315c5365441a"
CODE = ["crates/airk-retrieval/src/" + name for name in
        ("vector.rs", "intent.rs", "embedding_batch.rs", "vector_units.rs", "lib.rs")]
PROSE = ["docs/" + name for name in (
    "ai/overview.md", "ai/how-it-works.md", "product/indexing/semantic-index-optimization.md",
    "product/indexing/code-indexing-options.md", "product/interfaces/search-execution.md",
    "product/interfaces/read-interface-parity.md")]
UNICODE = [
    "東京駅の発車時刻は？", "mañana", "Schrödinger prüft die Länge.", "caf\u00e9", "cafe\u0301",
    "Crème brûlée à midi", "Καλημέρα κόσμε", "Поиск по заголовку", "آیا این نتیجه درست است؟",
    "שלום עולם", "फ़ाइल का नाम", "索引を再構築する", "서울에서 부산까지", "指標與查詢",
    "fólder/niño/über.rs", "let π = 3.14159;", "Δt ≤ 10 ms", "北 → 南",
    "résumé #42 – payé", "🌲 🧭 🌧️", "🧑🏽‍💻 opens the README", "👨‍👩‍👧‍👦",
    "a\u200bb", "a\u00a0b", "İstanbul / ı / i", "Straße ≠ Strasse?", "新しい API v2",
    "กรุณาค้นหาไฟล์", "đường dẫn", "தமிழ் ஆவணம்", "ñ", "🪶",
]
SHORT = ["x", "fn", "0", "?", "[]", "{}", "007", "::", "a_b", "x-y", "v1.2",
         "Yes.", "No.", "OK", "[CLS]", "[SEP]", "cargo fmt", "Read me.", "\tA\n", "  two  words  "]


def source(path):
    return subprocess.check_output(["git", "show", f"{BASE}:{path}"]).decode("utf-8").splitlines()


def sample(candidates, count):
    unique = {text: origin for text, origin in candidates}
    ordered = sorted(unique, key=lambda text: hashlib.sha256(text.encode()).digest())
    if len(ordered) < count:
        raise ValueError("insufficient distinct excerpts")
    return [(text, unique[text]) for text in ordered[:count]]


def inputs():
    code = []
    for filename in CODE:
        lines = source(filename)
        for i in range(0, len(lines) - 3, 4):
            snippet = "\n".join(lines[i:i + 4]).strip()
            if 45 <= len(snippet) <= 450 and any(ch.isalpha() for ch in snippet):
                code.append((snippet, f"{filename}#L{i + 1}-L{i + 4}"))
    prose = []
    for filename in PROSE:
        for i, line in enumerate(source(filename), 1):
            if len(line) >= 75 and line[0].isalpha():
                prose.append((line, f"{filename}#L{i}"))
    blocks = sample(code, 100)
    rows = []

    def add(kind, text, origin):
        rows.append({"id": f"m{len(rows) + 1:03}", "kind": kind, "text": text, "source": origin})

    for text, origin in blocks[:50]:
        add("code", text, origin)
    for text, origin in sample(prose, 48):
        add("prose", text, origin)
    prompts = ["What does this do?", "Find the surrounding definition.",
               "Explain this excerpt.", "Which values does this use?"]
    for i, (text, origin) in enumerate(blocks[50:]):
        add("mixed", prompts[i % len(prompts)] + "\n\n" + text, origin)
    for text in SHORT:
        add("short", text, "original fixture")
    for text in UNICODE:
        add("unicode", text, "original fixture")
    # Single-token words straddle each padding width and the 254-content-token cap.
    for n in (29, 30, 31, 61, 62, 63, 125, 126, 127, 253, 254, 255, 256, 511, 800):
        words = itertools.cycle(["read", "the", "next", "line", "and", "record", "its", "date"])
        add("width", " ".join(itertools.islice(words, n)), f"original, {n} words")
    for n in (16382, 16383, 16384):
        add("byte-boundary", " " * n + "éA", f"original, U+00E9 at byte offset {n}")
    # A nonblank prefix survives the UTF-8 byte cap in every vector-bearing case.
    for row in rows[-3:]:
        row["text"] = "x" + row["text"][1:]
    if len({row["text"] for row in rows}) != len(rows):
        raise ValueError("duplicate input text")
    return rows


def gte():
    groups = []
    panel = source("scripts/workbench-scoring/gte-panel.tsv")
    for line in (line for line in panel if line and not line.startswith("#")):
        query, doc, label, passage = line.split("\t", 3)
        if not groups or len(groups[-1]["passages"]) == 3:
            groups.append({"query": query, "passages": [], "sources": [], "labels": []})
        group = groups[-1]
        if group["query"] != query:
            raise ValueError("query changed within panel group")
        group["passages"].append(passage.replace("\\n", "\n"))
        group["sources"].append(doc)
        group["labels"].append(int(label))
    if len(groups) != 10 or any(len(g["passages"]) != 3 for g in groups):
        raise ValueError("unexpected panel shape")
    return groups


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    for name, rows in (("minilm-inputs.json", inputs()), ("gte-inputs.json", gte())):
        with (args.output / name).open("x", encoding="utf-8", newline="\n") as stream:
            json.dump(rows, stream, ensure_ascii=False, indent=2)
            stream.write("\n")
        print(name, len(rows))

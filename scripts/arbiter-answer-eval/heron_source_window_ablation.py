# SPDX-License-Identifier: Apache-2.0
"""Contrast frozen ServiceWire passages with source context inside the same test method."""
import argparse
import ctypes as ct
import hashlib
import json
from pathlib import Path


class Node(ct.Structure):
    _fields_ = [("context", ct.c_uint32 * 4), ("id", ct.c_void_p), ("tree", ct.c_void_p)]


def digest(data):
    return hashlib.sha256(data).hexdigest()


def scan(dll, source):
    def fn(name, result, *args):
        f = getattr(dll, name)
        f.restype, f.argtypes = result, list(args)
        return f

    p, u, t, b = ct.c_void_p, ct.c_uint32, ct.c_char_p, ct.c_bool
    parser = fn("ts_parser_new", p)()
    tree = None
    try:
        if not fn("ts_parser_set_language", b, p, p)(parser, fn("tree_sitter_c_sharp", p)()):
            raise ValueError("grammar ABI mismatch")
        tree = fn("ts_parser_parse_string", p, p, p, t, u)(parser, None, source, len(source))
        if not tree:
            raise ValueError("no syntax tree")
        root = fn("ts_tree_root_node", Node, p)(tree)
        kind = fn("ts_node_type", t, Node)
        count = fn("ts_node_child_count", u, Node)
        child = fn("ts_node_child", Node, Node, u)
        field = fn("ts_node_child_by_field_name", Node, Node, t, u)
        start, end = (fn("ts_node_" + x + "_byte", u, Node) for x in ("start", "end"))
        bad, missing = (fn("ts_node_" + n, b, Node) for n in ("has_error", "is_missing"))
        stack, methods, errors = [root], [], []
        while stack:
            n = stack.pop()
            typ = kind(n).decode()
            if typ in ("method_declaration", "ERROR") or missing(n):
                lo, hi = (source.count(b"\n", 0, bound(n)) + 1 for bound in (start, end))
                if typ == "method_declaration":
                    name = field(n, b"name", 4)
                    methods.append(dict(name=source[start(name):end(name)].decode(), lo=lo, hi=hi, error=bad(n)))
                else:
                    errors.append(dict(kind=typ, missing=missing(n), lo=lo, hi=hi))
            stack.extend(child(n, i) for i in reversed(range(count(n))))
        return dict(root_error=bad(root), errors=errors, methods=methods)
    finally:
        if tree:
            fn("ts_tree_delete", None, p)(tree)
        fn("ts_parser_delete", None, p)(parser)


def context(lines, scope, witness, budget=1536):
    """Actual assertion lines first, then one preceding context line; render in original order."""
    choices = {}
    for i in range(scope["lo"], scope["hi"] + 1):
        if "Assert." in lines[i - 1] and not lines[i - 1].lstrip().startswith(("//", "/*")):
            choices[i] = 0
            if i > scope["lo"]:
                choices.setdefault(i - 1, 1)
    selected, size = [], 0
    for i, _ in sorted(choices.items(), key=lambda item: (item[1], item[0])):
        line = lines[i - 1].strip()
        if i == witness or not line or line in ("{", "}"):
            continue
        needed = len(line.encode()) + 1
        if size + needed <= budget:
            selected.append(i)
            size += needed
    return sorted(selected)


def write_new(path, value):
    with path.open("x", encoding="utf-8", newline="\n") as dest:
        json.dump(value, dest, indent=2, ensure_ascii=False, allow_nan=False)
        dest.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("frozen", "tree", "parser", "output", "evidence"):
        parser.add_argument("--" + arg, type=Path, required=True)
    args = parser.parse_args()
    data = json.loads(args.frozen.read_bytes())
    dll = ct.CDLL(str(args.parser.resolve(strict=True)))
    records, scans = [], {}
    roster = ("a17", "b42", "c08", "d63")
    data["cases"] = [c for c in data["cases"] if c["id"] in roster]
    if tuple(c["id"] for c in data["cases"]) != roster:
        raise ValueError("frozen four-case roster changed")
    for case in data["cases"]:
        for candidate in case["candidates"]:
            path = candidate["path"]
            file = (args.tree / path).resolve(strict=True)
            if not file.is_relative_to(args.tree.resolve(strict=True)):
                raise ValueError("candidate escapes tree")
            source = file.read_bytes()
            if digest(source) != candidate["source_sha256"] or digest(candidate["passage"].encode()) != candidate["passage_sha256"]:
                raise ValueError("source or original passage identity changed")
            if path not in scans:
                scans[path] = scan(dll, source)
            owners = [m for m in scans[path]["methods"] if m["name"] == candidate["test"] and
                      not m["error"] and m["lo"] <= candidate["line"] <= m["hi"]]
            if len(owners) != 1:
                raise ValueError("no unique error-free enclosing method for " + candidate["test"])
            lines = source.decode("utf-8-sig").splitlines()
            selected = context(lines, owners[0], candidate["line"])
            old = candidate["passage_sha256"]
            candidate["passage"] += "".join("\n" + lines[i - 1].strip() for i in selected)
            candidate["passage_sha256"] = digest(candidate["passage"].encode())
            records.append(dict(case=case["id"], id=candidate["id"], test=candidate["test"], path=path,
                                old_hash=old, new_hash=candidate["passage_sha256"], scope=owners[0], lines=selected))
    write_new(args.output, data)
    write_new(args.evidence, dict(inputs=digest(args.frozen.read_bytes()), dll=digest(args.parser.read_bytes()),
                                 output=digest(args.output.read_bytes()), trees=scans, cases=records))


if __name__ == "__main__":
    main()

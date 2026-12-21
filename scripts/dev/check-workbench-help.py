# SPDX-License-Identifier: Apache-2.0
"""Check that release Help covers every public command, MCP tool and browser page."""
import argparse
from collections import Counter
import importlib.util
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
FIXTURE = "fixtures/split/workbench_help/coverage.json"
MANIFEST = "packages/ui/generated/help-manifest.json"
NATIVE = "crates/airk-mcp/src/help/content.json"
COMMANDS = "crates/airk-mcp/src/help/cli_commands.json"
TOOLS = "fixtures/split/agents/agent_tools.json"
PAGES = "packages/contracts-gen/i3.routes.ts"


def read_json(root, relative):
    return json.loads((root / relative).read_text(encoding="utf-8"))


def browser_pages(root):
    pages = re.findall(r'^\s+"page": "([a-z]+)",$', (root / PAGES).read_text(encoding="utf-8"), re.MULTILINE)
    if not pages:
        raise ValueError(f"Cannot identify the browser pages in {PAGES}")
    return pages


def production_roster(root, native):
    """Read the shipped rosters directly, so a new entry point also needs a guide."""
    parser = read_json(root, COMMANDS)
    if native["cliCommands"] != parser:
        raise ValueError("Native Help command reference differs from the emitted client parser")
    return {
        "browser_page": browser_pages(root),
        "cli_command": [path for path in parser if path],
        "mcp_tool": [tool["name"] for tool in read_json(root, TOOLS)["tools"]],
    }


def names_entry_point(row, text):
    """A guide that does not name the entry point does not tell a person how to reach it."""
    if row["kind"] == "cli_command":
        return re.search(rf"\bairk {re.escape(row['id'])}(?![\w-])", text) is not None
    if row["kind"] == "mcp_tool":
        return f"`{row['id']}`" in text
    # The name of a page is its label in the browser.
    return f"**{row['name']}**" in text


def site_renderer(root):
    spec = importlib.util.spec_from_file_location("airk_workbench_help_site", root / "scripts/help-site.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def compare_coverage(expected, production, manifest, native, anchors, gaps=()):
    """Return failures. A gap is a shipped entry point that no guide describes correctly."""
    errors = []
    keys = [(row["kind"], row["id"]) for row in (*expected, *gaps)]
    for key, count in Counter(keys).items():
        if count != 1:
            errors.append(f"Duplicate expectation {key[0]}: {key[1]}")
    shipped = [(kind, identity) for kind, identities in production.items() for identity in identities]
    for key, count in Counter(shipped).items():
        if count != 1:
            errors.append(f"Duplicate registration {key[0]}: {key[1]}")
    for kind, identity in sorted(set(shipped) - set(keys)):
        errors.append(f"Uncovered shipped {kind}: {identity}")
    for kind, identity in sorted(set(keys) - set(shipped)):
        errors.append(f"Expected registration is missing: {kind}: {identity}")

    published = {topic["id"]: topic for topic in manifest["topics"]}
    canonical = {topic["id"]: topic for topic in native["topics"]}
    for row in expected:
        topic_id, label = row.get("topic"), f"{row['kind']}: {row['id']}"
        article, topic = published.get(topic_id), canonical.get(topic_id)
        if (article is None or topic is None or row.get("section") not in anchors.get(topic_id, ())
                or article["body"] != f"# {topic['title']}\n\n{topic['text']}"):
            errors.append(f"Missing or inconsistent Help mapping: {label}")
        elif not names_entry_point(row, topic["text"]):
            errors.append(f"The guide {topic_id} does not name {label}")
    for row in gaps:
        if not row.get("owner") or not row.get("reason") or row.get("topic") not in canonical:
            errors.append(f"Help gap lacks owner, reason or an existing topic: {row['kind']}: {row['id']}")
    return errors


def run_check(root, require_complete=False):
    fixture = read_json(root, FIXTURE)
    native = read_json(root, NATIVE)
    renderer = site_renderer(root)
    manifest = renderer.manifest_bytes((root / MANIFEST).read_bytes(), native["version"])
    if manifest.get("native") != native:
        raise ValueError("Shipping Help differs from the complete native Help projection")
    anchors = renderer.Markdown(manifest["topics"]).anchors
    errors = compare_coverage(fixture["expected"], production_roster(root, native),
                              manifest, native, anchors, fixture["gaps"])
    for row in fixture["gaps"]:
        print(f"GAP {row['kind']}: {row['id']} in {row['topic']} ({row['owner']}) {row['reason']}")
    print(f"Help checked {len(fixture['expected'])} mappings, {len(fixture['gaps'])} Help gaps, {len(errors)} errors")
    for error in errors:
        print(error, file=sys.stderr)
    return int(bool(errors or (require_complete and fixture["gaps"])))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", required=True)
    parser.add_argument("--require-complete", action="store_true", help="Fail while a tracked gap remains")
    args = parser.parse_args()
    try:
        return run_check(ROOT, args.require_complete)
    except (KeyError, OSError, ValueError) as error:
        print(f"Help check failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())

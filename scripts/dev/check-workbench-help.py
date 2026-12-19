# SPDX-License-Identifier: Apache-2.0
"""Check the reviewed Workbench Help roster against committed entry points and release Help."""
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
I3_SCHEMA = "packages/contracts-gen/i3.schema.json"
# Every file that draws a control of the browser Workbench. A file that moves or loses its marks fails the check.
BROWSER_CONTROLS = (
    "packages/admin/src/BrowserProjectPage.tsx", "packages/admin/src/BrowserWorkbench.tsx",
    "packages/admin/src/BrowserSearch.tsx", "packages/ui/src/workbench/contextPage.ts",
    "packages/vscode/src/editorWebview/evidencePage.ts",
    "packages/admin/src/RecordsPage.tsx",
    "packages/ui/src/workbench/searchPage.ts", "packages/ui/src/workbench/conversation.ts",
)
# A control names itself in markup or in an element's properties. The conversation also takes
# the name as the `help` option of a button, and a labelled menu as its second argument.
CONTROL_MARK = r"""(?:data-help-action['"]?[=:] ?|\bhelp: |\b(?:field|menu)\('[^']+', )['"]([a-z-]+)['"]"""


def read_json(root, relative):
    return json.loads((root / relative).read_text(encoding="utf-8"))


def source_matches(root, relative, pattern):
    text = (root / relative).read_text(encoding="utf-8")
    matches = re.findall(pattern, text, flags=re.MULTILINE)
    if not matches:
        raise ValueError(f"Cannot identify Workbench registrations in {relative}")
    return matches


def rust_variants(root, relative, name):
    pattern = rf"^pub(?:\([^\n]+\))? enum {name} \{{\n([\s\S]*?)^\}}"
    body, = source_matches(root, relative, pattern)
    variants = re.findall(r"^    ([A-Z][A-Za-z0-9]+)[ ,({]", body, flags=re.MULTILINE)
    if not variants:
        raise ValueError(f"No variants for {name} in {relative}")
    return [re.sub(r"(?<!^)(?=[A-Z])", "_", variant).lower() for variant in variants]


def admitted_browser_views(root):
    routes = read_json(root, I3_SCHEMA).get("workbench_routes")
    if not isinstance(routes, list) or not routes:
        raise ValueError(f"{I3_SCHEMA} requires a nonempty workbench_routes roster")
    views = [route["view"] for route in routes if route["area"] == "workbench"]
    if not views:
        raise ValueError(f"{I3_SCHEMA} has no admitted Workbench views")
    if len(set(views)) != len(views):
        raise ValueError(f"{I3_SCHEMA} has duplicate admitted Workbench views")
    return set(views)


def browser_route_errors(admitted, bound, pending, aliases=()):
    bound = set(bound)
    alias_pairs = [alias.split("/", 1) for alias in aliases]
    alias_sources = {source for source, _ in alias_pairs}
    pending_screens = [row for row in pending if row["kind"] == "browser_screen"]
    pending = {row["id"] for row in pending_screens}
    return [
        *(f"Bound browser screen is not natively admitted: {view}" for view in sorted(bound - admitted)),
        *(f"Admitted Workbench view needs a browser screen or pending row: {view}"
          for view in sorted(admitted - bound - pending - alias_sources)),
        *(f"Browser alias is not natively admitted: {source}" for source in sorted(alias_sources - admitted)),
        *(f"Browser alias is also a screen or pending: {source}" for source in sorted(alias_sources & (bound | pending))),
        *(f"Browser alias has no bound destination: {source}/{target}"
          for source, target in sorted(alias_pairs) if target not in bound),
        *(f"Duplicate browser alias: {source}"
          for source, count in sorted(Counter(source for source, _ in alias_pairs).items()) if count > 1),
        *(f"Pending browser screen is already bound: {view}" for view in sorted(pending & bound)),
        *(f"Pending browser screen is not natively admitted: {view}" for view in sorted(pending - admitted)),
        *(f"Pending browser screen must be owned by WP-16: {row['id']}"
          for row in pending_screens if row.get("owner") != "WP-16"),
    ]


def production_roster(root, native):
    """Read scoped registrations directly, so a new entry point also needs a guide."""
    extension = read_json(root, "packages/vscode/package.json")
    contributed = [
        item["command"] for item in extension["contributes"]["commands"]
        if item["command"].startswith("airk.workbench2.") or item["command"] == "airk.feedback"
    ]
    commands = source_matches(root, "packages/vscode/src/workbench/index.ts",
                              r"registerCommand\('(airk\.(?:workbench2\.[a-zA-Z]+|feedback))'")
    if Counter(contributed) != Counter(commands):
        raise ValueError("Workbench VS Code command contributions differ from registrations")
    view = source_matches(root, "packages/vscode/src/workbench/contracts.ts",
                          r"^export const WORKBENCH2_VIEW_TYPE = '([^']+)';$")
    actions = source_matches(root, "packages/vscode/src/workbench/contracts.ts",
                             r"case '([a-zA-Z.]+)':")
    actions = [action for action in actions if action != "ready"]


    management_contract = "packages/vscode/src/management/contracts.ts"
    management_index = "packages/vscode/src/management/index.ts"
    management_commands = source_matches(root, management_index, r"^    '(airk\.management2\.[a-z]+)':")
    management_commands += source_matches(root, "packages/vscode/src/management/impact/impact.ts",
                                          r"^export const IMPACT_COMMAND = '(airk\.management2\.[a-z]+)';$")
    contributions = [item["command"] for item in extension["contributes"]["commands"]
                     if item["command"].startswith("airk.management2.")]
    if Counter(contributions) != Counter(management_commands):
        raise ValueError("VS Code Management command contributions differ from registrations")
    management_screens = source_matches(root, management_contract, r"^    \{ id: '([a-z]+)', title:")
    operations, = source_matches(root, management_contract, r"^export const MANAGEMENT_OPERATIONS.+? = \{\n([\s\S]+?)^\};")
    management_operations = [
        f"{screen}/{operation}"
        for screen, entries in re.findall(r"([a-z]+):\s*\[([^\]]*)\]", operations)
        for operation in re.findall(r"'([^']+)'", entries)
    ]
    messages = source_matches(root, management_contract, r"^    \| \{ readonly type: ([^;}\n]+)")
    management_actions = [action for action in re.findall(r"'([^']+)'", " ".join(messages))
                          if action != "ready"]

    browser_contract = "crates/airk-endpoint/src/admin_contract/local.rs"
    browser_workbench = "crates/airk-endpoint/src/admin_contract/local/workbench.rs"
    browser_routes = "packages/admin/src/browserRoutes.ts"
    screen_types = source_matches(root, browser_routes, r"area: 'workbench'; view: ([^;}\n]+)")
    browser_screens = re.findall(r"'([^']+)'", " ".join(screen_types))
    route_source = (root / browser_routes).read_text(encoding="utf-8")
    browser_aliases = [f"{source}/{target}" for source, target in re.findall(
        r"^  if \(view === '([a-z-]+)'[^\n]+\) return \{ space, area, view: '([a-z-]+)' \};$",
        route_source, flags=re.MULTILINE)]
    manage_types, = source_matches(root, browser_routes, r"MANAGE_VIEWS = \[([\s\S]+?)\] as const;")
    browser_manage = re.findall(r"'([^']+)'", manage_types)
    project_events, = source_matches(root, browser_contract, r'if rest == "(events)" \{')
    project_api, = source_matches(root, browser_contract, r'target.strip_prefix\("(/admin/api/v1/spaces/)"\)')
    event_routes = [f"{project_api}{{project}}/{project_events}"]
    event_routes += source_matches(root, browser_contract, r'^        "([^"]+)" => \{\n            return Some\(LocalRoute::Events')
    browser_arms = source_matches(root, browser_workbench, r'^        ((?:"workbench\.[^"]+"(?: \| )?)+) (?:if|=>)')
    browser_ops = [operation for arm in browser_arms for operation in re.findall(r'"([^"]+)"', arm)]
    browser_ops += source_matches(root, browser_workbench, r'^pub const (?:PERMISSION_DECISION|RECIPE|DISPOSITION)_OPERATION: &str = "([^"]+)";')
    browser_ops += source_matches(root, browser_contract, r'^pub const (?:RECORD_DETAILS|SCORING_STATUS)_OPERATION: &str = "([^"]+)";')
    browser_ops += source_matches(root, "crates/airk-https/src/admin_plane/local.rs",
                                  r'^            "(project\.describe|search\.call)" => \{')
    browser_actions = []
    for source in BROWSER_CONTROLS:
        browser_actions += source_matches(root, source, CONTROL_MARK)
    # The side menu has one entry for each Workbench page.
    menu, = source_matches(root, "packages/ui/src/destinations.ts",
                           r"^export const WORKBENCH_DESTINATIONS = \[\n([\s\S]+?)^\] as const")
    browser_menu = re.findall(r"^\s*\{ id: '([a-z]+)',", menu, flags=re.MULTILINE)
    if not browser_menu:
        raise ValueError("Cannot identify the pages in the Workbench side menu")
    host = rust_variants(root, "crates/airk-core/src/workbench_owner.rs", "WorkbenchOwnerRequest")
    records = rust_variants(root, "crates/airk-core/src/workbench_records/record.rs", "RecordClass")
    record_owner = rust_variants(root, "crates/airk-core/src/workbench_records/transfer/owner.rs", "Request")
    read_schemas = source_matches(root, "crates/airk-core/src/workbench_records/reads.rs",
                                  r'^pub const [A-Z_]+_SCHEMA: &str = "airk\.workbench\.([^"]+)/1";$')
    read_schemas += source_matches(root, "crates/airk-core/src/workbench_records/reads/list.rs",
                                   r'^pub const [A-Z_]+_SCHEMA: &str = "airk\.workbench\.([^"]+)/1";$')
    browser_events = rust_variants(root, "crates/airk-endpoint/src/admin_contract/workbench_events.rs",
                                   "WorkbenchEventSubscription")
    public_mcp = read_json(root, "fixtures/split/catalog/public_tool_names.json")["mcp_tools"]
    parser = read_json(root, "crates/airk-mcp/src/help/cli_commands.json")
    if native["cliCommands"] != parser:
        raise ValueError("Native Help command reference differs from the emitted client parser")
    workbench_cli_roots = {
        "case", "citation", "feedback", "find", "help", "index", "project", "read-document",
        "records", "related",
        "result", "scoring", "search", "settings", "trail", "workbench",
    }
    cli = [path for path in parser if path.split(" ", 1)[0] in workbench_cli_roots
           or path in {"service", "service status", "agents skills"}]
    return {
        "vscode_command": commands, "vscode_screen": view, "vscode_action": actions,
        "management_command": management_commands, "management_screen": management_screens,
        "management_operation": management_operations, "management_action": management_actions,
        "host_request": host, "record_class": records, "record_read": read_schemas,
        "record_owner": record_owner, "browser_route": event_routes, "browser_event": browser_events,
        "browser_screen": browser_screens, "browser_alias": browser_aliases, "browser_management": browser_manage,
        "browser_action": sorted(set(browser_actions)), "browser_menu": browser_menu,
        "browser_operation": sorted(set(browser_ops)), "mcp_tool": public_mcp, "cli_command": cli,
    }


def site_renderer(root):
    spec = importlib.util.spec_from_file_location("airk_workbench_help_site", root / "scripts/help-site.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def compare_coverage(expected, pending, production, manifest, native, anchors, gaps=()):
    """Return failures and outstanding work. A real registration cannot be pending.

    A gap is a shipped page or control that no topic describes under its present name.
    """
    errors = []
    rows = [*expected, *pending, *gaps]
    keys = [(row["kind"], row["id"]) for row in rows]
    for key, count in Counter(keys).items():
        if count != 1:
            errors.append(f"Duplicate expectation {key[0]}: {key[1]}")
    shipped = [(kind, identity) for kind, identities in production.items() for identity in identities]
    for key, count in Counter(shipped).items():
        if count != 1:
            errors.append(f"Duplicate registration {key[0]}: {key[1]}")
    shipped = set(shipped)
    current = {(row["kind"], row["id"]) for row in (*expected, *gaps)}
    for kind, identity in sorted(shipped - current):
        errors.append(f"Uncovered shipped {kind}: {identity}")
    for kind, identity in sorted(current - shipped):
        errors.append(f"Expected registration is missing: {kind}: {identity}")

    published = {topic["id"]: topic for topic in manifest["topics"]}
    canonical = {topic["id"]: topic for topic in native["topics"]}
    for row in expected:
        topic_id = row.get("topic")
        section = row.get("section")
        article = published.get(topic_id)
        topic = canonical.get(topic_id)
        if (article is None or topic is None or section not in anchors.get(topic_id, ())
                or article["body"] != f"# {topic['title']}\n\n{topic['text']}"):
            errors.append(f"Missing or inconsistent Help mapping: {row['kind']}: {row['id']}")
    for row in pending:
        if not row.get("owner") or not row.get("reason"):
            errors.append(f"Pending identity lacks owner or reason: {row['kind']}: {row['id']}")
    for row in gaps:
        if not row.get("owner") or not row.get("reason") or row.get("topic") not in canonical:
            errors.append(f"Help gap lacks owner, reason or an existing topic: {row['kind']}: {row['id']}")
    return errors


def run_check(root, require_complete=False):
    fixture = read_json(root, FIXTURE)
    native = read_json(root, NATIVE)
    renderer = site_renderer(root)
    encoded = (root / MANIFEST).read_bytes()
    manifest = renderer.manifest_bytes(encoded, native["version"])
    if manifest.get("native") != native:
        raise ValueError("Shipping Help differs from the complete native Help projection")
    anchors = renderer.Markdown(manifest["topics"]).anchors
    production = production_roster(root, native)
    errors = browser_route_errors(admitted_browser_views(root), production["browser_screen"],
                                  fixture["pending"], production["browser_alias"])
    errors += compare_coverage(fixture["expected"], fixture["pending"], production,
                               manifest, native, anchors, fixture["gaps"])
    for topic, expected in fixture["instruction_sections"].items():
        # The first heading is the exact article title added by the shared projection.
        if Counter(anchors.get(topic, ())[1:]) != Counter(expected):
            errors.append(f"Missing or duplicate Workbench instruction sections: {topic}")
    native_ids = {topic["id"] for topic in native["topics"]}
    for topic in sorted(native_ids.intersection(fixture["retired_topics"])):
        errors.append(f"Retired Help topic is still published: {topic}")
    for topic in fixture['activity_topics']:
        if anchors.get(topic, ()).count('activity-instruction') != 1:
            errors.append(f'Missing or duplicate activity instruction: {topic}')
    for row in fixture["pending"]:
        print(f"PENDING {row['kind']}: {row['id']} ({row['owner']}) {row['reason']}")
    for row in fixture["gaps"]:
        print(f"GAP {row['kind']}: {row['id']} in {row['topic']} ({row['owner']}) {row['reason']}")
    print(f"Workbench Help checked {len(fixture['expected'])} mappings, {len(fixture['gaps'])} Help gaps, "
          f"{len(fixture['pending'])} pending, {len(errors)} errors")
    for error in errors:
        print(error, file=sys.stderr)
    return int(bool(errors or (require_complete and (fixture["pending"] or fixture["gaps"]))))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", required=True)
    parser.add_argument("--require-complete", action="store_true", help="Fail while a tracked phase gap remains")
    args = parser.parse_args()
    try:
        return run_check(ROOT, args.require_complete)
    except (KeyError, OSError, ValueError) as error:
        print(f"Workbench Help check failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())

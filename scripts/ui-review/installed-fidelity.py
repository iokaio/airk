# SPDX-License-Identifier: Apache-2.0
"""Compare installed desktop captures with the checked-in designs for human review."""
import argparse
import hashlib
import json
import re
from pathlib import Path
import time

from PIL import Image, ImageChops, ImageStat

DESIGN = Path(__file__).resolve().parents[2] / "docs/campaigns/workbench-v2/design"
CASES = (
    ("Workbench", "editor", "workbench", "images2/04-developer-search-selection.png"),
    ("Browser Workbench", "6.9", "search", "images2/04-developer-search-selection.png"),
    ("Management", "editor", "management", "images/50-manage-service-quiet.png"),
    ("Help", "editor", "help", "images/45-workbench-help-quiet.png"),
    ("Admin overview", "5.1", "overview", "images/48-manage-indexes-quiet.png"),
    ("Admin index library", "5.2", "index-library", "images/48-manage-indexes-quiet.png"),
    ("Admin Records", "5.7", "records", "images/29-local-records-quiet.png"),
    ("Admin logs", "5.1", "logs", "images/51-manage-jobs-quiet.png"),
    ("Browser Workbench record note", "6.9", "record-note", "images/29-local-records-quiet.png"),
    ("Browser Workbench role composer", "6.9", "role-compose", "images2/06-developer-preview-send.png"),
    ("Admin service", "5.1", "service", "images/50-manage-service-quiet.png"),
    ("Project overview", "5.12", "project-overview", "images/48-manage-indexes-quiet.png"),
    ("Project logs", "5.12", "project-logs", "images/51-manage-jobs-quiet.png"),
    ("Project agents", "5.12", "project-agents", "images/49-manage-agents-quiet.png"),
    ("Project Help", "5.12", "project-help", "images/45-workbench-help-quiet.png"),
)


# Each role board maps to the installed component whose state the case actually
# captures. An indexed citation or saved note does not establish the whole storyboard.
ROLE_SURFACES = (
    ("01-architect-open-conflict", "6.5", "citation-architect", "Architect citation and source"),
    ("02-architect-compare-remedies", "6.5", "preview-architect", "Architect outgoing preview"),
    ("03-architect-record-recommendation", "6.4", "saved-note", "Saved recommendation"),
    ("04-developer-search-selection", "6.5", "search-developer", "Developer search results"),
    ("05-developer-find-posting-date", "6.5", "citation-developer", "Developer cited passage"),
    ("06-developer-preview-send", "6.5", "preview-developer", "Developer outgoing preview"),
    ("07-developer-review-patch", "6.4", "fixture-note-form", "Review disposition form"),
    ("08-qa-reopen-old-run", "6.4", "reopened-note", "Reopened saved record"),
    ("09-qa-select-retest-evidence", "6.5", "citation-qa", "QA cited evidence"),
    ("10-qa-hold-signoff", "6.4", "saved-note", "Saved disposition"),
    ("11-qa-reopen-receipt", "6.4", "reloaded-note", "Reloaded record and citation"),
    ("12-writer-find-governing-passage", "6.5", "citation-writer", "Writer cited passage"),
    ("13-writer-redline-guide", "6.5", "preview-writer", "Writer outgoing preview"),
    ("14-writer-approve-wording", "6.4", "saved-note", "Saved disposition"),
)


def pair(actual_path, design_path, output, label):
    with Image.open(actual_path) as capture, Image.open(design_path) as reference:
        if capture.format != "PNG" or reference.format != "PNG":
            raise ValueError("fidelity_input_format: both inputs must be PNG")
        actual, design = capture.convert("RGB"), reference.convert("RGB")
    width, height = min(actual.width, design.width), min(actual.height, design.height)
    difference = ImageChops.difference(actual.crop((0, 0, width, height)), design.crop((0, 0, width, height)))
    bounds = difference.getbbox()
    comparison = Image.new("RGB", (design.width + 12 + actual.width, max(design.height, actual.height)), "#ddd")
    comparison.paste(design, (0, 0))
    comparison.paste(actual, (design.width + 12, 0))
    file = output / (label + ".png")
    with file.open("xb") as saved:
        comparison.save(saved, format="PNG")
    return {"actual": str(actual_path), "approved": str(design_path), "pair": file.name,
            "actual_size": actual.size, "reference_size": design.size, "compared_size": [width, height],
            "changed_bounds": bounds, "mean_rgb_difference": ImageStat.Stat(difference).mean,
            "actual_sha256": hashlib.sha256(actual_path.read_bytes()).hexdigest(),
            "reference_sha256": hashlib.sha256(design_path.read_bytes()).hexdigest()}


def candidate_identity(browser, editor):
    if not re.fullmatch(r"[0-9a-f]{40}", browser["source"]) or browser["source"] != editor["source"]:
        raise ValueError("fidelity_revision_mismatch")
    if editor["versionSkew"] or not browser["version"] or not browser["version"] == editor["service"] == editor["candidate"]:
        raise ValueError("fidelity_version_mismatch")
    install_id = browser.get("installId")
    if not isinstance(install_id, str) or not re.fullmatch(r"[0-9a-f]{32}", install_id) or install_id != editor.get("installId"):
        raise ValueError("fidelity_installation_mismatch")
    cli = browser["installed_cli_sha256"].lower()
    vsix = editor["candidateSha256"].lower()
    if not re.fullmatch(r"[0-9a-f]{64}", cli) or cli != editor["installedCliSha256"].lower():
        raise ValueError("fidelity_cli_digest_mismatch")
    if not re.fullmatch(r"[0-9a-f]{64}", vsix):
        raise ValueError("fidelity_vsix_digest_missing")
    return {"source": browser["source"], "version": browser["version"], "install_id": install_id, "cli_sha256": cli, "vsix_sha256": vsix}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("browser", "editor", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--i4-role-boards", type=Path, help="Complete development board capture batch from capture-parity.mjs")
    args = parser.parse_args()
    start = time.monotonic()
    browser = json.loads((args.browser / "summary.json").read_text(encoding="utf-8"))
    editor = json.loads((args.editor / "summary.json").read_text(encoding="utf-8"))
    identity = candidate_identity(browser, editor)
    args.output.mkdir(exist_ok=False)
    rows = []
    catalog = [(name, group, stem, ref, stem, "view reference") for name, group, stem, ref in CASES]
    for board, group, stem, component in ROLE_SURFACES:
        catalog.append((board, group, stem, "images2/" + board + ".png", board, "Installed component: " + component))
    for name, group, stem, reference, label, scope in catalog:
        case_id = "13.14" if group == "editor" else group
        results = editor["result"] if group == "editor" else browser["results"]
        matches = [r for r in results if r["id"] == case_id]
        if len(matches) != 1 or (matches[0].get("result") if group == "editor" else matches[0].get("verdict")) != ("pass" if group == "editor" else "PASS"):
            raise ValueError(f"fidelity_case_unqualified: {case_id}")
        folder = (args.editor / "13.14") if group == "editor" else (args.browser / group)
        modes = ("airk", "vscode") if group == "editor" else ("light", "dark")
        for mode in modes:
            if time.monotonic() - start > 120:
                raise TimeoutError("fidelity_report_deadline")
            file = ("workbench-" + stem + "-" + mode if group == "editor" else stem + "-1440x900-" + mode) + ".png"
            item = pair(folder / file, DESIGN / reference, args.output, label + "-" + mode)
            rows.append(dict(item, surface=name, mode=mode, case="13.14" if group == "editor" else group,
                             design_scope=scope, reference_appearance="light board only"))
    scene_rows = []
    if args.i4_role_boards:
        for board, *_ in ROLE_SURFACES:
            for mode in ("light", "dark"):
                image = args.i4_role_boards / f"{board}-web-{mode}.png"
                if not image.is_file():
                    raise ValueError(f"fidelity_role_capture_missing: {image.name}")
                if time.monotonic() - start > 120:
                    raise TimeoutError("fidelity_report_deadline")
                item = pair(image, DESIGN / "images2" / f"{board}.png", args.output, f"i4-{board}-{mode}")
                scene_rows.append(dict(item, surface=board, mode=mode, case="I4 development role journey",
                                       design_scope="Full role scene in development fixture", reference_appearance="light board only"))
    report = {"verdict": "REVIEW_REQUIRED", **identity, "pairs": rows, "i4_role_pairs": scene_rows}
    (args.output / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    lines = ["# Installed UI fidelity", "", "**Review required by the coordinator and owner.**", "",
             f"Candidate {browser['version']} at {browser['source']}. Each pair shows the light design on the left and the installed view on the right at original scale. The role rows identify the captured component. Full storyboard journeys use separate I4 fixtures.",
             "", "| Surface | Appearance | Design reference | Pair | Design / installed dimensions | Changed pixel bounds in common area |",
             "| --- | --- | --- | --- | --- | --- |"]
    for row in rows:
        lines.append(f"| {row['surface']} | {row['mode']} | {Path(row['approved']).name} ({row['design_scope']}, {row['reference_appearance']}) | [Compare]({row['pair']}) | {row['reference_size']} / {row['actual_size']} | {row['changed_bounds']} |")
    lines.extend(["", "## Full role scenes from the I4 development fixture", ""])
    if scene_rows:
        for row in scene_rows:
            lines.append(f"- [{row['surface']} ({row['mode']}, light board only)]({row['pair']}) "
                         f"— changed pixel bounds {row['changed_bounds']}")
    else:
        lines.append("Full I4 role captures were not supplied. The installed rows above identify the component actually photographed.")
    lines.extend(["", "Review control placement, wording, typography and color in each pair. Record the owner’s disposition with the release evidence.", ""])
    (args.output / "review.md").write_text("\n".join(lines), encoding="utf-8")


if __name__ == "__main__":
    main()

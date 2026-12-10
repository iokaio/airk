# SPDX-License-Identifier: Apache-2.0
"""Compare installed desktop captures with the checked-in designs for human review."""
import argparse
import hashlib
import json
from pathlib import Path
import time

from PIL import Image, ImageChops, ImageStat

DESIGN = Path(__file__).resolve().parents[2] / "docs/campaigns/workbench-v2/design"
CASES = (
    ("Workbench", "editor", "workbench", "images2/04-developer-search-selection.png"),
    ("Management", "editor", "management", "images/50-manage-service-quiet.png"),
    ("Help", "editor", "help", "images/45-workbench-help-quiet.png"),
    ("Admin", "5.1", "service", "images/50-manage-service-quiet.png"),
    ("Project overview", "5.12", "project-overview", "images/48-manage-indexes-quiet.png"),
    ("Project logs", "5.12", "project-logs", "images/51-manage-jobs-quiet.png"),
    ("Project agents", "5.12", "project-agents", "images/49-manage-agents-quiet.png"),
    ("Project Help", "5.12", "project-help", "images/45-workbench-help-quiet.png"),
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("browser", "editor", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    start = time.monotonic()
    browser = json.loads((args.browser / "summary.json").read_text(encoding="utf-8"))
    editor = json.loads((args.editor / "summary.json").read_text(encoding="utf-8"))
    if not browser["source"] or browser["source"] != editor["source"]:
        raise ValueError("fidelity_revision_mismatch")
    args.output.mkdir(exist_ok=False)
    rows = []
    for name, group, stem, reference in CASES:
        folder = (args.editor / "13.14") if group == "editor" else (args.browser / group)
        modes = ("airk", "vscode") if group == "editor" else ("light", "dark")
        for mode in modes:
            if time.monotonic() - start > 120:
                raise TimeoutError("fidelity_report_deadline")
            file = ("workbench-" + stem + "-" + mode if group == "editor" else stem + "-1440x900-" + mode) + ".png"
            item = pair(folder / file, DESIGN / reference, args.output, stem + "-" + mode)
            rows.append(dict(item, surface=name, mode=mode))
    report = {"verdict": "REVIEW_REQUIRED", "source": browser["source"], "version": browser["version"], "pairs": rows}
    (args.output / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    lines = ["# Installed UI fidelity", "", "**Review required by the coordinator and owner.**", "",
             f"Candidate {browser['version']} at {browser['source']}. Each pair shows the design on the left and the installed view on the right at original scale.",
             "", "| Surface | Appearance | Pair | Design / installed dimensions | Changed pixel bounds in common area |",
             "| --- | --- | --- | --- | --- |"]
    for row in rows:
        lines.append(f"| {row['surface']} | {row['mode']} | [Compare]({row['pair']}) | {row['reference_size']} / {row['actual_size']} | {row['changed_bounds']} |")
    lines.extend(["", "Review control placement, wording, typography and color in each pair. Record the owner’s disposition with the release evidence.", ""])
    (args.output / "review.md").write_text("\n".join(lines), encoding="utf-8")


if __name__ == "__main__":
    main()

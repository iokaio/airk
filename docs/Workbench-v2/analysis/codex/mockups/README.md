# Workbench mockup source

The [product proposal](../summary.md) links to static Workbench concepts for the fictional payout-export example. The interface labels, people, revisions, permissions, timings, and test results illustrate design choices.

The four JSON files contain the screen titles, example data, inspector fields, and primary actions. `drawing.py` defines the shared Workbench frame and typography. `render.py` draws each view and writes a 1480 × 940 RGB PNG with the corresponding screen ID into [images](../images/).

From the repository root, use Python 3 with Pillow and a font family listed in `drawing.py`. The supplied PNGs were rendered with Pillow 12.3 and Segoe UI on Windows. Apply the repository’s checked execution procedure for writes.

```text
python -B docs/codex-analysis/mockups/render.py --check-only
python -B docs/codex-analysis/mockups/render.py --screen 14-brief-composer
python -B docs/codex-analysis/mockups/render.py
```

The first command checks every layout in memory. The second regenerates one named screen. The last regenerates the full set. To revise a screen, update its JSON entry, regenerate the PNG, and check its Markdown link in the proposal.

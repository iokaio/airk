# AIRK 1.9 screen gallery

[Open the gallery](index.html) or [browse the master list](screens.md). In a local checkout, open `index.html` directly. Each surface page links to every numbered state and its four PNGs. In GitHub's repository viewer, use the Markdown list to open images. The HTML pages also work on GitHub Pages.

| Surface | States |
| --- | ---: |
| [Browser Admin](admin/index.html) | 109 |
| [Help](help/index.html) | 43 |
| [Workbench](workbench/index.html) | 59 |
| [VS Code panels and console](host/index.html) | 64 |
| [Management](management/index.html) | 128 |

## Review status and provenance

- **Approved by the owner** covers all five surfaces and the [70 significant layout changes](significant-changes.md), approved on 11 December 2026. Numbers match the design review correspondence.
- **Fixture only, not reachable in 1.9** covers the 60 Browser Admin bridge states numbered 22–80 and 86. Their fixtures mount a component outside the released browser entry. The released Investigate routes open the scoped project Workbench. See [the cleanup roadmap](../../roadmap/cleanup.md).
- Graphical pages show full product layouts in Dark and Light. Panel and wide usually refer to 1280 × 800 and 1520 × 1000. Native VS Code controls were captured in private editor windows. Terminal frames show the real console at 80 and 120 columns. Host chrome and terminal metrics can affect pixel dimensions.
- The captures include scoped fictional service responses and selected private-service journeys. A screenshot records one visible state. The [source audit](../../campaigns/workbench-v2/ui-redesign-final-audit.md) records the released routes and findings. The design lead reviewed captures, the owner approved the design, and technical corrections retained their screen numbers.

## Privacy and image sizes

All 1,612 original PNGs went through local English OCR at native and double size. The review checked for account and machine names, home and build paths, email addresses and credential-shaped text. Native path fields received separate visual inspection. 16 frames were recaptured with fictional locations. 0 frames required a redaction bar. Replacement pixels were checked before publication. [The review by image](privacy-review.md) lists keyword matches, companion replacements and their dispositions.

The original captures total **109,251,810 bytes**. The selected publication inputs total **109,093,202 bytes**. The losslessly optimized PNGs total **107,489,492 bytes**. Compression preserves each selected image's decoded samples and rendering chunks. The generator removes incidental text metadata.

## Regeneration

The [generator and instructions](../../../scripts/design-screens/README.md) describe the master list, reviewed input fingerprints and replacement mapping. To rebuild from a checkout with Python 3, run `python -B scripts/design-screens/gallery.py build docs/design/screens/screens.md` from the repository root. The pages use relative links, system fonts and inline CSS.

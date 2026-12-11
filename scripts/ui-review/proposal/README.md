# AIRK interface proposal mockups

These static pages accompany the [interface proposal](../../../docs/campaigns/workbench-v2/ui-redesign-proposal.md). All folder names, job times, counts, excerpts, clients’ connection states and results are fictional. The Help footer uses the version the owner reviewed, 1.8.230.

`mock.html` contains the 17 proposed scenes. `proposal.css` uses the shared Workbench palette and the reviewed AIRK title bar. `preview.js` fills common navigation, registers the appearance switch and links sample scenes. The proposal uses 13 px body type and 26 px list rows. Both graphical hosts use the same markup. The default AIRK Dark uses navy surfaces and lavender accents. AIRK Light uses the approved light palette with a navy rail. The title bar has one keyboard-operable slider switch labelled Dark, checked in the default palette. Each scene keeps its page navigation and a link to the surface’s main view. The private capture also checks that a simulated VS Code high-contrast signal overrides either preference. `before.html` reconstructs the original Indexes and sources layout from the assigned source baseline, using its actual styles and fictional catalog items. It provides the “before” half of the gallery’s density comparison.

## Capture privately on Windows

Run from the repository root in PowerShell 7 under the verified human identity in the repository’s checked Windows procedure. The project needs Node, the repository browser harness and a private Chromium-based Edge executable supported by that harness. No project build, AIRK service, editor window, personal browser or server is needed.

```powershell
pwsh -NoProfile -File scripts/ui-review/proposal/render.ps1
```

`render.ps1` checks output parents and files and assigns a dedicated scratch directory. `capture.mjs` uses the [private browser harness](../../../packages/ui/test/browserHarness.mjs) and visits file URLs. It checks Dark on first open, keyboard activation of the switch, high-contrast host colors, the active navigation item, navigation to the surface’s main view, headings, the view title, horizontal fit, compact index rows, Help content, closed result disclosures and the PNG dimensions. It verifies private profile removal after capture.

The gallery is `temp/ui-proposal/index.html`. The complete filename list is `temp/ui-proposal/png-list.txt`. Each scene has four PNGs named `<scene>-<dark|light>-<panel|browser>.png`. The panel is 1280 × 800 and the browser is 1520 × 1000. The additional `indexes-before-airk-panel.png` makes 69 images. Images and gallery stay in ignored local output. To view a single scene in an isolated static preview, select a template ID and set the query parameters `screen` and `mode`. The controls illustrate the design. They have no access to product operations, source files or client settings.

# Workbench console mock images

These seven 1360 × 820 PNGs illustrate the terminal views opened by `airk workbench` in the [console plan](../alt-airk.md). The Harbor Ledger project, paths, revisions, reply, pending choices, byte count and receipts are fictional. The preview illustrates the readable projection of a frozen packet. Its byte count stands in for the native receipt, and **Exact bytes** opens the full serialized attachment in the proposed interface.

## Inputs and outputs

`render.ps1` draws the fictional data included in the script with Windows Consolas. It reads the palette from the sibling Workbench mock sources and writes these files next to the script.

| File | Console state |
| --- | --- |
| `01-start.png` | Project, indexed scope, intended write folder and client settings |
| `02-search.png` | Indexed passages with partial coverage and a continuation |
| `03-outgoing-preview.png` | Outgoing prompt, history, skill, pinned evidence and local omission |
| `04-permission.png` | Streamed reply and a human permission choice |
| `05-subagents.png` | Turn-scoped supervision and a child awaiting a human answer |
| `06-records-and-trail.png` | Saved decision with revision-bound citation and retained witness status |
| `07-command-palette.png` | Search, Preview, Send, Stop, permissions, children, records, Help and feedback |

## Palette

The frame uses the actual web mock frame colors. Evidence and the composer use the palette of the Workbench work cards. Status words carry their meaning in a monochrome terminal.

| Terminal use | Exact RGB | Source and example |
| --- | --- | --- |
| Frame, surround and edge | `#18273A`, `#F2F4F8`, `#D8DEE8` | `NAV`, `MIST` and `EDGE` in [build.py](../mockups/build.py). These frame colors also occur in [the search image](../images/11-search-and-pin-quiet.png). |
| Active view | `#5143B1` on `#EFEDFF` | `VIOLET` and `LILAC` in [build.py](../mockups/build.py), sampled in [the developer search image](../images/56-context-developer-search.png). |
| Body, text and rules | `#FFFFFF`, `#172C32`, `#465D63`, `#D3DEDA` | `PAPER`, `INK`, `MUTED` and `LIGHT` in [drawing.py](../mockups/drawing.py), also used in [the packet preview](../images/15-packet-preview-quiet.png). |
| Focus, prompt and verified state | `#EAF5EE`, `#E9F0EC`, `#006F60` on `#DDF2E8` | Search highlight from [render.py](../mockups/render.py) and `PANEL`, `TEAL` and `MINT` from [drawing.py](../mockups/drawing.py). The selected result and accepted row follow the work-card profiles in [preparation.json](../mockups/preparation.json) and [review.json](../mockups/review.json). |
| Working and report/citation detail | `#315C83` on `#E5EEF5` | `BLUE` and `ICE` from [drawing.py](../mockups/drawing.py), also visible in [the packet preview](../images/15-packet-preview-quiet.png). |
| Partial coverage, Needs you and unavailable detail | `#80541B` on `#FFF0CD`, `#7A5415` on `#FFF3D6`, `#58646B` | `GOLD`, `SAND` and `GRAY` from [drawing.py](../mockups/drawing.py). The permission surface and child attention state use `AMBER` and `SAND` in [build.py](../mockups/build.py). The labels follow the child board in [new-screens.json](../mockups/new-screens.json) and [its rendered image](../images/55-sub-agents-direct.png). |

## Rerender

Use PowerShell 7 on Windows with Consolas and the .NET drawing assembly available. From the repository root, run the [checked Windows execution procedure](../../../../../CONTRIBUTING.md#checked-windows-execution) against the seven output paths and render.

```powershell
pwsh -NoProfile -File docs/campaigns/workbench-v2/design/cli-images/render.ps1 -CheckOnly
pwsh -NoProfile -File docs/campaigns/workbench-v2/design/cli-images/render.ps1
```

`-CheckOnly` performs the drawing and layout bounds checks in memory. A render writes just the seven listed files. Open each PNG at native size to verify labels, clipping, focus and visual order after changes. Use the same Windows font and rendering environment for byte-for-byte comparison.

## Terminal grid renderings

[render-terminal.ps1](render-terminal.ps1) draws the same seven Harbor Ledger views in the dark theme. It adds a light outgoing preview and an 80-column search view in [terminal/](terminal/). The project data, replies, key hints and fictional 618-byte attachment receipt are defined in the script.

Each screen is a 36-row matrix of characters, foreground and background colors, and bold, dim or underline attributes. The renderer accepts only the single-column glyphs used here, checks grid bounds, and rasterizes the cells with 20 px Cascadia Mono. Each cell is 12 × 24 px. The Windows Terminal-style tab bar is one additional row outside the console viewport. Standard images are 1440 × 888 px. The narrow search is 960 × 888 px.

### Terminal colors

The light palette uses the Workbench source colors above. The dark palette keeps the same hues and adjusts luminance for the navy canvas. Chrome, foregrounds and fills use explicit 24-bit RGB values. The status words and key hints remain legible without color.

| Role | Workbench origins | Dark foreground / background | Light foreground / background |
| --- | --- | --- | --- |
| Body and panels | NAV, MIST, INK, PAPER | `#E5EEF5` on `#111B25` / `#162633` | `#172C32` on `#F2F4F8` / `#FFFFFF` |
| Secondary text and box rules | MUTED, LIGHT, EDGE | `#A0B3C2` / `#638093` | `#465D63` / `#637D85` |
| Active view and key hints | VIOLET, LILAC | `#D6CFFF` / `#382D63` | `#5143B1` / `#EFEDFF` |
| Ready, pinned and selected | TEAL, MINT, search highlight | `#98DEC1` / `#193D35` | `#006F60` / `#DDF2E8` |
| Citations, clients and working | BLUE, ICE | `#A4CFFF` / `#233A53` | `#315C83` / `#E5EEF5` |
| Partial coverage, permission and needs you | GOLD, SAND | `#FFD68C` / `#433219` | `#80541B` / `#FFF0CD` |

### Rerender the terminal views

Use PowerShell 7 on Windows with `System.Drawing` and the installed Cascadia Mono family. Use the same Windows and font version when comparing PNG bytes. On a campaign checkout, run the [checked Windows execution procedure](../../../../../CONTRIBUTING.md#checked-windows-execution) against the nine terminal PNG paths before rendering.

```powershell
pwsh -NoProfile -File docs/campaigns/workbench-v2/design/cli-images/render-terminal.ps1 -CheckOnly
pwsh -NoProfile -File docs/campaigns/workbench-v2/design/cli-images/render-terminal.ps1
```

`-CheckOnly` builds and rasterizes all nine buffers in memory and prints their dimensions. The render writes the same nine filenames in `terminal/`. Inspect the PNGs at 100% to check glyph alignment, joined rules, clipping and focus.

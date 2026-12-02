# Screen-local agent mockups

[Alternative proposal](../summary.md) · [Offline comparison viewer](../compare.html)

The original comparison renderer makes two PNGs for each of the first 44 features, showing an idle conversation and the response to **Propose Options**. Five selected features also show a direct request and the observed result. All people, worktrees, actions, revisions, and measurements in the mocks are illustrative.

- `screen-profiles.json` supplies the proposed skill, MCP read, indexed selection, and two sample options for each of the 32 original feature screens.
- `new-screens.json` supplies 12 additional conflict, conversation, and host screens.
- `build.py` reuses the [original feature renderer](../../mockups/render.py) and [drawing primitives](../../mockups/drawing.py), adds the host and chat surfaces, and renders both states. Direct-turn examples are defined next to the renderer.
- The [comparison viewer](../compare.html) opens local PNGs from both proposals. Its comparison modes switch among original versus alternative, quiet versus requested options, and the available direct turns.

Run from the repository root with Python 3, Pillow, and the fonts supported by the original renderer. The supplied files use Segoe UI on Windows. Use AIRK’s checked same-user procedure when writing.

```text
python -B docs/codex-analysis/agent-workbench/mockups/build.py --check-only
python -B docs/codex-analysis/agent-workbench/mockups/build.py --screen 33-conflict-inbox
python -B docs/codex-analysis/agent-workbench/mockups/build.py
```

The first command exercises those 44 layouts in memory. The second regenerates one feature. The last writes all 93 PNGs into the [alternative image directory](../images/). The renderer does not launch an agent.

[Screen 45 · AIRK Workbench Help](../workbench-help.md#screen-45-in-three-states) is a static documentation study. Its three standalone SVG sources can be opened directly or rasterized at 1680 × 1030. [Quiet entry](45-workbench-help-quiet.svg) · [Requested options](45-workbench-help-options.svg) · [Follow-up packet and answer](45-workbench-help-followup.svg). The Help artwork illustrates screen-owned indexed context on each turn. The original gallery preserves the earlier “Hook context” label for comparison.

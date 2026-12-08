# Workbench v2 screen mocks: source

This folder holds the generator for the Workbench v2 screen mocks. The rendered images are in [`../images/`](../images/), and [`../ui-mocks.md`](../ui-mocks.md) is the gallery that explains them. These are the only Workbench v2 mocks. The earlier sets from the four analyses were removed on 1 December 2026 and remain in Git history at commit `77af87a80`.

The mocks are static pictures with invented data. They show layout and wording. They are not evidence of behaviour.

## Files

| File | Purpose |
| --- | --- |
| `build.py` | Draws the frame of every screen: navigation, header with search, the current-source card and the agent conversation. Writes the PNG files |
| `render.py` | Draws the task-specific work card of the first 32 screens, such as a timeline, a comparison, a brief or a table |
| `drawing.py` | Shared drawing primitives, colours and fonts |
| `workflow.json`, `preparation.json`, `review.json`, `observations.json` | Work-card content for screens 01 to 32 |
| `screen-profiles.json` | For screens 01 to 32: the screen skill, the agent tool, the context item and the two options an agent proposes |
| `new-screens.json` | Everything for screens 33 to 58 |

## Inputs and outputs

Input is the JSON in this folder. Output is one 1680 × 1030 PNG for each screen state in `../images/`, named `<screen id>-<state>.png`. Every screen has a `quiet` and an `options` state. Screens 05, 34, 35, 36, 40, 45 and 55 also have a `direct` state. The worked examples, screens 56 to 58, have `search`, `edit` and `sent` states instead.

## Use

Run from this folder with Python 3 and Pillow. The supplied images were rendered with Pillow 13.0 and Segoe UI on Windows; `drawing.py` lists the fonts it looks for.

```text
python -B build.py --check-only
python -B build.py --screen 46-check-report
python -B build.py
```

The first command lays out every screen in memory and fails if any text overflows its box. The second renders one screen. The third renders all of them.

To change a screen, edit its JSON entry and render again. To add one, append an entry to `new-screens.json` with a `kind` that `build.py` knows (`rows`, `table`, `check`, `roots`, `help`, `agents`, `example`, or one of the Manuscript case kinds), then add it to the gallery.

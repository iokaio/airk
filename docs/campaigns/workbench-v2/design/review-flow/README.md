# Four-track Workbench storyboard

This folder owns the ordered gallery for [the alternative design](../../design-recommendations-v2.md). The [14 PNGs](../images2/) use the same dimensions and Workbench frame as the [original gallery](../ui-mocks.md). All example records are fictional.

| Input | Use |
| --- | --- |
| [screens.json](screens.json) | Defines the reading order, the seven original images to copy, and the content and layout of the seven new states. The filename prefix is the step number. |
| [storyboard.py](storyboard.py) | Draws the new screens, computes the developer evidence preview’s UTF-8 byte count and SHA-256, and copies the original PNGs byte for byte. |
| [Original mock source](../mockups/README.md) and [original PNGs](../images/) | Provide the shared drawing primitives, navigation frame, font choices, and images selected for reuse. |

Use Python 3 with Pillow. The supplied images were rendered with Pillow 13.0 and Segoe UI on Windows. From this folder, with the sibling `images2` directory present, run:

```text
python -B storyboard.py --check-only
python -B storyboard.py
```

The first command opens the original PNGs and lays out each new state in memory. The second refreshes the numbered files in `../images2/`. To change a track, edit its entries in `screens.json`. Update the step links in the companion document if a filename or position changes.

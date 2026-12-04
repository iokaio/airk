# SPDX-License-Identifier: Apache-2.0
"""Pair an accepted board with a same-width public capture without scaling either image."""
import argparse
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("board", type=Path)
    parser.add_argument("capture", type=Path)
    parser.add_argument("pair", type=Path)
    parser.add_argument("--host", choices=("Workbench web", "Workbench VS Code"), required=True)
    args = parser.parse_args()
    with Image.open(args.board) as accepted, Image.open(args.capture) as actual:
        if accepted.width != actual.width:
            raise ValueError(f"Capture width {actual.width} differs from board width {accepted.width}")
        gutter, bar = 12, 40
        pair = Image.new("RGB", (accepted.width + gutter + actual.width,
                                bar + max(accepted.height, actual.height)), "#e5e8ee")
        pair.paste(accepted.convert("RGB"), (0, bar))
        pair.paste(actual.convert("RGB"), (accepted.width + gutter, bar))
        draw = ImageDraw.Draw(pair)
        font = ImageFont.load_default(size=18)
        draw.text((14, 9), "Accepted design", font=font, fill="#202b3d")
        draw.text((accepted.width+gutter+14, 9), args.host + " · isolated I4 capture",
                  font=font, fill="#202b3d")
        pair.save(args.pair, "PNG")


if __name__ == "__main__":
    main()

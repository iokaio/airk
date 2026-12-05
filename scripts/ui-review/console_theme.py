# SPDX-License-Identifier: Apache-2.0
"""Observe actual VT colors from the I4 Windows pseudoconsole and verify every visible text row."""
from pathlib import Path
import queue
import sys
import threading
import time

from PIL import Image, ImageDraw, ImageFont
import pyte
from winpty import PtyProcess

import os


def render(screen, public, path):
    """Project the verified public glyphs onto the colors and underline of the observed cells."""
    width, height = screen.columns, screen.lines
    image = Image.new("RGB", (width * 12, height * 24))
    draw = ImageDraw.Draw(image)
    font = ImageFont.truetype(str(Path(os.environ["WINDIR"], "Fonts", "CascadiaMono.ttf")), 20)
    lines = public.splitlines()
    names = ["black","red","green","brown","blue","magenta","cyan","white",
             "brightblack","brightred","brightgreen","brightbrown","brightblue","brightmagenta","brightcyan","brightwhite"]
    colors = ["0c0c0c","c50f1f","13a10e","c19c00","0037da","881798","3a96dd","cccccc",
              "767676","e74856","16c60c","f9f1a5","3b78ff","b4009e","61d6d6","f2f2f2"]
    defaults = {name: "#" + rgb for name, rgb in zip(names, colors)}
    defaults["default"] = "#cccccc"
    def color(name, background=False):
        if name == "default" and background:
            return "#0c0c0c"
        return defaults.get(name, "#" + name if len(name) == 6 else name)
    for y in range(height):
        line = lines[y] if y < len(lines) else ""
        for x in range(width):
            cell = screen.buffer[y][x]
            bg = color(cell.bg, True)
            fg = color(cell.fg)
            if cell.reverse:
                bg, fg = fg, bg
            draw.rectangle((12*x, 24*y, 12*x+11, 24*y+23), fill=bg)
            glyph = line[x] if x < len(line) else " "
            if glyph != " ":
                draw.text((12*x, 24*y), glyph, font=font, fill=fg)
            if cell.underscore:
                draw.line((12*x, 24*y+22, 12*x+11, 24*y+22), fill=fg)
    image.save(path)


def capture_width(argv, directory, width):
    """The inner driver reads Win32 cells. This outer observer independently decodes ConPTY VT."""
    screen = pyte.Screen(width, 36)
    stream = pyte.Stream(screen)
    pending = queue.Queue(maxsize=32)
    # pywinpty accepts the backend number as text, preserving the zero-valued ConPTY selection.
    child = PtyProcess.spawn(argv, dimensions=(36, width), backend="0")
    def receive():
        try:
            while True:
                chunk = child.read(65536)
                if not chunk:
                    break
                pending.put(chunk)
        except (EOFError, OSError):
            pass
        finally:
            pending.put(None)
    thread = threading.Thread(target=receive, daemon=True)
    thread.start()
    requests = directory / "raw"
    until = time.monotonic() + 180
    try:
        while time.monotonic() < until:
            try:
                chunk = pending.get(timeout=.05)
            except queue.Empty:
                chunk = ""
            if chunk is None:
                break
            if chunk:
                stream.feed(chunk)
            for request in requests.glob(f"*-console-{width}.capture"):
                stem = request.stem
                raw = (requests / (stem + ".txt")).read_text(encoding="utf-8")
                observed = "\n".join(line.rstrip() for line in screen.display).rstrip() + "\n"
                if raw != observed:
                    continue
                public = (directory / (stem + ".txt")).read_text(encoding="utf-8")
                destination = directory / (stem + ".png")
                if stem.startswith("terminal-03-outgoing-preview-light-console-"):
                    backgrounds = {screen.buffer[y][x].bg for y in range(screen.lines) for x in range(screen.columns)}
                    if not {"f2f4f8", "ffffff", "efedff"}.issubset(backgrounds):
                        raise ValueError("Light host did not produce the light canvas, panel and active tab")
                render(screen, public, destination)
                request.unlink()
                (requests / (stem + ".rendered")).touch()
        if child.isalive() or child.exitstatus != 0:
            (requests / f"vt-last-{width}.txt").write_text("\n".join(screen.display), encoding="utf-8")
            raise RuntimeError(f"Console color observation did not complete at {width} columns")
    finally:
        child.close(force=True)

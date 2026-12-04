#!/usr/bin/env python3
"""Render the kakaocli README demo GIFs from real command output.

vhs (0.12.1) cannot record on the build Mac: Homebrew ttyd reports
`ttyd version 1.7.7-unknown`, which vhs's version parser rejects, and after a
version shim its rod browser still fails page creation. This script is the
replacement recorder: it runs the demo commands for real (captures in
capture/), trims private rows, and renders terminal-style frames with PIL.

  python3 docs/demo/render_demo.py            # writes docs/demo/demo-{light,dark}.gif

Privacy: the chats capture drops the test account's private 1:1/group rows
(only service rooms and the self chat may show), and the setup capture shows
the demo phone as <phone>. Everything else is verbatim real output.
"""
from pathlib import Path
import re

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[2]
CAP = ROOT / "docs/demo/capture"
OUT = ROOT / "docs/demo"

# One monospace font with real Hangul glyphs (lead review 2026-12-05: per-char
# fallback spaced Korean as double-width cells). Noto Sans Mono CJK KR gives
# Latin and Hangul their true advances; we still draw per character so the
# prompt "$" can be coloured.
MONO = str(Path.home() / "Library/Fonts/NotoSansMonoCJKkr-Regular.otf")
SIZE = 18
W, H = 1200, 720
PAD = 28
BAR = 30
LINE = 24
CELL = None  # measured from the font

THEMES = {
    "light": {"bg": "#EFF1F5", "fg": "#4C4F69", "dim": "#8C8FA1", "prompt": "#40A02B",
              "bar": "#DCE0E8", "title": "#6C6F85"},
    "dark": {"bg": "#1E1E2E", "fg": "#CDD6F4", "dim": "#6C7086", "prompt": "#A6E3A1",
             "bar": "#181825", "title": "#A6ADC8"},
}

# command, capture file, seconds on screen, extra lines dropped from the capture
FRAMES = [
    ("kakaocli setup --check", "1-setup.txt", 3.5, ()),
    ("kakaocli doctor", "2-doctor.txt", 3.0, ()),
    ("kakaocli --android chats", "3-chats.txt", 3.0, ("B2M", "El Fenómeno", "ym")),
    ('kakaocli --android read --chat "Fenok"', "4-read.txt", 4.5, ()),
    ('kakaocli --android send --self --chat "Fenok" --text "Hello from kakaocli!"',
     "5-send.txt", 4.0, ()),
]

PRIVATE = ("B2M", "El Fenómeno", "ym")


def load_capture(name: str, drop: tuple[str, ...]) -> list[str]:
    lines = (CAP / name).read_text(encoding="utf-8").splitlines()
    out = []
    for line in lines:
        if any(line.strip() == d or line.strip().startswith(d + " ") for d in drop):
            continue
        out.append(re.sub(r"\b100\.\d+\.\d+\.\d+:\d+", "<phone>:5555", line))
    return out


def render(theme_name: str) -> None:
    theme = THEMES[theme_name]
    latin = ImageFont.truetype(MONO, SIZE)
    cell = latin.getlength("M")
    max_cols = int((W - 2 * PAD) / cell)
    max_rows = (H - BAR - 2 * PAD) // LINE

    frames = []
    for command, cap, seconds, drop in FRAMES:
        lines = [f"$ {command}", *load_capture(cap, drop)]
        # Terminal scroll: keep the last max_rows lines.
        lines = lines[-max_rows:]
        img = Image.new("RGB", (W, H), theme["bg"])
        d = ImageDraw.Draw(img)
        d.rectangle([0, 0, W, BAR], fill=theme["bar"])
        for i, color in enumerate(("#FF5F57", "#FEBC2E", "#28C840")):
            d.ellipse([14 + i * 20, 10, 24 + i * 20, 20], fill=color)
        title = "kakaocli demo"
        tw = latin.getlength(title)
        d.text(((W - tw) / 2, 7), title, font=latin, fill=theme["title"])
        y = BAR + PAD
        for row, line in enumerate(lines):
            x = PAD
            is_prompt = row == 0
            for ch in line[: max_cols * 2]:
                color = theme["prompt"] if is_prompt and ch == "$" else theme["fg"]
                d.text((x, y), ch, font=latin, fill=color)
                x += latin.getlength(ch)
            y += LINE
        frames.append((img, int(seconds * 1000)))

    out = OUT / f"demo-{theme_name}.gif"
    frames[0][0].save(
        out,
        save_all=True,
        append_images=[f for f, _ in frames[1:]],
        duration=[d for _, d in frames],
        loop=0,
        optimize=True,
    )
    print(f"wrote {out} ({out.stat().st_size} bytes, {len(frames)} frames)")


if __name__ == "__main__":
    render("light")
    render("dark")

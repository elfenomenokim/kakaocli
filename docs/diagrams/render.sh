#!/usr/bin/env bash
# Re-render the command-flow diagrams: mermaid -> SVG, then replace
# foreignObject HTML labels with real SVG <text> so the committed SVGs
# render outside a browser too (GitHub serves them through <img>).
# Usage: docs/diagrams/render.sh   (needs mmdc and the vhs headless_shell)
set -euo pipefail
cd "$(dirname "$0")"
SHELL_BIN="$HOME/.local/share/vhs-browser/chromium_headless_shell-1194/chrome-mac/headless_shell"
PUPPETEER=/tmp/mmdc-puppeteer.json
printf '{"executablePath": "%s", "args": ["--no-sandbox"]}' "$SHELL_BIN" > "$PUPPETEER"

LIGHT='{"flowchart":{"curve":"basis"},"theme":"base","themeVariables":{"primaryColor":"#FEE500","primaryTextColor":"#191600","primaryBorderColor":"#D9B800","lineColor":"#55524A","secondaryColor":"#FFF6BF","tertiaryColor":"#FFFBE0","fontFamily":"Helvetica, Arial, sans-serif"}}'
DARK='{"flowchart":{"curve":"basis"},"theme":"base","darkMode":true,"themeVariables":{"primaryColor":"#FEE500","primaryTextColor":"#191600","primaryBorderColor":"#D9B800","lineColor":"#9AA0A6","secondaryColor":"#3A3A28","tertiaryColor":"#2A2A20","fontFamily":"Helvetica, Arial, sans-serif","background":"#1E1E2E","edgeLabelBackground":"#FFF6BF"}}'
echo "$LIGHT" > /tmp/mmdc-light.json
echo "$DARK" > /tmp/mmdc-dark.json

for f in command-flow command-flow.ko; do
  mmdc -p "$PUPPETEER" -c /tmp/mmdc-light.json -i "$f.mmd" -o "$f.light.svg" -b transparent -q
  mmdc -p "$PUPPETEER" -c /tmp/mmdc-dark.json -i "$f.mmd" -o "$f.dark.svg" -b transparent -q
done

python3 - <<'PY'
import re
from pathlib import Path

def convert(path: Path) -> None:
    s = path.read_text(encoding="utf-8")

    def repl(m: re.Match) -> str:
        attrs, inner = m.group(1), m.group(2)
        def attr(name):
            mm = re.search(rf'{name}="([\d.\-]+)"', attrs)
            return float(mm.group(1)) if mm else 0.0
        x, y, w, h = attr("x"), attr("y"), attr("width"), attr("height")
        text = re.sub(r"<br\s*/?>", "\n", inner)
        text = re.sub(r"</p>\s*<p[^>]*>", "\n", text)
        text = re.sub(r"<[^>]+>", "", text)
        lines = [ln.strip() for ln in text.split("\n") if ln.strip()]
        if not lines:
            return ""
        line_h = 20.0
        cy = y + h / 2 - (len(lines) - 1) * line_h / 2
        tspans = []
        for i, ln in enumerate(lines):
            esc = ln.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")
            tspans.append(f'<tspan x="{x + w / 2:.1f}" y="{cy + i * line_h:.1f}">{esc}</tspan>')
        return (f'<text text-anchor="middle" font-family="Helvetica, Arial, sans-serif" '
                f'font-size="16" fill="#191600">{"".join(tspans)}</text>')

    s = re.sub(r"<foreignObject([^>]*)>(.*?)</foreignObject>", repl, s, flags=re.S)
    path.write_text(s, encoding="utf-8")
    print(f"{path.name}: foreignObject -> text ({s.count('foreignObject')} left)")

for name in ["command-flow.light.svg", "command-flow.dark.svg",
             "command-flow.ko.light.svg", "command-flow.ko.dark.svg"]:
    convert(Path(name))
PY

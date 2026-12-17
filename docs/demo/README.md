# Demo media

- `demo-light.gif` / `demo-dark.gif` — the terminal demo (`setup --check`, `doctor`,
  `chats`, `read`, a verified `send` to the test account's self chat), rendered by
  `render_demo.py` from the real captured output in `capture/`.
- `send.gif` — the tablet's own screen while `kakaocli --android send` delivers the
  message (adb screenrecord, trimmed; the picker's private rows are masked).
- `capture/*.txt` — the real command output the GIFs are rendered from.

## Why not VHS tapes

VHS v2 (installed 2026-12-09) no longer uses ttyd or a browser, so `vhs-safe` can
record this demo again; the note below describes v0.12.1.
The fleet standard records demos with `vhs-safe`, but vhs 0.12.1 cannot run on the
build Mac (2026-12-05): Homebrew ttyd reports `ttyd version 1.7.7-unknown`, which
vhs's version parser rejects (`ttyd version (<nil>) is out of date, VHS requires
1.7.2`), and with a version shim its rod browser still fails page creation
(`could not open ttyd: EOF` — the error wraps `browser.Page`, not ttyd; ttyd itself
serves the websocket fine). `render_demo.py` is the replacement recorder: real
commands, real output, PIL-rendered terminal frames with a monospace CJK font.

## Privacy

The demo device is the designated test phone. `render_demo.py` drops the test
account's private 1:1/group rows from the `chats` capture (only service rooms and
the self chat may show) and prints the phone as `<phone>:5555`. In `send.gif` the
share picker's private rows are masked with the sheet's background colour. Re-run
`python3 docs/demo/render_demo.py` after refreshing `capture/` to regenerate the
terminal GIFs.

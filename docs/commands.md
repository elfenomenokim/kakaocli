# Commands and settings

[Back](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [한국어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/commands.md)

| Command | What it does | macOS | Windows | Android |
|---|---|:-:|:-:|:-:|
| `chats` | List rooms (desktop: open windows plus visible Chats-tab rows; Android: visible rows) | ✓ | ✓ | ✓ |
| `read --chat NAME` | Print the newest messages as `time sender: text` (`--:--` / `?` when unknown) | ✓ | ✓ | ✓ |
| `read --watch` | Keep reading and print only new messages (`--interval`, 5 s minimum and default) | ✓ | ✓ | ✓ |
| `read --since-last` | Only what arrived since the previous read of that room | ✓ | ✓ | ✓ |
| `read --since HH:MM` | Only today's messages from that time on (24-hour clock) | ✓ | ✓ | |
| `send --chat NAME --text TEXT` | Send one message, guarded (not empty, at most 4000 UTF-16 units, no control characters; several lines on macOS and Windows) | ✓ | ✓ | ✓ |
| `send --draft` | Prepare the message or the files in the room and stop; you press send | ✓ | ✓ | |
| `send --file PATH` | Send files of one folder (repeat it for each file), then the text if there is one | | ✓ | |
| `send --dry-run` | Show what would be sent; touch nothing | ✓ | ✓ | ✓ |
| `send --self` | Same share-picker route, for your own self chat (requires `--android`) | | | ✓ |
| `friends` / `open-chats` | List visible friends / joined Open Chat rooms | | | ✓ |
| `index [--refresh]` | Cache room and friend names locally so `--chat` resolves fast and fuzzy | ✓ | ✓ | ✓ |
| `status` | Running, signed in, screen locked, account, app version | ✓ | ✓ | ✓ |
| `status --refresh-account` | Read the account from the profile screen (moves the phone's screen) | | | ✓ |
| `login` | Inspect or complete desktop sign-in (`--wait-seconds`, `--confirm-logout`) | ✓ | ✓ | |
| `start` / `quit` | Open or close the desktop app | ✓ | ✓ | |
| `doctor` | Permissions, OCR engines, adb devices, which optional providers are present | ✓ | ✓ | ✓ |
| `setup [--check] [--yes]` | Detect this machine, write a first-run config asking only what applies | ✓ | ✓ | ✓ |
| `keys set\|list\|remove gemini\|jev\|kakao` | Store optional keys in the OS credential store | ✓ | ✓ | ✓ |
| `mcp [--allow-send]` | MCP server for AI apps such as Claude and Codex | ✓ | ✓ | ✓ |

Every command takes `--json` (or `--format json|jsonl`), `--android [--serial SERIAL]` and `--config FILE`.

**Finding the right room.** `--chat` is matched exactly first, then by prefix, substring and Korean initial consonants (초성) against the local index. If several rooms tie and you configured Jev or Gemini Decision, it asks that helper to pick (anonymous features only); otherwise it stops with the candidates. On a desktop, a room that is not open is opened from the Chats or Friends list by its indexed name.

## Settings and environment variables

Global flags: `--android`, `--serial`, `--config`, `--no-rapidocr`, `--no-gemini`, `--format text|json|jsonl` (`--json` is a shortcut). `--idle-seconds` is still accepted for older callers and changes nothing.

Config: `~/.config/katokbridge/config.toml` on macOS/Linux, `%LOCALAPPDATA%\katokbridge\config.toml` on Windows (`--config` overrides). Unknown keys are rejected.

```toml
send_enabled = false        # sends stay off until you opt in
idle_seconds = 120          # accepted for compatibility; nothing waits on it
agent_only = false          # true only on a dedicated automation desktop
rapidocr_enabled = true
native_ocr_timeout_ms = 2000
send_interval_seconds = 3
send_burst = 3
# key_files = ['keys.env']  # NAME=value lines, relative to this file or absolute
# rapidocr_model_dir = '/path/to/verified/model/cache'
```

Environment: `KAKAOTALK_ID` / `KAKAOTALK_PASSWORD` (login), `GEMINI_API_KEY`, `GEMINI_API_KEY_EXCLUDE`, `GEMINI_OCR_MODEL`, `GEMINI_DECISION_API_KEY`, `GEMINI_DECISION_MODEL`, `TYPESAFE_API_KEY` / `JEV_API_KEY`, `KATOKBRIDGE_GEMINI_OCR=off`, `ANDROID_SERIAL`.

## Optional providers

All off until you add a key; the CLI works end to end without any of them.

| Provider | What it adds | Without it |
|---|---|---|
| Apple Vision (built into macOS) | Offline OCR | always present on macOS |
| Windows.Media.Ocr (built into Windows) | Offline OCR | install the Korean OCR capability |
| RapidOCR ONNX (bundled DLLs on Windows; one ~23 MB model download, size- and SHA-256-verified) | Local PP-OCR: first choice on Windows, backup on macOS Apple silicon | `--no-rapidocr` or `rapidocr_enabled = false` |
| Gemini (`GEMINI_API_KEY`) | Cloud transcription for hard frames; **sends a cropped conversation image to Google**. `GEMINI_OCR_MODEL` overrides the model; keys in `GEMINI_API_KEY_EXCLUDE` are never used | local OCR only; `--no-gemini` per command, `KATOKBRIDGE_GEMINI_OCR=off` globally |
| Jev (`TYPESAFE_API_KEY` / `JEV_API_KEY`) | Tie-breaks ambiguous room names and sender sides | asks for an exact name |
| Gemini Decision (`GEMINI_DECISION_API_KEY`, falls back to the Gemini key) | The same tie-breaks when no Jev key is set | same |

`katokbridge keys set gemini|jev|kakao` prompts without echo and stores the key in the OS credential store (Keychain, Credential Manager, Secret Service), falling back to a private file next to the config (mode `0600`, owner-only ACL). Lookup order: environment → stored key → `key_files` in your config.

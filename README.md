<div align="center">

<img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/logo.svg" width="96" height="96" alt="A yellow speech bubble with a terminal prompt inside">

# kakaocli

An unofficial CLI that reads and sends messages in the KakaoTalk app you are signed into, on your own Android phone, Mac or Windows PC.

[한국어](README.ko.md) · Rust 1.89+

[![crates.io](https://img.shields.io/crates/v/kakaocli)](https://crates.io/crates/kakaocli) [![license](https://img.shields.io/github/license/elfenomenokim/kakaocli)](LICENSE)

[What it can do](#what-it-can-do) · [Pick your setup](#pick-your-setup) · [Install](#install) · [Quick start](#quick-start) · [How it works](#how-it-works) · [Reference](#reference)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/demo-dark.gif">
    <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/demo-light.gif" width="900" alt="Terminal demo: kakaocli setup --check, doctor, chats, read and a verified send to the test account's own self chat on an Android tablet">
  </picture>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/send.gif" width="300" alt="The tablet's own screen while kakaocli --android send delivers the message into the self chat">
  <br>
  <em>The same send on the device screen: the message lands in KakaoTalk.</em>
</p>

kakaocli drives the real KakaoTalk app on your own device: it reads the visible window with
on-device OCR or Android UI automation, and sends only after verifying the exact room and an
empty composer. It does not touch Kakao's servers, protocol, credentials or history files.
Every feature works with no account, key or download beyond the app itself; optional
providers only make it better.

## Why this exists

KakaoTalk has no official API for personal messages. The alternatives are a rooted phone, a
bot account, or a service that uploads your chat. kakaocli takes the boring route: it looks
at the app you already run, the way you do, and it can miss lines or misread a timestamp —
it says so in its output instead of guessing.

| | KakaoTalk on a 2nd PC | Phone-mirroring tools | kakaocli |
|---|---|---|---|
| Reads one chat, not your whole screen | ✓ | ✗ | ✓ |
| Keeps no message history | ✓ | varies | ✓ |
| Works on the phone you carry | ✗ (one desktop login) | ✓ | ✓ |
| Scriptable (JSON/JSONL output) | ✗ | ✗ | ✓ |

## What it can do

| Command | What it does | macOS | Windows | Android |
|---|---|:-:|:-:|:-:|
| `chats` | List the rooms on the Chats tab, newest first | ✓ | ✓ | ✓ |
| `read --chat NAME` | Print the visible messages of one room as `[time] sender: text` | ✓ | ✓ | ✓ |
| `read --watch` | Keep reading and print only new messages (`--interval`, default 5 s) | ✓ | ✓ | ✓ |
| `read --since-last` | Print only what arrived since the previous read of that room | ✓ | ✓ | ✓ |
| `send --chat NAME --text TEXT` | Send one message, then read the room back to confirm it landed | ✓ | ✓ | ✓ |
| `send --dry-run` | Show what would be sent without touching KakaoTalk or the clipboard | ✓ | ✓ | ✓ |
| `send --self` | Send to your own self chat through the Android share picker | | | ✓ |
| `friends` | List friends on the Friends tab | | | ✓ |
| `open-chats` | List the Open Chat rooms you joined | | | ✓ |
| `index [--refresh]` | Cache room and friend names locally so `--chat` resolves fast and fuzzy | ✓ | ✓ | ✓ |
| `status` | Running, signed in, screen locked, account and app version | ✓ | ✓ | ✓ |
| `login` | Sign the desktop app in with your stored ID/password, or wait for phone approval (`--wait-seconds`, `--confirm-logout`) | ✓ | ✓ | |
| `start` / `quit` | Open or close the desktop app | ✓ | ✓ | |
| `doctor` | Permissions, OCR engines, adb devices and which optional providers are present | ✓ | ✓ | ✓ |
| `setup [--check] [--yes]` | Detect this machine and write a first-run config, asking only what applies | ✓ | ✓ | ✓ |
| `keys set\|list\|remove gemini\|jev\|kakao` | Store optional keys in the OS credential store; `list` shows sources, never values | ✓ | ✓ | ✓ |

Every command takes `--json` (or `--format json|jsonl`) for scripts, `--android --serial SERIAL` to target a phone, and `--config` for another config file.

**Finding the right room.** `--chat` is matched exactly first, then by prefix and Korean initial consonants (초성) against the local index, then, only when the name is still ambiguous, by Jev or Gemini Decision if you configured one. Without any provider, an ambiguous name stops with the candidates instead of guessing.

**Reading.** On Android the text comes from the UI tree. On a desktop the window is captured and read by on-device OCR: Apple Vision then RapidOCR on macOS, RapidOCR then the Windows OCR engine on Windows; Gemini is used first only when you set a key. Sender names, times and date dividers are separated from the message text.

**Sending safely.** Sends are off until `send_enabled = true`. Each send checks that the exact room is open, that the input box is empty (an unsent draft stops it), that nobody used the PC within `idle_seconds`, and that the screen is unlocked; it never overwrites a rich clipboard, types the text, presses Enter and reads the room back. `send_interval_seconds` and `send_burst` rate-limit bursts. KakaoTalk keeps only one PC signed in at a time, so signing in on one computer signs out the previous one.

## Pick your setup

One person has only a phone, another only a Mac, another only a Windows PC. Each path is
self-contained: install, permissions, what works and what does not. Using several devices?
Follow each device's path — every install is independent, with its own config and its own
`send_enabled` switch, and nothing syncs between them.

### A. Android only — phone plus any computer with adb, no PC KakaoTalk

The CLI runs on the computer and reads the phone over adb; nothing is installed on the phone.

1. Install [Android platform tools](https://developer.android.com/tools/releases/platform-tools)
   and kakaocli (see [Install](#install)).
2. On the phone: **Developer options → USB debugging**, connect, authorize the computer
   (`adb devices` must say `device`, not `unauthorized`). Wireless: `adb pair`, then
   `adb connect`. Unlock the phone and open KakaoTalk yourself — the CLI never unlocks it.
3. Works: read the visible chat, list chats/friends/joined Open Chats, index, open a room by
   name, send through the app's own share picker. Does not: read chat history, run with the
   screen off, sign you in.

### B. Mac only — macOS 14 or later

1. Install the macOS build (see [Install](#install)). Grant the launching terminal
   **Privacy & Security → Screen & System Audio Recording** (reads) and **Accessibility**
   (input), and restart the terminal when macOS asks.
2. Works: read with Apple Vision OCR (offline, no key), index Chats and Friends, open closed
   rooms by exact name, login assist, verified sends. Does not: scan the separate Open Chat
   tab. Intel builds have no RapidOCR (Vision still covers reads).

### C. Windows only — Windows 10/11 x64

1. Unzip the Windows build to `%LOCALAPPDATA%\kakaocli\` (see [Install](#install)). The zip
   carries `kakaocli.exe` and the official Microsoft ONNX Runtime DLLs for local OCR.
   SmartScreen warns about unsigned builds. Install the Korean OCR language capability if
   `doctor` reports it absent.
2. Works: read with RapidOCR or Windows.Media.Ocr (both offline), index Chats and Friends,
   open a closed room whose exact row is visible, login assist, verified sends. Does not:
   scan the separate Open Chat tab. Versions without a known layout are read-only (verified
   against KakaoTalk 26.10.0.5364).

### D. A mix — phone plus one or more computers

Follow path A for the phone and B or C for each computer. Each device gets its own
`config.toml`, index cache and send switch; `kakaocli status` on each device shows which
account is signed in there. Reads never cross devices: a chat open on the phone is read with
`--android`, a chat on the Mac with the plain command.

## Install

Prebuilt binaries are on the [v0.1.0 release](../../releases/tag/v0.1.0) page. Only the
platforms below were actually run; everything else is build-from-source.

With a Rust toolchain (macOS, Linux):

```sh
cargo install kakaocli
```

On Windows use the release zip below: it carries the ONNX Runtime DLLs that RapidOCR needs.

### macOS (Apple silicon and Intel, universal)

```sh
curl -L https://github.com/elfenomenokim/kakaocli/releases/download/v0.1.0/kakaocli-0.1.0-macos-universal.tar.gz | tar xz
mv kakaocli ~/.local/bin/
```

### Windows x64

Download [kakaocli-0.1.0-windows-x64.zip](https://github.com/elfenomenokim/kakaocli/releases/download/v0.1.0/kakaocli-0.1.0-windows-x64.zip)
and unzip it to `%LOCALAPPDATA%\kakaocli\`. The zip carries the official ONNX Runtime DLLs
and their license; without the DLLs every read engine except RapidOCR still works.

Checksums for every asset are in `SHA256SUMS.txt` on the release page.

### Build from source

Rust 1.89+ (`cargo build --release --locked`). Windows also needs the MSVC C++ build tools;
bundle `onnxruntime.dll` and `onnxruntime_providers_shared.dll` from the
[Microsoft.ML.OnnxRuntime 1.26.0 NuGet package](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.26.0)
beside the exe (package SHA-256 `50cc3772668f04b8373ad65a36793f94699bc4e818f6e691fc68f1578c38ce42`),
and include the package license when redistributing them.

## Quick start

Output below is from a real run against an Android tablet (paths shortened). First run
`kakaocli setup` to detect the machine and write `config.toml` from your own answers;
`--check` prints the detection without writing.

```console
$ kakaocli setup --check
platform: macos aarch64
desktop: no installed KakaoTalk
native OCR: yes
RapidOCR: available
android: adb=yes devices=<phone>:5555
keys: gemini=- jev=- kakao=-
current: send_enabled=false agent_only=false idle_seconds=120

$ kakaocli doctor
platform: macos
ocr_order: ["apple-vision","rapidocr-onnx"]
send_enabled: false
gemini_ocr: absent — conversation OCR; sends a cropped conversation image
...
```

Desktop (Mac or Windows): sign in once, then cache names and read.

```sh
kakaocli keys set kakao     # prompts for your Kakao ID and password without echo
kakaocli login              # completes sign-in; approve the phone prompt if asked
kakaocli index --refresh    # caches room and friend names locally
kakaocli chats
kakaocli read --chat "Example chat" --json
kakaocli send --chat "Example chat" --text "Hello" --dry-run
```

Android: the same verbs with `--android` (and `--serial` when several devices are attached).
No `login` — you sign in on the phone itself.

```console
$ kakaocli --android chats
Fenok
IBK기업은행
LG유플러스 만족도조사
롯데잇츠
카카오계정
카카오톡 지갑
페오펫

$ kakaocli --android read --chat "Fenok"
오후 4:02 me: kakaocli 데모 준비 중
오후 4:02 me: Hello from kakaocli!
오후 4:03 me: 이 채팅은 CLI가 읽고 씁니다
...

$ kakaocli --android send --self --chat "Fenok" --text "Hello from kakaocli!"
chat: Fenok
text: Hello from kakaocli!
route: kakao-picker
appeared: true
```

Sends stay disabled until `send_enabled = true` in the config. Try `--dry-run`, then your
self-chat, before messaging anyone else. `read --watch --since-last` streams new lines as
JSONL. `status` shows the app version and which account is signed in on that device.

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/diagrams/command-flow.dark.svg">
  <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/diagrams/command-flow.light.svg" alt="Flow: a command picks the platform, captures the window or dumps UI nodes, runs the OCR chain, resolves the room, passes the draft guard, sends, and reports the read-back">
</picture>

Every send passes the same guard chain: the exact room must verify, the composer must be
empty and focused, the pasted text is read back before Enter, a rate limit spans CLI
invocations, and an idle/unlocked check keeps the CLI from typing while a person uses the
machine. `enter_dispatched` / `appeared` are read-backs, not delivery confirmations.

## Measured on our own devices

December 2026, release build, visible-conversation reads and verified sends.

| Host | Command | Time |
|---|---|---|
| Mac mini M4 | desktop read | 0.3–0.4 s |
| Mac mini M4 | desktop send | ~2 s |
| Windows 11 laptop | send | 1.2–1.9 s |
| Galaxy Tab S8 Ultra | chats | ~4–5 s |
| Galaxy Tab S8 Ultra | send | ~12 s |
| iPlay 60 tablet | chats | ~9 s |

Android times are dominated by the share-picker round trip; desktop reads are one capture
plus OCR.

## Optional providers

Nothing here is required, and nothing assumes a specific host, file or account: every
provider is off until you set its key, and the CLI works end to end without any of them.

| Provider | Setups | What it adds | Without it |
|---|---|---|---|
| Apple Vision (built into macOS) | B, D | Native offline OCR | — always present on macOS |
| Windows.Media.Ocr (built into Windows) | C, D | Native offline OCR | install the Korean OCR capability |
| RapidOCR ONNX (bundled DLLs on Windows; one ~23 MB model download, SHA-256-verified) | B, C, D | Local PP-OCR: first choice on Windows, backup on macOS | `--no-rapidocr` or `rapidocr_enabled = false` |
| Gemini key (`GEMINI_API_KEY`) | all | Cloud transcription for hard frames; sends a cropped conversation image to Google. `GEMINI_OCR_MODEL` overrides the model; a key listed in `GEMINI_API_KEY_EXCLUDE` is never used | local OCR only; `--no-gemini` opts out per command |
| Jev key (`TYPESAFE_API_KEY` / `JEV_API_KEY`) | all | Tie-breaks ambiguous room names and sender sides | the CLI asks for an exact name instead of guessing |
| Gemini Decision (`GEMINI_DECISION_API_KEY`, falls back to the Gemini key) | all | Same tie-breaks when no Jev key is set | same |

Only anonymous match features or bubble geometry leave the device for a tie-break — never
room names, message text or the index. `kakaocli keys set gemini|jev|kakao` prompts without
echo and stores keys in the OS credential store (Keychain, Credential Manager, Secret
Service), falling back to a private file next to the config (mode `0600`, owner-only ACL).
Lookup order is environment → stored key → `key_files` in your own config. `keys list` and
`doctor` report sources, never values.

## Reference

Commands: `setup`, `doctor`, `status`, `login`, `index`, `chats`, `friends`,
`open-chats`, `read`, `send`, `start`, `quit`, `keys`. Global flags: `--android`,
`--serial`, `--config`, `--no-rapidocr`, `--no-gemini`, `--idle-seconds`,
`--format text|json|jsonl` (`--json` is a shortcut).

`~/.config/kakaocli/config.toml` on macOS/Linux, `%LOCALAPPDATA%\kakaocli\config.toml` on
Windows (`--config` overrides):

```toml
send_enabled = false        # sends stay off until you opt in
idle_seconds = 120          # never type while a person used the PC this recently
agent_only = false          # true only on a dedicated automation desktop
rapidocr_enabled = true
native_ocr_timeout_ms = 2000
send_interval_seconds = 3
send_burst = 3
# key_files = ['keys.env']  # NAME=value lines, relative to this file or absolute
# rapidocr_model_dir = '/path/to/verified/model/cache'
```

Environment: `KAKAOTALK_ID` / `KAKAOTALK_PASSWORD` (login), `GEMINI_API_KEY`,
`GEMINI_API_KEY_EXCLUDE`, `GEMINI_OCR_MODEL`, `GEMINI_DECISION_API_KEY`,
`GEMINI_DECISION_MODEL`, `TYPESAFE_API_KEY` / `JEV_API_KEY`, `KAKAOCLI_GEMINI_OCR=off`,
`ANDROID_SERIAL`.

## Limits

- Reads return only the visible conversation. Times and senders can come back `null`;
  repeated identical lines are not unique message IDs.
- Windows layout is verified against KakaoTalk 26.10.0.5364; a version without a known
  profile is read-only. macOS needs no per-version profile.
- Small or low-contrast text, stickers and lettering inside images are not transcribed.
- One desktop sign-in per account is Kakao's rule, not ours; `login --confirm-logout`
  accepts a verified takeover prompt, nothing more.
- Android: tested on two tablets in portrait; other phone models, landscape and custom
  chat folders are untested. The CLI never unlocks the phone.
- Linux has no desktop KakaoTalk driver; the binary there builds for the Android path.

## Privacy

The CLI saves no message text and no screenshots. Incremental reads store a SHA-256 of the
last recognized line per hashed chat key; the send rate file holds one timestamp. To run
fully offline: cache the RapidOCR models once (or `--no-rapidocr`), set
`KAKAOCLI_GEMINI_OCR=off`, and configure no cloud decision key.

## Contributing

Issues and PRs welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). Build and test with
`cargo build --release --locked` and `cargo test`; say which platform you ran.

## License

[MIT](LICENSE). **Unofficial: not affiliated with, endorsed by, or sponsored by Kakao.**
KakaoTalk is a trademark of Kakao Corp. Automating your own account may violate the app's
terms of service; you are responsible for how you use this tool.

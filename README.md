<div align="center">

<img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/logo.svg" width="96" height="96" alt="A yellow speech bubble with a terminal prompt inside">

# kakaocli

**Read and send KakaoTalk messages from your terminal — in the app you already use, on the Mac, Windows PC or Android phone you already own.**

[한국어](README.ko.md) · Rust 1.89+ · Unofficial

[![crates.io](https://img.shields.io/crates/v/kakaocli)](https://crates.io/crates/kakaocli) [![license](https://img.shields.io/github/license/elfenomenokim/kakaocli)](LICENSE)

[What you get](#what-you-get) · [Why](#why) · [Safety](#safety-what-it-does-and-does-not-touch) · [Install](#install) · [Quick start](#quick-start) · [Commands](#commands) · [Where it works](#where-it-works) · [FAQ](#faq)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/demo-dark.gif">
    <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/demo-light.gif" width="900" alt="Feature demo: kakaocli setup --check, doctor, chats, read, a verified send to the test account's own self chat, and the supported platforms">
  </picture>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/send.gif" width="300" alt="The tablet's own screen while kakaocli --android send delivers the message into the self chat">
  <br>
  <em>The same send, seen on the device screen: the message lands in KakaoTalk.</em>
</p>

kakaocli reads your chats from the KakaoTalk app you are already signed in to and, if you allow
it, sends a message to the exact room you name. One command, one answer, JSON if you want it, so a
script, a cron job or an AI agent can read your own chats without anyone sharing a password.
Nothing is installed on the phone.

## What you get

- **Read a room from the terminal.** `kakaocli read --chat "Project team"` prints the newest messages as text, JSON or JSONL. `--since-last` and `--watch` give you only what is new.
- **The original text on a Mac or Windows PC.** Text, sender and time come straight from KakaoTalk, without screen recognition, one message per bubble. `--since 09:00` reads only today's messages from that time on.
- **Send a message, guarded.** Off by default. When you turn it on, every send is tied to the exact room, rate-limited, and refused when anything looks unsafe (see [Safety](#safety-what-it-does-and-does-not-touch)).
- **Or only prepare it.** `send --draft` puts the text, or on Windows the files, into the room and stops. You look and press the send button yourself.
- **Find rooms the way you think of them.** Exact name, prefix, substring or Korean initial consonants (`ㅎㄱㄷ`), from a local name index. Ambiguous? It stops and lists candidates; it never guesses a recipient.
- **Works on the device you have.** Android phone/tablet over adb, a Mac, or a Windows PC — each independent, no account, API key or cloud service required.
- **Tells you when it is unsure.** Times and senders come back `null` rather than invented; `doctor` says exactly which permission or engine is missing.

## Why

KakaoTalk shows your messages in its app and gives a script no way in. The official API is for services, not for your own chats, and protocol clients sign in to your account in the app's place. kakaocli takes the remaining route: it works with the window you already have open.

| | kakaocli | [Kakao Talk Message API](https://developers.kakao.com/docs/latest/ko/kakaotalk-message/common) | LOCO protocol libraries such as [node-kakao](https://github.com/storycraft/node-kakao) |
|---|---|---|---|
| Made for | your own chats, from a script or an agent | a service whose users message each other | clients that replace the app |
| Reads your chats | the newest part of a room (up to eight screens on a Mac or PC, one on Android) | no, it sends | yes |
| Sends to | the exact room you name | yourself, or friends who use the same service, with Kakao's permission | any room |
| Sign-in | the app you are signed in to | Kakao Login in your registered app | your account, outside the official app |
| Cost of the approach | needs an unlocked screen or a connected phone, and where OCR has to step in it can misread | app registration and review | speaks an unofficial protocol |

## Safety: what it does and does not touch

**It does not:** log in to Kakao's servers, speak Kakao's protocol, read or copy chat-history files, or bypass the app. (KakaoTalk itself still talks to Kakao as usual.) It sees what a person using the window would see.

**It does:**

- **Read only the conversation in the one KakaoTalk window** it was asked about, never another room or app. [Where a read stops](#where-a-read-stops) has the extent.
- **Refuse to send** until you set `send_enabled = true` in your config. `--draft` works without it, because it never sends. `--dry-run` shows what would be sent without touching the app or the clipboard.
- **Verify before it types.** Desktop: the exact room window must be the one named and the message field must be empty (it will not overwrite an unsent draft); the text is read back from the field before Enter. Android: the room must be an exact title row in Kakao's own share picker. All platforms: a cross-invocation rate limit, and on desktop an unlocked-screen check.
- **Never claim delivery it did not see.** After Return a desktop send reads the room again for up to 2.5 s and sets `delivery_verified: true` only when the exact sent text is there: on Windows one more time than before in KakaoTalk's own copy of the room, on a Mac (and on Windows without a copy) in your newest bubble by local OCR. Otherwise it reports `false` with a `delivery_note` reason. An Android send reports `appeared` after reading the room back. Read the room afterwards if it matters.
- **Keep secrets out of output.** Optional keys live in the OS credential store (or an owner-only file); `keys list` and `doctor` print where a key comes from, never the key.
- **Stay local by default.** Optional cloud helpers (Gemini, Jev) are off until you add a key. Gemini transcription, if you enable it, uploads a cropped image of the conversation to Google; tie-break helpers receive only anonymous match features, never room names or message text.

Details: [Privacy](#privacy), [Limits](#limits), [SECURITY.md](SECURITY.md).

## Install

Pick one. Releases are on the [v0.1.13 page](../../releases/tag/v0.1.13); checksums for every file are in `SHA256SUMS.txt` there.

| You use | Install |
|---|---|
| **macOS** (Apple silicon or Intel, one universal binary) | `curl -L https://github.com/elfenomenokim/kakaocli/releases/download/v0.1.13/kakaocli-0.1.13-macos-universal.tar.gz \| tar xz && mv kakaocli ~/.local/bin/` |
| **Windows x64** | Download [kakaocli-0.1.13-windows-x64.zip](https://github.com/elfenomenokim/kakaocli/releases/download/v0.1.13/kakaocli-0.1.13-windows-x64.zip) and unzip to `%LOCALAPPDATA%\kakaocli\`. It carries the official Microsoft ONNX Runtime DLLs for local OCR. |
| **Any OS with Rust** (Android path on Linux) | `cargo install kakaocli` (Rust 1.89+). On Windows prefer the zip: it bundles the DLLs RapidOCR needs. |
| **From source** | `cargo build --release --locked`. Windows also needs the MSVC C++ build tools and `onnxruntime.dll` + `onnxruntime_providers_shared.dll` from the [Microsoft.ML.OnnxRuntime 1.26.0 NuGet package](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.26.0) (package SHA-256 `50cc3772668f04b8373ad65a36793f94699bc4e818f6e691fc68f1578c38ce42`) beside the exe; include the package license if you redistribute them. |

Android needs [Android platform tools](https://developer.android.com/tools/releases/platform-tools) (`adb`) on the computer that runs kakaocli; nothing is installed on the phone.

Which builds were actually run is listed in [Where it works](#where-it-works). Anything not listed there is built, not tested.

## Quick start

`kakaocli setup` detects your machine and writes a `config.toml` from your answers (`--check` only prints what it found).

### Android phone or tablet

1. On the device: **Developer options → USB debugging**, connect it, and allow the computer. `adb devices` must show `device`, not `unauthorized`. (Wireless works too: `adb pair`, `adb connect`.)
2. Run:

```console
$ kakaocli setup
$ kakaocli --android chats
Fenok
IBK기업은행
롯데잇츠
...

$ kakaocli --android read --chat "Fenok"
오후 4:02 me: kakaocli 데모 준비 중
오후 4:02 me: Hello from kakaocli!
...
```

3. To send, set `send_enabled = true` in the config, try `--dry-run`, then message **your own self chat** first:

```console
$ kakaocli --android send --self --chat "Fenok" --text "Hello from kakaocli!"
chat: Fenok
text: Hello from kakaocli!
route: kakao-picker
appeared: true
```

Use `--serial SERIAL` (or `ANDROID_SERIAL`) when several devices are attached. No `login` step: you sign in on the phone yourself.

### Mac or Windows PC

1. Sign in to the KakaoTalk desktop app. **macOS:** allow your terminal under *Privacy & Security → Screen & System Audio Recording* and *Accessibility*, then reopen it. **Windows:** if `doctor` says the Korean OCR capability is absent, install it.
2. Run:

```sh
kakaocli setup
kakaocli doctor                       # every line should answer without an error
kakaocli index --refresh              # cache room and friend names locally
kakaocli chats
kakaocli read --chat "Example chat" --json
kakaocli send --chat "Example chat" --text "Hello" --dry-run
```

If the app is signed out, `kakaocli login` can fill the app's own login window from an ID and password you stored with `kakaocli keys set kakao`, and waits for the phone approval if Kakao asks. Signing in on a computer signs out Kakao's previous PC session (Kakao's rule); `login --confirm-logout` accepts that prompt and nothing else.

## Commands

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

Every command takes `--json` (or `--format json|jsonl`), `--android [--serial SERIAL]` and `--config FILE`.

**Finding the right room.** `--chat` is matched exactly first, then by prefix, substring and Korean initial consonants (초성) against the local index. If several rooms tie and you configured Jev or Gemini Decision, it asks that helper to pick (anonymous features only); otherwise it stops with the candidates. On a desktop, a room that is not open is opened from the Chats or Friends list by its indexed name.

### How it reads

| | Source of the text | When that fails |
|---|---|---|
| macOS | Text, sender and time that KakaoTalk gives macOS Accessibility | One screen by OCR, and `note` says so (Apple Vision, then RapidOCR) |
| Windows | KakaoTalk's own "select all" and "copy" in the message list of that room | One screen by OCR, and `note` says why (RapidOCR, then Windows.Media.Ocr) |
| Android | The UI tree over adb | Screenshot OCR |

KakaoTalk gives no text for a date divider, so on a Mac that one strip is captured and read when the date matters. With a Gemini key, Gemini reads only the frames local OCR reads weakly. `provider` in the JSON names the source (`kakaotalk-accessibility` for the original text on a Mac, `kakaotalk-copy` on Windows).

On Windows the copied text is on the clipboard for a few milliseconds; then your own text is back. The room can be covered or minimized, and no window comes to the front. OCR reads the room instead when:

- the clipboard holds more than text (a picture, files); it is left untouched
- you keep typing in KakaoTalk without a pause: a read goes into the first gap of 0.3 s between your keys and waits at most 2 s for one (`--watch` tries again in its next round instead)
- the room shows no single message list, KakaoTalk copies nothing, or the copy has a form kakaocli does not know (KakaoTalk in English, for example)

A read looks like this (example from a Mac):

```text
오전 9:12 Minsu: The slides for today are up
오전 9:12 Minsu: [파일] slides.pdf
오전 9:14 Jieun: [답장] Got it, thanks
오전 9:15 me: [사진]
```

`[파일]` is a file, `[답장]` a reply (Mac only), `[사진]` a photo, `[동영상]` a video on Windows and `[이모티콘]` an emoticon.

### Where a read stops

Android, and any read by OCR, takes the one visible screen. A Mac or Windows PC starts at the newest message and goes back until the first of these:

| Command | Stops at |
|---|---|
| `read` | the last-read message or the start of today; the newest screen is always shown |
| `read --since HH:MM` | that time today; the last-read message does not stop it |
| `read --since-last`, `--watch` | the last-read message, also past midnight |
| all of them | eight screens or 60 rows |

- `stop_reason` in the JSON says why it stopped; `screens_read`, `first_time` and `last_time` say how far it got.
- When the last-read message cannot be found, it returns `anchor_found: false` instead of guessing what is new. A plain `read` sets a new starting point.
- A position saved on a Mac by 0.1.10 or older, or on Windows by 0.1.11 or older, is not recognized. After the update, run a plain `read` once per room.
- A read by OCR on Windows keeps its own position. The next read by copy goes on from the last copy.

## How it works

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/diagrams/command-flow.dark.png">
  <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/diagrams/command-flow.light.png" width="640" alt="Flow: the command finds the room and reads KakaoTalk's own text, OCR or UI nodes depending on the platform. A send passes the draft guard and is checked by reading the room again">
</picture>

What each platform checks before it sends:

| Check | macOS | Windows | Android |
|---|:-:|:-:|:-:|
| `send_enabled = true` (not for `--draft`) | ✓ | ✓ | ✓ |
| Exact room (title) | window title | window title | exact row in Kakao's share picker |
| Message field empty | ✓ | ✓ | n/a (picker route) |
| Text verified before Enter | field value read back | paste read back, clipboard restored | n/a |
| Files | n/a | number and send button read in KakaoTalk's own dialog | n/a |
| Clipboard | not used (types one line, sets several) | pasted then restored; a non-text clipboard is never overwritten (text is typed or inserted instead); not used for files | not used |
| Unlocked-screen check (no idle wait) | ✓ | ✓ | refuses a secure-locked phone |
| Rate limit (`send_interval_seconds`, `send_burst`) | ✓ | ✓ | ✓ |
| Delivery confirmed | room read-back (`delivery_verified`) | room read-back (`delivery_verified`) | `appeared` read-back |

## Where it works

Plain status, not hopes. "Tested" means we ran the release build against a real KakaoTalk.

| Setup | Status |
|---|---|
| macOS, Apple silicon (Mac mini M4), KakaoTalk 26.9.0 in Korean | Tested: read, send |
| Windows 11 x64 laptop, KakaoTalk 26.10.0.5364 | Tested: read, send |
| Windows 11 x64 desktop, KakaoTalk 26.11.0.5380 | Tested: read. Sending is enabled (same measured layout as 26.10); no live send recorded yet. Other KakaoTalk versions are **read-only** (no known send layout) |
| Windows 10 x64 desktop, KakaoTalk 26.11.0.5380 in Korean, 100 % scale | Tested: read by copy, also covered and minimized; send into an open room |
| Android tablet: Galaxy Tab S8 Ultra (portrait) | Tested: chats, read, send |
| Android tablet: iPlay 60 (portrait) | Tested: chats. Other commands: no result recorded here |
| Android foldable: Galaxy Z Fold4, KakaoTalk 26.10.2, kakaocli 0.1.1 | **Cover panel** tested: chats, read, self-chat send. **Main panel** tested: chats, read (no send). The main panel was opened by a software override; **the phone was not physically unfolded.** |
| Android phones (other models), landscape, custom chat folders | Not tested |
| macOS on Intel, Windows on ARM | Built or expected to work; **not tested** |
| Linux | No desktop KakaoTalk driver; the Android path builds there but is not tested by us |
| Open Chat tab scan on desktop | Not supported (Android `open-chats` lists joined rooms) |

Measured on our own devices, December 2026, release build:

| Host | Command | Time |
|---|---|---|
| Mac mini M4 | desktop read, room window open | 0.5–0.9 s for what is new, ~2 s for eight screens |
| Mac mini M4 | desktop read, opening a closed room | 5–11 s |
| Mac mini M4 | desktop send | ~2 s |
| Windows 10 desktop | read, room window open | 0.1 s for what is new, ~0.3 s for eight screens |
| Windows 10 desktop | read, opening a closed room | 2–10 s |
| Windows 11 laptop | send | 1.2–1.9 s |
| Galaxy Tab S8 Ultra | chats / send | ~4–5 s / ~12 s |
| iPlay 60 tablet | chats | ~9 s |

Android times are dominated by the share-picker round trip.

## FAQ

**Is this allowed?** It is unofficial and not affiliated with Kakao. It drives your own signed-in app, but automating an account may still break KakaoTalk's terms of service; that risk and the responsibility are yours.

**Does it need my Kakao password?** No, except for the optional desktop `login` helper, which fills an ID and password you stored with `keys set kakao` into the app's own login window. Reading and sending never need it.

**Why does it only see part of a long chat?** It reads the app's window, not a stored history. [Where a read stops](#where-a-read-stops) says how far it goes.

**What if it picks the wrong room?** It should refuse instead. A send into any room other than the verified one is a defect we treat as a security issue; report it privately ([SECURITY.md](SECURITY.md)).

**Can it unlock my phone?** No. It wakes the screen and swipes away a plain (non-secure) lock screen; it stops with an error if a PIN, pattern or password lock is set.

**Can two devices use it at once?** Yes, each with its own install, config, index and `send_enabled` switch; nothing syncs. Remember Kakao allows one desktop sign-in per account.

**Why are some lines missing or wrong?** A Mac or Windows PC uses KakaoTalk's own text, and what KakaoTalk does not give is missing. When OCR has to read the screen, it can misread letters or miss lines; `note` says so. [Limits](#limits) has the list. Output marks what it could not determine instead of guessing.

**Do I need Gemini or Jev?** No. Everything works without any key; they only help with hard frames and ambiguous room names.

## Optional providers

All off until you add a key; the CLI works end to end without any of them.

| Provider | What it adds | Without it |
|---|---|---|
| Apple Vision (built into macOS) | Offline OCR | always present on macOS |
| Windows.Media.Ocr (built into Windows) | Offline OCR | install the Korean OCR capability |
| RapidOCR ONNX (bundled DLLs on Windows; one ~23 MB model download, size- and SHA-256-verified) | Local PP-OCR: first choice on Windows, backup on macOS Apple silicon | `--no-rapidocr` or `rapidocr_enabled = false` |
| Gemini (`GEMINI_API_KEY`) | Cloud transcription for hard frames; **sends a cropped conversation image to Google**. `GEMINI_OCR_MODEL` overrides the model; keys in `GEMINI_API_KEY_EXCLUDE` are never used | local OCR only; `--no-gemini` per command, `KAKAOCLI_GEMINI_OCR=off` globally |
| Jev (`TYPESAFE_API_KEY` / `JEV_API_KEY`) | Tie-breaks ambiguous room names and sender sides | asks for an exact name |
| Gemini Decision (`GEMINI_DECISION_API_KEY`, falls back to the Gemini key) | The same tie-breaks when no Jev key is set | same |

`kakaocli keys set gemini|jev|kakao` prompts without echo and stores the key in the OS credential store (Keychain, Credential Manager, Secret Service), falling back to a private file next to the config (mode `0600`, owner-only ACL). Lookup order: environment → stored key → `key_files` in your config.

## Reference

Global flags: `--android`, `--serial`, `--config`, `--no-rapidocr`, `--no-gemini`, `--format text|json|jsonl` (`--json` is a shortcut). `--idle-seconds` is still accepted for older callers and changes nothing.

Config: `~/.config/kakaocli/config.toml` on macOS/Linux, `%LOCALAPPDATA%\kakaocli\config.toml` on Windows (`--config` overrides). Unknown keys are rejected.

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

Environment: `KAKAOTALK_ID` / `KAKAOTALK_PASSWORD` (login), `GEMINI_API_KEY`, `GEMINI_API_KEY_EXCLUDE`, `GEMINI_OCR_MODEL`, `GEMINI_DECISION_API_KEY`, `GEMINI_DECISION_MODEL`, `TYPESAFE_API_KEY` / `JEV_API_KEY`, `KAKAOCLI_GEMINI_OCR=off`, `ANDROID_SERIAL`.

## Limits

**All platforms**

- Reads return only the newest part of a room. Times and senders can be `null`; repeated identical lines carry no ID to tell them apart.
- One desktop sign-in per account is Kakao's rule, not ours.
- A send is one message of at most 4000 UTF-16 units; on Android it is one line. Without Screen Recording (macOS) or without a readable room it cannot verify and reports `delivery_verified: false` with the reason. That does not mean that the message was lost: run `read` before you send again.
- `--draft` never overwrites what is in the message field. A second draft is refused until the first one is sent or removed.
- After `--draft` your previous window comes back to the front, so the prepared room can lie behind it.

**macOS**

- The message quoted above a reply and the title and description of a link preview are missing. The reply itself starts with `[답장]`, and the address of the link is there.
- A long message ends where the window cuts it, at about 500 characters. Line breaks become spaces.
- Photos, emoticons and files come out as `[사진]`, `[이모티콘]` and `[파일] name`. A kind it does not know comes out with its texts or as `[알 수 없는 메시지]`; join and leave notices are left out.
- `--since HH:MM` reads on to the date divider to make sure the times are today's. When eight screens or 60 rows end before a divider, they are taken as today's.
- Reads need the Accessibility and Screen Recording permissions. Not tried live: a Retina display and `--since-last` across midnight.
- The Intel build has no RapidOCR (Apple Vision is the fallback OCR).

**Windows**

- `--file` takes files of one folder; KakaoTalk's file window refuses more. With `--file --draft --text`, only the files are prepared and `text_pending` is `true`: press send in the dialog, then run `send --draft` with the text.
- Files and a text in one call count as two messages for the rate limit. Both places are taken at the start, or nothing is sent; with `send_burst = 1`, send them apart.
- `dialog_file_count` is checked against the number of your files. `dialog_file_names` is read by OCR and can have wrong letters.
- For several pictures KakaoTalk asks one more question (사진 묶어보내기). kakaocli does not answer it: it stops and says so. Send the pictures one by one, or use `--draft`.
- With a picture or files on the clipboard the message is sent, but it cannot be copied from the room, so a send can come back unverified.
- If KakaoTalk shows no file dialog after it took the files, kakaocli stops with an error and says that they may have been sent.
- Sends work on KakaoTalk 26.10.0.5364 and 26.11.0.5380 (both tested); other versions are read-only.
- When two rooms have the same name (your self chat and an open chat, for example), kakaocli opens neither: open the right one in KakaoTalk and run the command again. An open room is always used as it is.
- `send` into a room that is not open yet needs the layout of 26.11. Where it cannot read the whole search, it sends nothing and asks you to open the room first; `read` opens the first result and says so in `note`.
- A copy does not tell what kind of message a line is. A message that is only the word `사진`, `동영상` or `이모티콘`, or starts with `파일: `, comes out as `[사진]`, `[동영상]`, `[이모티콘]` or `[파일] name` also when a person typed it, and a reply looks like any other message.
- KakaoTalk may copy only about the first 500 characters of a long message and end it with `...`; `note` says when that can be the case. Line breaks become spaces. Join and leave notices and deleted messages are left out.
- Your own messages are `me` in your self chat, and elsewhere when the sender has the name of the signed-in account. In an open chat where you use another name, they come out under that name.
- Original text needs KakaoTalk in Korean and an unlocked desktop. Not tried live: a display scale other than 100 % and `--since-last` across midnight.
- A room under the Open Chat tab is found by its full name only; `index` and `chats` do not list that tab.
- By OCR, small or low-contrast text, stickers and text inside images are not read.

**Android and Linux**

- Android was tested only on the tablets above in portrait and on the Fold4 as its row says. The CLI wakes the screen and may launch KakaoTalk; it does not defeat a secure lock.
- The first account read needs the phone awake and unlocked. Later reads answer from the last profile, marked `cached`, also when the app is closed.
- Linux has no desktop driver.

## Privacy

Message text and screenshots are not saved. This is what stays in your config directory:

| What | Content |
|---|---|
| Read position | per hashed chat key, a SHA-256 of the last line; on macOS and Windows a shortened SHA-256 of sender, time and text for each of the last eight messages (more when the last text was repeated) |
| Send rate | one timestamp |
| Room index | room and friend names |
| `account.json` | the signed-in account's name, email and phone from desktop `status`, up to seven days; read from the app's window on macOS and the app's small account list on Windows, not from chat data |
| Android profile | only with `status --refresh-account`, keyed by a hash of the adb serial, up to seven days |

Android `status` reads the KakaoTalk account from Android's account list without saving it.

A Windows read uses the clipboard as said in [How it reads](#how-it-reads). The copied conversation is there too briefly for the clipboard history (Win+V): it recorded none of 72 test copies. Your own text, when it is put back, is marked to stay out of the history and the cloud clipboard, so it is not recorded a second time.

To run fully offline: cache the RapidOCR models once (or `--no-rapidocr`), set `KAKAOCLI_GEMINI_OCR=off`, and configure no cloud decision key.

## Contributing

Issues and PRs welcome — see [CONTRIBUTING.md](CONTRIBUTING.md). Build and test with `cargo build --release --locked` and `cargo test --locked`; say which platform you ran.

## License

[MIT](LICENSE). **Unofficial: not affiliated with, endorsed by, or sponsored by Kakao.** KakaoTalk is a trademark of Kakao Corp. Automating your own account may violate the app's terms of service; you are responsible for how you use this tool.

# How it reads

[Back](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [한국어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/reading.md)

| | Source of the text | When that fails |
|---|---|---|
| macOS | Text, sender and time that KakaoTalk gives macOS Accessibility | One screen by OCR, and `note` says so (Apple Vision, then RapidOCR) |
| Windows | KakaoTalk's own "select all" and "copy" in the message list of that room | One screen by OCR, and `note` says why (RapidOCR, then Windows.Media.Ocr) |
| Android | The UI tree over adb | Screenshot OCR |

KakaoTalk gives no text for a date divider, so on a Mac that one strip is captured and read when the date matters. With a Gemini key, Gemini reads only the frames local OCR reads weakly. `provider` in the JSON names the source (`kakaotalk-accessibility` for the original text on a Mac, `kakaotalk-copy` on Windows).

On Windows the copied text is on the clipboard for a few milliseconds; then your own text is back. The room can be covered or minimized, and no window comes to the front. OCR reads the room instead when:

- the clipboard holds more than text (a picture, files); it is left untouched
- you keep typing in KakaoTalk without a pause: a read goes into the first gap of 0.3 s between your keys and waits at most 2 s for one (`--watch` tries again in its next round instead)
- the room shows no single message list, KakaoTalk copies nothing, or the copy has a form katokbridge does not know (KakaoTalk in English, for example)

A read looks like this (example from a Mac):

```text
오전 9:12 Minsu: The slides for today are up
오전 9:12 Minsu: [파일] slides.pdf
오전 9:14 Jieun: [답장] Got it, thanks
오전 9:15 me: [사진]
```

`[파일]` is a file, `[답장]` a reply (Mac only), `[사진]` a photo, `[동영상]` a video on Windows and `[이모티콘]` an emoticon.

## Where a read stops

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
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/diagrams/command-flow.dark.png">
  <img src="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/diagrams/command-flow.light.png" width="640" alt="Flow: the command finds the room and reads KakaoTalk's own text, OCR or UI nodes depending on the platform. A send passes the draft guard and is checked by reading the room again">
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

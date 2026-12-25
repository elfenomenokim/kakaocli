# Safety and what is stored

[Back](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [한국어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/privacy.md)

**When Claude or Codex reads a room,** the messages go to that AI company. "Local" below is about katokbridge itself.

**It does not:** log in to Kakao's servers, speak Kakao's protocol, read or copy chat-history files, or bypass the app. (KakaoTalk itself still talks to Kakao as usual.) It sees what a person using the window would see.

**It does:**

- **Read only the conversation in the one KakaoTalk window** it was asked about, never another room or app. [Where a read stops](https://github.com/elfenomenokim/katokbridge/blob/main/docs/reading.md#where-a-read-stops) has the extent.
- **Refuse to send** until you set `send_enabled = true` in your config. `--draft` works without it, because it never sends. `--dry-run` shows what would be sent without touching the app or the clipboard.
- **Verify before it types.** Desktop: the exact room window must be the one named and the message field must be empty (it will not overwrite an unsent draft); the text is read back from the field before Enter. Android: the room must be an exact title row in Kakao's own share picker. All platforms: a cross-invocation rate limit, and on desktop an unlocked-screen check.
- **Never claim delivery it did not see.** After Return a desktop send reads the room again for up to 2.5 s and sets `delivery_verified: true` only when the exact sent text is there: on Windows one more time than before in KakaoTalk's own copy of the room, on a Mac (and on Windows without a copy) in your newest bubble by local OCR. Otherwise it reports `false` with a `delivery_note` reason. An Android send reports `appeared` after reading the room back. Read the room afterwards if it matters.
- **Keep secrets out of output.** Optional keys live in the OS credential store (or an owner-only file); `keys list` and `doctor` print where a key comes from, never the key.
- **Stay local by default.** Optional cloud helpers (Gemini, Jev) are off until you add a key. Gemini transcription, if you enable it, uploads a cropped image of the conversation to Google; tie-break helpers receive only anonymous match features, never room names or message text.

Details: [Privacy](https://github.com/elfenomenokim/katokbridge/blob/main/docs/privacy.md#what-is-stored), [Limits](https://github.com/elfenomenokim/katokbridge/blob/main/docs/limits.md), [SECURITY.md](https://github.com/elfenomenokim/katokbridge/blob/main/SECURITY.md).

## What is stored

Message text and screenshots are not saved. This is what stays in your config directory:

| What | Content |
|---|---|
| Read position | per hashed chat key, a SHA-256 of the last line; on macOS and Windows a shortened SHA-256 of sender, time and text for each of the last eight messages (more when the last text was repeated) |
| Send rate | one timestamp |
| Room index | room and friend names |
| `account.json` | the signed-in account's name, email and phone from desktop `status`, up to seven days; read from the app's window on macOS and the app's small account list on Windows, not from chat data |
| Android profile | only with `status --refresh-account`, keyed by a hash of the adb serial, up to seven days |

Android `status` reads the KakaoTalk account from Android's account list without saving it.

A Windows read uses the clipboard as said in [How it reads](https://github.com/elfenomenokim/katokbridge/blob/main/docs/reading.md). The copied conversation is there too briefly for the clipboard history (Win+V): it recorded none of 72 test copies. Your own text, when it is put back, is marked to stay out of the history and the cloud clipboard, so it is not recorded a second time.

To run fully offline: cache the RapidOCR models once (or `--no-rapidocr`), set `KATOKBRIDGE_GEMINI_OCR=off`, and configure no cloud decision key.

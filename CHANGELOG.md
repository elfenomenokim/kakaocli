# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
`MAJOR.MINOR.PATCH`.

## [Unreleased]

## [0.2.1] - 2026-12-26

No change in what the program does; the prebuilt files on the release page stay at 0.2.0.

### Added

- `server.json` for the official MCP Registry. It starts `katokbridge mcp`, with sending off.

### Changed

- `serde` is locked to 1.0.230, because 1.0.229 was withdrawn from crates.io.

## [0.2.0] - 2026-12-26

The tool is now called **katokbridge**. It was kakaocli.

### Added

- `katokbridge mcp` connects Claude, Codex and other AI apps: they can check the status, list rooms,
  read a room and leave a draft. Sending is offered only with `mcp --allow-send` and
  `send_enabled = true`. `--android mcp` serves the phone, without drafts.
- `install.ps1` (Windows) and `install.sh` (macOS) install the latest release and check its checksum.

### Changed

- The command, the release files and the crate are named katokbridge. An existing `kakaocli` settings
  folder, model cache and stored keys are still used, and so is `KAKAOCLI_GEMINI_OCR`. The Mac installer
  points an existing `kakaocli` in the same folder to the new program.
- `KAKAOCLI_DEBUG` is now `KATOKBRIDGE_DEBUG`.
- New README in both languages. Commands, limits, tested devices and privacy moved to `docs/` and `docs/ko/`.

## [0.1.13] - 2026-12-24

### Added

- `send --draft` (macOS and Windows) puts the text into the empty message field of the exact room,
  reads it back and stops. Nothing is sent: you look at it and press the send button. The room and
  lock checks are the same as for a send, and a field that already holds a draft is refused. It does
  not need `send_enabled`. The JSON says `drafted: true` and `enter_dispatched: false`.
- `send --file PATH` (Windows), once for each file, gives files of one folder to KakaoTalk's own
  "파일 전송" dialog. With `--draft` it stops there and reports the number and the names the dialog
  shows; without it, it presses the dialog's send button and looks for the files in the room. Files
  go first, then the text. A file that is missing, empty or not readable is refused before KakaoTalk
  is touched. The clipboard is not used for files. Files and a text in one call take two places of the
  rate limit at the start. When the text fails after the files went, the error says so.
- `send` takes text of several lines on macOS and Windows and sends it as one message. Android still
  takes one line and says so.

### Changed

- Windows: a send looks for its message in KakaoTalk's own copy of the room, not in a screenshot, so
  a message that arrived is no longer reported as unverified because OCR misread it. OCR is used only
  when there is no copy, for example with a picture or files on the clipboard.

### Fixed

- Windows: `send` into a minimized room restores it. It was refused as two rooms of one name.

## [0.1.12] - 2026-12-24

### Changed

- Windows `read` takes the exact text, sender and time of the messages from KakaoTalk's own copy of
  the room instead of recognizing a screenshot, also when the room is covered or minimized. It covers
  up to eight screens or 60 rows and loads older messages only when it needs them. `provider` is
  `kakaotalk-copy`. The text you had on the clipboard is put back; a clipboard with anything but text
  is left alone.
- With KakaoTalk in front, the copy goes into the first gap of 0.3 s between your keys. The cursor
  stays in the message field, and an unsent draft or a Hangul letter being composed is not touched.
- When the copy is not possible (keys that keep coming for 2 s, a picture on the clipboard, an
  unknown form), one screen is read by OCR and `note` gives the reason. `--watch` waits for its next
  round instead of using OCR while you type.
- `--since HH:MM` works on Windows, and the Windows read position is the same as on macOS: a hash for
  each of the last eight messages. A position saved by 0.1.11 or older is not recognized until a plain
  `read` stores a new one.
- `--watch` on Windows copies only when the picture of the room changed.

### Fixed

- Windows: `login` and `send` put your own clipboard text back. In every version up to 0.1.11 the
  password of a `login`, or the text of a `send`, stayed on the clipboard afterwards. If you used
  `login` on Windows, copy something else or clear the clipboard once.
- macOS `login` no longer refuses a clipboard that only mirrors another Apple device (Universal
  Clipboard).
- Windows: an OLE object whose program is gone, with nothing left to read, no longer counts as
  clipboard content: `login`, `send` and the copying `read` go on.
- Windows: when two rooms have the same name, for example your self chat and an open chat, `send` and
  `read` open neither and say so. The room that was searched first was opened before. `send` into a room
  that is not open also stops when it cannot read the whole search; `read` then opens the first result
  and says so in `note`.
- Windows: `send` works while another app is in front. It stopped before typing.
- Windows: a room under the Open Chat tab is found by its full name, and the tab that was shown before
  comes back.
- Windows: a room is searched in the shown Chats tab. From the Friends tab, your own profile name could
  pass for the search result, and the first room of the chat list was opened instead (it was not read).
- Windows: the first search result is recognized in a wide main window and with misread letters.
- Windows: a room that was already open stays open after a read by a self-chat name or an indexed
  name, and closing a room no longer leaves KakaoTalk in front of the window you were using.

## [0.1.11] - 2026-12-24

### Changed

- macOS `read` takes the exact text, sender and time of every message from the Accessibility tree of
  the room window instead of recognizing screenshots. It covers the rows KakaoTalk has loaded, up to
  eight screens or 60 rows, and scrolls only to load older rows or to read a date divider, whose date
  KakaoTalk does not give as text. `provider` is `kakaotalk-accessibility`; the other JSON fields
  keep their names. Each bubble is one message.
- Replies start with `[답장]`, a shared file is `[파일] name`. The quoted message of a reply and the
  title of a link preview are not given by KakaoTalk and are left out, as are join and leave notices.
- When KakaoTalk exposes no message text, one screen is read by OCR and `note` says so. Joining
  several screenshots by their pixels is gone.
- The macOS `--since-last` and `--watch` position is a hash for each of the last eight messages. A
  position saved by 0.1.10 or older is not recognized: `--since-last` reports `anchor_found: false`
  and changes nothing until a plain `read` stores a new one. `--since-last` goes on past midnight.

### Fixed

- macOS no longer mixes the lettering of a photo into the messages. Photos and emoticons come out as
  `[사진]` or `[이모티콘]` with their sender.
- macOS notices that KakaoTalk came to the front also in `login --activate`, `send` and the room list; a
  sign-in ended with "focus the KakaoTalk login confirmation first" while it was already in front.
- macOS waits up to four seconds, not one, for the KakaoTalk main window to come to the front.

## [0.1.10] - 2026-12-24

### Changed

- macOS `read` stitches up to eight overlapping views of the exact room using on-device OCR,
  stops at the cursor or today's cutoff, and restores the bottom. Recognized photos and stickers
  appear as placeholders. Output includes the number of screens read, the first and last times,
  and the stop reason. Windows and Android still read one view.
- macOS joins two views by comparing their pixels, with the scrollbar distance as a hint, and
  groups the text of all views once. Without a match it stops with `unjoined_screen`. The unread
  count, reply and reaction marks and lettering in profile pictures are left out of the text.
- macOS `--since-last` and `--watch` remember the last eight lines (hashes, positions and times, no text)
  instead of one row, so a new time stamp, reaction or scroll position does not lose the place. A
  position saved by an older version is not recognized: the first `--since-last` reports
  `anchor_found: false` and changes nothing, and a plain `read` stores a new one.

### Fixed

- macOS opened a room only while KakaoTalk was already in front; from another app it ended with
  "KakaoTalk main window is not the active window". The previous app now also comes back.
- macOS waits up to four seconds for a room window to appear and settle. A slow one ended with the
  same error or with `scroll_unavailable`, and the room stayed open.
- A floating date label beside a scrolling conversation no longer shrinks the macOS capture.

## [0.1.9] - 2026-12-21

### Fixed

- Windows desktop status distinguishes application lock from sign-out and reports observed login state separately from stored account identity. Account contacts are classified by format.
- Windows chat lookup resolves Chats and Friends by native control identity and recognizes the self-chat badge on wide lists.
- Windows four-cell lock recognition handles verified PIN entry one digit at a time.

## [0.1.8] - 2026-12-19

### Fixed

- Windows `status` on a locked PC: `screen_locked` comes from the session manager, because the
  Windows 10/11 lock screen runs on the normal desktop and the desktop name read it as unlocked.
- Windows `status` run outside KakaoTalk's own session (an SSH shell runs in session 0, where no
  KakaoTalk window can be seen) reports `login_state: "unknown"`, `signed_in: null` and
  `login_unknown_reason`, instead of guessing "signed in" from the stored account. Run in the
  person's session, even behind the lock screen, it still finds the sign-in form.

## [0.1.7] - 2026-12-19

### Changed

- Windows reads load the local OCR models while the room is being found and check for the opened
  room every 25 ms instead of every 100 ms (a named-room read about 0.15 s faster).

### Fixed

- Windows reads name the sender: the name KakaoTalk 26.11 draws above a person's first bubble is
  used for that bubble and the ones after it, instead of "other".
- Windows reads keep the top message when the view cuts its bubble; RapidOCR read one line fewer
  than the cloud reader because that line was dropped.
- A just-opened Windows room is captured once its painting has stopped changing, not at the first
  painted frame: 26.11 paints a room in steps, and about one read in five of a long room found no
  text.
- Windows `status` reports a KakaoTalk that waits at its sign-in form in the tray (or behind a
  locked screen) as signed out; it guessed "signed in" from the stored account before.

## [0.1.6] - 2026-12-19

### Changed

- Windows reads locally first: RapidOCR, then Gemini only for a frame RapidOCR reads weakly,
  then Windows OCR. A read of a named room took 1.4-1.8 s inside the CLI instead of 3.5-5.3 s.
- `timing_ms` also shows the room lookup's steps (`login_check`, `search_result`, `room_open`,
  `draw_wait`, `self_find`).

### Fixed

- Windows `read --chat "나와의 채팅"` remembers the self chat's window title after the first open
  and then opens it through the search, only when the first result carries the "나" badge
  (1.4 s instead of 18-22 s paging the Chats list). A later `index --refresh` keeps it.
- Windows reads no longer OCR the main window to check sign-in when its chat list is shown and no
  password field is open (0.6 s on every read).
- Windows search reads only the first result row and checks it every 0.1 s (0.5 s instead of
  1.6 s); a misread 오픈채팅 header is no longer taken for the result.
- A just-opened Windows room is captured as soon as it is painted instead of after a fixed 0.6 s.

## [0.1.5] - 2026-12-19

### Added

- Windows KakaoTalk 26.11.0.5380 layout: rooms open from the list and the Chats/Friends tabs
  switch, as on 26.10.
- `read --chat "나와의 채팅"` (or "나", "me") on Windows opens the self chat by the "나" badge
  on its Chats row and reads the window that opens; OCR misreads the name itself.

### Fixed

- Windows 26.11 chat list: room names sit slightly above the date, so the list parser found no
  rooms; a clock read without its colon ("오후 323") also counts as the row's time; a member or
  unread count joined to the name ("Room 59") is dropped.
- Windows search took the 채팅/오픈채팅 header, or the self chat's badge alone, for the first result.
- A room opened for a read is closed even when the read fails, and a just-opened Windows room is
  given a moment to draw before the capture. A failed list search scrolls the list back to the top.
- Windows `login` presses 확인 on KakaoTalk's "로그아웃되었습니다" notice before filling the saved
  credentials, when run with `--activate`. Before, the notice kept the login form from coming to
  the front and login stopped with "KakaoTalk did not come to the front". `--activate` no longer
  requires `--confirm-logout`.

## [0.1.4] - 2026-12-19

### Added

- `status --refresh-account` (Android) reads the account name, email and phone from KakaoTalk's
  own profile screen. It moves the phone's screen, so it runs only when you ask for it.
- `read --chat` accepts your own chat as "나와의 채팅", "나", "me" or your signed-in account name
  (macOS). It opens the Chats row that KakaoTalk marks with the "me" badge, never a room or Open
  Chat that only shares its name. Sends still need the exact room title.
- `login --confirm-logout --activate` brings KakaoTalk to the front before pressing the verified
  "sign out the other computer" prompt. Use it only on a computer nobody is using.
- `chats --refresh` re-reads the Chats and Friends lists before answering.

### Changed

- `chats` answers when no room window is open: open rooms first, then the cached Chats list in
  KakaoTalk's own order (newest first). The index keeps that order instead of sorting by name.
- Android `status` no longer touches the phone's screen. It reads the KakaoTalk account from
  Android's account list and falls back to the last saved read. `account.source` says
  `android_account_manager` or `cache`, and a cached account alone no longer reports `signed_in: true`.

### Fixed

- macOS reads no longer fall back to the cloud on clean frames. Vision scores clock stamps and
  date dividers 0.5 even when it reads them right, which pulled the frame mean under the 0.85
  threshold; the threshold now uses message text only.
- The first Vision request after installing a new binary compiles Apple's model (about 14 s on an
  M4). That request is now waited for once instead of being reported as `native_ocr_timeout`,
  and a read that arrives while another Vision request runs waits for it instead of timing out.
- Opening a room through KakaoTalk's search clears and closes the search afterwards, whether or
  not the room opened, so the main window shows the full list again.

## [0.1.3] - 2026-12-09

### Changed

- **No idle wait.** Reads, room opening and sends no longer wait for the PC to be unused; only a
  locked screen stops input. `--idle-seconds` and `idle_seconds` are still accepted and change
  nothing. `doctor` reports `idle_gate: "off"`.
- **Windows opens a closed room through KakaoTalk's own search field.** The name is set in the
  field in the background, and Enter is posted only when the first result matches it. KakaoTalk
  shows the room briefly and the previous window is put back in front. A search the person has
  typed is left alone. If search fails, the row double click and then a short foreground click
  follow. Tested with a self chat on KakaoTalk 26.10.0.5364: opened, read and closed in about 7 s.
- A read closes the room it opened. A room that was already open stays open.
- Small Windows list windows are enlarged 3x for OCR, so more room names are read.

### Fixed

- Windows focus checks compare top-level windows, so a focused input box no longer reads as
  another window.

### Added

- A desktop send reads the room back after Return with local OCR and reports
  `delivery_verified: true` only when a frame that differs from the pre-send
  capture shows the exact sent text as the newest own bubble (whitespace the
  OCR wraps is ignored, 2.5 s bound). Every other outcome stays `false` with the
  reason in `delivery_note`.
- `status --android` fills `signed_in` and `account` from KakaoTalk's own
  Settings profile block (display name, phone or email, and the registered
  email), then restores the tab it opened. Nothing is typed. Each successful
  read is cached per device serial for seven days, so a secure-locked phone or a
  closed app answers from that cache with `cached: true`; the first read still
  needs the phone awake and unlocked.

## [0.1.2] - 2026-12-05

### Changed

- Documentation-only release so the crates.io page shows the rewritten README:
  per-platform install, quick start, send-guard table, tested/untested device
  table (now including the Galaxy Z Fold4 cover and main panels), FAQ and limits.
  No code changes; the v0.1.1 release binaries remain current.

## [0.1.1] - 2026-12-05

### Fixed

- `status` reports the running app version beside `installed_version` and
  `upgrade_pending` after an in-place upgrade; `start` restarts an older running
  Windows build and launches the newest installed one. Locked desktops still
  report running/version/account, while `send` stays blocked.
- macOS sends raise the exact room window instead of requiring it to be focused
  first; date dividers merged into a bubble are dropped; the idle guard measures
  physical HID input, so an agent's own clicks do not block the next command.
- Android tablets use the left rail's selected tab, normalize the Chats tab to
  the `전체` chip by geometry, and send through the share picker's submit button.

### Changed

- All OS FFI lives in `src/ffi/macos.rs` and `src/ffi/windows.rs`; the crate denies
  `unsafe_code` everywhere else. Clippy is warning-free and the pure logic has unit
  tests, including OCR line assembly and Android tab/chip detection from dumps.
- `feno-cowork kakao accounts` never contacts the Fold4 and reads `status` over
  the recorded SSH route when a locked provider refuses `run_script`.

## [0.1.0] - 2026-12-05

Initial public release, prepared from the tool as run on its author's machines.

### Added

- Read the visible KakaoTalk conversation on macOS (Apple Vision, RapidOCR, optional
  Gemini), Windows (RapidOCR, Windows.Media.Ocr, optional Gemini) and Android over adb
  (UI nodes plus screenshot OCR), as text, JSON or JSONL, with `--watch --since-last`
  streaming.
- Verified sends: exact-room and empty-composer checks, clipboard-preserving paste with
  readback, a cross-invocation rate limit, and an idle/unlocked guard; `--dry-run`
  prints the proposal without touching the app. Disabled until `send_enabled = true`.
- Room and friend index with exact, prefix, substring, Korean initial-consonant and
  romanized matching; opening a closed room by name on desktop and Android.
- Login assist for the desktop app, including the verified other-device confirmation
  and the phone-approval wait; signed-in account detection for `status`.
- Optional providers, all off by default: Gemini transcription, Jev or Gemini Decision
  tie-breaks that send only anonymous match features or bubble geometry. Keys live in
  the OS credential store with a private-file fallback.
- RapidOCR with pinned, SHA-256-verified model downloads; official ONNX Runtime DLLs
  bundled on Windows.
- `doctor`, `setup` (first-run detection and config), `keys set|list|remove`, per-OS
  config file, English and Korean READMEs with a terminal demo, a device-screen send
  demo, and a command-flow diagram.

### Known limits at release

- Windows send layout is verified against KakaoTalk 26.10.0.5364; unknown versions are
  read-only.
- The macOS x86_64 build has no RapidOCR (no prebuilt ONNX Runtime for that target).
- No unit tests yet; the build on the three desktop targets is the current suite.

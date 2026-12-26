# Agent guide

## Set up for a user

Goal: the user can run `katokbridge read --chat "<name>"` against the KakaoTalk they are
signed into, on the setup they actually have (Android only, Mac only, Windows only, or a
mix). Nothing here needs the person except the steps listed as theirs.

1. Pick the setup with the user. One question: "카카오톡을 쓰는 기기가 무엇인가요? 폰만,
   Mac만, Windows만, 아니면 섞어서?" Each path below is independent; repeat for each device.
2. Check what is present.
   - `katokbridge --version` prints a version. If not, install from Releases or build:
     `cargo build --release --locked` (Rust 1.89+; Windows also needs the MSVC C++ build
     tools and the ONNX Runtime DLLs from the README's Install section).
   - Desktop paths: KakaoTalk is installed and signed in. Android path: `adb version`
     prints a version and `adb devices` lists the phone as `device` (not `unauthorized`).
3. Steps only the person can do — say them exactly:
   - Desktop: "카카오톡에 로그인해 주세요. 다른 PC에서 로그인 중이면 이 PC를 쓸지 묻는
     창이 뜹니다." Then run `katokbridge login`; if the phone asks, "폰에서 이 컴퓨터를
     승인해 주세요."
   - macOS: "시스템 설정 → 개인정보 보호 및 보안에서 이 터미널에 화면 녹음과 손쉬운
     사용을 허용하고 터미널을 다시 열어 주세요."
   - Windows: install the Korean OCR language capability if `katokbridge doctor` says it is
     absent.
   - Android: "폰에서 개발자 옵션 → USB 디버깅을 켜고, 연결 후 뜨는 승인 창을 허용해
     주세요. 폰 잠금을 풀고 카카오톡을 열어 두세요."
4. Prove it works: `katokbridge doctor` (every line answers, no error), then
   `katokbridge chats` lists at least one room, then `katokbridge read --chat "<exact room>"
   --json` returns messages. For Android prefix every command with `--android`.
5. If a step fails, in this order:
   - `doctor` reports a permission false: redo step 3 for that permission; macOS needs a
     terminal restart after granting.
   - "no open room has that exact title": run `katokbridge index --refresh`, then use an
     exact name from `katokbridge chats`.
   - A read refuses with "screen is locked" or a capture error: unlock the PC; nothing waits
     for the screen to go idle, so a person who is using it is not a reason to refuse.
   - Sends refuse: `send_enabled` is false by default; set it in `config.toml` only after
     a `--dry-run` and a self-chat succeed.
   - OCR returns no rows: on Windows install the Korean OCR capability; elsewhere retry —
     the first Vision request on a new binary can compile Apple's model.

## Layout

- `src/main.rs`: CLI, config, read/send orchestration, output formats.
- `src/macos.rs` + `src/macos/room_list.rs`: macOS capture, Vision OCR, Accessibility.
- `src/windows.rs`: Windows capture, WinOCR, clipboard-verified send.
- `src/android.rs`: adb UI-automation read and share-picker send.
- `src/history.rs`: rows, dates, extent and read position shared by the macOS and Windows reads.
- `src/mac_history.rs`: macOS reads from the Accessibility rows.
- `src/win_history.rs`: Windows reads from KakaoTalk's own copy of a room, and its parser.
- `src/ocr.rs`, `src/rapidocr.rs`, `src/rapidocr/db.rs`: OCR routing and local PP-OCR.
- `src/provider.rs`, `src/keys.rs`: optional cloud providers and credential storage.
- `src/index.rs`, `src/login.rs`, `src/account.rs`: room index, sign-in, account detection.
- `release/`: public-release preparation (trace work order, public README draft, build
  script, setup-flow proposal). Not part of the exported tool.

## Build and test

```sh
cargo build --release --locked
cargo test --locked
```

`cargo test` runs the unit tests (room matching, config parsing, OCR line assembly,
Android tab/chip detection from dumps); they do not drive a live KakaoTalk, so also
build on all three desktop targets and run the changed path on a real device.
`release/build.sh` produces the distributable binaries (macOS universal, Windows
x64 with the pinned ONNX Runtime DLLs) and their SHA-256 manifests.

## Implementation rules

- Never type into KakaoTalk without verifying the exact room and an empty, focused
  composer first; never treat `enter_dispatched` or `appeared` as delivery.
- There is no idle gate. A request from the person at the PC is the permission, and a read
  of an already-open room never takes the pointer or the foreground. The person's past input
  is never a reason to refuse or wait; only the desktop lock state gates input. `idle_seconds`
  and `--idle-seconds` stay accepted so older configs and callers keep working, and they
  change nothing.
- Opening a room that is not open yet tries window messages first (no pointer, no activation),
  then the older short foreground click, and restores the previous window and pointer.
- Reads return only the conversation in the named window (one view; on macOS and Windows
  the rows KakaoTalk has loaded there, up to eight screens or 60 rows); no history files, no protocol, no servers.
- A Windows read posts Ctrl+A and Ctrl+C to the message list only. It posts nothing when the key
  state of KakaoTalk's thread cannot be set, when the clipboard holds more than text, or when
  keys keep coming for 2 s in KakaoTalk (it waits for a gap of 0.3 s); then OCR reads the room. It
  never moves the focus: that ends a Hangul composition. The clipboard text goes back at once.
- A send requires `send_enabled = true`, the rate slot, and a verified paste/readback.
- `send --draft` never sends: it stops before Enter, or at KakaoTalk's own file dialog. It needs neither
  `send_enabled` nor the rate slot; the exact room, the lock check, the empty field and the readback stay.
- Files go in through KakaoTalk's own file command and its file window, not the clipboard: KakaoTalk
  26.10 ignores a simulated Ctrl+V with files. The dialog must show the number of files that was given.
- A Windows send is verified in KakaoTalk's own copy of the room, taken before and after; OCR only
  when there is no copy.
- Keys live in the OS credential store or a `0600`/owner-ACL file; logs and `doctor`
  report sources, never values. Only anonymous match features or bubble geometry may
  leave the device for a provider decision — never names, text or the index.
- New dependencies need a reason in the pull request; the CLI stays buildable with
  `cargo build --release --locked` on macOS, Windows and Linux.

## Code review rules

A change is a real defect when it:

- can type or send into a room other than the verified exact one;
- skips the empty-composer check, the paste readback, the rate limit, or the
  unlocked-desktop check before input;
- treats `enter_dispatched` or `appeared` as delivery confirmation;
- exposes a credential, a private path, a device name or a chat room name in code,
  logs, output or docs;
- sends room names, message text or the index to a provider (only anonymous match
  features or bubble geometry may leave the device);
- reads windows or screens other than the target KakaoTalk window;
- breaks the locked release build on macOS, Windows or Linux.

Not defects: wording, formatting, comment style, requested extra tests, or a renamed
private helper.

## Do not

- Do not publish to GitHub or crates.io, or run `feno-publish public-export --push`, without owner
  review.
- Do not put real home paths, host names, device names, credentials, chat room names or
  account data in code, docs or tests. `release/PRIVATE_TRACES.md` lists the known ones.
- Do not weaken the send verification chain (exact room, empty composer, paste readback,
  rate limit) to make a test pass.

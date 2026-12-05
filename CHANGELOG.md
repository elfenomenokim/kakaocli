# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
`MAJOR.MINOR.PATCH`.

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

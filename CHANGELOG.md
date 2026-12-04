# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
`MAJOR.MINOR.PATCH`.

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

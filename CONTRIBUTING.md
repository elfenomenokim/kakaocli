# Contributing to katokbridge

Fixes and reports are welcome. You do not need to ask before opening a pull request for
a bug fix.

## Before you start

- **A bug:** open an [issue](https://github.com/elfenomenokim/katokbridge/issues/new/choose)
  with the command you ran, your setup (Android only / Mac only / Windows only / mix),
  the KakaoTalk version, and `katokbridge doctor` output with any private paths removed.
- **A bigger change** (a new verb, a new provider, a change to the send verification
  chain): open an issue first so the shape can be agreed before you write it.
- **A security problem:** do not open a public issue. See [SECURITY.md](SECURITY.md).

## Set up

Rust 1.89+.

```sh
git clone https://github.com/elfenomenokim/katokbridge
cd katokbridge
cargo build --release --locked
cargo test --locked
```

Windows builds need the MSVC C++ build tools; bundle the ONNX Runtime DLLs per the
README's Install section to exercise RapidOCR. `cargo test --locked` runs the unit tests,
which do not drive a live KakaoTalk — so also build on your platform and run the
changed path on a real device.

## What a good patch has

- **A real run behind it.** This tool drives a live app; say what you ran it against
  (KakaoTalk version, OS, Android model) and what you looked at.
- **The verification chain intact.** Exact room, empty composer, paste readback, rate
  limit, lock check. A change that skips one to make something work is a defect, not a
  shortcut.
- **No new private traces.** No real home paths, host or device names, credentials, or
  chat room names in code, docs or comments.
- **A line under Unreleased** in [CHANGELOG.md](CHANGELOG.md) when a user would notice.
- **The platforms you did not test** written in the pull request. The `tests` workflow
  builds on Ubuntu, macOS and Windows.

## Review

Every pull request runs an automatic DeepSeek review. Ask for another pass with
`@claude review` in a comment. If a finding looks wrong, say why in the pull request.

A change is a real defect when it can type into the wrong room, sends without the
verified paste/readback, weakens the lock check, exposes a credential or a
private path, sends names or message text to a provider, or breaks the build on a
target the README lists.

Not defects: wording, formatting, comment style, requested extra tests, or a renamed
private helper.

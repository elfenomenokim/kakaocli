# Install

[Back](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [한국어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/install.md)

Pick one. Releases are on the [latest release page](https://github.com/elfenomenokim/katokbridge/releases/latest); checksums for every file are in `SHA256SUMS.txt` there.

| You use | Install |
|---|---|
| **macOS** (Apple silicon or Intel) | `curl -fsSL https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.sh \| sh`. It installs into `~/.local/bin` and checks the checksum. |
| **Windows x64** | In PowerShell: `irm https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.ps1 \| iex`. It installs into `%LOCALAPPDATA%\Programs\katokbridge`, checks the checksum and adds the folder to PATH. The official Microsoft ONNX Runtime DLLs for local OCR are included. |
| **Any OS with Rust** (Android path on Linux) | `cargo install katokbridge` (Rust 1.89+). On Windows prefer the zip: it bundles the DLLs RapidOCR needs. |
| **From source** | `cargo build --release --locked`. Windows also needs the MSVC C++ build tools and `onnxruntime.dll` + `onnxruntime_providers_shared.dll` from the [Microsoft.ML.OnnxRuntime 1.26.0 NuGet package](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.26.0) (package SHA-256 `50cc3772668f04b8373ad65a36793f94699bc4e818f6e691fc68f1578c38ce42`) beside the exe; include the package license if you redistribute them. |

Android needs [Android platform tools](https://developer.android.com/tools/releases/platform-tools) (`adb`) on the computer that runs katokbridge; nothing is installed on the phone.

Which builds were actually run is listed in [Where it works](https://github.com/elfenomenokim/katokbridge/blob/main/docs/tested.md). Anything not listed there is built, not tested.

## Mac or Windows PC

`katokbridge setup` detects your machine and writes a `config.toml` from your answers (`--check` only prints what it found).

1. Sign in to the KakaoTalk desktop app. **macOS:** allow your terminal under *Privacy & Security → Screen & System Audio Recording* and *Accessibility*, then reopen it. **Windows:** if `doctor` says the Korean OCR capability is absent, install it.
2. Run:

```sh
katokbridge setup
katokbridge doctor                       # every line should answer without an error
katokbridge index --refresh              # cache room and friend names locally
katokbridge chats
katokbridge read --chat "Example chat" --json
katokbridge send --chat "Example chat" --text "Hello" --dry-run
```

If the app is signed out, `katokbridge login` can fill the app's own login window from an ID and password you stored with `katokbridge keys set kakao`, and waits for the phone approval if Kakao asks. Signing in on a computer signs out Kakao's previous PC session (Kakao's rule); `login --confirm-logout` accepts that prompt and nothing else.

## Update and remove

Run the install command again to update. To remove it, delete `~/.local/bin/katokbridge` on a Mac or the `%LOCALAPPDATA%\Programs\katokbridge` folder on Windows. Settings and the list of room names are in `~/.config/katokbridge` or `%LOCALAPPDATA%\katokbridge`. `claude mcp remove --scope user katokbridge` disconnects Claude Code.

## Coming from kakaocli

This tool was called kakaocli up to 0.1.13. Your existing `kakaocli` settings folder and stored keys are still read. The Mac installer points an existing `kakaocli` in the same folder to the new program. The old variable `KAKAOCLI_GEMINI_OCR` still works.

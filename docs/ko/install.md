<!-- language-check: allow — public Korean documentation -->
# 설치

[처음으로](https://github.com/elfenomenokim/katokbridge/blob/main/README.ko.md) · [English](https://github.com/elfenomenokim/katokbridge/blob/main/docs/install.md)

하나만 고르세요. 릴리스는 [최신 버전 페이지](https://github.com/elfenomenokim/katokbridge/releases/latest)에 있고, 모든 파일의 체크섬은 거기 `SHA256SUMS.txt`에 있습니다.

| 쓰는 환경 | 설치 |
|---|---|
| **macOS** (Apple silicon·Intel) | `curl -fsSL https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.sh \| sh`. `~/.local/bin`에 깔고 체크섬을 확인합니다. |
| **Windows x64** | PowerShell에서 `irm https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.ps1 \| iex`. `%LOCALAPPDATA%\Programs\katokbridge`에 깔고 체크섬을 확인하고 PATH에 넣습니다. 로컬 OCR용 공식 Microsoft ONNX Runtime DLL이 들어 있습니다. |
| **Rust가 있는 모든 OS** (Linux에서는 안드로이드 경로) | `cargo install katokbridge` (Rust 1.89+). Windows는 RapidOCR에 필요한 DLL이 들어 있는 zip을 권장합니다. |
| **소스에서 빌드** | `cargo build --release --locked`. Windows는 MSVC C++ 빌드 도구와, exe 옆에 둘 [Microsoft.ML.OnnxRuntime 1.26.0 NuGet 패키지](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.26.0)의 `onnxruntime.dll`, `onnxruntime_providers_shared.dll`도 필요합니다(패키지 SHA-256 `50cc3772668f04b8373ad65a36793f94699bc4e818f6e691fc68f1578c38ce42`). 재배포할 때는 패키지 라이선스를 함께 넣으세요. |

안드로이드는 katokbridge를 실행하는 컴퓨터에 [Android platform tools](https://developer.android.com/tools/releases/platform-tools)(`adb`)가 필요합니다. 폰에는 아무것도 설치하지 않습니다.

실제로 실행해 본 빌드는 [동작 환경](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/tested.md)에 적었습니다. 거기 없는 것은 빌드만 된 것이고 시험하지 않았습니다.

## Mac 또는 Windows PC

`katokbridge setup`이 기기를 감지하고 답변대로 `config.toml`을 씁니다(`--check`는 감지 결과만 보여 주고 쓰지 않습니다).

1. PC 카카오톡에 로그인합니다. **macOS:** *개인정보 보호 및 보안 → 화면 및 시스템 오디오 녹음*과 *손쉬운 사용*에서 터미널을 허용하고 터미널을 다시 엽니다. **Windows:** `doctor`가 한국어 OCR 기능이 없다고 하면 설치합니다.
2. 실행합니다.

```sh
katokbridge setup
katokbridge doctor                       # 모든 줄이 오류 없이 답해야 합니다
katokbridge index --refresh              # 방과 친구 이름을 로컬에 저장
katokbridge chats
katokbridge read --chat "Example chat" --json
katokbridge send --chat "Example chat" --text "Hello" --dry-run
```

앱이 로그아웃 상태라면 `katokbridge login`이 `katokbridge keys set kakao`로 저장해 둔 아이디·비밀번호를 앱의 로그인 창에 채워 주고, 카카오가 요구하면 폰 승인을 기다립니다. 컴퓨터에서 로그인하면 카카오 규칙상 이전 PC 로그인은 끊깁니다. `login --confirm-logout`은 그 확인 창만 받아들입니다.

## 업데이트와 삭제

설치 명령을 다시 실행하면 최신 버전으로 바뀝니다. 지우려면 맥은 `rm ~/.local/bin/katokbridge`, 윈도우는 `%LOCALAPPDATA%\Programs\katokbridge` 폴더를 지웁니다. 설정과 방 이름 목록은 맥은 `~/.config/katokbridge`, 윈도우는 `%LOCALAPPDATA%\katokbridge`에 있습니다. 클로드 코드 연결은 `claude mcp remove --scope user katokbridge`로 끊습니다.

## kakaocli를 쓰던 분

0.1.13까지 이 도구의 이름은 kakaocli였습니다. 전에 쓰던 설정 폴더(`kakaocli`)와 저장한 키는 그대로 읽습니다. 맥 설치 스크립트는 같은 폴더에 `kakaocli`가 있으면 새 프로그램으로 이어 줍니다. 예전 환경 변수 `KAKAOCLI_GEMINI_OCR`도 계속 됩니다.

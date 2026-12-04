<div align="center">

<img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/logo.svg" width="96" height="96" alt="터미널 프롬프트가 들어간 노란 말풍선">

# kakaocli

내 안드로이드 폰, Mac, Windows PC에서 이미 로그인된 카카오톡 앱의 메시지를 읽고 보내는 비공식 CLI입니다.

[English](README.md) · Rust 1.89+

[![crates.io](https://img.shields.io/crates/v/kakaocli)](https://crates.io/crates/kakaocli) [![license](https://img.shields.io/github/license/elfenomenokim/kakaocli)](LICENSE)

[할 수 있는 것](#할-수-있는-것) · [사용 환경 고르기](#사용-환경-고르기) · [설치](#설치) · [빠른 시작](#빠른-시작) · [동작 원리](#동작-원리) · [레퍼런스](#레퍼런스)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/demo-dark.gif">
    <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/demo-light.gif" width="900" alt="터미널 시연: 안드로이드 태블릿에서 kakaocli setup --check, doctor, chats, read와 나와의 채팅으로 검증된 보내기">
  </picture>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/send.gif" width="300" alt="kakaocli --android send가 메시지를 나와의 채팅에 전달하는 동안의 태블릿 화면">
  <br>
  <em>같은 보내기를 기기 화면으로 본 것: 메시지가 카카오톡에 도착합니다.</em>
</p>

kakaocli는 사용자의 기기에서 실제 카카오톡 앱을 다룹니다. 보이는 창을 온디바이스 OCR이나
안드로이드 UI 자동화로 읽고, 정확한 방과 빈 입력창을 확인한 뒤에만 보냅니다. 카카오
서버, 프로토콜, 자격 증명, 대화 기록 파일은 건드리지 않습니다. 계정·키·추가 다운로드
없이 모든 기능이 동작하고, 선택 프로바이더는 결과를 더 좋게 할 뿐입니다.

## 왜 만들었나

카카오톡에는 개인 메시지용 공식 API가 없습니다. 남은 길은 루팅한 폰, 봇 계정, 대화를
올려주는 서비스뿐입니다. kakaocli는 정직한 길을 택했습니다. 사용자가 이미 쓰는 앱을
사용자처럼 보는 것입니다. 줄을 놓치거나 시각을 잘못 읽을 수 있지만, 추측하는 대신
출력에 그 사실을 적습니다.

| | 두 번째 PC의 카카오톡 | 폰 미러링 도구 | kakaocli |
|---|---|---|---|
| 화면 전체가 아닌 한 대화만 읽기 | ✓ | ✗ | ✓ |
| 메시지 기록을 남기지 않음 | ✓ | 제각각 | ✓ |
| 가지고 다니는 폰에서 동작 | ✗ (데스크톱 로그인 1개) | ✓ | ✓ |
| 스크립트 가능 (JSON/JSONL) | ✗ | ✗ | ✓ |

## 할 수 있는 것

| 명령 | 하는 일 | macOS | Windows | 안드로이드 |
|---|---|:-:|:-:|:-:|
| `chats` | 채팅 탭의 대화방 목록을 최근 순으로 보여 줍니다 | ✓ | ✓ | ✓ |
| `read --chat 이름` | 대화방 하나의 보이는 메시지를 `[시각] 보낸 사람: 내용`으로 출력합니다 | ✓ | ✓ | ✓ |
| `read --watch` | 계속 지켜보다가 새 메시지만 출력합니다(`--interval`, 기본 5초) | ✓ | ✓ | ✓ |
| `read --since-last` | 그 방을 지난번에 읽은 뒤 새로 온 것만 출력합니다 | ✓ | ✓ | ✓ |
| `send --chat 이름 --text 내용` | 메시지를 하나 보내고, 방을 다시 읽어 실제로 올라갔는지 확인합니다 | ✓ | ✓ | ✓ |
| `send --dry-run` | 카카오톡이나 클립보드를 건드리지 않고 보낼 내용만 보여 줍니다 | ✓ | ✓ | ✓ |
| `send --self` | 안드로이드 공유 선택기로 나와의 채팅에 보냅니다 | | | ✓ |
| `friends` | 친구 탭의 친구 목록을 보여 줍니다 | | | ✓ |
| `open-chats` | 참여 중인 오픈채팅방 목록을 보여 줍니다 | | | ✓ |
| `index [--refresh]` | 대화방·친구 이름을 내 컴퓨터에 저장해 `--chat`을 빠르고 느슨하게 찾게 합니다 | ✓ | ✓ | ✓ |
| `status` | 실행 여부, 로그인 여부, 화면 잠금, 계정, 앱 버전을 보여 줍니다 | ✓ | ✓ | ✓ |
| `login` | 저장해 둔 아이디·비밀번호로 PC 카카오톡에 로그인하거나 폰 승인을 기다립니다(`--wait-seconds`, `--confirm-logout`) | ✓ | ✓ | |
| `start` / `quit` | PC 카카오톡을 켜거나 끕니다 | ✓ | ✓ | |
| `doctor` | 권한, 글자 인식 엔진, 연결된 안드로이드, 선택 기능 키 상태를 점검합니다 | ✓ | ✓ | ✓ |
| `setup [--check] [--yes]` | 이 컴퓨터를 감지하고, 해당하는 것만 물어서 첫 설정 파일을 만듭니다 | ✓ | ✓ | ✓ |
| `keys set\|list\|remove gemini\|jev\|kakao` | 선택 기능 키를 OS 자격 증명 저장소에 넣습니다. `list`는 값이 아니라 출처만 보여 줍니다 | ✓ | ✓ | ✓ |

모든 명령에 `--json`(또는 `--format json|jsonl`)을 붙이면 스크립트에서 쓰기 좋은 출력이 나옵니다. 폰을 쓰려면 `--android --serial 시리얼`, 다른 설정 파일은 `--config`로 지정합니다.

**대화방 찾기.** `--chat`은 먼저 이름이 정확히 같은 방을 찾고, 다음으로 저장된 목록에서 앞부분과 초성으로 찾습니다. 그래도 후보가 여럿이면 설정한 경우에만 Jev나 Gemini Decision에게 고르게 합니다. 아무것도 설정하지 않았으면 짐작하지 않고 후보를 보여 주며 멈춥니다.

**읽기.** 안드로이드는 화면 구조(UI 트리)에서 글자를 바로 읽습니다. PC는 창을 캡처해 기기 안에서 글자를 인식합니다. macOS는 Apple Vision 다음 RapidOCR, Windows는 RapidOCR 다음 Windows 기본 OCR 순서이고, Gemini 키를 넣은 경우에만 Gemini를 먼저 씁니다. 보낸 사람, 시각, 날짜 구분선은 메시지 내용과 따로 나눕니다.

**안전하게 보내기.** 설정에서 `send_enabled = true`로 켜기 전에는 보내지 않습니다. 보낼 때마다 정확한 방이 열렸는지, 입력창이 비었는지(보내지 않은 글이 있으면 멈춤), `idle_seconds` 안에 사람이 PC를 쓰지 않았는지, 화면이 잠기지 않았는지 확인합니다. 서식 있는 클립보드는 덮어쓰지 않고 글자를 직접 입력한 뒤 Enter를 누르고, 방을 다시 읽어 확인합니다. `send_interval_seconds`와 `send_burst`로 연속 전송 속도를 제한합니다. 카카오톡은 PC를 한 번에 한 대만 로그인시키므로, 다른 컴퓨터에서 로그인하면 이전 컴퓨터는 로그아웃됩니다.

## 사용 환경 고르기

어떤 사람은 폰만, 어떤 사람은 Mac만, 어떤 사람은 Windows PC만 씁니다. 아래 경로는
각각 설치, 권한, 되는 것과 안 되는 것을 모두 담은 독립 안내입니다. 여러 기기를 쓴다면
기기마다 해당 경로를 따르세요. 설치는 서로 독립이고 설정과 `send_enabled` 스위치도
기기마다 따로이며, 기기 사이에 동기화되는 것은 없습니다.

### A. 안드로이드만 — 폰과 adb가 있는 컴퓨터, PC 카카오톡 불필요

CLI는 컴퓨터에서 실행되고 adb로 폰을 읽습니다. 폰에는 아무것도 설치하지 않습니다.

1. [Android platform tools](https://developer.android.com/tools/releases/platform-tools)와
   kakaocli([설치](#설치) 참고)를 설치합니다.
2. 폰에서 **개발자 옵션 → USB 디버깅**을 켜고 연결한 뒤 컴퓨터를 승인합니다
   (`adb devices`가 `unauthorized`가 아니라 `device`여야 합니다). 무선은 `adb pair` 후
   `adb connect`입니다. 폰을 잠금 해제하고 카카오톡을 직접 열어 두세요. CLI는 폰을
   잠금 해제하지 않습니다.
3. 되는 것: 보이는 대화 읽기, 채팅·친구·참여 중인 오픈채팅 목록, 인덱스, 이름으로 방
   열기, 앱 자체 공유 선택기를 통한 보내기. 안 되는 것: 대화 기록 읽기, 화면이 꺼진
   상태에서 실행, 로그인 대행.

### B. Mac만 — macOS 14 이상

1. macOS 빌드를 설치합니다([설치](#설치) 참고). 실행한 터미널에 **개인정보 보호 및
   보안 → 화면 및 시스템 오디오 녹음**(읽기)과 **손쉬운 사용**(입력)을 허용하고,
   macOS가 요청하면 터미널을 재시작합니다.
2. 되는 것: Apple Vision OCR(오프라인, 키 불필요) 읽기, 채팅·친구 인덱스, 정확한 이름으로
   닫힌 방 열기, 로그인 도우미, 검증된 보내기. 안 되는 것: 별도 오픈채팅 탭 스캔.
   Intel 빌드에는 RapidOCR이 없습니다(Vision이 읽기를 담당).

### C. Windows만 — Windows 10/11 x64

1. Windows 빌드를 `%LOCALAPPDATA%\kakaocli\`에 풉니다([설치](#설치) 참고). zip에는
   `kakaocli.exe`와 로컬 OCR용 공식 Microsoft ONNX Runtime DLL이 들어 있습니다.
   서명되지 않은 빌드라 SmartScreen 경고가 뜹니다. `doctor`가 없다고 알리면 한국어
   OCR 언어 기능을 설치합니다.
2. 되는 것: RapidOCR 또는 Windows.Media.Ocr(둘 다 오프라인) 읽기, 채팅·친구 인덱스,
   정확한 행이 보이는 닫힌 방 열기, 로그인 도우미, 검증된 보내기. 안 되는 것: 별도
   오픈채팅 탭 스캔. 알려진 레이아웃이 없는 버전은 읽기 전용입니다(카카오톡
   26.10.0.5364에서 검증).

### D. 혼합 — 폰과 한 대 이상의 컴퓨터

폰에는 경로 A를, 컴퓨터마다 B 또는 C를 따릅니다. 기기마다 `config.toml`, 인덱스 캐시,
보내기 스위치가 따로이고, `kakaocli status`가 그 기기의 로그인 계정을 보여 줍니다.
읽기는 기기를 넘지 않습니다. 폰에 열린 대화는 `--android`로, Mac에 열린 대화는 일반
명령으로 읽습니다.

## 설치

빌드된 바이너리는 [v0.1.0 릴리스](../../releases/tag/v0.1.0)에 있습니다. 아래 플랫폼만
실제로 실행했고, 나머지는 소스에서 빌드합니다.

Rust가 설치돼 있다면(macOS, Linux):

```sh
cargo install kakaocli
```

Windows에서는 아래 릴리스 zip을 쓰세요. RapidOCR에 필요한 ONNX Runtime DLL이 들어 있습니다.

### macOS (Apple silicon과 Intel, universal)

```sh
curl -L https://github.com/elfenomenokim/kakaocli/releases/download/v0.1.0/kakaocli-0.1.0-macos-universal.tar.gz | tar xz
mv kakaocli ~/.local/bin/
```

### Windows x64

[kakaocli-0.1.0-windows-x64.zip](https://github.com/elfenomenokim/kakaocli/releases/download/v0.1.0/kakaocli-0.1.0-windows-x64.zip)을
`%LOCALAPPDATA%\kakaocli\`에 풉니다. zip에는 공식 ONNX Runtime DLL과 그 라이선스가
들어 있습니다. DLL이 없으면 RapidOCR을 뺀 나머지 읽기 엔진은 그대로 동작합니다.

모든 자산의 체크섬은 릴리스 페이지의 `SHA256SUMS.txt`에 있습니다.

### 소스에서 빌드

Rust 1.89+ (`cargo build --release --locked`). Windows는 MSVC C++ 빌드 도구도 필요하고,
exe 옆에 [Microsoft.ML.OnnxRuntime 1.26.0 NuGet 패키지](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.26.0)의
`onnxruntime.dll`과 `onnxruntime_providers_shared.dll`을 둡니다(패키지 SHA-256
`50cc3772668f04b8373ad65a36793f94699bc4e818f6e691fc68f1578c38ce42`). 재배포할 때는
패키지 라이선스를 함께 넣습니다.

## 빠른 시작

아래 출력은 안드로이드 태블릿에서 실제로 실행한 것입니다(경로는 줄였습니다). 먼저
`kakaocli setup`이 기기를 감지하고 답변대로 `config.toml`을 씁니다. `--check`는 쓰지
않고 감지 결과만 보여 줍니다.

```console
$ kakaocli setup --check
platform: macos aarch64
desktop: no installed KakaoTalk
native OCR: yes
RapidOCR: available
android: adb=yes devices=<phone>:5555
keys: gemini=- jev=- kakao=-
current: send_enabled=false agent_only=false idle_seconds=120

$ kakaocli doctor
platform: macos
ocr_order: ["apple-vision","rapidocr-onnx"]
send_enabled: false
gemini_ocr: absent — conversation OCR; sends a cropped conversation image
...
```

데스크톱(Mac 또는 Windows): 한 번 로그인하고, 이름을 캐시하고, 읽습니다.

```sh
kakaocli keys set kakao     # 카카오 ID와 비밀번호를 입력 숨김으로 묻습니다
kakaocli login              # 로그인을 마칩니다. 폰 승인이 뜨면 승인하세요
kakaocli index --refresh    # 방과 친구 이름을 로컬에 캐시합니다
kakaocli chats
kakaocli read --chat "Example chat" --json
kakaocli send --chat "Example chat" --text "Hello" --dry-run
```

안드로이드: 같은 동사에 `--android`를 붙입니다(기기가 여러 대면 `--serial`).
`login`은 없습니다. 폰에서 직접 로그인합니다.

```console
$ kakaocli --android chats
Fenok
IBK기업은행
LG유플러스 만족도조사
롯데잇츠
카카오계정
카카오톡 지갑
페오펫

$ kakaocli --android read --chat "Fenok"
오후 4:02 me: kakaocli 데모 준비 중
오후 4:02 me: Hello from kakaocli!
오후 4:03 me: 이 채팅은 CLI가 읽고 씁니다
...

$ kakaocli --android send --self --chat "Fenok" --text "Hello from kakaocli!"
chat: Fenok
text: Hello from kakaocli!
route: kakao-picker
appeared: true
```

보내기는 설정에서 `send_enabled = true`로 바꾸기 전까지 꺼져 있습니다. `--dry-run`,
그다음 나와의 채팅 순으로 시험하고 다른 사람에게 보내세요. `read --watch --since-last`는
새 줄을 JSONL로 흘립니다. `status`는 그 기기의 앱 버전과 로그인 계정을 보여 줍니다.

## 동작 원리

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/diagrams/command-flow.ko.dark.svg">
  <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/diagrams/command-flow.ko.light.svg" alt="흐름: 명령이 플랫폼을 고르고, 창을 캡처하거나 UI 노드를 읽고, OCR 체인을 거쳐 방을 확인하고, 초안 가드를 지나 보내고, 읽어 확인한 결과를 보고합니다">
</picture>

모든 보내기는 같은 가드 사슬을 지납니다. 정확한 방이 확인되어야 하고, 입력창이 비어
있고 포커스되어 있어야 하며, 붙여넣은 텍스트를 Enter 전에 읽어 확인합니다. 속도 제한은
CLI 실행을 넘어 적용되고, 유휴·잠금 확인이 사람이 기기를 쓰는 동안의 입력을 막습니다.
`enter_dispatched`와 `appeared`는 읽어 확인한 결과이지 전달 확인이 아닙니다.

## 우리 기기에서 잰 시간

2026년 12월, 릴리스 빌드, 보이는 대화 읽기와 검증된 보내기 기준.

| 기기 | 명령 | 시간 |
|---|---|---|
| Mac mini M4 | 데스크톱 읽기 | 0.3–0.4초 |
| Mac mini M4 | 데스크톱 보내기 | ~2초 |
| Windows 11 노트북 | 보내기 | 1.2–1.9초 |
| Galaxy Tab S8 Ultra | chats | ~4–5초 |
| Galaxy Tab S8 Ultra | 보내기 | ~12초 |
| iPlay 60 태블릿 | chats | ~9초 |

안드로이드 시간은 대부분 공유 선택기 왕복이고, 데스크톱 읽기는 캡처 한 번과 OCR입니다.

## 선택 프로바이더

아무것도 필수가 아니며, 특정 호스트·파일·계정을 전제하지 않습니다. 모든 프로바이더는
키를 설정하기 전까지 꺼져 있고, 하나도 없이 처음부터 끝까지 동작합니다.

| 프로바이더 | 환경 | 더해 주는 것 | 없으면 |
|---|---|---|---|
| Apple Vision (macOS 내장) | B, D | 네이티브 오프라인 OCR | — macOS에는 항상 있음 |
| Windows.Media.Ocr (Windows 내장) | C, D | 네이티브 오프라인 OCR | 한국어 OCR 기능 설치 |
| RapidOCR ONNX (Windows는 DLL 동봉, 모델은 한 번만 다운로드 ~23 MB, SHA-256 검증) | B, C, D | 로컬 PP-OCR. Windows에서는 첫 선택, macOS에서는 예비 | `--no-rapidocr` 또는 `rapidocr_enabled = false` |
| Gemini 키 (`GEMINI_API_KEY`) | 전부 | 어려운 프레임의 클라우드 전사. 잘라낸 대화 이미지가 Google로 갑니다. `GEMINI_OCR_MODEL`로 모델 변경, `GEMINI_API_KEY_EXCLUDE`에 적힌 키는 쓰지 않음 | 로컬 OCR만. 명령마다 `--no-gemini`로 끌 수 있음 |
| Jev 키 (`TYPESAFE_API_KEY` / `JEV_API_KEY`) | 전부 | 모호한 방 이름·보낸 사람 판별 | CLI가 추측 대신 정확한 이름을 물어봄 |
| Gemini Decision (`GEMINI_DECISION_API_KEY`, 없으면 Gemini 키 사용) | 전부 | Jev 키가 없을 때 같은 판별 | 동일 |

판별에 기기 밖으로 나가는 것은 익명의 매치 특징이나 말풍선 좌표뿐입니다. 방 이름,
메시지 본문, 인덱스는 나가지 않습니다. `kakaocli keys set gemini|jev|kakao`는 입력을
숨기고 묻고, OS 자격 증명 저장소(Keychain, Credential Manager, Secret Service)에
저장합니다. 저장소가 없으면 설정 옆의 비공개 파일(모드 `0600`, 소유자 전용 ACL)에
둡니다. 조회 순서는 환경 변수 → 저장된 키 → 내 설정의 `key_files`입니다. `keys list`와
`doctor`는 값이 아니라 출처만 보여 줍니다.

## 레퍼런스

명령: `setup`, `doctor`, `status`, `login`, `index`, `chats`, `friends`,
`open-chats`, `read`, `send`, `start`, `quit`, `keys`. 전역 플래그: `--android`,
`--serial`, `--config`, `--no-rapidocr`, `--no-gemini`, `--idle-seconds`,
`--format text|json|jsonl`(`--json`은 줄임).

macOS/Linux는 `~/.config/kakaocli/config.toml`, Windows는
`%LOCALAPPDATA%\kakaocli\config.toml`입니다(`--config`로 변경).

```toml
send_enabled = false        # 직접 켜기 전까지 보내기는 꺼져 있습니다
idle_seconds = 120          # 사람이 이 시간 안에 PC를 썼으면 입력하지 않습니다
agent_only = false          # 전용 자동화 데스크톱에서만 true
rapidocr_enabled = true
native_ocr_timeout_ms = 2000
send_interval_seconds = 3
send_burst = 3
# key_files = ['keys.env']  # 이 파일 기준 상대 경로 또는 절대 경로의 NAME=value 줄
# rapidocr_model_dir = '/path/to/verified/model/cache'
```

환경 변수: `KAKAOTALK_ID` / `KAKAOTALK_PASSWORD`(로그인), `GEMINI_API_KEY`,
`GEMINI_API_KEY_EXCLUDE`, `GEMINI_OCR_MODEL`, `GEMINI_DECISION_API_KEY`,
`GEMINI_DECISION_MODEL`, `TYPESAFE_API_KEY` / `JEV_API_KEY`, `KAKAOCLI_GEMINI_OCR=off`,
`ANDROID_SERIAL`.

## 한계

- 읽기는 보이는 대화만 돌려줍니다. 시각과 보낸 사람은 `null`일 수 있고, 반복되는 같은
  줄은 고유한 메시지 ID가 아닙니다.
- Windows 레이아웃은 카카오톡 26.10.0.5364에서 검증했습니다. 알려진 프로필이 없는
  버전은 읽기 전용입니다. macOS는 버전별 프로필이 필요 없습니다.
- 작거나 대비가 낮은 글자, 스티커, 이미지 속 글자는 전사하지 않습니다.
- 계정당 데스크톱 로그인 하나는 카카오의 규칙입니다. `login --confirm-logout`은 검증된
  인계 확인 창을 받아들일 뿐, 그 이상은 없습니다.
- 안드로이드: 세로 태블릿 두 대에서 시험했습니다. 다른 폰 모델, 가로 화면, 사용자
  정의 폴터는 시험하지 않았습니다. CLI는 폰을 잠금 해제하지 않습니다.
- Linux에는 데스크톱 카카오톡 드라이버가 없습니다. 그곳의 바이너리는 안드로이드
  경로용입니다.

## 프라이버시

메시지 본문과 스크린샷을 저장하지 않습니다. 증분 읽기는 해시된 채팅 키마다 마지막으로
인식한 줄의 SHA-256만 저장하고, 보내기 속도 파일은 시각 하나만 담습니다. 완전 오프라인으로
쓰려면 RapidOCR 모델을 한 번 캐시하고(또는 `--no-rapidocr`), `KAKAOCLI_GEMINI_OCR=off`를
설정하고, 클라우드 판별 키를 두지 않으면 됩니다.

## 기여

이슈와 PR을 환영합니다. [CONTRIBUTING.md](CONTRIBUTING.md)를 보세요. 빌드와 시험은
`cargo build --release --locked`와 `cargo test`로 하고, 실행한 플랫폼을 적어 주세요.

## 라이선스

[MIT](LICENSE). **비공식 도구로, 카카오와 제휴·보증·후원 관계가 없습니다.** 카카오톡은
카카오 주식회사의 상표입니다. 자신의 계정을 자동화하는 것은 앱 이용약관에 어긋날 수
있으며, 사용 책임은 사용자에게 있습니다.

<div align="center">

<img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/logo.svg" width="96" height="96" alt="터미널 프롬프트가 들어간 노란 말풍선">

# kakaocli

**이미 쓰고 있는 카카오톡 앱의 메시지를, 이미 가진 Mac·Windows PC·안드로이드 폰에서 터미널로 읽고 보냅니다.**

[English](README.md) · Rust 1.89+ · 비공식

[![crates.io](https://img.shields.io/crates/v/kakaocli)](https://crates.io/crates/kakaocli) [![license](https://img.shields.io/github/license/elfenomenokim/kakaocli)](LICENSE)

[할 수 있는 것](#할-수-있는-것) · [왜 필요한가](#왜-필요한가) · [안전](#안전-무엇을-건드리고-무엇을-건드리지-않나) · [설치](#설치) · [빠른 시작](#빠른-시작) · [명령](#명령) · [동작 환경](#동작-환경) · [자주 묻는 질문](#자주-묻는-질문)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/demo-dark-ko.gif">
    <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/demo-light-ko.gif" width="900" alt="기능 시연: kakaocli setup --check, doctor, chats, read, 테스트 계정의 나와의 채팅으로 확인한 보내기, 지원 환경">
  </picture>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/demo/send.gif" width="300" alt="kakaocli --android send가 메시지를 나와의 채팅에 전달하는 동안의 태블릿 화면">
  <br>
  <em>같은 보내기를 기기 화면으로 본 모습: 메시지가 카카오톡에 도착합니다.</em>
</p>

kakaocli는 이미 로그인해 둔 카카오톡 앱에서 대화를 읽고, 허용한 경우에만 이름을 지정한 정확한 방에
글을 보냅니다. 명령 하나에 결과 하나가 나오고 JSON으로도 받을 수 있어서 스크립트, cron, AI 에이전트가
내 대화를 읽을 수 있습니다. 비밀번호를 누구와 나눌 필요가 없고, 폰에는 아무것도 설치하지 않습니다.

## 할 수 있는 것

- **터미널에서 대화방 읽기.** `kakaocli read --chat "프로젝트 팀"`은 최근 메시지를 텍스트, JSON, JSONL로 출력합니다. `--since-last`와 `--watch`를 쓰면 새로 온 것만 받습니다.
- **Mac과 Windows PC에서는 원문 그대로.** 글자, 보낸 사람, 시각을 화면 인식 없이 카카오톡에서 직접 받고, 말풍선 하나가 메시지 하나로 나옵니다. `--since 09:00`으로 오늘 그 시각 이후만 읽을 수도 있습니다.
- **가드가 걸린 보내기.** 기본은 꺼짐입니다. 켜면 모든 보내기가 정확한 방에 묶이고, 속도 제한을 받고, 조금이라도 위험해 보이면 거부됩니다([안전](#안전-무엇을-건드리고-무엇을-건드리지-않나) 참고).
- **준비만 할 수도 있습니다.** `send --draft`는 글을(Windows에서는 파일도) 방에 넣어 두고 멈춥니다. 보고 나서 전송은 직접 누릅니다.
- **평소 부르는 이름으로 방 찾기.** 정확한 이름, 앞부분, 일부 글자, 초성(`ㅎㄱㄷ`)으로 로컬 이름 목록에서 찾습니다. 후보가 여럿이면 멈추고 목록을 보여 줄 뿐, 받는 사람을 짐작하지 않습니다.
- **내가 가진 기기에서 동작.** 안드로이드 폰·태블릿(adb), Mac, Windows PC 각각 독립적이고, 계정·API 키·클라우드 서비스가 필요 없습니다.
- **모를 때는 모른다고 말하기.** 시각과 보낸 사람은 지어내지 않고 `null`로 돌려주고, `doctor`는 어떤 권한이나 엔진이 빠졌는지 정확히 알려 줍니다.

## 왜 필요한가

카카오톡 메시지는 앱 화면에서만 볼 수 있고, 스크립트가 읽을 방법은 따로 없습니다. 공식 API는 내 대화가 아니라 서비스 개발용이고, 프로토콜 라이브러리는 공식 앱 대신 내 계정으로 로그인합니다. kakaocli는 남은 길을 택했습니다. 이미 열려 있는 내 카카오톡 창을 그대로 씁니다.

| | kakaocli | [카카오톡 메시지 API](https://developers.kakao.com/docs/latest/ko/kakaotalk-message/common) | [node-kakao](https://github.com/storycraft/node-kakao) 같은 LOCO 프로토콜 라이브러리 |
|---|---|---|---|
| 용도 | 스크립트나 에이전트로 내 대화 다루기 | 서비스 사용자끼리 메시지 주고받기 | 공식 앱을 대신하는 클라이언트 |
| 내 대화 읽기 | 방의 최근 부분(Mac·Windows 최대 8개 화면, 안드로이드는 한 화면) | 안 됨, 발송 전용 | 됨 |
| 보내는 대상 | 이름을 지정한 정확한 방 | 나 자신, 또는 권한을 받은 뒤 같은 서비스를 쓰는 친구 | 모든 방 |
| 로그인 | 이미 로그인해 둔 앱 | 등록한 앱의 카카오 로그인 | 공식 앱 밖에서 내 계정으로 |
| 감수할 점 | 잠기지 않은 화면이나 연결된 폰이 필요하고, OCR로 대신 읽을 때는 틀릴 수 있음 | 앱 등록과 검수 | 비공식 프로토콜 사용 |

## 안전: 무엇을 건드리고 무엇을 건드리지 않나

**하지 않는 것:** 카카오 서버에 로그인하기, 카카오 프로토콜 사용, 대화 기록 파일 읽기·복사, 앱 우회. (카카오톡 앱 자체는 평소처럼 카카오와 통신합니다.) 그 창을 쓰는 사람이 볼 수 있는 것만 봅니다.

**하는 것:**

- **지정한 카카오톡 창 하나의 대화만 읽습니다.** 다른 방이나 다른 앱은 읽지 않습니다. 범위는 [읽기가 멈추는 곳](#읽기가-멈추는-곳)에 있습니다.
- **설정에서 `send_enabled = true`로 켜기 전에는 보내지 않습니다.** `--draft`는 보내는 일이 없으므로 이 설정 없이도 됩니다. `--dry-run`은 앱과 클립보드를 건드리지 않고 보낼 내용만 보여 줍니다.
- **입력하기 전에 확인합니다.** PC: 이름을 지정한 정확한 방 창이어야 하고 입력창이 비어 있어야 하며(보내지 않은 글을 덮어쓰지 않습니다), Enter 전에 입력창의 글자를 다시 읽어 확인합니다. 안드로이드: 카카오 자체 공유 선택기에서 제목이 정확히 같은 행이어야 합니다. 모든 플랫폼에서 실행 사이에도 이어지는 속도 제한이 걸리고, PC에서는 화면이 잠겨 있으면 입력하지 않습니다.
- **보지 못한 전달은 전달됐다고 하지 않습니다.** PC 보내기는 Enter 뒤 최대 2.5초 동안 방을 다시 읽고, 보낸 글자가 정확히 있을 때만 `delivery_verified: true`를 보고합니다. Windows에서는 카카오톡이 복사해 준 대화에 그 글이 보내기 전보다 한 번 더 있어야 하고, Mac에서는(Windows에서 복사가 안 될 때도) 가장 최근의 내 말풍선을 로컬 OCR로 봅니다. 아니면 `false`와 이유(`delivery_note`)를 보고합니다. 안드로이드 보내기는 방을 다시 읽은 뒤 `appeared`를 보고합니다. 중요하면 보낸 뒤 방을 직접 읽어 확인하세요.
- **비밀은 출력에 남기지 않습니다.** 선택 기능 키는 OS 자격 증명 저장소(또는 소유자 전용 파일)에 있고, `keys list`와 `doctor`는 키가 어디서 왔는지만 출력하지 키 값은 출력하지 않습니다.
- **기본은 로컬입니다.** 클라우드 보조 기능(Gemini, Jev)은 키를 넣기 전까지 꺼져 있습니다. Gemini 전사를 켜면 잘라낸 대화 이미지가 Google로 전송되고, 판별 보조 기능에는 익명의 매치 특징만 가며 방 이름이나 메시지 본문은 가지 않습니다.

자세한 내용: [프라이버시](#프라이버시), [한계](#한계), [SECURITY.md](SECURITY.md).

## 설치

하나만 고르세요. 릴리스는 [v0.1.13 페이지](../../releases/tag/v0.1.13)에 있고, 모든 파일의 체크섬은 거기 `SHA256SUMS.txt`에 있습니다.

| 쓰는 환경 | 설치 |
|---|---|
| **macOS** (Apple silicon·Intel 공용 universal 바이너리 하나) | `curl -L https://github.com/elfenomenokim/kakaocli/releases/download/v0.1.13/kakaocli-0.1.13-macos-universal.tar.gz \| tar xz && mv kakaocli ~/.local/bin/` |
| **Windows x64** | [kakaocli-0.1.13-windows-x64.zip](https://github.com/elfenomenokim/kakaocli/releases/download/v0.1.13/kakaocli-0.1.13-windows-x64.zip)을 받아 `%LOCALAPPDATA%\kakaocli\`에 풉니다. 로컬 OCR용 공식 Microsoft ONNX Runtime DLL이 들어 있습니다. |
| **Rust가 있는 모든 OS** (Linux에서는 안드로이드 경로) | `cargo install kakaocli` (Rust 1.89+). Windows는 RapidOCR에 필요한 DLL이 들어 있는 zip을 권장합니다. |
| **소스에서 빌드** | `cargo build --release --locked`. Windows는 MSVC C++ 빌드 도구와, exe 옆에 둘 [Microsoft.ML.OnnxRuntime 1.26.0 NuGet 패키지](https://www.nuget.org/packages/Microsoft.ML.OnnxRuntime/1.26.0)의 `onnxruntime.dll`, `onnxruntime_providers_shared.dll`도 필요합니다(패키지 SHA-256 `50cc3772668f04b8373ad65a36793f94699bc4e818f6e691fc68f1578c38ce42`). 재배포할 때는 패키지 라이선스를 함께 넣으세요. |

안드로이드는 kakaocli를 실행하는 컴퓨터에 [Android platform tools](https://developer.android.com/tools/releases/platform-tools)(`adb`)가 필요합니다. 폰에는 아무것도 설치하지 않습니다.

실제로 실행해 본 빌드는 [동작 환경](#동작-환경)에 적었습니다. 거기 없는 것은 빌드만 된 것이고 시험하지 않았습니다.

## 빠른 시작

`kakaocli setup`이 기기를 감지하고 답변대로 `config.toml`을 씁니다(`--check`는 감지 결과만 보여 주고 쓰지 않습니다).

### 안드로이드 폰·태블릿

1. 기기에서 **개발자 옵션 → USB 디버깅**을 켜고 연결한 뒤 컴퓨터를 승인합니다. `adb devices`에 `unauthorized`가 아니라 `device`로 보여야 합니다. (무선은 `adb pair`, `adb connect`.)
2. 실행합니다.

```console
$ kakaocli setup
$ kakaocli --android chats
Fenok
IBK기업은행
롯데잇츠
...

$ kakaocli --android read --chat "Fenok"
오후 4:02 me: kakaocli 데모 준비 중
오후 4:02 me: Hello from kakaocli!
...
```

3. 보내려면 설정에서 `send_enabled = true`로 바꾸고, `--dry-run`을 해 본 뒤, 먼저 **나와의 채팅**에 보내 보세요.

```console
$ kakaocli --android send --self --chat "Fenok" --text "Hello from kakaocli!"
chat: Fenok
text: Hello from kakaocli!
route: kakao-picker
appeared: true
```

기기가 여러 대면 `--serial 시리얼`(또는 `ANDROID_SERIAL`)을 씁니다. `login` 단계는 없습니다. 폰에서 직접 로그인하세요.

### Mac 또는 Windows PC

1. PC 카카오톡에 로그인합니다. **macOS:** *개인정보 보호 및 보안 → 화면 및 시스템 오디오 녹음*과 *손쉬운 사용*에서 터미널을 허용하고 터미널을 다시 엽니다. **Windows:** `doctor`가 한국어 OCR 기능이 없다고 하면 설치합니다.
2. 실행합니다.

```sh
kakaocli setup
kakaocli doctor                       # 모든 줄이 오류 없이 답해야 합니다
kakaocli index --refresh              # 방과 친구 이름을 로컬에 저장
kakaocli chats
kakaocli read --chat "Example chat" --json
kakaocli send --chat "Example chat" --text "Hello" --dry-run
```

앱이 로그아웃 상태라면 `kakaocli login`이 `kakaocli keys set kakao`로 저장해 둔 아이디·비밀번호를 앱의 로그인 창에 채워 주고, 카카오가 요구하면 폰 승인을 기다립니다. 컴퓨터에서 로그인하면 카카오 규칙상 이전 PC 로그인은 끊깁니다. `login --confirm-logout`은 그 확인 창만 받아들입니다.

## 명령

| 명령 | 하는 일 | macOS | Windows | 안드로이드 |
|---|---|:-:|:-:|:-:|
| `chats` | 방 목록(PC: 열린 창과 채팅 탭에 보이는 행, 안드로이드: 보이는 행) | ✓ | ✓ | ✓ |
| `read --chat 이름` | 최근 메시지를 `시각 보낸사람: 내용`으로 출력(모르면 `--:--` / `?`) | ✓ | ✓ | ✓ |
| `read --watch` | 계속 읽으며 새 메시지만 출력(`--interval`, 기본·최소 5초) | ✓ | ✓ | ✓ |
| `read --since-last` | 그 방을 지난번에 읽은 뒤 새로 온 것만 | ✓ | ✓ | ✓ |
| `read --since HH:MM` | 오늘 그 시각(24시간제) 이후 메시지만 | ✓ | ✓ | |
| `send --chat 이름 --text 내용` | 가드를 거쳐 메시지 하나 보내기(비어 있지 않고 UTF-16 4000단위 이하, 제어 문자 없음. 여러 줄은 macOS와 Windows) | ✓ | ✓ | ✓ |
| `send --draft` | 글이나 파일을 방에 준비만 하고 멈춤. 전송은 직접 누름 | ✓ | ✓ | |
| `send --file 경로` | 한 폴더에 있는 파일 보내기(파일마다 반복), 글이 있으면 그다음에 보냄 | | ✓ | |
| `send --dry-run` | 보낼 내용만 보여 주고 아무것도 건드리지 않음 | ✓ | ✓ | ✓ |
| `send --self` | 같은 공유 선택기 경로로 나와의 채팅에 보내기(`--android` 필요) | | | ✓ |
| `friends` / `open-chats` | 보이는 친구 / 참여 중인 오픈채팅방 목록 | | | ✓ |
| `index [--refresh]` | 방·친구 이름을 로컬에 저장해 `--chat`을 빠르고 느슨하게 찾음 | ✓ | ✓ | ✓ |
| `status` | 실행 여부, 로그인 여부, 화면 잠금, 계정, 앱 버전 | ✓ | ✓ | ✓ |
| `status --refresh-account` | 프로필 화면에서 계정 다시 읽기(폰 화면이 움직임) | | | ✓ |
| `login` | PC 로그인 상태 확인·완료(`--wait-seconds`, `--confirm-logout`) | ✓ | ✓ | |
| `start` / `quit` | PC 카카오톡 켜기 / 끄기 | ✓ | ✓ | |
| `doctor` | 권한, OCR 엔진, adb 기기, 선택 기능 존재 여부 점검 | ✓ | ✓ | ✓ |
| `setup [--check] [--yes]` | 이 기기를 감지하고 해당하는 것만 물어 첫 설정 파일 작성 | ✓ | ✓ | ✓ |
| `keys set\|list\|remove gemini\|jev\|kakao` | 선택 기능 키를 OS 자격 증명 저장소에 보관 | ✓ | ✓ | ✓ |

모든 명령에 `--json`(또는 `--format json|jsonl`), `--android [--serial 시리얼]`, `--config 파일`을 붙일 수 있습니다.

**대화방 찾기.** `--chat`은 먼저 이름이 정확히 같은 방을 찾고, 다음으로 로컬 목록에서 앞부분, 일부 글자, 초성으로 찾습니다. 점수가 같은 방이 여럿이고 Jev나 Gemini Decision을 설정했다면 그쪽에 고르게 하고(익명 특징만 전달), 아니면 후보를 보여 주며 멈춥니다. PC에서 열려 있지 않은 방은 저장된 이름으로 채팅·친구 목록에서 열어 줍니다.

### 읽는 방법

| | 원문을 얻는 곳 | 안 될 때 |
|---|---|---|
| macOS | macOS 손쉬운 사용으로 카카오톡이 알려 주는 글, 보낸 사람, 시각 | 한 화면을 OCR로 읽고 `note`에 적음(Apple Vision 다음 RapidOCR) |
| Windows | 그 방의 메시지 목록에서 카카오톡 자체의 "전체 선택"과 "복사" | 한 화면을 OCR로 읽고 이유를 `note`에 적음(RapidOCR 다음 Windows.Media.Ocr) |
| 안드로이드 | adb로 읽은 화면 구조(UI 트리) | 스크린샷 OCR |

Mac에서도 날짜 구분선은 글자로 받을 수 없어, 날짜가 필요할 때 그 줄만 캡처해 읽습니다. Gemini 키를 넣으면 로컬 OCR이 약하게 읽은 화면만 Gemini가 읽습니다. JSON의 `provider`가 어떤 방법으로 읽었는지 알려 줍니다(Mac 원문은 `kakaotalk-accessibility`, Windows 원문은 `kakaotalk-copy`).

Windows에서는 복사한 대화가 클립보드에 몇 밀리초 머문 뒤 원래 있던 글이 돌아옵니다. 방이 가려져 있거나 최소화되어 있어도 읽고, 어떤 창도 앞으로 나오지 않습니다. 다음 경우에는 OCR로 읽습니다.

- 클립보드에 글자가 아닌 것(그림, 파일)이 있을 때. 클립보드는 건드리지 않습니다.
- 카카오톡에서 쉬지 않고 글을 쓰고 있을 때. 키 입력이 0.3초 멈추는 첫 순간에 읽고, 길어도 2초까지만 기다립니다(`--watch`는 OCR 대신 다음 차례에 다시 읽습니다).
- 메시지 목록을 하나로 정할 수 없거나, 복사된 것이 없거나, 모르는 형식일 때(예: 영어로 쓰는 카카오톡)

읽은 결과는 이런 모양입니다(Mac 예시).

```text
오전 9:12 민수: 오늘 회의 자료 올렸어요
오전 9:12 민수: [파일] 회의자료.pdf
오전 9:14 지은: [답장] 확인했습니다
오전 9:15 me: [사진]
```

### 읽기가 멈추는 곳

안드로이드, 그리고 OCR로 읽을 때는 보이는 한 화면을 읽습니다. Mac과 Windows PC는 가장 최근 메시지부터 거슬러 올라가다가 아래 중 먼저 닿는 곳에서 멈춥니다.

| 실행 | 멈추는 곳 |
|---|---|
| `read` | 지난번 읽은 메시지, 또는 오늘의 시작. 최근 한 화면은 항상 보여 줌 |
| `read --since HH:MM` | 오늘 그 시각. 지난번 읽은 메시지에서는 멈추지 않음 |
| `read --since-last`, `--watch` | 지난번 읽은 메시지. 자정을 넘어서도 찾아감 |
| 모두 | 8개 화면 또는 60줄 |

- JSON의 `stop_reason`이 멈춘 이유를, `screens_read`, `first_time`, `last_time`이 읽은 범위를 알려 줍니다.
- 지난번 메시지를 못 찾으면 새 글을 짐작하지 않고 `anchor_found: false`를 돌려줍니다. 옵션 없이 `read`를 한 번 실행하면 그 지점부터 다시 시작합니다.
- Mac은 0.1.10 이하, Windows는 0.1.11 이하에서 저장한 읽은 위치를 알아보지 못합니다. 업데이트한 뒤 방마다 옵션 없이 `read`를 한 번 실행하세요.
- Windows에서 OCR로 읽은 위치는 따로 저장합니다. 다음에 복사로 읽으면 지난번 복사한 곳에서 이어집니다.

## 동작 원리

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/diagrams/command-flow.ko.dark.png">
  <img src="https://raw.githubusercontent.com/elfenomenokim/kakaocli/main/docs/diagrams/command-flow.ko.light.png" width="640" alt="흐름: 명령이 방을 찾고, 플랫폼에 따라 카카오톡 원문이나 OCR이나 UI 노드로 읽어 결과를 냅니다. 보내기는 초안 가드를 지나 보낸 뒤 방을 다시 읽어 확인합니다">
</picture>

보내기 전에 플랫폼별로 확인하는 것:

| 확인 | macOS | Windows | 안드로이드 |
|---|:-:|:-:|:-:|
| `send_enabled = true`(`--draft`는 제외) | ✓ | ✓ | ✓ |
| 정확한 방(제목) | 창 제목 | 창 제목 | 카카오 공유 선택기의 정확한 행 |
| 입력창이 비어 있음 | ✓ | ✓ | 해당 없음(선택기 경로) |
| Enter 전 글자 확인 | 입력창 값을 다시 읽음 | 붙여넣은 글자를 다시 읽고 클립보드 복원 | 해당 없음 |
| 파일 | 해당 없음 | 카카오톡 전송 창의 개수와 전송 버튼을 읽음 | 해당 없음 |
| 클립보드 | 쓰지 않음(한 줄은 키 입력, 여러 줄은 값 넣기) | 붙여넣기 후 복원. 글자가 아닌 클립보드는 덮어쓰지 않고 글자를 직접 입력하거나 넣음. 파일에는 쓰지 않음 | 쓰지 않음 |
| 화면 잠금 확인(유휴 대기 없음) | ✓ | ✓ | 보안 잠금이 걸린 폰은 거부 |
| 속도 제한(`send_interval_seconds`, `send_burst`) | ✓ | ✓ | ✓ |
| 전달 확인 | 방 다시 읽기(`delivery_verified`) | 방 다시 읽기(`delivery_verified`) | `appeared` 다시 읽기 |

## 동작 환경

바람이 아니라 실제 상태입니다. "시험함"은 릴리스 빌드를 실제 카카오톡에 대고 실행해 봤다는 뜻입니다.

| 환경 | 상태 |
|---|---|
| macOS, Apple silicon (Mac mini M4), 한국어 카카오톡 26.9.0 | 시험함: 읽기, 보내기 |
| Windows 11 x64 노트북, 카카오톡 26.10.0.5364 | 시험함: 읽기, 보내기 |
| Windows 11 x64 데스크톱, 카카오톡 26.11.0.5380 | 시험함: 읽기. 보내기는 26.10과 화면 배치가 같아 켜 두었지만 실제로 보내 본 기록은 아직 없음. 다른 카카오톡 버전은 알려진 보내기 레이아웃이 없어 **읽기 전용** |
| Windows 10 x64 데스크톱, 한국어 카카오톡 26.11.0.5380, 화면 배율 100% | 시험함: 복사로 읽기(가려진 방, 최소화한 방 포함), 열려 있는 방에 보내기 |
| 안드로이드 태블릿: Galaxy Tab S8 Ultra (세로) | 시험함: chats, 읽기, 보내기 |
| 안드로이드 태블릿: iPlay 60 (세로) | 시험함: chats. 다른 명령은 여기에 기록된 결과 없음 |
| 안드로이드 폴더블: Galaxy Z Fold4, 카카오톡 26.10.2, kakaocli 0.1.1 | **커버 화면** 시험함: chats, 읽기, 나와의 채팅 보내기. **메인 화면** 시험함: chats, 읽기(보내기는 안 함). 메인 화면은 펼침 상태를 소프트웨어로 바꿔 시험했고 **폰을 실제로 펼치지는 않았습니다.** |
| 그 밖의 안드로이드 폰, 가로 화면, 사용자 정의 채팅 폴더 | 시험하지 않음 |
| Intel Mac, Windows ARM | 빌드되거나 동작할 것으로 예상될 뿐 **시험하지 않음** |
| Linux | PC 카카오톡 드라이버 없음. 안드로이드 경로는 빌드되지만 우리가 시험하지는 않음 |
| PC의 오픈채팅 탭 스캔 | 지원하지 않음(안드로이드 `open-chats`는 참여 중인 방을 보여 줌) |

우리 기기에서 잰 시간(2026년 12월, 릴리스 빌드):

| 기기 | 명령 | 시간 |
|---|---|---|
| Mac mini M4 | PC 읽기, 방 창이 열려 있을 때 | 새 글만 0.5–0.9초, 8개 화면 약 2초 |
| Mac mini M4 | PC 읽기, 닫힌 방을 열어서 | 5–11초 |
| Mac mini M4 | PC 보내기 | 약 2초 |
| Windows 10 데스크톱 | 읽기, 방 창이 열려 있을 때 | 새 글만 0.1초, 8개 화면 약 0.3초 |
| Windows 10 데스크톱 | 읽기, 닫힌 방을 열어서 | 2–10초 |
| Windows 11 노트북 | 보내기 | 1.2–1.9초 |
| Galaxy Tab S8 Ultra | chats / 보내기 | 약 4–5초 / 약 12초 |
| iPlay 60 태블릿 | chats | 약 9초 |

안드로이드 시간은 대부분 공유 선택기 왕복입니다.

## 자주 묻는 질문

**써도 되나요?** 비공식 도구이며 카카오와 무관합니다. 내가 로그인한 내 앱을 다루지만, 계정 자동화는 카카오톡 이용약관에 어긋날 수 있고 그 위험과 책임은 사용자에게 있습니다.

**카카오 비밀번호가 필요한가요?** 아니요. 선택 기능인 PC `login` 도우미만 `keys set kakao`로 저장해 둔 아이디·비밀번호를 앱의 로그인 창에 채웁니다. 읽기와 보내기에는 필요 없습니다.

**긴 대화가 일부만 보이는 이유는요?** 저장된 대화 기록이 아니라 앱 창을 읽기 때문입니다. 얼마나 읽고 어디서 멈추는지는 [읽기가 멈추는 곳](#읽기가-멈추는-곳)에 있습니다.

**엉뚱한 방을 고르면요?** 고르는 대신 거부해야 합니다. 확인된 방이 아닌 곳으로 보내는 것은 보안 결함으로 다룹니다. [SECURITY.md](SECURITY.md)에 따라 비공개로 알려 주세요.

**폰 잠금을 풀어 주나요?** 아니요. 화면을 깨우고 보안이 없는 단순 잠금 화면은 밀어서 넘기지만, PIN·패턴·비밀번호 잠금이 걸려 있으면 오류로 멈춥니다.

**여러 기기에서 같이 쓸 수 있나요?** 됩니다. 기기마다 설치, 설정, 인덱스, `send_enabled` 스위치가 따로이고 동기화되는 것은 없습니다. 카카오는 계정당 PC 로그인을 하나만 허용하는 점을 기억하세요.

**일부 줄이 빠지거나 틀리는 이유는요?** Mac과 Windows PC는 카카오톡의 원문을 쓰지만 카카오톡이 알려 주지 않는 것은 빠집니다. OCR로 대신 읽을 때는 글자를 틀리거나 줄을 놓칠 수 있고, 그때는 `note`에 적습니다. 자세한 목록은 [한계](#한계)에 있습니다. 판단할 수 없는 것은 추측하지 않고 표시합니다.

**Gemini나 Jev가 있어야 하나요?** 아니요. 키 없이도 전부 동작합니다. 어려운 화면이나 모호한 방 이름에서만 도움이 됩니다.

## 선택 프로바이더

키를 넣기 전까지 모두 꺼져 있고, 하나도 없이 처음부터 끝까지 동작합니다.

| 프로바이더 | 더해 주는 것 | 없으면 |
|---|---|---|
| Apple Vision (macOS 내장) | 오프라인 OCR | macOS에는 항상 있음 |
| Windows.Media.Ocr (Windows 내장) | 오프라인 OCR | 한국어 OCR 기능 설치 |
| RapidOCR ONNX (Windows는 DLL 동봉, 모델은 한 번만 약 23 MB 다운로드, 크기·SHA-256 검증) | 로컬 PP-OCR. Windows에서는 첫 선택, Apple silicon macOS에서는 예비 | `--no-rapidocr` 또는 `rapidocr_enabled = false` |
| Gemini (`GEMINI_API_KEY`) | 어려운 프레임의 클라우드 전사. **잘라낸 대화 이미지가 Google로 갑니다.** `GEMINI_OCR_MODEL`로 모델 변경, `GEMINI_API_KEY_EXCLUDE`에 적힌 키는 쓰지 않음 | 로컬 OCR만. 명령마다 `--no-gemini`, 전체는 `KAKAOCLI_GEMINI_OCR=off` |
| Jev (`TYPESAFE_API_KEY` / `JEV_API_KEY`) | 모호한 방 이름·보낸 사람 쪽 판별 | 정확한 이름을 요구함 |
| Gemini Decision (`GEMINI_DECISION_API_KEY`, 없으면 Gemini 키 사용) | Jev 키가 없을 때 같은 판별 | 동일 |

`kakaocli keys set gemini|jev|kakao`는 입력을 숨기고 묻고, OS 자격 증명 저장소(Keychain, Credential Manager, Secret Service)에 저장합니다. 저장소가 없으면 설정 옆의 비공개 파일(모드 `0600`, 소유자 전용 ACL)에 둡니다. 조회 순서는 환경 변수 → 저장된 키 → 설정의 `key_files`입니다.

## 레퍼런스

전역 플래그: `--android`, `--serial`, `--config`, `--no-rapidocr`, `--no-gemini`, `--format text|json|jsonl`(`--json`은 줄임). `--idle-seconds`는 예전 호출을 위해 계속 받지만 아무것도 기다리지 않습니다.

설정: macOS/Linux는 `~/.config/kakaocli/config.toml`, Windows는 `%LOCALAPPDATA%\kakaocli\config.toml`입니다(`--config`로 변경). 모르는 키가 있으면 거부합니다.

```toml
send_enabled = false        # 직접 켜기 전까지 보내기는 꺼져 있습니다
idle_seconds = 120          # 호환용으로 계속 읽지만 아무것도 기다리지 않습니다
agent_only = false          # 전용 자동화 데스크톱에서만 true
rapidocr_enabled = true
native_ocr_timeout_ms = 2000
send_interval_seconds = 3
send_burst = 3
# key_files = ['keys.env']  # 이 파일 기준 상대 경로 또는 절대 경로의 NAME=value 줄
# rapidocr_model_dir = '/path/to/verified/model/cache'
```

환경 변수: `KAKAOTALK_ID` / `KAKAOTALK_PASSWORD`(로그인), `GEMINI_API_KEY`, `GEMINI_API_KEY_EXCLUDE`, `GEMINI_OCR_MODEL`, `GEMINI_DECISION_API_KEY`, `GEMINI_DECISION_MODEL`, `TYPESAFE_API_KEY` / `JEV_API_KEY`, `KAKAOCLI_GEMINI_OCR=off`, `ANDROID_SERIAL`.

## 한계

**모든 플랫폼**

- 읽기는 방의 최근 부분만 돌려줍니다. 시각과 보낸 사람은 `null`일 수 있고, 같은 글이 반복되면 서로 구별할 ID가 없습니다.
- 계정당 PC 로그인 하나는 카카오의 규칙입니다.
- 보내기 한 번은 메시지 하나(UTF-16 4000단위 이하)이고, 안드로이드에서는 한 줄입니다. macOS 화면 기록 권한이 없거나 방을 읽을 수 없으면 확인하지 못하고 이유와 함께 `delivery_verified: false`를 보고합니다. 메시지가 사라졌다는 뜻은 아니니, 다시 보내기 전에 `read`로 확인하세요.
- `--draft`는 입력창에 있는 글을 덮어쓰지 않습니다. 먼저 준비한 글을 보내거나 지울 때까지 두 번째는 거부합니다.
- `--draft`가 끝나면 원래 쓰던 창이 다시 앞으로 옵니다. 준비한 방은 그 뒤에 있을 수 있습니다.

**macOS**

- 답장에 인용된 글과 링크 미리보기의 제목·설명은 나오지 않습니다. 답장은 `[답장]`으로 시작하고, 링크 주소는 나옵니다.
- 긴 메시지는 창에서 잘리는 약 500자까지만 나오고, 줄바꿈은 빈칸으로 바뀝니다.
- 사진, 이모티콘, 파일은 `[사진]`, `[이모티콘]`, `[파일] 이름`으로 나옵니다. 모르는 종류는 그 안의 글자나 `[알 수 없는 메시지]`로 나오고, 들어오고 나간 알림은 뺍니다.
- `--since HH:MM`은 오늘 글인지 확인하려고 날짜 구분선까지 읽습니다. 8개 화면이나 60줄 안에 구분선이 없으면 오늘 글로 봅니다.
- 읽기에는 손쉬운 사용과 화면 기록 권한이 필요합니다. Retina 화면과 자정을 넘긴 `--since-last`는 실제로 시험하지 않았습니다.
- Intel 빌드에는 RapidOCR이 없습니다(예비 OCR은 Apple Vision이 담당).

**Windows**

- `--file`은 한 폴더에 있는 파일만 받습니다. 카카오톡의 파일 선택 창이 그렇습니다. `--file --draft --text`를 함께 쓰면 파일만 준비하고 `text_pending: true`를 보고합니다. 창에서 전송을 누른 뒤 글만 `send --draft`로 다시 실행하세요.
- 파일과 글을 한 번에 보내면 속도 제한에서 메시지 두 개로 셉니다. 시작할 때 두 자리를 함께 잡고, 안 되면 아무것도 보내지 않습니다. `send_burst = 1`이면 따로 보내세요.
- `dialog_file_count`는 파일 개수와 맞는지 확인한 값입니다. `dialog_file_names`는 OCR로 읽어서 글자가 틀릴 수 있습니다.
- 사진이 여러 장이면 카카오톡이 한 번 더 묻습니다(사진 묶어보내기). kakaocli는 답하지 않고 멈춘 뒤 알려 줍니다. 한 장씩 보내거나 `--draft`를 쓰세요.
- 클립보드에 그림이나 파일이 있으면 보내기는 되지만 방의 대화를 복사할 수 없어서, 확인되지 않았다고 나올 수 있습니다.
- 카카오톡이 파일을 받은 뒤 전송 창을 띄우지 않으면, 이미 보내졌을 수 있다고 알리고 오류로 끝납니다.
- 카카오톡 26.10.0.5364와 26.11.0.5380에서만 보낼 수 있고(둘 다 시험함), 다른 버전은 읽기 전용입니다.
- 이름이 같은 방이 둘이면(예: 나와의 채팅과 오픈채팅) 어느 쪽도 열지 않습니다. 카카오톡에서 맞는 방을 연 뒤 다시 실행하세요. 이미 열려 있는 방은 그대로 씁니다.
- 열려 있지 않은 방에 보내려면 26.11의 화면 배치가 필요합니다. 검색 결과를 다 읽지 못하면 보내지 않고 방을 먼저 열어 달라고 합니다. `read`는 첫 결과를 열고 `note`에 적습니다.
- 복사한 글에는 메시지 종류가 없습니다. 내용이 `사진`, `동영상`, `이모티콘` 한 단어뿐이거나 `파일: `로 시작하면 사람이 직접 쓴 글이어도 `[사진]`, `[동영상]`, `[이모티콘]`, `[파일] 이름`으로 나오고, 답장은 보통 메시지와 구별되지 않습니다.
- 긴 메시지는 앞부분 약 500자만 복사되고 `...`로 끝날 수 있으며, 그럴 수 있을 때 `note`에 적습니다. 줄바꿈은 빈칸으로 바뀌고, 들어오고 나간 알림과 삭제된 메시지는 뺍니다.
- 내가 쓴 글은 나와의 채팅에서, 그리고 보낸 사람 이름이 로그인한 계정 이름과 같을 때 `me`로 나옵니다. 다른 이름을 쓰는 오픈채팅에서는 그 이름으로 나옵니다.
- 원문은 한국어 카카오톡과 잠기지 않은 화면에서만 읽습니다. 100%가 아닌 화면 배율과 자정을 넘긴 `--since-last`는 실제로 시험하지 않았습니다.
- 오픈채팅 탭의 방은 전체 이름으로만 찾습니다. `index`와 `chats`는 그 탭을 보여 주지 않습니다.
- OCR로 읽을 때는 작거나 대비가 낮은 글자, 스티커, 이미지 속 글자를 읽지 못합니다.

**안드로이드와 Linux**

- 안드로이드는 위에 적은 태블릿의 세로 화면과 Fold4 행에 적은 범위에서만 시험했습니다. 화면을 깨우고 카카오톡을 실행할 수 있으며, 보안 잠금은 뚫지 않습니다.
- 계정을 처음 읽을 때는 폰이 깨어 있고 잠금이 풀려 있어야 합니다. 이후에는 앱이 꺼져 있어도 마지막으로 읽은 프로필을 `cached` 표시와 함께 돌려줍니다.
- Linux에는 PC 드라이버가 없습니다.

## 프라이버시

메시지 본문과 스크린샷은 저장하지 않습니다. 설정 폴더에 남는 것은 다음과 같습니다.

| 무엇 | 내용 |
|---|---|
| 읽은 위치 | 해시된 채팅 키마다 마지막 줄의 SHA-256. macOS와 Windows는 마지막 메시지 8개마다 보낸 사람·시각·내용으로 만든 짧은 SHA-256(같은 글이 반복되면 더 많이) |
| 보내기 속도 | 시각 하나 |
| 방 인덱스 | 방 이름과 친구 이름 |
| `account.json` | PC `status`가 읽은 로그인 계정의 이름·이메일·전화번호, 최대 7일. macOS는 앱 창에서, Windows는 앱이 저장해 둔 작은 계정 목록에서 읽으며 대화 데이터가 아님 |
| 안드로이드 프로필 | `status --refresh-account`를 쓸 때만, adb 시리얼의 해시를 키로 최대 7일 |

안드로이드 `status`는 안드로이드 계정 목록에서 카카오톡 계정을 읽고 저장하지 않습니다.

Windows에서 읽을 때는 [읽는 방법](#읽는-방법)에 적은 대로 클립보드를 씁니다. 복사한 대화는 아주 잠깐만 있어서 클립보드 기록(Win+V)에 남지 않았습니다(시험 복사 72번 중 0번). 원래 있던 글은 기록과 클라우드 클립보드에 다시 남지 않게 표시해서 되돌립니다.

완전 오프라인으로 쓰려면 RapidOCR 모델을 한 번 캐시하고(또는 `--no-rapidocr`), `KAKAOCLI_GEMINI_OCR=off`를 설정하고, 클라우드 판별 키를 두지 않으면 됩니다.

## 기여

이슈와 PR을 환영합니다. [CONTRIBUTING.md](CONTRIBUTING.md)를 보세요. 빌드와 시험은 `cargo build --release --locked`와 `cargo test --locked`로 하고, 실행한 플랫폼을 적어 주세요.

## 라이선스

[MIT](LICENSE). **비공식 도구로, 카카오와 제휴·보증·후원 관계가 없습니다.** 카카오톡은 카카오 주식회사의 상표입니다. 자신의 계정을 자동화하는 것은 앱 이용약관에 어긋날 수 있으며, 사용 책임은 사용자에게 있습니다.

<!-- language-check: allow — public Korean documentation -->
# 명령어와 설정

[처음으로](https://github.com/elfenomenokim/katokbridge/blob/main/README.ko.md) · [English](https://github.com/elfenomenokim/katokbridge/blob/main/docs/commands.md)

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
| `mcp [--allow-send]` | 클로드, 코덱스 같은 AI 앱에 연결하는 MCP 서버 | ✓ | ✓ | ✓ |

모든 명령에 `--json`(또는 `--format json|jsonl`), `--android [--serial 시리얼]`, `--config 파일`을 붙일 수 있습니다.

**대화방 찾기.** `--chat`은 먼저 이름이 정확히 같은 방을 찾고, 다음으로 로컬 목록에서 앞부분, 일부 글자, 초성으로 찾습니다. 점수가 같은 방이 여럿이고 Jev나 Gemini Decision을 설정했다면 그쪽에 고르게 하고(익명 특징만 전달), 아니면 후보를 보여 주며 멈춥니다. PC에서 열려 있지 않은 방은 저장된 이름으로 채팅·친구 목록에서 열어 줍니다.

## 설정과 환경 변수

전역 플래그: `--android`, `--serial`, `--config`, `--no-rapidocr`, `--no-gemini`, `--format text|json|jsonl`(`--json`은 줄임). `--idle-seconds`는 예전 호출을 위해 계속 받지만 아무것도 기다리지 않습니다.

설정: macOS/Linux는 `~/.config/katokbridge/config.toml`, Windows는 `%LOCALAPPDATA%\katokbridge\config.toml`입니다(`--config`로 변경). 모르는 키가 있으면 거부합니다.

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

환경 변수: `KAKAOTALK_ID` / `KAKAOTALK_PASSWORD`(로그인), `GEMINI_API_KEY`, `GEMINI_API_KEY_EXCLUDE`, `GEMINI_OCR_MODEL`, `GEMINI_DECISION_API_KEY`, `GEMINI_DECISION_MODEL`, `TYPESAFE_API_KEY` / `JEV_API_KEY`, `KATOKBRIDGE_GEMINI_OCR=off`, `ANDROID_SERIAL`.

## 선택 프로바이더

키를 넣기 전까지 모두 꺼져 있고, 하나도 없이 처음부터 끝까지 동작합니다.

| 프로바이더 | 더해 주는 것 | 없으면 |
|---|---|---|
| Apple Vision (macOS 내장) | 오프라인 OCR | macOS에는 항상 있음 |
| Windows.Media.Ocr (Windows 내장) | 오프라인 OCR | 한국어 OCR 기능 설치 |
| RapidOCR ONNX (Windows는 DLL 동봉, 모델은 한 번만 약 23 MB 다운로드, 크기·SHA-256 검증) | 로컬 PP-OCR. Windows에서는 첫 선택, Apple silicon macOS에서는 예비 | `--no-rapidocr` 또는 `rapidocr_enabled = false` |
| Gemini (`GEMINI_API_KEY`) | 어려운 프레임의 클라우드 전사. **잘라낸 대화 이미지가 Google로 갑니다.** `GEMINI_OCR_MODEL`로 모델 변경, `GEMINI_API_KEY_EXCLUDE`에 적힌 키는 쓰지 않음 | 로컬 OCR만. 명령마다 `--no-gemini`, 전체는 `KATOKBRIDGE_GEMINI_OCR=off` |
| Jev (`TYPESAFE_API_KEY` / `JEV_API_KEY`) | 모호한 방 이름·보낸 사람 쪽 판별 | 정확한 이름을 요구함 |
| Gemini Decision (`GEMINI_DECISION_API_KEY`, 없으면 Gemini 키 사용) | Jev 키가 없을 때 같은 판별 | 동일 |

`katokbridge keys set gemini|jev|kakao`는 입력을 숨기고 묻고, OS 자격 증명 저장소(Keychain, Credential Manager, Secret Service)에 저장합니다. 저장소가 없으면 설정 옆의 비공개 파일(모드 `0600`, 소유자 전용 ACL)에 둡니다. 조회 순서는 환경 변수 → 저장된 키 → 설정의 `key_files`입니다.

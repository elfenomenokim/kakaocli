<!-- language-check: allow — public Korean documentation -->
# 안전과 저장되는 것

[처음으로](https://github.com/elfenomenokim/katokbridge/blob/main/README.ko.md) · [English](https://github.com/elfenomenokim/katokbridge/blob/main/docs/privacy.md)

**클로드나 코덱스로 읽으면** 읽은 대화가 그 AI 회사로 전달됩니다. 아래의 "로컬"은 katokbridge 자체를 말합니다.

**하지 않는 것:** 카카오 서버에 로그인하기, 카카오 프로토콜 사용, 대화 기록 파일 읽기·복사, 앱 우회. (카카오톡 앱 자체는 평소처럼 카카오와 통신합니다.) 그 창을 쓰는 사람이 볼 수 있는 것만 봅니다.

**하는 것:**

- **지정한 카카오톡 창 하나의 대화만 읽습니다.** 다른 방이나 다른 앱은 읽지 않습니다. 범위는 [읽기가 멈추는 곳](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/reading.md#읽기가-멈추는-곳)에 있습니다.
- **설정에서 `send_enabled = true`로 켜기 전에는 보내지 않습니다.** `--draft`는 보내는 일이 없으므로 이 설정 없이도 됩니다. `--dry-run`은 앱과 클립보드를 건드리지 않고 보낼 내용만 보여 줍니다.
- **입력하기 전에 확인합니다.** PC: 이름을 지정한 정확한 방 창이어야 하고 입력창이 비어 있어야 하며(보내지 않은 글을 덮어쓰지 않습니다), Enter 전에 입력창의 글자를 다시 읽어 확인합니다. 안드로이드: 카카오 자체 공유 선택기에서 제목이 정확히 같은 행이어야 합니다. 모든 플랫폼에서 실행 사이에도 이어지는 속도 제한이 걸리고, PC에서는 화면이 잠겨 있으면 입력하지 않습니다.
- **보지 못한 전달은 전달됐다고 하지 않습니다.** PC 보내기는 Enter 뒤 최대 2.5초 동안 방을 다시 읽고, 보낸 글자가 정확히 있을 때만 `delivery_verified: true`를 보고합니다. Windows에서는 카카오톡이 복사해 준 대화에 그 글이 보내기 전보다 한 번 더 있어야 하고, Mac에서는(Windows에서 복사가 안 될 때도) 가장 최근의 내 말풍선을 로컬 OCR로 봅니다. 아니면 `false`와 이유(`delivery_note`)를 보고합니다. 안드로이드 보내기는 방을 다시 읽은 뒤 `appeared`를 보고합니다. 중요하면 보낸 뒤 방을 직접 읽어 확인하세요.
- **비밀은 출력에 남기지 않습니다.** 선택 기능 키는 OS 자격 증명 저장소(또는 소유자 전용 파일)에 있고, `keys list`와 `doctor`는 키가 어디서 왔는지만 출력하지 키 값은 출력하지 않습니다.
- **기본은 로컬입니다.** 클라우드 보조 기능(Gemini, Jev)은 키를 넣기 전까지 꺼져 있습니다. Gemini 전사를 켜면 잘라낸 대화 이미지가 Google로 전송되고, 판별 보조 기능에는 익명의 매치 특징만 가며 방 이름이나 메시지 본문은 가지 않습니다.

자세한 내용: [프라이버시](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/privacy.md#저장되는-것), [한계](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/limits.md), [SECURITY.md](https://github.com/elfenomenokim/katokbridge/blob/main/SECURITY.md).

## 저장되는 것

메시지 본문과 스크린샷은 저장하지 않습니다. 설정 폴더에 남는 것은 다음과 같습니다.

| 무엇 | 내용 |
|---|---|
| 읽은 위치 | 해시된 채팅 키마다 마지막 줄의 SHA-256. macOS와 Windows는 마지막 메시지 8개마다 보낸 사람·시각·내용으로 만든 짧은 SHA-256(같은 글이 반복되면 더 많이) |
| 보내기 속도 | 시각 하나 |
| 방 인덱스 | 방 이름과 친구 이름 |
| `account.json` | PC `status`가 읽은 로그인 계정의 이름·이메일·전화번호, 최대 7일. macOS는 앱 창에서, Windows는 앱이 저장해 둔 작은 계정 목록에서 읽으며 대화 데이터가 아님 |
| 안드로이드 프로필 | `status --refresh-account`를 쓸 때만, adb 시리얼의 해시를 키로 최대 7일 |

안드로이드 `status`는 안드로이드 계정 목록에서 카카오톡 계정을 읽고 저장하지 않습니다.

Windows에서 읽을 때는 [읽는 방법](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/reading.md)에 적은 대로 클립보드를 씁니다. 복사한 대화는 아주 잠깐만 있어서 클립보드 기록(Win+V)에 남지 않았습니다(시험 복사 72번 중 0번). 원래 있던 글은 기록과 클라우드 클립보드에 다시 남지 않게 표시해서 되돌립니다.

완전 오프라인으로 쓰려면 RapidOCR 모델을 한 번 캐시하고(또는 `--no-rapidocr`), `KATOKBRIDGE_GEMINI_OCR=off`를 설정하고, 클라우드 판별 키를 두지 않으면 됩니다.

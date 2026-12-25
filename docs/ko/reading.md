<!-- language-check: allow — public Korean documentation -->
# 읽는 방법

[처음으로](https://github.com/elfenomenokim/katokbridge/blob/main/README.ko.md) · [English](https://github.com/elfenomenokim/katokbridge/blob/main/docs/reading.md)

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

## 읽기가 멈추는 곳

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
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/diagrams/command-flow.ko.dark.png">
  <img src="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/diagrams/command-flow.ko.light.png" width="640" alt="흐름: 명령이 방을 찾고, 플랫폼에 따라 카카오톡 원문이나 OCR이나 UI 노드로 읽어 결과를 냅니다. 보내기는 초안 가드를 지나 보낸 뒤 방을 다시 읽어 확인합니다">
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

<div align="center">

<img src="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/logo.svg" width="96" height="96" alt="katokbridge 로고">

# katokbridge

**클로드에게 카톡을 읽히세요. 윈도우, 맥, 안드로이드에서 됩니다.**

[English](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [설치](#설치) · [클로드에 연결](#클로드에-연결) · [명령어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/commands.md)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/demo/ask-ko-dark.gif">
    <img src="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/demo/ask-ko.gif" width="880" alt="클로드에게 카톡 방에서 부탁받은 일을 뽑아 달라고 시켜 목록을 받는 화면(지어낸 대화)">
  </picture>
</p>

이렇게 시키면 됩니다.

- "프로젝트 팀 방에서 나한테 부탁한 것만 뽑아 줘"
- "동창회 방에 새로 온 얘기만 요약해 줘"
- "지은이한테 보낼 답장 써서 입력창에 넣어만 둬"

## 다른 점

- **켜 둔 카톡을 그대로 씁니다.** 카카오 비밀번호나 API 키를 넣을 일이 없고, 폰에 따로 까는 앱도 없습니다.
- **윈도우에서는 창이 가려져 있어도 읽습니다.** 최소화한 방도 됩니다. 하던 일 위로 카톡이 튀어나오지 않습니다.
- **글자를 원문으로 가져옵니다.** 윈도우와 맥에서는 누가 몇 시에 쓴 글인지도 함께 나옵니다.
- **새로 온 것만 읽을 수 있습니다.** 방이 열려 있으면 윈도우에서 0.1초, 맥에서 1초 안에 끝납니다.
- **보내기는 꺼져 있습니다.** 직접 켜기 전에는 아무것도 보내지 않습니다. 답장을 입력창에 넣어만 두고 전송은 손으로 눌러도 됩니다.

## 설치

**윈도우** (PowerShell)

```powershell
irm https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.ps1 | iex
```

**맥**

```sh
curl -fsSL https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.sh | sh
```

맥은 처음 한 번 *시스템 설정 → 개인정보 보호 및 보안*에서 **손쉬운 사용**과 **화면 기록**을 켭니다. 명령을 실행하는 앱(터미널이나 클로드)에 켜고 그 앱을 다시 여세요.

카톡에 로그인한 채로 확인해 보세요. 방 이름은 `chats`에 나온 대로 적습니다.

```sh
katokbridge chats
katokbridge read --chat "프로젝트 팀"
```

안 되면 `katokbridge doctor`가 빠진 것을 알려 줍니다. **안드로이드**는 이렇게 깐 컴퓨터에 폰을 연결해서 씁니다. [안드로이드 연결하기](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/android.md)

## 클로드에 연결

**클로드 코드**

```sh
claude mcp add --scope user katokbridge -- katokbridge mcp
```

**코덱스**

```sh
codex mcp add katokbridge -- katokbridge mcp
```

**클로드 데스크톱** 설정 파일에 넣고 앱을 다시 켭니다.

```json
{
  "mcpServers": {
    "katokbridge": { "command": "katokbridge", "args": ["mcp"] }
  }
}
```

새 대화를 열고 물어보세요. "프로젝트 팀 카톡방에서 나한테 부탁한 것만 뽑아 줘"

처음에는 읽기와 입력창에 넣기만 됩니다. 보내기까지 맡기려면 [보내기 켜기](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/send.md)를 보세요.

클로드 코드나 코덱스처럼 명령어를 실행할 수 있는 곳에서는 연결 없이 `katokbridge read`를 바로 시켜도 됩니다.

## 알아 둘 것

- 비공식 도구입니다. 계정 자동화는 카카오 약관에 어긋날 수 있고 이용이 제한될 수도 있습니다.
- 읽은 대화는 연결한 AI 회사로 넘어갑니다. 다른 사람의 말도 함께 가니 방을 골라서 쓰세요.
- 대화방에는 남이 쓴 글이 있습니다. AI를 속이려는 글일 수도 있으니, 보내기를 켰다면 보낼 때마다 직접 확인하세요.
- 최근 대화만 읽습니다. 윈도우와 맥은 최대 8개 화면, 안드로이드는 한 화면입니다.
- 닫혀 있던 방은 잠깐 열었다가 닫습니다. 그 방의 안 읽은 메시지는 읽음으로 바뀝니다.
- 화면이 잠겨 있으면 안 됩니다.

[자세한 한계](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/limits.md) · [명령어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/commands.md) · [시험한 기기와 카톡 버전](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/tested.md) · [남는 기록](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/privacy.md) · [업데이트와 삭제](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/install.md#업데이트와-삭제)

---

도움이 됐다면 별 하나 눌러 주세요. 카톡 때문에 같은 고생을 하는 사람이 찾기 쉬워집니다. 안 되는 방이 있으면 [이슈](https://github.com/elfenomenokim/katokbridge/issues)로 알려 주세요.

예전 이름은 kakaocli입니다. [쓰던 설정은 그대로 됩니다.](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/install.md#kakaocli를-쓰던-분)

[MIT](https://github.com/elfenomenokim/katokbridge/blob/main/LICENSE) · 카카오와 관계없는 개인 프로젝트입니다.

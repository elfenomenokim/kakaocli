<!-- language-check: allow — public Korean documentation -->
# 보내기 켜기

[처음으로](https://github.com/elfenomenokim/katokbridge/blob/main/README.ko.md) · [English](https://github.com/elfenomenokim/katokbridge/blob/main/docs/send.md)

처음에는 보내기가 꺼져 있습니다. 클로드는 읽고, 입력창에 초안을 넣어 두는 것까지만 합니다. 켜려면 두 가지를 모두 해야 합니다.

**1. 설정 파일에서 켭니다.** 맥은 `~/.config/katokbridge/config.toml`, 윈도우는 `%LOCALAPPDATA%\katokbridge\config.toml`입니다. 파일이 없으면 만들고 이 줄을 넣으세요.

```toml
send_enabled = true
```

**2. 연결을 `--allow-send`로 다시 만듭니다.** 새 대화부터 보내기 도구가 보입니다.

```sh
claude mcp remove --scope user katokbridge
claude mcp add --scope user katokbridge -- katokbridge mcp --allow-send
```

클로드 데스크톱은 `"args": ["mcp", "--allow-send"]`로 바꾸고 앱을 다시 켭니다.

## 켜기 전에

- **먼저 나와의 채팅에 보내 보세요.** 보낸 메시지는 이 도구로 되돌릴 수 없습니다.
- **보내기 승인은 매번 확인하세요.** 클로드가 물을 때 "항상 허용"을 누르면, 대화방에 누가 써 둔 말에 속아 메시지를 보낼 위험이 커집니다.
- 잠깐에 여러 번 보내면 멈춥니다. 기본은 3초마다 하나, 이어서 최대 3개입니다.
- 보냈는지 확인하지 못하면 확인하지 못했다고 알려 줍니다. 다시 보내기 전에 방을 보세요.

## 보내지 않고 초안만

```sh
katokbridge send --chat "프로젝트 팀" --text "내일 3시에 봬요" --draft
```

입력창에 글을 넣고 멈춥니다. 보고 나서 전송을 직접 누르면 됩니다. 입력창에 쓰던 글이 있으면 넣지 않습니다. 맥과 윈도우에서 되고 안드로이드에서는 안 됩니다. 윈도우에서는 `--file 경로`로 파일도 준비합니다.

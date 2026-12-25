<!-- language-check: allow — public Korean documentation -->
# 안드로이드 폰·태블릿

[처음으로](https://github.com/elfenomenokim/katokbridge/blob/main/README.ko.md) · [English](https://github.com/elfenomenokim/katokbridge/blob/main/docs/android.md)

1. 기기에서 **개발자 옵션 → USB 디버깅**을 켜고 연결한 뒤 컴퓨터를 승인합니다. `adb devices`에 `unauthorized`가 아니라 `device`로 보여야 합니다. (무선은 `adb pair`, `adb connect`.)
2. 실행합니다.

```console
$ katokbridge setup
$ katokbridge --android chats
Fenok
IBK기업은행
롯데잇츠
...

$ katokbridge --android read --chat "Fenok"
오후 4:02 me: katokbridge 데모 준비 중
오후 4:02 me: Hello from katokbridge!
...
```

3. 보내려면 설정에서 `send_enabled = true`로 바꾸고, `--dry-run`을 해 본 뒤, 먼저 **나와의 채팅**에 보내 보세요.

```console
$ katokbridge --android send --self --chat "Fenok" --text "Hello from katokbridge!"
chat: Fenok
text: Hello from katokbridge!
route: kakao-picker
appeared: true
```

기기가 여러 대면 `--serial 시리얼`(또는 `ANDROID_SERIAL`)을 씁니다. `login` 단계는 없습니다. 폰에서 직접 로그인하세요.

클로드에 연결할 때는 끝에 `--android`를 붙입니다.

```sh
claude mcp add --scope user katokbridge -- katokbridge --android mcp
```

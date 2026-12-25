# Android phone or tablet

[Back](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [한국어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/android.md)

1. On the device: **Developer options → USB debugging**, connect it, and allow the computer. `adb devices` must show `device`, not `unauthorized`. (Wireless works too: `adb pair`, `adb connect`.)
2. Run:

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

3. To send, set `send_enabled = true` in the config, try `--dry-run`, then message **your own self chat** first:

```console
$ katokbridge --android send --self --chat "Fenok" --text "Hello from katokbridge!"
chat: Fenok
text: Hello from katokbridge!
route: kakao-picker
appeared: true
```

Use `--serial SERIAL` (or `ANDROID_SERIAL`) when several devices are attached. No `login` step: you sign in on the phone yourself.

To connect Claude to the phone, add `--android`:

```sh
claude mcp add --scope user katokbridge -- katokbridge --android mcp
```

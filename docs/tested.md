# Tested devices and versions

[Back](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [한국어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/tested.md)

Plain status, not hopes. "Tested" means we ran the release build against a real KakaoTalk.

| Setup | Status |
|---|---|
| macOS, Apple silicon (Mac mini M4), KakaoTalk 26.9.0 in Korean | Tested: read, send |
| Windows 11 x64 laptop, KakaoTalk 26.10.0.5364 | Tested: read, send |
| Windows 11 x64 desktop, KakaoTalk 26.11.0.5380 | Tested: read. Sending is enabled (same measured layout as 26.10); no live send recorded yet. Other KakaoTalk versions are **read-only** (no known send layout) |
| Windows 10 x64 desktop, KakaoTalk 26.11.0.5380 in Korean, 100 % scale | Tested: read by copy, also covered and minimized; send into an open room |
| Android tablet: Galaxy Tab S8 Ultra (portrait) | Tested: chats, read, send |
| Android tablet: iPlay 60 (portrait) | Tested: chats. Other commands: no result recorded here |
| Android foldable: Galaxy Z Fold4, KakaoTalk 26.10.2, kakaocli 0.1.1 | **Cover panel** tested: chats, read, self-chat send. **Main panel** tested: chats, read (no send). The main panel was opened by a software override; **the phone was not physically unfolded.** |
| Android phones (other models), landscape, custom chat folders | Not tested |
| macOS on Intel, Windows on ARM | Built or expected to work; **not tested** |
| Linux | No desktop KakaoTalk driver; the Android path builds there but is not tested by us |
| Open Chat tab scan on desktop | Not supported (Android `open-chats` lists joined rooms) |

Measured on our own devices, December 2026, release build:

| Host | Command | Time |
|---|---|---|
| Mac mini M4 | desktop read, room window open | 0.5–0.9 s for what is new, ~2 s for eight screens |
| Mac mini M4 | desktop read, opening a closed room | 5–11 s |
| Mac mini M4 | desktop send | ~2 s |
| Windows 10 desktop | read, room window open | 0.1 s for what is new, ~0.3 s for eight screens |
| Windows 10 desktop | read, opening a closed room | 2–10 s |
| Windows 11 laptop | send | 1.2–1.9 s |
| Galaxy Tab S8 Ultra | chats / send | ~4–5 s / ~12 s |
| iPlay 60 tablet | chats | ~9 s |

Android times are dominated by the share-picker round trip.

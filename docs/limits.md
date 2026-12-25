# Limits and FAQ

[Back](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [한국어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/limits.md)

**All platforms**

- Reads return only the newest part of a room. Times and senders can be `null`; repeated identical lines carry no ID to tell them apart.
- One desktop sign-in per account is Kakao's rule, not ours.
- A send is one message of at most 4000 UTF-16 units; on Android it is one line. Without Screen Recording (macOS) or without a readable room it cannot verify and reports `delivery_verified: false` with the reason. That does not mean that the message was lost: run `read` before you send again.
- `--draft` never overwrites what is in the message field. A second draft is refused until the first one is sent or removed.
- After `--draft` your previous window comes back to the front, so the prepared room can lie behind it.

**macOS**

- The message quoted above a reply and the title and description of a link preview are missing. The reply itself starts with `[답장]`, and the address of the link is there.
- A long message ends where the window cuts it, at about 500 characters. Line breaks become spaces.
- Photos, emoticons and files come out as `[사진]`, `[이모티콘]` and `[파일] name`. A kind it does not know comes out with its texts or as `[알 수 없는 메시지]`; join and leave notices are left out.
- `--since HH:MM` reads on to the date divider to make sure the times are today's. When eight screens or 60 rows end before a divider, they are taken as today's.
- Reads need the Accessibility and Screen Recording permissions. Not tried live: a Retina display and `--since-last` across midnight.
- The Intel build has no RapidOCR (Apple Vision is the fallback OCR).

**Windows**

- `--file` takes files of one folder; KakaoTalk's file window refuses more. With `--file --draft --text`, only the files are prepared and `text_pending` is `true`: press send in the dialog, then run `send --draft` with the text.
- Files and a text in one call count as two messages for the rate limit. Both places are taken at the start, or nothing is sent; with `send_burst = 1`, send them apart.
- `dialog_file_count` is checked against the number of your files. `dialog_file_names` is read by OCR and can have wrong letters.
- For several pictures KakaoTalk asks one more question (사진 묶어보내기). katokbridge does not answer it: it stops and says so. Send the pictures one by one, or use `--draft`.
- With a picture or files on the clipboard the message is sent, but it cannot be copied from the room, so a send can come back unverified.
- If KakaoTalk shows no file dialog after it took the files, katokbridge stops with an error and says that they may have been sent.
- Sends work on KakaoTalk 26.10.0.5364 and 26.11.0.5380 (both tested); other versions are read-only.
- When two rooms have the same name (your self chat and an open chat, for example), katokbridge opens neither: open the right one in KakaoTalk and run the command again. An open room is always used as it is.
- `send` into a room that is not open yet needs the layout of 26.11. Where it cannot read the whole search, it sends nothing and asks you to open the room first; `read` opens the first result and says so in `note`.
- A copy does not tell what kind of message a line is. A message that is only the word `사진`, `동영상` or `이모티콘`, or starts with `파일: `, comes out as `[사진]`, `[동영상]`, `[이모티콘]` or `[파일] name` also when a person typed it, and a reply looks like any other message.
- KakaoTalk may copy only about the first 500 characters of a long message and end it with `...`; `note` says when that can be the case. Line breaks become spaces. Join and leave notices and deleted messages are left out.
- Your own messages are `me` in your self chat, and elsewhere when the sender has the name of the signed-in account. In an open chat where you use another name, they come out under that name.
- Original text needs KakaoTalk in Korean and an unlocked desktop. Not tried live: a display scale other than 100 % and `--since-last` across midnight.
- A room under the Open Chat tab is found by its full name only; `index` and `chats` do not list that tab.
- By OCR, small or low-contrast text, stickers and text inside images are not read.

**Android and Linux**

- Android was tested only on the tablets above in portrait and on the Fold4 as its row says. The CLI wakes the screen and may launch KakaoTalk; it does not defeat a secure lock.
- The first account read needs the phone awake and unlocked. Later reads answer from the last profile, marked `cached`, also when the app is closed.
- Linux has no desktop driver.

## FAQ

**Is this allowed?** It is unofficial and not affiliated with Kakao. It drives your own signed-in app, but automating an account may still break KakaoTalk's terms of service; that risk and the responsibility are yours.

**Does it need my Kakao password?** No, except for the optional desktop `login` helper, which fills an ID and password you stored with `keys set kakao` into the app's own login window. Reading and sending never need it.

**Why does it only see part of a long chat?** It reads the app's window, not a stored history. [Where a read stops](https://github.com/elfenomenokim/katokbridge/blob/main/docs/reading.md#where-a-read-stops) says how far it goes.

**What if it picks the wrong room?** It should refuse instead. A send into any room other than the verified one is a defect we treat as a security issue; report it privately ([SECURITY.md](https://github.com/elfenomenokim/katokbridge/blob/main/SECURITY.md)).

**Can it unlock my phone?** No. It wakes the screen and swipes away a plain (non-secure) lock screen; it stops with an error if a PIN, pattern or password lock is set.

**Can two devices use it at once?** Yes, each with its own install, config, index and `send_enabled` switch; nothing syncs. Remember Kakao allows one desktop sign-in per account.

**Why are some lines missing or wrong?** A Mac or Windows PC uses KakaoTalk's own text, and what KakaoTalk does not give is missing. When OCR has to read the screen, it can misread letters or miss lines; `note` says so. [Limits](https://github.com/elfenomenokim/katokbridge/blob/main/docs/limits.md) has the list. Output marks what it could not determine instead of guessing.

**Do I need Gemini or Jev?** No. Everything works without any key; they only help with hard frames and ambiguous room names.

**How is it different from other tools?** 

KakaoTalk shows your messages in its app and gives a script no way in. The official API is for services, not for your own chats, and protocol clients sign in to your account in the app's place. katokbridge takes the remaining route: it works with the window you already have open.

| | katokbridge | [Kakao Talk Message API](https://developers.kakao.com/docs/latest/ko/kakaotalk-message/common) | LOCO protocol libraries such as [node-kakao](https://github.com/storycraft/node-kakao) |
|---|---|---|---|
| Made for | your own chats, from a script or an agent | a service whose users message each other | clients that replace the app |
| Reads your chats | the newest part of a room (up to eight screens on a Mac or PC, one on Android) | no, it sends | yes |
| Sends to | the exact room you name | yourself, or friends who use the same service, with Kakao's permission | any room |
| Sign-in | the app you are signed in to | Kakao Login in your registered app | your account, outside the official app |
| Cost of the approach | needs an unlocked screen or a connected phone, and where OCR has to step in it can misread | app registration and review | speaks an unofficial protocol |

<div align="center">

<img src="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/logo.svg" width="96" height="96" alt="katokbridge logo">

# katokbridge

**Let Claude read your KakaoTalk. Works on Windows, Mac and Android.**

[한국어](https://github.com/elfenomenokim/katokbridge/blob/main/README.ko.md) · [Install](#install) · [Connect Claude](#connect-claude) · [Commands](https://github.com/elfenomenokim/katokbridge/blob/main/docs/commands.md)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/demo/ask-dark.gif">
    <img src="https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/docs/demo/ask.gif" width="880" alt="Asking Claude what people in a KakaoTalk room want from me, and getting a list (made-up chat)">
  </picture>
</p>

KakaoTalk is the messenger most of Korea runs on, and it gives scripts no way to read your own chats. katokbridge reads them from the app you already have open.

Ask for things like:

- "Read the project room and list what people asked me to do."
- "Catch me up on what's new in the school parents' room."
- "It's in Korean. Give me the short version in English."
- "Write a reply to Jieun and leave it in the message box. I'll send it."

## Why this one

- **It uses the app you are signed in to.** Reading needs no Kakao password and no API key, and nothing is installed on your phone.
- **On Windows it reads rooms you can't see.** Covered or minimized, the room is read where it is, and no window jumps in front of your work.
- **You get the original text.** On Windows and Mac each message comes with its sender and time.
- **It can fetch only what is new.** With the room open that took 0.1 seconds on our Windows PC and under a second on a Mac.
- **Sending is off until you turn it on.** Claude can also leave a draft in the message box for you to check and send.

## Install

**Windows** (PowerShell)

```powershell
irm https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.ps1 | iex
```

**Mac**

```sh
curl -fsSL https://raw.githubusercontent.com/elfenomenokim/katokbridge/main/install.sh | sh
```

On a Mac, first open *System Settings → Privacy & Security* and turn on **Accessibility** and **Screen Recording** for the app that runs the command (your terminal, or Claude). Then reopen that app.

With KakaoTalk signed in, try a room. Use a name as `chats` shows it.

```sh
katokbridge chats
katokbridge read --chat "Project team"
```

If that fails, `katokbridge doctor` says what is missing. **Android**: connect the phone to a computer set up this way. [Android setup](https://github.com/elfenomenokim/katokbridge/blob/main/docs/android.md)

## Connect Claude

**Claude Code**

```sh
claude mcp add --scope user katokbridge -- katokbridge mcp
```

**Codex**

```sh
codex mcp add katokbridge -- katokbridge mcp
```

**Claude Desktop**: add this to its config file and restart the app.

```json
{
  "mcpServers": {
    "katokbridge": { "command": "katokbridge", "args": ["mcp"] }
  }
}
```

Open a new conversation and ask: "What do people in the Project team room on KakaoTalk want from me?"

Claude can read and draft from the start. To let it send, see [Turn on sending](https://github.com/elfenomenokim/katokbridge/blob/main/docs/send.md).

Agents that run shell commands, such as Claude Code and Codex, can also call `katokbridge read` without any of this.

## Before you use it

- This is unofficial. Automating your account may break Kakao's terms, and Kakao could restrict the account.
- What Claude reads goes to Anthropic, or to whichever AI you connect. That includes other people's messages, so choose the rooms.
- Rooms contain text by other people, and some of it may try to trick an AI. If you turn sending on, approve each message yourself.
- It reads recent messages only: up to eight screens on Windows and Mac, one on Android.
- A room that was closed is opened for a moment and closed again, so its unread messages become read.
- It does not work while the screen is locked.
- On Windows, original text needs KakaoTalk set to Korean. In other languages it reads the screen and can misread.

[All limits](https://github.com/elfenomenokim/katokbridge/blob/main/docs/limits.md) · [Commands](https://github.com/elfenomenokim/katokbridge/blob/main/docs/commands.md) · [Tested devices and versions](https://github.com/elfenomenokim/katokbridge/blob/main/docs/tested.md) · [What is stored](https://github.com/elfenomenokim/katokbridge/blob/main/docs/privacy.md) · [Update and remove](https://github.com/elfenomenokim/katokbridge/blob/main/docs/install.md#update-and-remove)

MCP Registry name: `mcp-name: io.github.elfenomenokim/katokbridge`

---

If it helps, a star makes it easier for the next person stuck with KakaoTalk to find it. If a room does not read, [open an issue](https://github.com/elfenomenokim/katokbridge/issues).

This tool used to be called kakaocli. [Your settings still work.](https://github.com/elfenomenokim/katokbridge/blob/main/docs/install.md#coming-from-kakaocli)

[MIT](https://github.com/elfenomenokim/katokbridge/blob/main/LICENSE) · A personal project, not affiliated with Kakao.

[![katokbridge on Glama](https://glama.ai/mcp/servers/elfenomenokim/katokbridge/badges/score.svg)](https://glama.ai/mcp/servers/elfenomenokim/katokbridge)

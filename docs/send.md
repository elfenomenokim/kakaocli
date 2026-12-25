# Turn on sending

[Back](https://github.com/elfenomenokim/katokbridge/blob/main/README.md) · [한국어](https://github.com/elfenomenokim/katokbridge/blob/main/docs/ko/send.md)

Sending is off at first. Claude can read, and leave a draft in the message box. To turn sending on, do both steps.

**1. Turn it on in the settings file.** That is `~/.config/katokbridge/config.toml` on a Mac and `%LOCALAPPDATA%\katokbridge\config.toml` on Windows. Create it if it is missing and add:

```toml
send_enabled = true
```

**2. Connect again with `--allow-send`.** The send tool appears in the next conversation.

```sh
claude mcp remove --scope user katokbridge
claude mcp add --scope user katokbridge -- katokbridge mcp --allow-send
```

In Claude Desktop, change the line to `"args": ["mcp", "--allow-send"]` and restart the app.

## Before you do

- **Try it on your own chat (나와의 채팅) first.** This tool cannot take a message back.
- **Approve each send.** If you choose "always allow", a message somebody wrote in a room has a better chance of tricking the AI into sending something.
- Bursts are stopped: one message every 3 seconds, at most 3 in a row by default.
- When a send cannot be confirmed, the answer says so. Look at the room before sending again.

## Draft without sending

```sh
katokbridge send --chat "Project team" --text "See you at 3 tomorrow" --draft
```

It puts the text in the message box and stops; you press send. A box that already holds text is left alone. This works on Mac and Windows, not on Android. On Windows `--file PATH` prepares files too.

# Security policy

## Supported versions

Security fixes go into the latest release. Upgrade before reporting, in case the
problem is already fixed.

| Version | Supported |
| --- | --- |
| 0.1.x | Yes |
| Older | No |

## Reporting a vulnerability

Report it privately, not in a public issue: use the
[Report a vulnerability](https://github.com/elfenomenokim/kakaocli/security/advisories/new)
form on the repository's Security tab.

Include the command you ran, your setup (Android / macOS / Windows), the KakaoTalk
version, and what an attacker could do with the result. Remove private paths and account
details from any output you paste. You get a reply within a few days, and you hear when
a fix is out. Say how you want to be credited if you want a name in the release note.

## In scope

- A send that reaches a different room than the verified one, or text entered without
  the exact-room and empty-composer checks.
- A credential (Kakao password, provider API key) exposed in logs, output, config
  permissions, or a fallback file readable by others.
- Clipboard contents captured or left behind by the send path beyond the documented
  plain-text save/restore.
- Room names, message text or the local index leaving the device to a provider; only
  anonymous match features or bubble geometry may be sent.
- A capture or OCR path that reads windows or screens other than the target KakaoTalk
  window.
- The rate limit or idle guard being bypassable by a local caller in a way that types
  while a person is using the machine.

## Out of scope

- Kakao account restrictions or terms-of-service consequences of automating your own
  account; the README's notice covers this.
- OCR misreading text, missing lines, or returning `null` times and senders; that is
  accuracy, not a vulnerability.
- A provider receiving the cropped conversation image after you set its key; that is
  the documented feature, and `--no-gemini` opts out.
- Another local process with your user privileges reading the same window or the
  credential store; the OS account boundary is the sandbox.
- Bugs in KakaoTalk itself or in Android, macOS or Windows.

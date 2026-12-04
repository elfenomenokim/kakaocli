## What and why

<!-- One paragraph: the problem, and what this changes. -->

## How to check it

```sh
cargo build --release --locked
cargo test --locked
```

<!-- Say what you ran it against: KakaoTalk version, OS, Android model. The tool drives a live app, so a real run matters more than the build. -->

## Checklist

- [ ] The build passes on my platform (`cargo build --release --locked`)
- [ ] I ran the changed path against a real KakaoTalk and say what I looked at
- [ ] The send verification chain is intact (exact room, empty composer, paste readback, rate limit, idle guard)
- [ ] No real home paths, host or device names, credentials or chat room names added
- [ ] `CHANGELOG.md` has a line under Unreleased
- [ ] I state the platforms I did not test (macOS, Windows, Android)

# Demo media

- `demo-light.gif` / `demo-dark.gif`, and `-ko` for Korean: the feature demo at the top of the
  READMEs, a [Remotion](https://remotion.dev) film. Its source is `film/`; the command output in it
  comes from `film/capture.json`, an excerpt of the real output in `capture/`.
- `send.gif`: the tablet's own screen while `kakaocli --android send` delivers the message (adb
  screenrecord, trimmed; the picker's private rows are masked).

## Render

Put `film/` as `src/` into a Remotion 4 project, with the Pretendard fonts in `public/fonts` and
`docs/logo.svg` as `public/kakaocli.svg`. Render `KakaoDemoLight` and `KakaoDemoDark` with
`--muted --props='{"dark":false,"ko":true}'`, then make the GIF with ffmpeg at 960 px and 9 frames
a second. When a release changes how a platform reads or sends, change the words in
`film/scenes/KakaoDemo.tsx` and render again.

## Privacy

The demo device is the designated test phone. The `chats` excerpt shows only service rooms and the
self chat. In `send.gif` the share picker's private rows are masked with the sheet's background colour.

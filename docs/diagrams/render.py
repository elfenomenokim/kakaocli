#!/usr/bin/env python3
"""Draw the command-flow pictures of the READMEs as PNG, light and dark, English and Korean.

PNG because the READMEs are also read in apps that draw an SVG without its style sheet: the
earlier Mermaid SVG came out there as black shapes with the text beside the boxes. The SVG files
stay for the pages of released versions on crates.io, which link to them; they use no style sheet.

  python3 docs/diagrams/render.py     (needs rsvg-convert and the Pretendard font)
"""
import subprocess
from html import escape
from pathlib import Path

HERE = Path(__file__).resolve().parent
W, H = 640, 628
THEMES = {
    "light": dict(bg="#F9F7EF", paper="#FFFEFA", text="#26241C", sub="#5F5A4A", line="#D9D2BF", arrow="#8A8371", soft="#FFF2A0"),
    "dark": dict(bg="#181A1D", paper="#222529", text="#F7F4E8", sub="#B8BDC6", line="#42474F", arrow="#8D949E", soft="#37330F"),
}
WORDS = {
    "": dict(
        find=("Find the room", "exact name, prefix or initials; stops if unclear"),
        read="read", send="send",
        sources=[("macOS", "KakaoTalk's original text", "via Accessibility"),
                 ("Windows", "KakaoTalk's original text", "via its own copy"),
                 ("Android", "Text on the app screen", "via adb")],
        fallback="If that fails: one screen by OCR",
        result=("Time, sender, message", "text or JSON"),
        steps=[("Check the room", "the name has to match"),
               ("Check the message field", "stops if there is a draft"),
               ("Put in the text or files", "--draft stops here"),
               ("Send", "off until you turn it on"),
               ("Read the room again", "reports if it arrived")]),
    ".ko": dict(
        find=("채팅방 찾기", "이름, 앞 글자, 초성으로 찾고 여럿이면 멈춤"),
        read="읽기 read", send="보내기 send",
        sources=[("macOS", "카카오톡 원문", "손쉬운 사용으로 읽음"),
                 ("Windows", "카카오톡 원문", "카카오톡의 복사로 읽음"),
                 ("Android", "앱 화면의 글자", "adb로 읽음")],
        fallback="안 되면 한 화면을 OCR로 읽음",
        result=("시각, 보낸 사람, 내용", "텍스트 또는 JSON"),
        steps=[("채팅방 확인", "이름이 정확히 같아야 함"),
               ("입력창 확인", "쓰던 글이 있으면 멈춤"),
               ("글이나 파일 넣기", "--draft는 여기서 멈춤"),
               ("보내기", "직접 켜기 전에는 꺼져 있음"),
               ("방을 다시 읽기", "도착했는지 알려 줌")]),
}


def draw(words: dict, c: dict) -> str:
    out = []

    def box(x, y, w, h, fill, stroke):
        out.append(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="12" fill="{fill}" stroke="{stroke}" stroke-width="1.5"/>')

    def text(x, y, value, size, color, weight=400, anchor="middle"):
        out.append(f'<text x="{x}" y="{y}" font-family="Pretendard, sans-serif" font-size="{size}" font-weight="{weight}" '
                   f'text-anchor="{anchor}" fill="{color}">{escape(value)}</text>')

    def arrow(x, y1, y2):
        out.append(f'<path d="M{x} {y1}V{y2 - 7}" stroke="{c["arrow"]}" stroke-width="2" fill="none"/>'
                   f'<path d="M{x - 6} {y2 - 9}L{x} {y2 - 1}L{x + 6} {y2 - 9}Z" fill="{c["arrow"]}"/>')

    ink, yellow = "#201D15", "#FEE500"
    box(20, 20, 600, 76, yellow, yellow)
    text(320, 53, words["find"][0], 23, ink, 700)
    text(320, 80, words["find"][1], 17, ink)
    left, right, width = 20, 330, 290
    for x, title in ((left, words["read"]), (right, words["send"])):
        arrow(x + width / 2, 96, 122)
        box(x, 122, width, 40, c["soft"], c["line"])
        text(x + width / 2, 149, title, 19, c["text"], 700)
    # read: three sources, one of them for each platform
    for i, (name, source, way) in enumerate(words["sources"]):
        y = 176 + i * 98
        box(left, y, width, 88, c["paper"], c["line"])
        text(left + 18, y + 26, name, 16, c["sub"], 700, "start")
        text(left + 18, y + 51, source, 20, c["text"], 700, "start")
        text(left + 18, y + 74, way, 16, c["sub"], 400, "start")
    text(left + width / 2, 490, words["fallback"], 16, c["sub"])
    arrow(left + width / 2, 502, 532)
    box(left, 532, width, 76, c["paper"], c["line"])
    text(left + width / 2, 565, words["result"][0], 20, c["text"], 700)
    text(left + width / 2, 591, words["result"][1], 16, c["sub"])
    # send: five steps in order
    top, step, gap = 176, 69.6, 21
    for i, (name, note) in enumerate(words["steps"]):
        y = top + i * (step + gap)
        box(right, y, width, step, c["paper"], c["line"])
        text(right + width / 2, y + 30, name, 20, c["text"], 700)
        text(right + width / 2, y + 54, note, 16, c["sub"])
        if i:
            arrow(right + width / 2, y - gap, y)
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}">'
            f'<rect width="{W}" height="{H}" rx="18" fill="{c["bg"]}"/>{"".join(out)}</svg>')


for lang, words in WORDS.items():
    for theme, colors in THEMES.items():
        target = HERE / f"command-flow{lang}.{theme}.png"
        picture = draw(words, colors)
        target.with_suffix(".svg").write_text(picture, encoding="utf-8")
        subprocess.run(["rsvg-convert", "--zoom", "2", "-o", str(target)], input=picture.encode(), check=True)
        print(target.name, target.stat().st_size)

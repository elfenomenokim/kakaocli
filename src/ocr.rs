// Normalized boxes and pixel sizes are nonnegative and bounded by the captured
// image (far below 2^31); the integer pixel casts are intentional.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::{Message, Profile, Settings, Window, keys, native, provider, rapidocr};
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, ImageReader, RgbImage};
use regex::Regex;
use std::{collections::BTreeMap, sync::LazyLock, time::Instant};

#[derive(Clone, Debug)]
#[cfg_attr(target_os = "macos", derive(serde::Serialize, serde::Deserialize))]
pub struct Line {
    pub text: String,
    /// x, y, width, height in normalized top-left image coordinates.
    pub rect: [f32; 4],
    pub score: Option<f32>,
}
static CLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:오전|오후)\s*)?\d{1,2}:\d{2}(?:\s*(?:AM|PM))?$").unwrap()
});
/// A list-row clock that OCR read without its colon ("오후 323", Windows 26.11).
static LIST_CLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:오전|오후)\s*\d{1,2}\s*[:.;]?\s*\d{2}$").unwrap()
});
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:\d{4}[./년-]\s*\d{1,2}[./월-]\s*\d{1,2}.*|\d{1,2}월\s*\d{1,2}일.*|(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun)(?:day)?[,]?\s.+)$").unwrap()
});
/// The date divider token itself (no trailing `.*`), so the text after it on a
/// merged OCR line can be kept as the message.
static DATE_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\d{4}\s*년\s*\d{1,2}\s*월\s*\d{1,2}\s*일(?:\s*\S{1,4}요일)?|\d{1,2}\s*월\s*\d{1,2}\s*일(?:\s*\S{1,4}요일)?)").unwrap()
});
static SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(.*\S)\s{2,}((?:(?:오전|오후)\s*)?\d{1,2}:\d{2}(?:\s*(?:AM|PM))?)$").unwrap()
});
static MAC_STAMP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:(?:오전|오후)\s*\d{1,2}:\d{2}|\d{1,2}:\d{2}\s*(?:AM|PM))").unwrap()
});
fn cy(r: [f32; 4]) -> f32 {
    r[1] + r[3] * 0.5
}
fn right(r: [f32; 4]) -> f32 {
    r[0] + r[2]
}
fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .collect::<String>()
        .trim()
        .into()
}
struct Bubble {
    text: String,
    rect: [f32; 4],
    side: Option<&'static str>,
    name: Option<String>,
    time: Option<String>,
}
fn clean_lines(lines: &mut Vec<Line>) {
    lines.retain_mut(|l| {
        l.text = clean(&l.text);
        !l.text.is_empty()
            && l.rect.iter().all(|v| v.is_finite())
            && l.rect[2] > 0.0
            && l.rect[3] > 0.0
            && !matches!(
                l.text.as_str(),
                "메시지를 입력하세요"
                    | "메시지 입력"
                    | "Type a message"
                    | "Send"
                    | "전송"
                    | "이모티콘"
                    | "첨부"
                    | "+"
                    | "＋"
            )
            && !(l.text.chars().all(|c| c.is_ascii_digit())
                && l.text.len() <= 3
                && (l.rect[0] < 0.04 || right(l.rect) > 0.95))
    });
}
fn bodies(mut lines: Vec<Line>, windows_chat: Option<&RgbImage>) -> Vec<Bubble> {
    clean_lines(&mut lines);
    lines.sort_by(|a, b| {
        cy(a.rect)
            .total_cmp(&cy(b.rect))
            .then(a.rect[0].total_cmp(&b.rect[0]))
    });
    let mut times = Vec::new();
    let mut result: Vec<Bubble> = Vec::new();
    // Text outside any bubble: on Windows the sender's name sits just above their bubble.
    let mut labels = Vec::new();
    let mut divider = false;
    for l in lines {
        if DATE.is_match(&l.text) {
            divider = true;
            continue;
        }
        if CLOCK.is_match(&l.text) {
            times.push((cy(l.rect), l.rect[0], right(l.rect), l.text));
            continue;
        }
        let (text, explicit_time) = if let Some(parts) = SUFFIX.captures(&l.text) {
            (parts[1].to_string(), Some(parts[2].to_string()))
        } else {
            (l.text, None)
        };
        let side = if let Some(frame) = windows_chat {
            // Do not transcribe contact labels or lettering inside images as text messages.
            let Some(side) = windows_bubble_side(frame, l.rect) else {
                labels.push(Line { text, ..l });
                continue;
            };
            Some(side)
        } else if right(l.rect) >= 0.82 {
            Some("me")
        } else if l.rect[0] <= 0.29 {
            Some("other")
        } else {
            None
        };
        if let Some(prev) = result.last_mut().filter(|prev| {
            !divider
                && prev.side == side
                && side.is_some()
                && prev.time.is_none()
                && l.rect[1] - (prev.rect[1] + prev.rect[3]) < l.rect[3] * 0.38
                && ((prev.rect[0] - l.rect[0]).abs() < 0.021
                    || side == Some("me") && (right(prev.rect) - right(l.rect)).abs() < 0.028)
                && cy(l.rect) > cy(prev.rect)
        }) {
            prev.text.push('\n');
            prev.text.push_str(&text);
            prev.rect[3] = (l.rect[1] + l.rect[3]) - prev.rect[1];
            prev.rect[2] = prev.rect[2].max(l.rect[2]);
            prev.time = explicit_time;
        } else {
            result.push(Bubble {
                text,
                rect: l.rect,
                side,
                name: None,
                time: explicit_time,
            });
        }
        divider = false;
    }
    if windows_chat.is_some() {
        name_windows_senders(&mut result, &labels);
    }
    for (y, left, r, t) in times {
        let score = |b: &Bubble| {
            let bottom = b.rect[1] + b.rect[3];
            let dy = (y - (bottom - b.rect[3].min(0.028) * 0.4)).abs();
            let gap = if right(b.rect) <= left + 0.035 {
                left - right(b.rect)
            } else if b.rect[0] >= r - 0.035 {
                b.rect[0] - r
            } else {
                1.0
            };
            (dy, gap)
        };
        if let Some(b) = result
            .iter_mut()
            .filter(|b| {
                let (dy, gap) = score(b);
                b.time.is_none() && dy <= 0.038 && gap <= 0.24
            })
            .min_by(|a, b| {
                let (ay, ax) = score(a);
                let (by, bx) = score(b);
                (ay + ax.abs() * 0.15).total_cmp(&(by + bx.abs() * 0.15))
            })
        {
            b.time = Some(t);
        }
    }
    result
}
/// Windows 26.11 draws the sender's name just above the first of their bubbles, left-aligned
/// with it (measured: name x 0.168, bubble x 0.175, 0.018 between them). Later bubbles from
/// the same person carry no name until someone else speaks.
fn name_windows_senders(bubbles: &mut [Bubble], labels: &[Line]) {
    let mut current: Option<String> = None;
    for bubble in bubbles.iter_mut() {
        if bubble.side != Some("other") {
            current = None;
            continue;
        }
        let label = labels.iter().find(|l| {
            let gap = bubble.rect[1] - (l.rect[1] + l.rect[3]);
            (-0.005..=0.035).contains(&gap)
                && l.rect[0] <= bubble.rect[0] + 0.005
                && bubble.rect[0] - l.rect[0] <= 0.03
                && l.rect[3] <= bubble.rect[3].max(0.02) * 1.4
                && l.text.chars().any(char::is_alphabetic)
        });
        if let Some(label) = label {
            current = Some(label.text.clone());
        }
        bubble.name.clone_from(&current);
    }
}
fn hangul(c: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&c)
}

fn split_hangul_word(left: &str, right: &str) -> bool {
    let Some(tail) = left.split_whitespace().last() else {
        return false;
    };
    let Some(head) = right.split_whitespace().next() else {
        return false;
    };
    if !tail.chars().last().is_some_and(hangul) || !head.chars().next().is_some_and(hangul) {
        return false;
    }
    let head = head.trim_end_matches(|c: char| c.is_ascii_punctuation());
    let particle = matches!(
        head,
        "을" | "를"
            | "은"
            | "는"
            | "이"
            | "가"
            | "의"
            | "에"
            | "도"
            | "만"
            | "로"
            | "으로"
            | "와"
            | "과"
    );
    #[cfg(target_os = "macos")]
    {
        if particle {
            return true;
        }
        let standalone = matches!(
            tail,
            "이" | "그"
                | "저"
                | "한"
                | "새"
                | "큰"
                | "각"
                | "몇"
                | "두"
                | "세"
                | "네"
                | "더"
                | "덜"
                | "안"
                | "못"
                | "잘"
                | "또"
                | "꼭"
        );
        let fragment = tail.chars().count() == 1 && !standalone;
        let hada = ["한다", "하다", "하며", "하고", "했다", "합니다"]
            .iter()
            .any(|suffix| head.starts_with(suffix));
        let determiner_before_verb = matches!(tail, "이" | "그" | "저") && head.ends_with("합니다");
        native::korean_word_ok(&format!("{tail}{head}"))
            && (fragment
                || hada
                || determiner_before_verb
                || !native::korean_word_ok(tail)
                || !native::korean_word_ok(head))
    }
    #[cfg(not(target_os = "macos"))]
    particle
}

fn windows_plain_theme(frame: &RgbImage) -> bool {
    let (w, h) = frame.dimensions();
    [30, 40, 50, 60, 70].into_iter().all(|v| {
        let [r, g, b] = frame.get_pixel(w / 50, h * v / 100).0;
        r >= 100 && b.saturating_sub(r) >= 12 && g.saturating_sub(r) >= 8 && b.abs_diff(g) < 32
    })
}
fn windows_bubble_side(frame: &RgbImage, rect: [f32; 4]) -> Option<&'static str> {
    let (w, h) = frame.dimensions();
    let x = (rect[0] * w as f32) as u32;
    let x2 = (right(rect) * w as f32) as u32;
    let y = (rect[1] * h as f32) as u32;
    let y2 = ((rect[1] + rect[3]) * h as f32) as u32;
    let pad = ((y2.saturating_sub(y)) / 6).max(1);
    let mut yellow = 0;
    let mut white = 0;
    for y in [y.saturating_sub(pad), (y2 + pad).min(h - 1)] {
        for i in 1..=7 {
            let x = (x + x2.saturating_sub(x) * i / 8).min(w - 1);
            let [r, g, b] = frame.get_pixel(x, y).0;
            if r >= 225 && g >= 181 && b < 128 {
                yellow += 1;
            }
            if r >= 242 && g >= 242 && b >= 242 {
                white += 1;
            }
        }
    }
    // The top bubble can be cut by the top of the view: then only the row below the text is
    // inside it (measured on 26.11: the first line of a room was dropped this way).
    let cut = rect[1] < 0.1 && y.saturating_sub(pad) < h / 10;
    if yellow >= 8 || cut && yellow >= 7 && white == 0 {
        Some("me")
    } else if white >= 9 || cut && white >= 7 && yellow == 0 {
        Some("other")
    } else {
        None
    }
}
fn windows_notice_bottom(frame: &RgbImage) -> Option<u32> {
    let (w, h) = frame.dimensions();
    let is_blue = |x, y| {
        let [r, g, b] = frame.get_pixel(x, y).0;
        (20..=120).contains(&r) && g.saturating_sub(r) >= 35 && b.saturating_sub(g) >= 30
    };
    let has_notice = |y| {
        [88, 90, 92, 94]
            .into_iter()
            .all(|x| frame.get_pixel(w * x / 100, y).0.iter().all(|c| *c >= 240))
    };
    let icon = (h * 9 / 100..h * 17 / 100).find(|&y| {
        has_notice(y)
            && (w * 6 / 100..w / 5).filter(|&x| is_blue(x, y)).count() >= (w / 110).max(3) as usize
    })?;
    (icon + h / 32..h / 4).find(|&y| !has_notice(y))
}
fn windows_excel_theme(frame: &RgbImage) -> bool {
    // The spreadsheet theme has a distinctive green title strip, gray grid header,
    // and a row-number gutter. Do not use its geometry on the regular chat theme.
    let (w, h) = frame.dimensions();
    let [r, g, b] = frame.get_pixel(w / 5, h / 100).0;
    let header = frame.get_pixel(w / 5, h / 9).0;
    g > r.saturating_add(35)
        && g > b.saturating_add(25)
        && (220..=250).contains(&header[1])
        && header[0].abs_diff(header[2]) < 12
}
fn windows_excel_top(frame: &RgbImage) -> u32 {
    let (w, h) = frame.dimensions();
    let header = (h as f32 * 0.124).round() as u32;
    // The pinned notice spans the grid; its blue pin icon and bottom border distinguish it from chat text.
    let icon = (header..h * 18 / 100).find(|&y| {
        (w / 10..w / 5)
            .filter(|&x| {
                let [r, g, b] = frame.get_pixel(x, y).0;
                (20..=120).contains(&r) && g.saturating_sub(r) >= 35 && b.saturating_sub(g) >= 30
            })
            .count()
            >= (w / 90).max(3) as usize
    });
    icon.and_then(|y| {
        (y + h / 45..h * 23 / 100).find(|&y| {
            (w / 9..w * 94 / 100)
                .step_by(3)
                .filter(|&x| {
                    let [r, g, b] = frame.get_pixel(x, y).0;
                    (216..=243).contains(&r) && r.abs_diff(g) < 8 && r.abs_diff(b) < 8
                })
                .count()
                >= (w / 5) as usize
        })
    })
    .map_or(header, |y| y + 1)
}
fn windows_excel_bodies(mut lines: Vec<Line>, width: u32, height: u32) -> Vec<Bubble> {
    clean_lines(&mut lines);
    lines.sort_by(|a, b| (a.rect[1] + a.rect[3]).total_cmp(&(b.rect[1] + b.rect[3])));
    let mut result = Vec::new();
    let mut group: Vec<Line> = Vec::new();
    let mut sender = None;
    let flush =
        |result: &mut Vec<Bubble>, group: &mut Vec<Line>, sender: Option<&'static str>, time| {
            let Some(first) = group.first() else {
                return;
            };
            let left = group.iter().map(|l| l.rect[0]).fold(1.0, f32::min);
            let edge = group.iter().map(|l| right(l.rect)).fold(0.0, f32::max);
            let side = sender.or(if left >= 0.22 {
                Some("me")
            } else {
                Some("other")
            });
            let mut text = first.text.clone();
            for pair in group.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                let advance = (b.rect[1] - a.rect[1]) * height as f32;
                let glyph = a.rect[3] * height as f32;
                let wrap = (a.rect[0] - b.rect[0]).abs() * width as f32 <= glyph * 0.75
                    && advance < glyph * 1.8;
                if !wrap || !split_hangul_word(&a.text, &b.text) {
                    text.push(' ');
                }
                text.push_str(&b.text);
            }
            result.push(Bubble {
                text,
                rect: [left, first.rect[1], edge - left, first.rect[3]],
                side,
                name: None,
                time,
            });
            group.clear();
        };
    for l in lines {
        if right(l.rect) < 0.085 {
            continue;
        } // spreadsheet row numbers
        let time = if is_time(&l.text) {
            Some(l.text.as_str())
        } else {
            // The small AM/PM marker can be read as only 오. Retain the clock, not a guessed marker.
            l.text
                .strip_prefix('오')
                .map(str::trim)
                .filter(|s| is_time(s))
        };
        if let Some(time) = time {
            flush(&mut result, &mut group, sender, Some(time.to_owned()));
            sender = None;
        } else if DATE.is_match(&l.text) {
            flush(&mut result, &mut group, sender, None);
            sender = None;
        } else if l.rect[0] < 0.28 && l.text.ends_with(':') && l.text.chars().count() < 24 {
            flush(&mut result, &mut group, sender, None);
            sender = Some("other");
        } else {
            group.push(l);
        }
    }
    flush(&mut result, &mut group, sender, None);
    result
}
fn mac_bodies(lines: Vec<Line>, width: u32, height: u32) -> Vec<Bubble> {
    mac_bodies_impl(lines, width, height, false, None)
}
/// `after` is the height of the last-read line: a message below it starts a new row even
/// when KakaoTalk no longer shows a time under the last-read one.
fn mac_bodies_impl(
    mut lines: Vec<Line>,
    width: u32,
    height: u32,
    media: bool,
    after: Option<f32>,
) -> Vec<Bubble> {
    clean_lines(&mut lines);
    // KakaoTalk shows a timestamp beside or below the last line of a message block.
    // Sort by baseline so a small timestamp on the same row follows the bubble text.
    lines.sort_by(|a, b| {
        let baseline =
            |l: &Line| l.rect[1] + l.rect[3] + if is_time(&l.text) { 0.006 } else { 0.0 };
        baseline(a)
            .total_cmp(&baseline(b))
            .then(a.rect[0].total_cmp(&b.rect[0]))
    });
    let mut rows = Vec::new();
    let mut current = Vec::new();
    // KakaoTalk draws the sender's name in a smaller label left of the bubble.
    // Apple Vision returns it as its own line; without this split it becomes the
    // first words of the message ("Alice fresh C" instead of Alice / "fresh C").
    let sender_label = |label: &Line, bubble: &Line| {
        // The label starts 8 points left of the text. The box of either can be a few pixels
        // off, so a joined read takes that distance and allows more for the height.
        let (gap, taller) = if media {
            (5.0 / width as f32, 1.3)
        } else {
            (0.004, 1.06)
        };
        label.text.chars().count() <= 24
            && label.rect[0] + gap <= bubble.rect[0]
            && label.rect[3] <= bubble.rect[3] * taller
            && (label.rect[1] - bubble.rect[1]).abs() <= bubble.rect[3] * 3.0
    };
    let flush = |rows: &mut Vec<Bubble>, current: &mut Vec<Line>, time: Option<String>| {
        if current.is_empty() {
            return;
        }
        let mut start = 0;
        let mut end = current.len();
        let mut name = None;
        if current.len() >= 2 && sender_label(&current[0], &current[1]) {
            name = Some(current[0].text.clone());
            start = 1;
        } else if current.len() >= 2 && sender_label(&current[end - 1], &current[end - 2]) {
            name = Some(current[end - 1].text.clone());
            end -= 1;
        }
        let lines = &current[start..end];
        let Some(first) = lines.first() else { return };
        let left = lines.iter().map(|l| l.rect[0]).fold(1.0, f32::min);
        let edge = lines.iter().map(|l| right(l.rect)).fold(0.0, f32::max);
        let mut text = first.text.clone();
        for pair in lines.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let glyph = a.rect[3] * height as f32;
            let advance = (b.rect[1] - a.rect[1]) * height as f32;
            // A tight right edge and the same left alignment indicate a visual wrap,
            // not a paragraph break. Geometry alone cannot tell whether it split a word.
            let wrapped = (edge - right(a.rect)) * width as f32 <= glyph * 0.90
                && (a.rect[0] - b.rect[0]).abs() * width as f32 <= glyph * 0.75
                && (glyph * 0.45..=glyph * 1.70).contains(&advance);
            if !wrapped || !split_hangul_word(&a.text, &b.text) {
                text.push(' ');
            }
            text.push_str(&b.text);
        }
        let side = Some(if left >= 0.22 || edge >= 0.82 {
            "me"
        } else {
            "other"
        });
        rows.push(Bubble {
            text,
            rect: [left, first.rect[1], edge - left, first.rect[3]],
            side,
            name,
            time,
        });
        current.clear();
    };
    for l in lines {
        let stripped = l
            .text
            .trim_start_matches(|c: char| "|¦•·‣∙:;–—".contains(c) || c.is_whitespace());
        // Vision can join a centered date divider with a neighbouring bubble and a
        // stray glyph ("습 2026년 12월 5일 토요일 ..."). Drop the divider and any
        // short prefix, keep the text after the date token.
        let mut line_text = l.text.as_str();
        if let Some(m) = DATE_TOKEN.find(stripped)
            && m.start() <= 4
        {
            let rest = stripped[m.end()..]
                .trim_start_matches(|c: char| "|¦•·‣∙:;–—".contains(c) || c.is_whitespace());
            if rest.is_empty() {
                flush(&mut rows, &mut current, None);
                continue;
            }
            line_text = rest;
        }
        let text = if is_time(stripped) || DATE.is_match(stripped) {
            stripped
        } else {
            line_text
        };
        if text.is_empty() {
            continue;
        }
        if DATE.is_match(text) {
            flush(&mut rows, &mut current, None);
            continue;
        }
        if is_time(text) {
            flush(&mut rows, &mut current, Some(text.into()));
            continue;
        }
        let (text, time) = match MAC_STAMP.find(text) {
            Some(t) if t.end() == text.len() => (text[..t.start()].trim(), Some(t.as_str().into())),
            Some(t) if t.start() == 0 && text[t.end()..].starts_with(char::is_whitespace) => {
                (text[t.end()..].trim(), Some(t.as_str().into()))
            }
            _ => (text, None),
        };
        if text.is_empty() {
            continue;
        }
        let placeholder = |s: &str| matches!(s, "[이모티콘]" | "[사진]");
        if media && (placeholder(text) || current.first().is_some_and(|l| placeholder(&l.text))) {
            flush(&mut rows, &mut current, None);
        }
        if after.is_some_and(|y| cy(l.rect) > y && current.first().is_some_and(|c| cy(c.rect) <= y))
        {
            flush(&mut rows, &mut current, None);
        }
        current.push(Line {
            text: text.into(),
            ..l
        });
        if time.is_some() {
            flush(&mut rows, &mut current, time);
        }
    }
    flush(&mut rows, &mut current, None);
    rows
}
fn to_messages(rows: Vec<Bubble>, settings: &Settings) -> Vec<Message> {
    // Resolve at most one uncertain side per frame; send layout, never chat text.
    let ambiguous = rows.iter().position(|b| b.side.is_none());
    let decision = ambiguous.and_then(|i| {
        let boxes: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(j, _)| j.abs_diff(i) <= 2)
            .map(|(j, b)| serde_json::json!({"target":j==i,"rect":b.rect,"side":b.side}))
            .collect();
        provider::resolve_side(settings, &boxes)
    });
    rows.into_iter()
        .enumerate()
        .map(|(i, b)| Message {
            sender: b.name.or_else(|| b.side.map(str::to_string)).or_else(|| {
                if Some(i) == ambiguous {
                    decision.clone()
                } else {
                    None
                }
            }),
            time: b.time,
            text: b.text,
        })
        .collect()
}

pub const NATIVE_TIMEOUT: &str = "native_ocr_timeout";
#[cfg(target_os = "macos")]
const COLD_VISION_TIMEOUT_MS: u64 = 45_000;

#[cfg(target_os = "macos")]
pub fn native_lines(frame: &RgbImage, timeout_ms: u64) -> Option<Vec<Line>> {
    use std::{sync::mpsc, time::Duration};
    // The first Vision request of a newly installed binary compiles Apple's model:
    // 14.2 s on M4 (2026-12-19) against 0.2 s afterwards. Wait for that one instead of
    // reporting a timeout and sending every read after an install to the cloud.
    let timeout_ms = if native::vision_warm() {
        timeout_ms
    } else {
        timeout_ms.max(COLD_VISION_TIMEOUT_MS)
    };
    let started = Instant::now();
    let frame = frame.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    if std::thread::Builder::new()
        .spawn(move || {
            let result = native::run_vision_worker(&frame).unwrap_or_else(|_| Some(Vec::new()));
            let _ = tx.send(result);
        })
        .is_err()
    {
        return Some(Vec::new());
    }
    match rx.recv_timeout(Duration::from_millis(timeout_ms).saturating_sub(started.elapsed())) {
        Ok(Some(lines)) => {
            native::mark_vision_warm();
            Some(lines)
        }
        Ok(None) => None,
        Err(mpsc::RecvTimeoutError::Timeout) => None,
        Err(mpsc::RecvTimeoutError::Disconnected) => Some(Vec::new()),
    }
}
#[cfg(not(target_os = "macos"))]
pub fn native_lines(frame: &RgbImage, _: u64) -> Option<Vec<Line>> {
    Some(native::ocr(frame).unwrap_or_default())
}

/// Recognize a PNG using the host's native OCR, without cropping or calling a cloud provider.
/// Line boxes are normalized to the original image (left, top, width, height).
#[allow(dead_code)] // Android owns the screencap call site.
pub fn png_lines(bytes: &[u8], timeout_ms: u64) -> Result<Vec<Line>> {
    let reader = || ImageReader::with_format(std::io::Cursor::new(bytes), ImageFormat::Png);
    let (width, height) = reader()
        .into_dimensions()
        .context("invalid PNG screenshot")?;
    ensure!(
        (1..=32_000_000).contains(&(u64::from(width) * u64::from(height))),
        "PNG screenshot dimensions are out of range"
    );
    let frame = reader()
        .decode()
        .context("decode PNG screenshot")?
        .into_rgb8();
    native_lines(&frame, timeout_ms).context("native OCR did not answer")
}

fn fill_mac_senders(messages: &mut [Message], layout: &[Bubble]) {
    for message in messages.iter_mut().filter(|m| m.sender.is_none()) {
        let Some(time) = &message.time else { continue };
        let mut options = layout.iter().filter(|b| {
            b.time
                .as_ref()
                .is_some_and(|t| t.split_whitespace().eq(time.split_whitespace()))
        });
        if let Some(one) = options.next()
            && options.next().is_none()
        {
            message.sender = one.side.map(str::to_string);
        }
    }
}

enum Backend {
    Native,
    Gemini,
    Rapid,
}

impl Backend {
    fn name(&self) -> &'static str {
        match self {
            Self::Native => native::OCR_NAME,
            Self::Gemini => "gemini-text",
            Self::Rapid => "rapidocr-onnx",
        }
    }
}

fn backends(settings: &Settings) -> Vec<Backend> {
    let mut result = Vec::with_capacity(3);
    if cfg!(target_os = "macos") {
        result.push(Backend::Native);
    }
    // Windows reads locally first: RapidOCR took 0.7-1.1 s against Gemini's 1.1-1.9 s and
    // matched it on clean frames (2026-12-19); Gemini reads only the frames it finds weak.
    if cfg!(windows) && rapidocr::available(settings) {
        result.push(Backend::Rapid);
    }
    if provider::gemini_ocr_available(settings) {
        result.push(Backend::Gemini);
    }
    if !cfg!(windows) && rapidocr::available(settings) {
        result.push(Backend::Rapid);
    }
    if cfg!(windows) {
        result.push(Backend::Native);
    }
    result
}

pub fn provider_order(settings: &Settings) -> Vec<&'static str> {
    backends(settings).iter().map(Backend::name).collect()
}

pub struct ConversationCrop {
    pub pixels: RgbImage,
    #[cfg(target_os = "macos")]
    pub top: u32,
    verified_empty: bool,
    has_viewport: bool,
    excel: bool,
    windows_plain: bool,
}

pub fn conversation_crop(
    frame: &RgbImage,
    window: &Window,
    p: &Profile,
) -> Result<ConversationCrop> {
    ensure!(
        frame.width() >= 100 && frame.height() >= 150,
        "conversation capture was too small"
    );
    let mac = p.platform == "macos";
    let excel = p.platform == "windows" && windows_excel_theme(frame);
    let windows_plain = p.platform == "windows" && windows_plain_theme(frame);
    let top = if mac {
        // The title and unread badge are above the conversation, in a fixed-height header.
        (78.0 * f64::from(frame.height()) / f64::from(window.rect[3].max(1))).round() as u32
    } else if excel {
        windows_excel_top(frame)
    } else if windows_plain {
        windows_notice_bottom(frame)
            .unwrap_or_else(|| (frame.height() as f32 * 0.09).round() as u32)
    } else {
        (frame.height() as f32 * 0.065).round() as u32
    };
    let bottom = (f64::from(frame.height())
        * if mac {
            0.925
        } else if excel || windows_plain {
            0.865
        } else {
            p.input_y.unwrap_or(0.885) - 0.045
        })
    .round() as u32;
    #[cfg(target_os = "macos")]
    let viewport = native::conversation_bounds(window);
    #[cfg(not(target_os = "macos"))]
    let viewport: Option<(u32, u32, bool)> = None;
    let verified_empty = viewport.is_some_and(|(_, _, empty)| empty);
    let (top, bottom) = viewport.map_or((top, bottom), |(y1, y2, _)| {
        let scale = f64::from(frame.height()) / f64::from(window.rect[3].max(1));
        (
            (f64::from(y1) * scale).round() as u32,
            (f64::from(y2) * scale).round() as u32,
        )
    });
    ensure!(
        top < bottom && bottom <= frame.height(),
        "conversation crop was too small"
    );
    let pixels = image::imageops::crop_imm(frame, 0, top, frame.width(), bottom - top).to_image();
    Ok(ConversationCrop {
        pixels,
        #[cfg(target_os = "macos")]
        top,
        verified_empty,
        has_viewport: viewport.is_some(),
        excel,
        windows_plain,
    })
}

pub fn read(
    frame: RgbImage,
    window: &Window,
    settings: &Settings,
    p: &Profile,
    timings: &mut BTreeMap<&'static str, u128>,
) -> Result<(Vec<Message>, &'static str, Option<&'static str>)> {
    let ConversationCrop {
        pixels,
        verified_empty,
        has_viewport,
        excel,
        windows_plain,
        ..
    } = conversation_crop(&frame, window, p)?;
    let mac = p.platform == "macos";
    if has_viewport && flat_history(&pixels) {
        return Ok((Vec::new(), "none", Some("no_visible_messages")));
    }
    let parse = |lines| {
        if mac {
            mac_bodies(lines, pixels.width(), pixels.height())
        } else if excel {
            windows_excel_bodies(lines, pixels.width(), pixels.height())
        } else {
            bodies(lines, windows_plain.then_some(&pixels))
        }
    };
    let missing_gemini =
        !provider::gemini_ocr_off(settings) && !provider::gemini_ocr_available(settings);
    if cfg!(windows) && missing_gemini {
        keys::hint(keys::Kind::Gemini, "Windows chat OCR");
    }
    let mut note = None;
    let mut native_fallback = Vec::new();
    // A weak local read, kept for when no later backend reads the frame.
    let mut weak_rapid = Vec::new();
    let mut selected = None;
    for backend in backends(settings) {
        let started = Instant::now();
        match backend {
            Backend::Native => {
                if !weak_rapid.is_empty() {
                    // Windows OCR splits bubbles and misreads more than a weak RapidOCR read.
                    selected = Some((std::mem::take(&mut weak_rapid), Backend::Rapid.name()));
                    break;
                }
                let lines = native_lines(&pixels, settings.native_ocr_timeout_ms);
                timings.insert("native_ocr", started.elapsed().as_millis());
                let Some(lines) = lines else {
                    note = Some(NATIVE_TIMEOUT);
                    if missing_gemini {
                        keys::hint(keys::Kind::Gemini, "slow or low-confidence OCR");
                    }
                    continue;
                };
                // Vision also scores counters and wrapped fragments; use the frame mean
                // over message text (see text_confidence).
                let weak = mac && text_confidence(&lines).is_none_or(|mean| mean < 0.85);
                let rows = parse(lines);
                if verified_empty && rows.is_empty() {
                    return Ok((Vec::new(), "none", Some("no_visible_messages")));
                }
                if !weak && !rows.is_empty() {
                    selected = Some((rows, backend.name()));
                    break;
                }
                if missing_gemini {
                    keys::hint(keys::Kind::Gemini, "low-confidence OCR");
                }
                native_fallback = rows;
            }
            Backend::Gemini => {
                let messages = provider::gemini_ocr(&pixels, settings);
                timings.insert("gemini_ocr", started.elapsed().as_millis());
                if let Some(mut messages) = messages {
                    if mac {
                        fill_mac_senders(&mut messages, &native_fallback);
                    }
                    return Ok((messages, backend.name(), note));
                }
            }
            Backend::Rapid => {
                let lines = rapidocr::read(&pixels, settings);
                timings.insert("rapidocr", started.elapsed().as_millis());
                if let Ok(lines) = lines {
                    let strong = lines.len() >= 3
                        && lines.iter().all(|l| l.score.is_some_and(|s| s >= 0.62));
                    let rows = parse(lines);
                    if cfg!(windows) && !strong {
                        weak_rapid = rows;
                        continue;
                    }
                    if !rows.is_empty() && (strong || rows.len() > native_fallback.len()) {
                        selected = Some((rows, backend.name()));
                        break;
                    }
                }
            }
        }
    }
    let (rows, backend) = selected.unwrap_or(if weak_rapid.is_empty() {
        (native_fallback, native::OCR_NAME)
    } else {
        (weak_rapid, Backend::Rapid.name())
    });
    if rows.is_empty() && note.is_some() {
        return Ok((Vec::new(), "none", note));
    }
    ensure!(
        !rows.is_empty(),
        "no conversation text detected; check the window or OCR availability (see doctor)"
    );
    let t = Instant::now();
    let messages = to_messages(rows, settings);
    timings.insert("parse", t.elapsed().as_millis());
    Ok((messages, backend, note))
}

#[cfg(target_os = "macos")]
pub fn media_label(label: &str) -> Option<&'static str> {
    match label.trim().to_ascii_lowercase().as_str() {
        "이모티콘" | "이모티콘 보기" | "emoticon" | "sticker" => Some("[이모티콘]"),
        "사진" | "사진 보기" | "photo" | "view photo" => Some("[사진]"),
        _ => None,
    }
}

/// Text around the bubbles that changes between two reads of the same messages: the unread
/// count, the reply and reaction chips below a bubble, and lettering inside a profile picture.
#[cfg(target_os = "macos")]
fn beside_bubbles(l: &Line, pixels: &RgbImage, scale: f64) -> bool {
    static CHIP: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(?:\S{1,2}\s*)?댓글(?:\s*\S{1,3})?$").unwrap());
    let (width, height) = (f64::from(pixels.width()), f64::from(pixels.height()));
    let points = |x: f32| f64::from(x) * width / scale;
    let (left, end) = (points(l.rect[0]), points(right(l.rect)));
    // The profile picture ends 46 points from the edge; bubbles start at 55.
    if end <= 52.0 {
        return true;
    }
    let text = l.text.trim();
    let mark =
        text.chars().count() <= 3 && text.chars().all(|c| c.is_ascii() || !c.is_alphanumeric());
    // Text of a received bubble starts at 64 points and that of a sent one ends 24 before the edge.
    if !(CHIP.is_match(text) || mark && left > 72.0 && end < width / scale - 32.0) {
        return false;
    }
    let x = |i: f64| {
        (f64::from(l.rect[0]) * width + f64::from(l.rect[2]) * width * i / 8.0).min(width - 1.0)
    };
    let edges = [
        f64::from(l.rect[1]) * height - 1.0,
        f64::from(l.rect[1] + l.rect[3]) * height + 1.0,
    ];
    let inside = edges
        .iter()
        .flat_map(|y| (0..=8).map(move |i| (f64::from(i), y.clamp(0.0, height - 1.0))))
        .filter(|&(i, y)| {
            let [r, g, b] = pixels.get_pixel(x(i) as u32, y as u32).0;
            r.min(g).min(b) >= 242 || r >= 225 && g >= 181 && b < 128
        })
        .count();
    inside < 9
}

/// The lines of one captured view, in units of its height, with media placeholders.
/// `Err` holds the reason when the view has nothing to read.
#[cfg(target_os = "macos")]
pub fn mac_history_lines(
    crop: &ConversationCrop,
    frame_height: u32,
    window: &Window,
    settings: &Settings,
    scroll: Option<&native::HistoryScroll>,
) -> std::result::Result<Vec<Line>, &'static str> {
    let pixels = &crop.pixels;
    if crop.has_viewport && flat_history(pixels) {
        return Err("no_visible_messages");
    }
    // A history scan stays on-device even when an optional OCR provider is configured.
    let mut lines = native_lines(pixels, settings.native_ocr_timeout_ms).ok_or(NATIVE_TIMEOUT)?;
    let (width, height) = (f64::from(pixels.width()), f64::from(pixels.height()));
    let scale = f64::from(frame_height) / f64::from(window.rect[3].max(1));
    // A line that touches the top edge is cut; the next older view has it whole.
    lines.retain(|l| f64::from(l.rect[1]) * height >= 1.5 && !beside_bubbles(l, pixels, scale));
    for (kind, r) in scroll.into_iter().flat_map(native::HistoryScroll::media) {
        let x = (r.origin.x - f64::from(window.rect[0])) * scale / width;
        let y = ((r.origin.y - f64::from(window.rect[1])) * scale - f64::from(crop.top)) / height;
        let w = r.size.width * scale / width;
        let h = r.size.height * scale / height;
        if y + h <= 0.0 || y >= 1.0 {
            continue;
        }
        // Within that AX-identified image, OCR glyphs belong to the image, not to chat text.
        lines.retain(|l| {
            let cx = f64::from(l.rect[0] + l.rect[2] * 0.5);
            let cy = f64::from(cy(l.rect));
            !((x..x + w).contains(&cx) && (y..y + h).contains(&cy))
        });
        // Align to the image's baseline so its timestamp can follow the placeholder.
        lines.push(Line {
            text: kind.into(),
            rect: [x as f32, (y + h - 0.02) as f32, w as f32, 0.02],
            score: None,
        });
    }
    if lines.is_empty() && crop.verified_empty {
        return Err("no_visible_messages");
    }
    Ok(lines)
}

/// Text of a line that stays the same on every read, or nothing for a time or a date divider.
#[cfg(target_os = "macos")]
pub fn stable_text(line: &Line) -> Option<String> {
    let text = line.text.trim();
    if is_time(text) || DATE.is_match(text) || crate::mac_history::divider(text).is_some() {
        return None;
    }
    let text = MAC_STAMP.replace_all(text, "");
    let key: String = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    (!key.is_empty()).then_some(key)
}

/// The time shown in a line, alone or beside text.
#[cfg(target_os = "macos")]
pub fn line_time(line: &Line) -> Option<&str> {
    let text = line.text.trim();
    if is_time(text) {
        return Some(text);
    }
    MAC_STAMP.find(text).map(|time| time.as_str())
}

/// The day of a date divider. Dividers are centered; a date sent in a left or right bubble
/// is not one.
#[cfg(target_os = "macos")]
pub fn line_day(line: &Line) -> Option<crate::mac_history::Day> {
    ((0.10..=0.60).contains(&line.rect[0])
        && (0.30..=0.66).contains(&(line.rect[0] + line.rect[2] * 0.5)))
    .then(|| crate::mac_history::divider(&line.text))
    .flatten()
}

/// Rows with the height of their first line, and dividers as (rows above it, day).
/// `y` may be negative or above 1: the lines of several views share one coordinate.
#[cfg(target_os = "macos")]
#[expect(clippy::type_complexity, reason = "one caller takes the pair apart")]
pub fn mac_history_bodies(
    mut lines: Vec<Line>,
    width: u32,
    height: u32,
    after: Option<f32>,
    settings: &Settings,
) -> (Vec<(f32, Message)>, Vec<(usize, crate::mac_history::Day)>) {
    let mut dates = Vec::new();
    for line in &mut lines {
        if let Some(day) = line_day(line) {
            dates.push((line.rect[1], day));
            if !DATE.is_match(line.text.trim()) && !DATE_TOKEN.is_match(&line.text) {
                line.text = format!("{:04}-{:02}-{:02}", day.0, day.1, day.2);
            }
        }
    }
    dates.sort_by(|a, b| a.0.total_cmp(&b.0));
    let rows = mac_bodies_impl(lines, width, height, true, after);
    let dividers = dates
        .into_iter()
        .map(|(y, day)| (rows.iter().take_while(|row| row.rect[1] < y).count(), day))
        .collect();
    let heights: Vec<_> = rows.iter().map(|row| cy(row.rect)).collect();
    (
        heights
            .into_iter()
            .zip(to_messages(rows, settings))
            .collect(),
        dividers,
    )
}

fn flat_history(frame: &RgbImage) -> bool {
    // The verified history viewport can be genuinely empty. Leave a few pixels for its border/scrollbar.
    let (width, height) = frame.dimensions();
    let bg = frame.get_pixel(width / 2, height / 2);
    (4..height.saturating_sub(4)).all(|y| {
        (4..width.saturating_sub(10)).all(|x| {
            frame
                .get_pixel(x, y)
                .0
                .iter()
                .zip(bg.0)
                .all(|(a, b)| a.abs_diff(b) <= 3)
        })
    })
}

pub fn is_time(text: &str) -> bool {
    CLOCK.is_match(text.trim())
}

/// Mean Vision confidence over message text, leaving out clock stamps and date
/// dividers. Vision scores those 0.5 even when it reads them right: on a clean
/// self-chat frame (M4, 2026-12-19) every "오후 3:03" scored 0.5 and every message
/// 1.0, so the frame mean of 0.83 sent each read to the cloud fallback.
fn text_confidence(lines: &[Line]) -> Option<f32> {
    let (n, sum) = lines
        .iter()
        .filter(|l| {
            let text = l.text.trim();
            !is_time(text) && !DATE.is_match(text)
        })
        .filter_map(|l| l.score)
        .fold((0u32, 0.0f32), |(n, sum), score| (n + 1, sum + score));
    #[allow(clippy::cast_precision_loss)]
    (n > 0).then(|| sum / n as f32)
}

pub fn chat_names(lines: Vec<Line>) -> Vec<String> {
    if !lines
        .iter()
        .any(|l| l.rect[1] < 0.22 && matches!(l.text.trim(), "채팅" | "Chats"))
    {
        return Vec::new();
    }
    chat_rows(&lines)
        .into_iter()
        .map(|l| clean(&l.text))
        .collect()
}
pub fn chat_rows(lines: &[Line]) -> Vec<&Line> {
    // A right-side time/date marks the name row, not the preview underneath. The name
    // sits level with it (Windows 26.10) or up to 0.02 of the list above it (26.11,
    // where the stamp is between the name and the preview); the preview is below.
    lines
        .iter()
        .filter(|l| {
            l.rect[1] >= 0.12
                && l.rect[0] >= 0.65
                && (is_time(&l.text)
                    || LIST_CLOCK.is_match(l.text.trim())
                    || DATE.is_match(l.text.trim())
                    || matches!(l.text.trim(), "어제" | "Yesterday"))
        })
        .filter_map(|stamp| {
            lines
                .iter()
                .filter(|l| {
                    (0.12..=0.50).contains(&l.rect[0])
                        && right(l.rect) <= stamp.rect[0] + 0.02
                        && (-0.03..=0.013).contains(&(cy(l.rect) - cy(stamp.rect)))
                        && !l.text.trim().is_empty()
                        && !is_time(&l.text)
                })
                .max_by(|a, b| {
                    a.text.chars().count().cmp(&b.text.chars().count()).then_with(|| {
                        (cy(b.rect) - cy(stamp.rect))
                            .abs()
                            .total_cmp(&(cy(a.rect) - cy(stamp.rect)).abs())
                    })
                })
        })
        .collect()
}

/// KakaoTalk marks the self chat's row with a small "나" badge left of the name,
/// which pushes the name right; OCR reads the badge as one or two glyphs ("0").
#[cfg_attr(not(windows), allow(dead_code))]
pub fn self_badge(lines: &[Line], name: &Line) -> bool {
    name.rect[0] >= 0.42
        && lines.iter().any(|l| {
            l.rect != name.rect
                && (1..=2).contains(&l.text.trim().chars().count())
                && (0.30..0.42).contains(&l.rect[0])
                && l.rect[2] < 0.06
                && right(l.rect) <= name.rect[0] + 0.005
                && name.rect[0] - right(l.rect) <= 0.08
                && (cy(l.rect) - cy(name.rect)).abs() <= 0.02
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x: f32, y: f32, w: f32, h: f32) -> Line {
        Line {
            text: text.into(),
            rect: [x, y, w, h],
            score: None,
        }
    }

    #[test]
    fn chat_rows_prefer_name_over_self_badge_near_timestamp() {
        let lines = vec![
            line("0", 0.37, 0.433, 0.038, 0.016),
            line("Fen6meno", 0.455, 0.436, 0.152, 0.010),
            line("오후 3:03", 0.80, 0.435, 0.12, 0.012),
        ];
        let rows = chat_rows(&lines);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text, "Fen6meno");
    }

    #[test]
    fn windows_names_come_from_the_label_above_the_bubble() {
        // Geometry measured on Windows KakaoTalk 26.11 (names and texts replaced).
        let bubble = |text: &str, x: f32, y: f32, side| Bubble {
            text: text.into(),
            rect: [x, y, 0.25, 0.033],
            side: Some(side),
            name: None,
            time: None,
        };
        let mut bubbles = vec![
            bubble("cut top", 0.179, 0.059, "other"),
            bubble("one", 0.175, 0.172, "other"),
            bubble("two", 0.176, 0.299, "other"),
            bubble("mine", 0.60, 0.40, "me"),
            bubble("three", 0.179, 0.547, "other"),
        ];
        let labels = vec![
            line("2", 0.197, 0.010, 0.037, 0.027),
            line("Ann", 0.168, 0.122, 0.101, 0.032),
            line("Ann", 0.167, 0.495, 0.104, 0.035),
        ];
        name_windows_senders(&mut bubbles, &labels);
        let names: Vec<_> = bubbles.iter().map(|b| b.name.as_deref()).collect();
        assert_eq!(names, [None, Some("Ann"), Some("Ann"), None, Some("Ann")]);
    }

    #[test]
    fn chat_rows_read_the_26_11_list_and_its_self_badge() {
        // Geometry measured on Windows KakaoTalk 26.11 (names and stamps replaced).
        let lines = vec![
            line("Room A 59", 0.374, 0.382, 0.162, 0.023),
            line("preview line one", 0.374, 0.418, 0.366, 0.023),
            line("2026-12-11", 0.798, 0.402, 0.139, 0.015),
            line("Room B", 0.373, 0.652, 0.147, 0.023),
            line("preview line two", 0.375, 0.687, 0.408, 0.024),
            line("오후 323", 0.829, 0.668, 0.111, 0.020),
            line("0", 0.371, 0.701 + 0.25, 0.038, 0.029),
            line("Me", 0.455, 0.706 + 0.25, 0.151, 0.018),
            line("self preview", 0.373, 0.742 + 0.25, 0.249, 0.018),
            line("2026-12-05", 0.798, 0.709 + 0.25, 0.142, 0.015),
        ];
        let rows = chat_rows(&lines);
        let names: Vec<_> = rows.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(names, ["Room A 59", "Room B", "Me"]);
        let badged: Vec<_> = rows.iter().filter(|r| self_badge(&lines, r)).map(|l| l.text.as_str()).collect();
        assert_eq!(badged, ["Me"]);
    }

    #[test]
    fn mac_splits_sender_label_from_bubble() {
        let rows = mac_bodies(
            vec![
                line("Alice", 0.02, 0.200, 0.06, 0.010),
                line("fresh C", 0.03, 0.213, 0.20, 0.014),
            ],
            1000,
            1000,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name.as_deref(), Some("Alice"));
        assert_eq!(rows[0].text, "fresh C");
    }

    #[test]
    fn mac_splits_time_suffix() {
        let rows = mac_bodies(vec![line("hello  오후 1:20", 0.30, 0.40, 0.20, 0.02)], 1000, 1000);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text, "hello");
        assert_eq!(rows[0].time.as_deref(), Some("오후 1:20"));
    }

    #[test]
    fn mac_drops_date_divider_and_stray_prefix() {
        let rows = mac_bodies(
            vec![line("습 2026년 12월 5일 토요일 안녕하세요", 0.10, 0.50, 0.40, 0.02)],
            1000,
            1000,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].text, "안녕하세요");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn history_records_divider_and_keeps_media_placeholders_as_rows() {
        let (rows, dates) = mac_history_bodies(
            vec![
                line("사진", 0.10, 0.27, 0.10, 0.02),
                line("2026년 12월 18일 금요일", 0.30, 0.35, 0.26, 0.015),
                line(media_label("사진 보기").unwrap(), 0.10, 0.41, 0.20, 0.02),
                line("오전 10:45", 0.33, 0.415, 0.15, 0.015),
                line(media_label("Sticker").unwrap(), 0.10, 0.49, 0.20, 0.02),
                line("오전 10:46", 0.33, 0.495, 0.15, 0.015),
            ],
            1000,
            1000,
            None,
            &Settings::default(),
        );
        assert_eq!(dates, [(1, (2026, 12, 18))]);
        assert_eq!(
            rows.iter().map(|(_, r)| r.text.as_str()).collect::<Vec<_>>(),
            ["사진", "[사진]", "[이모티콘]"]
        );
        assert_eq!(rows[1].1.time.as_deref(), Some("오전 10:45"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn marks_beside_bubbles_are_left_out_and_the_same_text_in_a_bubble_stays() {
        // Wallpaper with one white bubble from (55, 100) to (250, 140).
        let pixels = RgbImage::from_fn(400, 400, |x, y| {
            let bubble = (55..250).contains(&x) && (100..140).contains(&y);
            image::Rgb(if bubble { [255; 3] } else { [80, 180, 130] })
        });
        let beside = |text: &str, x: f32, y: f32, w: f32| {
            let line = line(text, x / 400.0, y / 400.0, w / 400.0, 14.0 / 400.0);
            beside_bubbles(&line, &pixels, 1.0)
        };
        assert!(beside("99", 258.0, 105.0, 16.0)); // unread count
        assert!(beside("나 댓글 2", 62.0, 150.0, 42.0)); // replies
        assert!(beside("@2", 120.0, 150.0, 16.0)); // reactions
        assert!(beside("크런치", 12.0, 100.0, 32.0)); // profile picture
        assert!(!beside("댓글 2", 64.0, 110.0, 42.0));
        assert!(!beside("99", 100.0, 110.0, 16.0));
        assert!(!beside("ㅋㅋ", 258.0, 105.0, 16.0));
        assert!(!beside("sender", 56.0, 80.0, 60.0));
    }

    #[test]
    fn clock_stamps_do_not_make_a_clean_frame_weak() {
        let mut lines = vec![
            line("회의는 3시에 합니다", 0.10, 0.30, 0.40, 0.02),
            line("오후 3:03", 0.52, 0.31, 0.10, 0.02),
            line("2026년 12월 5일 토요일", 0.30, 0.20, 0.20, 0.015),
            line("네 알겠습니다", 0.10, 0.40, 0.30, 0.02),
            line("오후 3:04", 0.42, 0.41, 0.10, 0.02),
        ];
        for (line, score) in lines.iter_mut().zip([1.0, 0.5, 0.5, 1.0, 0.5]) {
            line.score = Some(score);
        }
        assert_eq!(text_confidence(&lines), Some(1.0));
        lines[3].score = Some(0.5);
        assert_eq!(text_confidence(&lines), Some(0.75));
        assert_eq!(text_confidence(&lines[1..3]), None);
    }

    #[test]
    fn mac_drops_a_date_divider_row() {
        let rows = mac_bodies(
            vec![
                line("첫 줄", 0.10, 0.30, 0.20, 0.02),
                line("2026년 12월 5일 토요일", 0.30, 0.35, 0.20, 0.015),
                line("둘째 줄", 0.10, 0.40, 0.20, 0.02),
            ],
            1000,
            1000,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].text, "첫 줄");
        assert_eq!(rows[1].text, "둘째 줄");
    }
}

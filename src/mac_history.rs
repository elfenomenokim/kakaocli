// Pixel rows and columns are bounded by the captured window; the casts are intentional.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::{Message, Profile, Settings, Window, digest, native, ocr, save, state_file};
use anyhow::{Context, Result, ensure};
use image::RgbImage;
use ocr::Line;
use regex::Regex;
use std::{
    collections::BTreeMap, io::Read, path::Path, process::Command, sync::LazyLock, time::Instant,
};

const MAX_SCREENS: usize = 8;
/// Points at the lower edge of a scrolled-up view that KakaoTalk may cover with the preview of
/// a new message or the button that returns to the end.
const COVERED: f64 = 55.0;
const BINS: usize = 96;
pub type Day = (u16, u8, u8);

pub fn divider(text: &str) -> Option<Day> {
    static DATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:\s*[^\d\s]{1,2}\s+)?([0-9]{4})\s*[년./-]\s*([0-9]{1,2})\s*[월./-]\s*([0-9]{1,2})(?:\s*일|\b)").unwrap()
    });
    static ENGLISH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:[a-z]{3,9},?\s+)?(January|February|March|April|May|June|July|August|September|October|November|December)\s+([0-9]{1,2}),?\s+([0-9]{4})\b").unwrap()
    });
    let parse = |year: &str, month, day: &str| {
        let day = day.parse::<u8>().ok()?;
        ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some((
            year.parse::<u16>().ok()?,
            month,
            day,
        ))
    };
    let text = text.trim();
    if let Some(parts) = DATE.captures(text) {
        return parse(&parts[1], parts[2].parse().ok()?, &parts[3]);
    }
    let parts = ENGLISH.captures(text)?;
    let month = match parts[1].to_ascii_lowercase().as_str() {
        "january" => 1,
        "february" => 2,
        "march" => 3,
        "april" => 4,
        "may" => 5,
        "june" => 6,
        "july" => 7,
        "august" => 8,
        "september" => 9,
        "october" => 10,
        "november" => 11,
        "december" => 12,
        _ => return None,
    };
    parse(&parts[3], month, &parts[2])
}

fn today() -> Result<Day> {
    let result = Command::new("/bin/date").arg("+%Y-%m-%d").output()?;
    ensure!(result.status.success(), "could not read the local date");
    divider(std::str::from_utf8(&result.stdout)?).context("could not parse the local date")
}

fn message_minute(value: &str) -> Option<u16> {
    let upper = value.trim().to_ascii_uppercase();
    let (clock, pm) = if let Some(time) = upper
        .strip_prefix("오전")
        .or_else(|| upper.strip_suffix("AM"))
    {
        (time.trim(), Some(false))
    } else if let Some(time) = upper
        .strip_prefix("오후")
        .or_else(|| upper.strip_suffix("PM"))
    {
        (time.trim(), Some(true))
    } else {
        (upper.as_str(), None)
    };
    let (h, m) = clock.split_once(':')?;
    let h: u16 = h.parse().ok()?;
    let m: u16 = m.parse().ok()?;
    match pm {
        Some(pm) if (1..=12).contains(&h) && m < 60 => Some((h % 12 + 12 * u16::from(pm)) * 60 + m),
        None if h < 24 && m < 60 => Some(h * 60 + m),
        _ => None,
    }
}

/// Mean brightness of one pixel row in equal parts of its width, and how many of them differ
/// from the next one. A row of text or picture has many such edges, an empty row none.
struct PixelRow {
    bins: [u8; BINS],
    edges: usize,
}

fn pixel_rows(image: &RgbImage, scale: f64) -> Vec<PixelRow> {
    // The scrollbar at the right edge moves against the conversation.
    let width = (f64::from(image.width()) - 12.0 * scale).max(1.0) as usize;
    image
        .as_raw()
        .chunks_exact(image.width() as usize * 3)
        .map(|row| {
            let mut bins = [0; BINS];
            for (i, bin) in bins.iter_mut().enumerate() {
                let from = (i * width / BINS).min(width - 1);
                let to = ((i + 1) * width / BINS).max(from + 1);
                let sum: usize = row[from * 3..to * 3].iter().map(|&v| usize::from(v)).sum();
                *bin = (sum / ((to - from) * 3)) as u8;
            }
            let edges = bins.windows(2).filter(|p| p[0].abs_diff(p[1]) > 20).count();
            PixelRow { bins, edges }
        })
        .collect()
}

/// How many pixel rows the newer view lies below the older one, from the pixels alone.
/// `expected` are distances from the scrollbar; new messages or loaded history make one of
/// them wrong, so they only decide between places that look alike.
fn offset(
    older: &[PixelRow],
    newer: &[PixelRow],
    covered: usize,
    expected: &[f64],
) -> Option<usize> {
    const EDGES: usize = 5;
    const ROWS: usize = 12;
    let near = |d: usize| expected.iter().any(|e| (e - d as f64).abs() <= 3.0);
    let clear = older.len().saturating_sub(covered);
    let mut found: Vec<(usize, f64)> = Vec::new();
    for d in 1..clear {
        let (mut seen, mut equal) = (0_usize, 0_usize);
        for (a, b) in older[d..clear].iter().zip(newer) {
            let edges = a.edges.max(b.edges);
            if edges < EDGES {
                continue;
            }
            seen += 1;
            let differ = a
                .bins
                .iter()
                .zip(&b.bins)
                .filter(|(a, b)| a.abs_diff(**b) > 20);
            equal += usize::from(differ.count() * 3 <= edges);
        }
        let share = equal as f64 / seen.max(1) as f64;
        // Two bubbles of one person look partly alike; away from the scrollbar's distance
        // nearly every row has to agree.
        if equal >= ROWS && share >= if near(d) { 0.6 } else { 0.85 } {
            found.push((d, share));
        }
    }
    let best = found.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let close: Vec<_> = found
        .into_iter()
        .filter(|(_, s)| *s >= best.1 - 0.1)
        .collect();
    if close.iter().all(|(d, _)| d.abs_diff(best.0) <= 2) {
        return Some(best.0);
    }
    close
        .into_iter()
        .filter(|(d, _)| near(*d))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(d, _)| d)
}

/// One line of text without the text itself: its hash and box in points. In a cursor `y` is
/// the distance above the last line, else the center height.
#[derive(Clone)]
struct Mark {
    hash: String,
    y: f32,
    left: f32,
    width: f32,
    /// Minute of the day of the next time below the line, and the day (yyyymmdd) of the
    /// divider above it; -1 when the view does not show it.
    minute: i32,
    day: i32,
}

impl Mark {
    /// A room can repeat the same text every hour or every morning.
    fn same_moment(&self, other: &Self) -> bool {
        let agree = |a: i32, b: i32| a == b || a < 0 || b < 0;
        agree(self.minute, other.minute) && agree(self.day, other.day)
    }
    fn equal(&self, other: &Self) -> bool {
        self.hash == other.hash && self.same_moment(other)
    }
    /// The same line with a letter recognized differently keeps its place and width.
    fn alike(&self, other: &Self) -> bool {
        self.same_moment(other)
            && (self.left - other.left).abs() <= 4.0
            && (self.width - other.width).abs() <= 5.0
    }
}

/// The last lines of the newest view, newest first. No chat text is stored.
type Cursor = Vec<Mark>;
const CURSOR_LINES: usize = 8;

fn parse_cursor(text: &str) -> Cursor {
    // An older version wrote one hash of a whole row here; it names no line and is not found.
    text.strip_prefix("v2")
        .into_iter()
        .flat_map(str::split_whitespace)
        .filter_map(|item| {
            let mut parts = item.split(',');
            let hash = parts.next()?.to_string();
            let mut number = || parts.next()?.parse::<i32>().ok();
            Some(Mark {
                hash,
                y: number()? as f32,
                left: number()? as f32,
                width: number()? as f32,
                minute: number()?,
                day: number()?,
            })
        })
        .collect()
}

fn write_cursor(cursor: &Cursor) -> String {
    cursor.iter().fold("v2".into(), |text, mark| {
        let Mark {
            hash,
            y,
            left,
            width,
            minute,
            day,
        } = mark;
        format!("{text} {hash},{y:.0},{left:.0},{width:.0},{minute},{day}")
    })
}

/// Lines that stay the same on every read, oldest first. `size` is a view in points.
fn stable_lines(lines: &[Line], size: (f32, f32)) -> Vec<Mark> {
    let center = |line: &Line| line.rect[1] + line.rect[3] * 0.5;
    let mut sorted: Vec<_> = lines.iter().collect();
    sorted.sort_by(|a, b| center(a).total_cmp(&center(b)));
    let mut day = -1;
    let mut marks: Vec<_> = sorted
        .iter()
        .map(|line| {
            if let Some((y, m, d)) = ocr::line_day(line) {
                day = i32::from(y) * 10_000 + i32::from(m) * 100 + i32::from(d);
            }
            let hash = ocr::stable_text(line).map(|text| digest(text.as_bytes())[..16].into());
            Mark {
                hash: hash.unwrap_or_default(),
                y: center(line) * size.1,
                left: line.rect[0] * size.0,
                width: line.rect[2] * size.0,
                minute: -1,
                day,
            }
        })
        .collect();
    let mut minute = -1;
    for (mark, line) in marks.iter_mut().zip(&sorted).rev() {
        if let Some(time) = ocr::line_time(line).and_then(message_minute) {
            minute = time.into();
        }
        mark.minute = minute;
    }
    marks.retain(|mark| !mark.hash.is_empty());
    marks
}

/// The cursor for the next read.
fn newest_lines(lines: &[Line], size: (f32, f32)) -> Cursor {
    let mut stable = stable_lines(lines, size);
    let end = stable.last().map_or(0.0, |mark| mark.y);
    stable.reverse();
    stable.truncate(CURSOR_LINES);
    for mark in &mut stable {
        mark.y = end - mark.y;
    }
    stable
}

/// Height of the last-read line in points. One line of short text can occur many times, so
/// most of the stored lines have to be there in order. Without the last line itself the
/// position is that of the newest stored line found: a message may then be shown again, but
/// none is skipped.
fn find_cursor(cursor: &Cursor, lines: &[Mark]) -> Option<f32> {
    let n = cursor.len();
    let enough = |equal: usize, alike: usize| {
        if n <= 2 {
            equal == n
        } else {
            equal >= (n * 3).div_ceil(5)
                || alike >= (n * 3).div_ceil(4) && equal >= (n * 3).div_ceil(10).max(2)
        }
    };
    let mut best: Option<(usize, usize, f32)> = None;
    for (skipped, start) in cursor.iter().enumerate().take(4) {
        for (at, line) in lines.iter().enumerate() {
            if !line.equal(start) && !line.alike(start) {
                continue;
            }
            let (mut equal, mut alike) = (usize::from(line.equal(start)), 1);
            let mut last = at;
            for mark in &cursor[skipped + 1..] {
                let above = || (last.saturating_sub(3)..last).rev();
                if let Some(i) = above().find(|&i| lines[i].equal(mark)) {
                    equal += 1;
                    last = i;
                } else if let Some(i) = above().find(|&i| lines[i].alike(mark)) {
                    last = i;
                } else {
                    continue;
                }
                alike += 1;
            }
            let score = equal + alike;
            if enough(equal, alike) && best.is_none_or(|(most, _, _)| score > most) {
                best = Some((score, skipped, line.y));
            }
        }
    }
    let (_, skipped, y) = best?;
    // The last-read line itself may be the one that differs; it is at its distance below.
    let end = y + cursor[skipped].y - cursor[0].y;
    Some(
        lines
            .iter()
            .map(|line| line.y)
            .filter(|line| *line >= y && (line - end).abs() <= 5.0)
            .fold(y, f32::max),
    )
}

struct History<'a> {
    settings: &'a Settings,
    today: Day,
    since: Option<u16>,
    cursor: Cursor,
    /// A cursor is stored, also one of an older version that cannot be found.
    stored: bool,
    incremental: bool,
    found: bool,
    rows: Vec<Message>,
    /// Width of a view, and the height of the newest one: the unit of `lines`.
    size: (u32, u32),
    /// Size of the newest view in points of the app.
    points: (f32, f32),
    /// Lines of all joined views; 0 is the top of the newest view, older lines are above it.
    lines: Vec<Line>,
    /// Top of the oldest view in pixels, on the same axis.
    top: f32,
}

impl History<'_> {
    /// Add the lines of a view. `joined` is its distance above the last one in pixels, its
    /// height, and how much of its lower edge may be covered; none for the newest view.
    fn add(&mut self, mut view: Vec<Line>, joined: Option<(usize, u32, usize)>) {
        let unit = self.size.1 as f32;
        if let Some((distance, height, covered)) = joined {
            let newer = self.top;
            self.top -= distance as f32;
            for line in &mut view {
                line.rect[1] = (line.rect[1] * height as f32 + self.top) / unit;
                line.rect[3] *= height as f32 / unit;
            }
            let end = self.top + height as f32;
            let cut = seam(
                newer,
                end,
                covered as f32,
                unit,
                view.iter().chain(&self.lines),
            ) / unit;
            let center = |line: &Line| line.rect[1] + line.rect[3] * 0.5;
            view.retain(|line| center(line) < cut);
            self.lines.retain(|line| center(line) >= cut);
        }
        self.lines.append(&mut view);
    }

    /// All rows of the joined lines, without a boundary.
    fn newest_view(&self) -> Vec<Message> {
        let lines = self.lines.clone();
        let (rows, _) =
            ocr::mac_history_bodies(lines, self.size.0, self.size.1, None, self.settings);
        rows.into_iter().map(|(_, row)| row).collect()
    }

    /// Group the joined lines into rows from the first boundary on; its name when there is one.
    fn boundary(&mut self) -> Option<&'static str> {
        // A time that was asked for counts also when the room was read since then.
        let anchor = (self.incremental || self.since.is_none())
            .then(|| find_cursor(&self.cursor, &stable_lines(&self.lines, self.points)))
            .flatten()
            .map(|y| y / self.points.1);
        let (rows, dividers) = ocr::mac_history_bodies(
            self.lines.clone(),
            self.size.0,
            self.size.1,
            anchor,
            self.settings,
        );
        // A visible earlier divider with no later divider means this room's newest
        // visible messages are from an earlier day, not today's matching clock time.
        let dated = dividers.last().copied();
        let resumed = self.incremental && anchor.is_some();
        if !resumed && dated.is_some_and(|(_, day)| day < self.today) {
            self.rows.clear();
            return Some("today_start");
        }
        let date = dated.filter(|(_, day)| *day == self.today).map(|(i, _)| i);
        let since = self.since.and_then(|since| {
            rows.iter()
                .enumerate()
                .skip(date.unwrap_or(0))
                .rfind(|(_, (_, row))| {
                    row.time
                        .as_deref()
                        .and_then(message_minute)
                        .is_some_and(|t| t < since)
                })
                .map(|(i, _)| i + 1)
        });
        // The next unread row; a plain read shows the last-read row too.
        let anchor = anchor.map(|y| {
            let unread = rows.iter().take_while(|(row, _)| *row <= y).count();
            unread.saturating_sub(usize::from(!self.incremental))
        });
        // Unread messages from before midnight are above today's divider.
        let mut boundary = date.filter(|_| !resumed).map(|i| (i, "today_start"));
        if let Some(i) = since
            && boundary.is_none_or(|(index, _)| i >= index)
        {
            boundary = Some((i, "since"));
        }
        if let Some(i) = anchor
            && boundary.is_none_or(|(index, _)| i >= index)
        {
            self.found = true;
            boundary = Some((i, "anchor"));
        }
        let start = boundary.map_or(0, |(i, _)| i);
        self.rows = rows.into_iter().skip(start).map(|(_, row)| row).collect();
        boundary.map(|(_, reason)| reason)
    }
}

/// Where the older view ends and the newer one begins, in pixels: near the middle of their
/// overlap, and not through a line of either.
fn seam<'a>(
    from: f32,
    to: f32,
    covered: f32,
    unit: f32,
    lines: impl Iterator<Item = &'a Line>,
) -> f32 {
    let middle = (from + to) * 0.5;
    let spans: Vec<_> = lines
        .map(|line| (line.rect[1] * unit, (line.rect[1] + line.rect[3]) * unit))
        .filter(|(top, bottom)| *bottom > from && *top < to)
        .collect();
    let end = (to - covered).max(middle);
    (from.ceil() as i32..=end as i32)
        .map(|y| y as f32)
        .filter(|y| y - from >= 6.0)
        .filter(|y| {
            !spans
                .iter()
                .any(|(top, bottom)| top + 1.0 < *y && *y < bottom - 1.0)
        })
        .min_by(|a, b| (a - middle).abs().total_cmp(&(b - middle).abs()))
        .unwrap_or(middle)
}

pub struct Sample {
    pub rows: Vec<Message>,
    pub anchor_found: bool,
    pub screens: usize,
    pub stop: &'static str,
    pub note: Option<&'static str>,
}

/// One captured view.
struct View {
    crop: ocr::ConversationCrop,
    frame_height: u32,
    rows: Vec<PixelRow>,
    /// Points hidden above and below it.
    hidden: Option<(f64, f64)>,
}

impl View {
    fn new(
        frame: &RgbImage,
        window: &Window,
        p: &Profile,
        scroll: Option<&native::HistoryScroll>,
        scale: f64,
    ) -> Result<Self> {
        let crop = ocr::conversation_crop(frame, window, p)?;
        Ok(Self {
            rows: pixel_rows(&crop.pixels, scale),
            crop,
            frame_height: frame.height(),
            hidden: scroll.and_then(native::HistoryScroll::hidden),
        })
    }

    /// Pixel rows from the top of this view down to the top of the newer one.
    fn above(&self, newer: &Self, scale: f64) -> Option<usize> {
        if self.crop.pixels.width() != newer.crop.pixels.width() {
            return None;
        }
        let shift = f64::from(newer.crop.top) - f64::from(self.crop.top);
        let expected: Vec<_> = self
            .hidden
            .zip(newer.hidden)
            .into_iter()
            .flat_map(|(old, new)| [new.0 - old.0, old.1 - new.1])
            .map(|points| points * scale + shift)
            .collect();
        offset(
            &self.rows,
            &newer.rows,
            (COVERED * scale) as usize,
            &expected,
        )
    }
}

/// Scroll up and capture the next older view that shares rows with `newer`, with its distance.
fn older_view(
    bar: &mut native::HistoryScroll,
    newer: &View,
    window: &Window,
    p: &Profile,
    scale: f64,
) -> Result<std::result::Result<(View, usize), &'static str>> {
    let height = f64::from(newer.crop.pixels.height()) / scale;
    // Two covered strips' height stays shared, so whole lines remain above the covered one.
    let step = (height - (height * 0.35).max(2.0 * COVERED)).max(height * 0.3);
    match bar.page_up(step) {
        Ok(true) => {}
        Ok(false) => return Ok(Err("history_start")),
        Err(_) => return Ok(Err("scroll_unavailable")),
    }
    for back in [step * 0.4, 0.0] {
        let view = View::new(
            &native::capture_history(window)?,
            window,
            p,
            Some(bar),
            scale,
        )?;
        if let Some(distance) = view.above(newer, scale) {
            return Ok(Ok((view, distance)));
        }
        // A moving sticker can fill the shared rows; share more of them once.
        if back > 0.0 && bar.page_back(back).is_err() {
            return Ok(Err("scroll_unavailable"));
        }
    }
    Ok(Err("unjoined_screen"))
}

#[expect(
    clippy::too_many_arguments,
    reason = "same read context as the single-screen path"
)]
pub fn read(
    window: &Window,
    p: &Profile,
    settings: &Settings,
    dir: &Path,
    scope: &str,
    chat: &str,
    since: Option<u16>,
    incremental: bool,
    watch: bool,
    frame_hash: &mut Option<String>,
    timings: &mut BTreeMap<&'static str, u128>,
) -> Result<Option<Sample>> {
    let mut scrollbar = native::HistoryScroll::new(window);
    let scroll_ok = scrollbar.as_mut().is_some_and(|bar| bar.begin().is_ok());
    let started = Instant::now();
    let frame = native::capture_history(window)?;
    timings.insert("capture", started.elapsed().as_millis());
    let newest_frame = digest(frame.as_raw());
    if watch && frame_hash.as_ref() == Some(&newest_frame) {
        return Ok(None);
    }
    let date = today()?;
    let key = digest(format!("{scope}\0{chat}").as_bytes());
    let mut cursor = state_file(dir, &format!("last-{key}"))?;
    let mut old = String::new();
    (&mut cursor).take(1024).read_to_string(&mut old)?;
    let started = Instant::now();
    let scale = f64::from(frame.height()) / f64::from(window.rect[3].max(1));
    let mut view = View::new(&frame, window, p, scrollbar.as_ref(), scale)?;
    let size = view.crop.pixels.dimensions();
    let mut history = History {
        settings,
        today: date,
        since,
        cursor: parse_cursor(&old),
        stored: !old.is_empty(),
        incremental,
        found: old.is_empty(),
        rows: vec![],
        size,
        points: (
            (f64::from(size.0) / scale) as f32,
            (f64::from(size.1) / scale) as f32,
        ),
        lines: vec![],
        top: 0.0,
    };
    let mut newest = Cursor::new();
    let mut first = vec![];
    let (mut screens, mut stop, mut note) = (0, "screen_limit", None);
    let mut scan = || -> Result<()> {
        let mut distance = None;
        loop {
            let scroll = scrollbar.as_ref();
            let lines =
                ocr::mac_history_lines(&view.crop, view.frame_height, window, settings, scroll);
            screens += 1;
            let lines = match lines {
                Ok(lines) => lines,
                Err(reason) => {
                    (stop, note) = (reason, Some(reason));
                    return Ok(());
                }
            };
            let covered = (COVERED * scale) as usize;
            let height = view.crop.pixels.height();
            history.add(lines, distance.map(|rows| (rows, height, covered)));
            let boundary = history.boundary();
            if screens == 1 {
                newest = newest_lines(&history.lines, history.points);
                first = history.newest_view();
            }
            if let Some(reason) = boundary {
                stop = reason;
                return Ok(());
            }
            if screens == MAX_SCREENS {
                return Ok(());
            }
            let Some(bar) = scrollbar.as_mut().filter(|_| scroll_ok) else {
                stop = "scroll_unavailable";
                return Ok(());
            };
            match older_view(bar, &view, window, p, scale)? {
                Ok((older, rows)) => (view, distance) = (older, Some(rows)),
                Err(reason) => {
                    stop = reason;
                    return Ok(());
                }
            }
        }
    };
    let scanned = scan();
    if let Some(scrollbar) = scrollbar {
        scrollbar.finish()?;
    }
    scanned?;
    timings.insert("history", started.elapsed().as_millis());
    if stop == "unjoined_screen" {
        // The messages between this read and the last one were not seen.
        history.found = !history.stored;
    }
    if !newest.is_empty()
        && note.is_none()
        && stop != "unjoined_screen"
        && (!incremental || history.found)
        && (stop != "today_start" || !history.rows.is_empty())
    {
        save(&mut cursor, &write_cursor(&newest))?;
        if watch {
            *frame_hash = Some(newest_frame);
        }
    }
    let anchor_found = history.found || (screens == 1 && stop == "no_visible_messages");
    let rows = if incremental && !anchor_found {
        vec![]
    } else if !incremental && since.is_none() && history.rows.len() < first.len() {
        // A plain read shows at least the newest screen, also in a room quiet today.
        first
    } else {
        history.rows
    };
    Ok(Some(Sample {
        rows,
        anchor_found,
        screens,
        stop,
        note,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    const TODAY: Day = (2026, 12, 18);
    const POINTS: (f32, f32) = (400.0, 500.0);

    /// A conversation `height` pixels long with a different "text" every 30 rows.
    fn conversation(height: u32) -> RgbImage {
        RgbImage::from_fn(384, height, |x, y| {
            let line = y / 30;
            let ink = y % 30 < 14
                && (40..300).contains(&x)
                && digest(&[(x / 4) as u8, line as u8, (y % 30 / 2) as u8]).as_bytes()[0] < b'6';
            Rgb([if ink { 20 } else { 180 }; 3])
        })
    }
    fn view(conversation: &RgbImage, top: u32, height: u32) -> RgbImage {
        image::imageops::crop_imm(conversation, 0, top, 384, height).to_image()
    }
    fn distance(older: &RgbImage, newer: &RgbImage, expected: &[f64]) -> Option<usize> {
        offset(
            &pixel_rows(older, 1.0),
            &pixel_rows(newer, 1.0),
            55,
            expected,
        )
    }

    #[test]
    fn finds_the_distance_from_the_pixels_also_when_the_scrollbar_is_wrong() {
        let all = conversation(1200);
        let (mut older, newer) = (view(&all, 300, 400), view(&all, 547, 400));
        assert_eq!(distance(&older, &newer, &[247.0]), Some(247));
        assert_eq!(distance(&older, &newer, &[389.0, 101.0]), Some(247));
        // The preview of a new message covers the lower edge, the scrollbar thumb moves.
        for y in 350..390 {
            for x in 100..280 {
                older.put_pixel(x, y, Rgb([255; 3]));
            }
        }
        for y in 20..60 {
            older.put_pixel(378, y, Rgb([0; 3]));
        }
        assert_eq!(distance(&older, &newer, &[]), Some(247));
    }

    #[test]
    fn does_not_join_views_without_shared_content() {
        let all = conversation(1200);
        assert_eq!(
            distance(&view(&all, 0, 400), &view(&all, 600, 400), &[260.0]),
            None
        );
        let blank = RgbImage::from_pixel(384, 400, Rgb([180; 3]));
        assert_eq!(distance(&blank, &blank, &[260.0]), None);
    }

    #[test]
    fn the_scrollbar_decides_between_equal_places_and_nothing_else_does() {
        // The same line again and again: every 30 rows look alike.
        let line = conversation(30);
        let same = RgbImage::from_fn(384, 400, |x, y| *line.get_pixel(x, y % 30));
        assert_eq!(distance(&same, &same, &[240.0]), Some(240));
        assert_eq!(distance(&same, &same, &[251.0]), None);
    }

    fn line(text: &str, x: f32, y: f32, w: f32) -> Line {
        Line {
            text: text.into(),
            rect: [x, y, w, 0.04],
            score: None,
        }
    }
    /// Message `n` of a room: a label, a text and its time, 0.2 of a view apart.
    fn message(n: i32, top: i32) -> [Line; 3] {
        let y = (n - top) as f32 * 0.2;
        [
            line(&format!("sender{}", n % 3), 0.14, y + 0.01, 0.2),
            line(&format!("message number {n}"), 0.17, y + 0.07, 0.4),
            line(&format!("10:{n:02}"), 0.6, y + 0.08, 0.1),
        ]
    }
    fn lines(from: i32, to: i32, top: i32) -> Vec<Line> {
        (from..to).flat_map(|n| message(n, top)).collect()
    }
    fn history<'a>(settings: &'a Settings, cursor: Cursor, incremental: bool) -> History<'a> {
        History {
            settings,
            today: TODAY,
            since: None,
            stored: !cursor.is_empty(),
            found: cursor.is_empty(),
            cursor,
            incremental,
            rows: vec![],
            size: (1000, 1000),
            points: POINTS,
            lines: vec![],
            top: 0.0,
        }
    }
    fn texts(history: &History<'_>) -> Vec<String> {
        history.rows.iter().map(|row| row.text.clone()).collect()
    }
    fn numbers(range: std::ops::Range<i32>) -> Vec<String> {
        range.map(|n| format!("message number {n}")).collect()
    }

    #[test]
    fn joined_views_keep_each_line_once_and_drop_what_covers_the_seam() {
        let settings = Settings::default();
        let mut history = history(&settings, vec![], false);
        history.add(lines(20, 25, 20), None);
        assert_eq!(history.boundary(), None);
        // Three messages older; the newest line is hidden behind the preview of a new message.
        let mut older = lines(17, 22, 17);
        older.retain(|l| l.rect[1] < 0.86);
        older.push(line("somebody new text", 0.36, 0.9, 0.36));
        history.add(older, Some((600, 1000, 110)));
        assert_eq!(history.boundary(), None);
        assert_eq!(texts(&history), numbers(17..25));
        assert_eq!(history.rows[0].sender.as_deref(), Some("sender2"));
        assert_eq!(history.rows[7].time.as_deref(), Some("10:24"));
        history.add(lines(14, 19, 14), Some((600, 1000, 110)));
        history.since = Some(10 * 60 + 16);
        assert_eq!(history.boundary(), Some("since"));
        assert_eq!(texts(&history), numbers(16..25));
    }

    #[test]
    fn the_seam_does_not_cut_a_line() {
        let lines = [line("a", 0.1, 0.78, 0.2), line("b", 0.1, 0.83, 0.2)];
        let y = seam(600.0, 1000.0, 110.0, 1000.0, lines.iter());
        assert!((820.0..=831.0).contains(&y) || y <= 781.0, "{y}");
    }

    #[test]
    fn the_cursor_is_found_at_another_scroll_position() {
        let settings = Settings::default();
        let cursor = newest_lines(&lines(17, 22, 17), POINTS);
        assert_eq!(cursor.len(), CURSOR_LINES);
        let stored = write_cursor(&cursor);
        assert!(!stored.contains("message"));
        let mut history = history(&settings, parse_cursor(&stored), true);
        history.add(lines(22, 27, 22), None);
        assert_eq!(history.boundary(), None);
        assert!(!history.found);
        let mut older = lines(19, 24, 19);
        // Three lines are recognized differently this time, one of them the last-read one.
        for (i, text) in [
            (7, "message numbar 21"),
            (4, "massage number 20"),
            (3, "sendor2"),
        ] {
            older[i].text = text.into();
        }
        history.add(older, Some((600, 1000, 110)));
        assert_eq!(history.boundary(), Some("anchor"));
        assert!(history.found);
        assert_eq!(texts(&history), numbers(22..27));
    }

    #[test]
    fn an_asked_time_is_not_cut_short_by_the_last_read_line() {
        let settings = Settings::default();
        let view = lines(17, 22, 17);
        let cursor = newest_lines(&view, POINTS);
        let mut asked = history(&settings, cursor.clone(), false);
        asked.since = Some(10 * 60 + 19);
        asked.add(view.clone(), None);
        assert_eq!(asked.boundary(), Some("since"));
        assert_eq!(texts(&asked), numbers(19..22));
        let mut both = history(&settings, cursor, true);
        both.since = Some(10 * 60 + 19);
        both.add(view, None);
        assert_eq!(both.boundary(), Some("anchor"));
        assert!(both.rows.is_empty());
    }

    #[test]
    fn a_later_message_without_its_own_time_starts_after_the_cursor() {
        let settings = Settings::default();
        let before = lines(17, 22, 17);
        let mut history = history(&settings, newest_lines(&before, POINTS), true);
        // KakaoTalk shows one time under messages of the same minute: the last-read one lost it.
        let mut now = before;
        now.pop();
        now.push(line("one more", 0.17, 0.95, 0.2));
        now.push(line("10:21", 0.4, 0.96, 0.1));
        history.add(now, None);
        assert_eq!(history.boundary(), Some("anchor"));
        assert_eq!(texts(&history), ["one more"]);
    }

    #[test]
    fn an_old_or_unknown_cursor_is_not_found_and_repeated_text_is_not_skipped() {
        assert!(parse_cursor(&"a".repeat(64)).is_empty());
        let settings = Settings::default();
        let mut old = history(&settings, parse_cursor(&"a".repeat(64)), true);
        old.found = false;
        old.add(lines(17, 22, 17), None);
        assert_eq!(old.boundary(), None);
        assert!(!old.found);
        // Ten equal lines, eight of them read: the first place that fits is taken.
        let same = |n: i32| -> Vec<Line> {
            (0..n)
                .map(|i| line("same", 0.17, i as f32 * 0.05, 0.2))
                .collect()
        };
        let cursor = newest_lines(&same(8), POINTS);
        let y = find_cursor(&cursor, &stable_lines(&same(10), POINTS)).unwrap();
        assert!(y <= (7.0 * 0.05 + 0.021) * POINTS.1, "{y}");
        // A notice repeated every hour: the read one is further up, and this is a later one.
        let hourly = |hour: i32| {
            let mut all = same(8);
            all.push(line(&format!("{hour}:00"), 0.5, 0.41, 0.1));
            all
        };
        let cursor = newest_lines(&hourly(9), POINTS);
        assert!(find_cursor(&cursor, &stable_lines(&hourly(9), POINTS)).is_some());
        assert!(find_cursor(&cursor, &stable_lines(&hourly(10), POINTS)).is_none());
        let cursor = newest_lines(&same(8), POINTS);
        // Other text of the same shape is another conversation.
        let mut other = same(8);
        for (i, line) in other.iter_mut().enumerate() {
            line.text = format!("some{i}");
        }
        assert!(find_cursor(&cursor, &stable_lines(&other, POINTS)).is_none());
    }

    #[test]
    fn dividers_bound_a_plain_read_and_not_the_way_back_to_the_cursor() {
        let settings = Settings::default();
        let with_divider = |day: &str| {
            let mut all = lines(17, 22, 17);
            all.push(line(day, 0.35, 0.58, 0.3));
            all
        };
        let mut plain = history(&settings, vec![], false);
        plain.add(with_divider("2026년 12월 18일 금요일"), None);
        assert_eq!(plain.boundary(), Some("today_start"));
        assert_eq!(texts(&plain), numbers(20..22));
        // Yesterday's divider and none after it: today has no messages.
        let mut quiet = history(&settings, vec![], false);
        quiet.add(with_divider("2026년 12월 17일 목요일"), None);
        assert_eq!(quiet.boundary(), Some("today_start"));
        assert!(quiet.rows.is_empty());
        // The last read ended before midnight: what came after it is unread.
        let cursor = newest_lines(&lines(17, 19, 17), POINTS);
        for day in ["2026년 12월 18일 금요일", "2026년 12월 17일 목요일"] {
            let mut resumed = history(&settings, cursor.clone(), true);
            resumed.add(with_divider(day), None);
            assert_eq!(resumed.boundary(), Some("anchor"));
            assert!(resumed.found);
            assert_eq!(texts(&resumed), numbers(19..22));
        }
    }

    #[test]
    fn reads_divider_and_localized_timestamps() {
        assert_eq!(divider("2026년 12월 18일 금요일"), Some((2026, 12, 18)));
        assert_eq!(divider("Friday, December 18, 2026"), Some((2026, 12, 18)));
        assert_eq!(divider("2026-12-18"), Some((2026, 12, 18)));
        assert_eq!(message_minute("오후 1:20"), Some(800));
        assert_eq!(message_minute("12:01 AM"), Some(1));
        assert_eq!(message_minute("16:66"), None);
    }
}

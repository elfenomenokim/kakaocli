//! What a desktop read does with the rows of a room, on macOS and Windows alike: whose message and
//! from when it is, where the asked part begins, and the place the next read goes on from.
use crate::{Message, digest, save, state_file};
use anyhow::Result;
use regex::Regex;
use std::{fs::File, io::Read, path::Path, sync::LazyLock};

const MAX_SCREENS: f64 = 8.0;
const MAX_ROWS: usize = 60;

#[derive(Debug, PartialEq)]
pub enum Row {
    Message {
        from: Sender,
        time: Option<String>,
        /// More than one for a picture with text below it.
        texts: Vec<String>,
    },
    /// Looks like a date divider; on a Mac KakaoTalk does not tell the date.
    Divider,
    /// The read marker, a join or leave notice, the space at the end.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // A Windows copy names every sender.
pub enum Sender {
    Me,
    Name(String),
    /// A further row of the person above, without a name of its own.
    Above,
    /// A profile picture without a name: somebody else than above.
    Unknown,
}

/// A row and its distances from the end of the conversation, in the unit of `Scan::view`.
pub struct PlacedRow {
    pub row: Row,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub index: usize,
    pub top: f64,
    pub bottom: f64,
}

/// Text on one line, as the rows are printed.
pub fn one_line(text: &str) -> String {
    let mut lines = text.split(['\n', '\r', '\u{2028}', '\u{2029}']);
    let mut out = lines.next().unwrap_or_default().to_string();
    for line in lines.map(str::trim_start).filter(|line| !line.is_empty()) {
        out.truncate(out.trim_end().len());
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// Year, month and day.
pub type Day = (u16, u8, u8);

/// The date a divider names, in the Korean or English form.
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

/// The last messages of a read, newest first, as hashes. No chat text is stored.
type Cursor = Vec<String>;
const CURSOR_MESSAGES: usize = 8;

fn hash(message: &Message) -> String {
    let Message { sender, time, text } = message;
    let part = |s: &Option<String>| s.clone().unwrap_or_default();
    digest(format!("{}\0{}\0{text}", part(sender), part(time)).as_bytes())[..16].into()
}

/// A cursor of an older version names lines of recognized text and is not found.
fn parse_cursor(text: &str) -> Cursor {
    text.strip_prefix("v3 ")
        .into_iter()
        .flat_map(str::split_whitespace)
        .map(str::to_string)
        .collect()
}

/// The last-read message among `hashes` (oldest first). The stored messages have to follow each
/// other there, except for deleted or edited ones; a short text repeated within a minute does
/// not match alone. Where several places fit equally the oldest counts, and without the
/// last-read message itself the newest stored one found: a message may be shown again, but none
/// is skipped.
fn find_cursor(cursor: &[String], hashes: &[String]) -> Option<usize> {
    let n = cursor.len();
    let enough = if n <= 2 { n } else { (n * 3).div_ceil(5) };
    let mut best: Option<(usize, usize)> = None;
    for at in 0..hashes.len() {
        for skipped in (0..n).filter(|&i| cursor[i] == hashes[at]) {
            let (mut equal, mut last) = (1, at);
            for stored in &cursor[skipped + 1..] {
                let above = (last.saturating_sub(2)..last).rev();
                if let Some(i) = above.into_iter().find(|&i| hashes[i] == *stored) {
                    equal += 1;
                    last = i;
                }
            }
            if equal >= enough && best.is_none_or(|(most, _)| equal > most) {
                best = Some((equal, at));
            }
        }
    }
    best.map(|(_, at)| at)
}

/// The rows read so far and where the asked part of them begins.
pub struct Scan {
    since: Option<u16>,
    incremental: bool,
    cursor: Cursor,
    /// A cursor is stored, also one of an older version that cannot be found.
    stored: bool,
    /// Height of the window's conversation in points.
    pub view: f64,
    /// Newest first.
    pub rows: Vec<PlacedRow>,
    /// The newest date divider as a place in `rows`, and whether it is today's.
    pub day: Option<(usize, bool)>,
}

impl Scan {
    /// The way back to the last-read message goes on past midnight; else today is the limit.
    pub fn needs_day(&self) -> bool {
        self.day.is_none()
            && (self.since.is_some() || !self.incremental || self.cursor.is_empty())
    }

    /// The oldest row read names its sender, so the messages below it are complete.
    fn complete(&self) -> bool {
        self.rows.last().is_some_and(|row| {
            !matches!(row.row, Row::Message { from: Sender::Above, .. })
        })
    }

    fn height(&self) -> f64 {
        self.rows.iter().map(|row| row.top).fold(0.0, f64::max)
    }

    /// The messages, oldest first, each with the place of its row.
    pub fn messages(&self) -> Vec<(usize, Message)> {
        let mut out: Vec<(usize, usize, Message)> = vec![];
        let (mut run, mut sender) = (0, None::<String>);
        for (at, placed) in self.rows.iter().enumerate().rev() {
            let (from, time, texts) = match &placed.row {
                Row::Message { from, time, texts } => (from, time, texts),
                Row::Divider if self.day.is_some_and(|(day, _)| day <= at) => {
                    (run, sender) = (run + 1, None);
                    continue;
                }
                Row::Divider | Row::Other => continue,
            };
            let name = match from {
                Sender::Name(name) => Some(name.clone()),
                Sender::Me => Some("me".into()),
                Sender::Unknown => Some("other".into()),
                Sender::Above => sender.clone().or(Some("other".into())),
            };
            if matches!(from, Sender::Name(_) | Sender::Unknown) || name != sender {
                run += 1;
            }
            sender = name;
            out.extend(texts.iter().map(|text| {
                let (sender, time, text) = (sender.clone(), time.clone(), text.clone());
                (at, run, Message { sender, time, text })
            }));
        }
        // Of the messages one person sent within a minute only the last one shows the time.
        let mut below: Option<(usize, String)> = None;
        for (_, run, message) in out.iter_mut().rev() {
            if message.time.is_none() {
                message.time = below.clone().filter(|(r, _)| r == run).map(|(_, time)| time);
            }
            below = message.time.clone().map(|time| (*run, time));
        }
        out.into_iter().map(|(at, _, message)| (at, message)).collect()
    }

    /// The first message to return and why it is the first; the newest reason counts.
    fn boundary(&self, messages: &[(usize, Message)]) -> Option<(usize, &'static str)> {
        // A time that was asked for counts also when the room was read since then.
        let anchor = (self.incremental || self.since.is_none())
            .then(|| find_cursor(&self.cursor, &hashes(messages)))
            .flatten();
        // Unread messages from before midnight are above today's divider.
        let day = self.day.filter(|_| !self.incremental || anchor.is_none());
        let first = match day {
            // The newest messages are from an earlier day.
            Some((_, false)) => return Some((messages.len(), "today_start")),
            Some((at, true)) => messages.iter().take_while(|(row, _)| *row > at).count(),
            None => 0,
        };
        let since = self.since.and_then(|since| {
            let early = |(_, m): &(usize, Message)| {
                m.time.as_deref().and_then(message_minute).is_some_and(|t| t < since)
            };
            Some(first + messages[first..].iter().rposition(early)? + 1)
        });
        // A plain read shows the last-read message too.
        let anchor = anchor.map(|at| at + usize::from(self.incremental));
        [
            day.map(|_| (first, "today_start")),
            since.map(|at| (at, "since")),
            anchor.map(|at| (at, "anchor")),
        ]
        .into_iter()
        .flatten()
        .max_by_key(|(at, _)| *at)
    }

    /// Why the asked part begins where it does, once that place is among the rows.
    #[cfg_attr(not(any(windows, test)), allow(dead_code))]
    pub fn reason(&self) -> Option<&'static str> {
        self.boundary(&self.messages()).map(|(_, reason)| reason)
    }

    #[cfg(test)]
    pub fn test(since: Option<u16>, incremental: bool, view: f64) -> Self {
        let (cursor, rows) = (vec![], vec![]);
        Self { since, incremental, cursor, stored: false, view, rows, day: None }
    }

    /// The limit of one read. The oldest message still needs its sender, whose name can be a few
    /// rows further up.
    pub fn full(&self) -> bool {
        let rows = self.rows.len();
        (rows >= MAX_ROWS || self.height() >= MAX_SCREENS * self.view)
            && (self.complete() || rows >= 2 * MAX_ROWS)
    }

    /// Nothing above the rows read so far can matter.
    pub fn done(&self) -> bool {
        if !self.complete() {
            return false;
        }
        let messages = self.messages();
        let Some((_, reason)) = self.boundary(&messages) else {
            return false;
        };
        let newest_screen = self.incremental || self.since.is_some() || self.height() >= self.view;
        // The clock times alone do not tell the day: go on to the divider above them.
        if reason == "since" && self.day.is_none() {
            return false;
        }
        // The stored messages could repeat further up: read on until one that is not stored.
        let settled = reason != "anchor"
            || messages.first().is_some_and(|(_, m)| !self.cursor.contains(&hash(m)));
        let kept = messages.len() >= CURSOR_MESSAGES
            && hash(&messages[0].1) != hash(&messages[messages.len() - 1].1);
        newest_screen && settled && kept
    }
}

fn hashes(messages: &[(usize, Message)]) -> Vec<String> {
    messages.iter().map(|(_, message)| hash(message)).collect()
}

/// The cursor for the next read. One text repeated many times is kept to its first one.
fn newest(messages: &[(usize, Message)]) -> Cursor {
    let mut all = hashes(messages);
    all.reverse();
    let same = all.iter().take_while(|hash| **hash == all[0]).count();
    all.truncate(CURSOR_MESSAGES.max(same + 1));
    all
}

pub struct Sample {
    pub rows: Vec<Message>,
    pub anchor_found: bool,
    pub screens: usize,
    pub stop: &'static str,
    pub note: Option<&'static str>,
}

impl Scan {
    /// An empty scan with the stored place of this room, and the file that holds it.
    pub fn open(
        dir: &Path,
        scope: &str,
        chat: &str,
        since: Option<u16>,
        incremental: bool,
        view: f64,
    ) -> Result<(File, Self)> {
        let key = digest(format!("{scope}\0{chat}").as_bytes());
        let mut file = state_file(dir, &format!("last-{key}"))?;
        let mut old = String::new();
        (&mut file).take(2048).read_to_string(&mut old)?;
        let scan = Self {
            since,
            incremental,
            cursor: parse_cursor(&old),
            stored: !old.is_empty(),
            view,
            rows: vec![],
            day: None,
        };
        Ok((file, scan))
    }

    /// The asked messages, and the place of the newest one stored for the next read. Nothing when
    /// the rows hold no message.
    pub fn finish(
        &self,
        mut file: File,
        stop: &'static str,
        note: Option<&'static str>,
    ) -> Result<Option<Sample>> {
        let messages = self.messages();
        if messages.is_empty() {
            return Ok(None);
        }
        let boundary = self.boundary(&messages);
        let anchor_found = !self.stored || boundary.is_some_and(|(_, reason)| reason == "anchor");
        let mut start = boundary.map_or(0, |(at, _)| at);
        if self.incremental && !anchor_found {
            start = messages.len();
        } else if !self.incremental && self.since.is_none() {
            // A plain read shows at least the newest screen, also in a room quiet today.
            let above = |(at, _): &&(usize, Message)| self.rows[*at].bottom >= self.view;
            start = start.min(messages.iter().take_while(above).count());
        }
        let newest = newest(&messages);
        let messages: Vec<_> = messages.into_iter().skip(start).map(|(_, m)| m).collect();
        // Messages that were neither shown nor read before stay unread.
        if if self.incremental { anchor_found } else { !messages.is_empty() } {
            save(&mut file, &format!("v3 {}", newest.join(" ")))?;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // At most a few screens.
        let screens = (self.height() / self.view).ceil().max(1.0) as usize;
        Ok(Some(Sample {
            rows: messages,
            anchor_found,
            screens,
            stop: boundary.map_or(stop, |(_, reason)| reason),
            note,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(from: Sender, time: Option<&str>, text: &str) -> Row {
        let (time, texts) = (time.map(str::to_string), vec![text.to_string()]);
        Row::Message { from, time, texts }
    }
    fn name(name: &str) -> Sender {
        Sender::Name(name.into())
    }
    /// Message `n` of a room, one a minute.
    fn number(n: usize) -> Row {
        let time = format!("오전 10:{n:02}");
        said(name(&format!("sender{}", n % 3)), Some(&time), &format!("message {n}"))
    }
    /// `rows` are oldest first, 100 points each.
    fn scan(rows: Vec<Row>, cursor: &[String], incremental: bool) -> Scan {
        let mut top = 0.0;
        let place = |(index, row)| {
            top += 100.0;
            PlacedRow { row, index, top, bottom: top - 100.0 }
        };
        Scan {
            since: None,
            incremental,
            cursor: cursor.to_vec(),
            stored: !cursor.is_empty(),
            view: 400.0,
            rows: rows.into_iter().enumerate().rev().map(place).collect(),
            day: None,
        }
    }
    fn texts(scan: &Scan) -> (Vec<String>, &'static str) {
        let messages = scan.messages();
        let (start, reason) = scan.boundary(&messages).unwrap_or((0, ""));
        (messages.into_iter().skip(start).map(|(_, m)| m.text).collect(), reason)
    }
    fn cursor(rows: Vec<Row>) -> Cursor {
        newest(&scan(rows, &[], false).messages())
    }
    fn numbers(range: std::ops::Range<usize>) -> Vec<String> {
        range.map(|n| format!("message {n}")).collect()
    }

    #[test]
    fn a_run_shares_its_sender_and_the_time_of_a_minute() {
        let mut scan = scan(
            vec![
                said(Sender::Above, Some("오전 9:58"), "cut"),
                said(name("민수"), None, "a"),
                Row::Other,
                said(Sender::Above, Some("오전 9:59"), "b"),
                said(Sender::Above, None, "c"),
                said(Sender::Me, None, "d"),
                said(Sender::Me, Some("오전 10:00"), "e"),
                said(name("영희"), None, "f"),
                Row::Divider,
                said(name("영희"), Some("오전 10:01"), "g"),
            ],
            &[],
            false,
        );
        scan.day = Some((1, true));
        let rows: Vec<_> = scan
            .messages()
            .into_iter()
            .map(|(_, m)| (m.sender.unwrap(), m.time.unwrap_or_default(), m.text))
            .collect();
        let expected = [
            ("other", "오전 9:58", "cut"),
            ("민수", "오전 9:59", "a"),
            ("민수", "오전 9:59", "b"),
            ("민수", "", "c"),
            ("me", "오전 10:00", "d"),
            ("me", "오전 10:00", "e"),
            ("영희", "", "f"),
            ("영희", "오전 10:01", "g"),
        ];
        assert_eq!(rows, expected.map(|(a, b, c)| (a.into(), b.into(), c.into())));
        assert_eq!(texts(&scan), (vec!["g".to_string()], "today_start"));
    }

    #[test]
    fn the_cursor_is_found_below_new_deleted_and_edited_messages() {
        let stored = cursor((0..20).map(number).collect());
        assert_eq!(stored.len(), CURSOR_MESSAGES);
        let written = format!("v3 {}", stored.join(" "));
        assert_eq!(parse_cursor(&written), stored);
        let all = |n: usize| (5..n).map(number).collect::<Vec<_>>();
        assert_eq!(texts(&scan(all(23), &stored, true)), (numbers(20..23), "anchor"));
        assert_eq!(texts(&scan(all(20), &stored, true)), (vec![], "anchor"));
        let mut deleted = all(23);
        deleted.remove(12);
        deleted[10] = said(name("sender0"), Some("오전 10:15"), "edited");
        assert_eq!(texts(&scan(deleted, &stored, true)), (numbers(20..23), "anchor"));
        // The last-read message itself was deleted.
        let mut gone = all(23);
        gone.remove(14);
        assert_eq!(texts(&scan(gone, &stored, true)), (numbers(20..23), "anchor"));
        // Another part of the room, and cursors of older versions.
        assert_eq!(texts(&scan((30..50).map(number).collect(), &stored, true)).1, "");
        assert!(parse_cursor("v2 0123,0,64,20,600,20261224").is_empty());
        assert!(parse_cursor(&"a".repeat(64)).is_empty());
    }

    #[test]
    fn a_new_message_in_the_same_minute_takes_the_time_and_not_the_place() {
        let start = |last: Row| (0..8).map(number).chain([last]).collect::<Vec<_>>();
        let stored = cursor(start(said(name("민수"), Some("오전 10:30"), "a")));
        let mut now = start(said(name("민수"), None, "a"));
        now.push(said(Sender::Above, Some("오전 10:30"), "b"));
        assert_eq!(texts(&scan(now, &stored, true)), (vec!["b".to_string()], "anchor"));
    }

    #[test]
    fn a_repeated_text_is_shown_again_rather_than_skipped() {
        let same = |n: usize| {
            let mut rows: Vec<_> = (0..4).map(number).collect();
            rows.push(said(name("민수"), None, "ㅋㅋ"));
            rows.extend((1..n).map(|_| said(Sender::Above, None, "ㅋㅋ")));
            rows
        };
        let new = |n: usize| (vec!["ㅋㅋ".to_string(); n], "anchor");
        assert_eq!(texts(&scan(same(3), &cursor(same(1)), true)), new(2));
        assert_eq!(texts(&scan(same(12), &cursor(same(10)), true)), new(2));
        // Only the newest ones are read yet: they fit, but may not be the ones stored.
        let mut part = scan(same(12), &cursor(same(10)), true);
        part.rows.truncate(11);
        assert!(!part.done());
        assert!(scan(same(12), &cursor(same(10)), true).done());
        // The same text alone, among other messages, is not the place.
        let mut other: Vec<_> = (20..30).map(number).collect();
        other.push(said(name("민수"), None, "ㅋㅋ"));
        assert_eq!(texts(&scan(other, &cursor(same(1)), true)).1, "");
    }

    #[test]
    fn midnight_ends_a_plain_read_and_not_the_way_back_to_the_cursor() {
        let mut rows: Vec<_> = (0..20).map(number).collect();
        rows.insert(16, Row::Divider);
        let mut plain = scan(rows, &[], false);
        assert!(plain.needs_day());
        plain.day = Some((4, true));
        assert_eq!(texts(&plain), (numbers(16..20), "today_start"));
        plain.day = Some((4, false));
        assert_eq!(texts(&plain), (vec![], "today_start"));
        let stored = cursor((0..14).map(number).collect());
        let mut resumed = scan((0..20).map(number).collect(), &stored, true);
        resumed.rows.insert(4, PlacedRow { row: Row::Divider, index: 0, top: 0.0, bottom: 0.0 });
        assert!(!resumed.needs_day());
        assert_eq!(texts(&resumed), (numbers(14..20), "anchor"));
    }

    #[test]
    fn an_asked_time_is_not_cut_short_by_the_last_read_message() {
        let all = || (0..20).map(number).collect::<Vec<_>>();
        let stored = cursor(all());
        let mut asked = scan(all(), &stored, false);
        asked.since = Some(10 * 60 + 17);
        assert_eq!(texts(&asked), (numbers(17..20), "since"));
        // Those times may be of an earlier day: only the divider above them tells.
        assert!(!asked.done());
        asked.day = Some((19, true));
        assert!(asked.done());
        asked.day = Some((19, false));
        assert_eq!(texts(&asked), (vec![], "today_start"));
        let mut both = scan(all(), &stored, true);
        both.since = Some(10 * 60 + 17);
        assert_eq!(texts(&both), (vec![], "anchor"));
        // A plain read shows the last-read message too.
        assert_eq!(texts(&scan(all(), &stored, false)), (numbers(19..20), "anchor"));
    }

    #[test]
    fn a_read_goes_on_to_the_name_of_the_oldest_sender() {
        let mut rows: Vec<_> = (0..20).map(number).collect();
        rows[8] = said(Sender::Above, Some("오전 10:08"), "message 8");
        let stored = cursor((0..18).map(number).collect());
        let mut part = scan(rows, &stored, true);
        part.rows.truncate(12);
        assert!(!part.complete() && !part.done());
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
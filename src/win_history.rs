//! Windows: the conversation as KakaoTalk itself copies it, read as text.
use crate::history::{Day, PlacedRow, Row, Scan, Sender, divider, one_line};
use regex::Regex;
use std::sync::LazyLock;

/// One record of a copied conversation, with the date when it is a divider.
type Record = (Row, Option<Day>);

/// The records of a copied conversation, oldest first. Nothing when it is not in the known form
/// ("[name] [오전 9:05] text", records apart by CRLF, a line break inside a text a bare LF).
/// `own` is the name of the signed-in account, when it is known (it can come from OCR, so accents
/// do not count).
pub fn parse(copied: &str, own: Option<&str>) -> Option<Vec<Record>> {
    static MESSAGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)^\[(.+?)\] \[((?:오전|오후) \d{1,2}:\d{2})\](?: (.*))?$").unwrap()
    });
    static DATE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\d{4}년 \d{1,2}월 \d{1,2}일 .요일$").unwrap());
    static NOTICE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:메시지가 삭제되었습니다|(?:채팅방 )?관리자가 메시지를 가렸습니다|.{1,80}님이 (?:.{1,200}님을 )?(?:들어왔습니다|나갔습니다|초대했습니다|초대하였습니다|내보냈습니다)|.{1,80}님을 내보냈습니다)\.$").unwrap()
    });
    let mut out: Vec<Record> = vec![];
    let mut texts: Vec<(usize, String)> = vec![];
    for record in copied.split("\r\n") {
        if let Some(parts) = MESSAGE.captures(record) {
            let name = one_line(&parts[1]);
            let from = if own.is_some_and(|own| crate::fold(own) == crate::fold(&name)) {
                Sender::Me
            } else {
                Sender::Name(name)
            };
            texts.push((out.len(), parts.get(3).map_or("", |m| m.as_str()).to_string()));
            out.push((Row::Message { from, time: Some(parts[2].to_string()), texts: vec![] }, None));
        } else if DATE.is_match(record) {
            out.push((Row::Divider, divider(record)));
        } else if NOTICE.is_match(record) {
            out.push((Row::Other, None));
        } else if let Some((at, text)) = texts.last_mut()
            && *at + 1 == out.len()
        {
            // A text pasted from another program can hold a CRLF of its own.
            text.push('\n');
            text.push_str(record);
        } else if !record.trim().is_empty() {
            out.push((Row::Other, None));
        }
    }
    for (at, text) in &texts {
        if let Row::Message { texts, .. } = &mut out[*at].0 {
            texts.push(shown(text));
        }
    }
    (!texts.is_empty()).then_some(out)
}

/// A text on one line, and the words KakaoTalk copies for a picture or file as on a Mac.
fn shown(text: &str) -> String {
    let text = one_line(text);
    match text.trim() {
        "" => "[알 수 없는 메시지]".into(),
        "사진" => "[사진]".into(),
        "이모티콘" => "[이모티콘]".into(),
        "동영상" => "[동영상]".into(),
        file => match file.strip_prefix("파일: ") {
            Some(name) => format!("[파일] {name}"),
            None => text,
        },
    }
}

/// What KakaoTalk copies for a file that was sent.
#[cfg(any(windows, test))]
pub fn file_message(name: &str) -> String {
    let kind = name.rsplit_once('.').map(|(_, kind)| kind.to_ascii_lowercase());
    match kind.as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "bmp") => "사진".into(),
        Some("mp4" | "mov" | "avi" | "wmv" | "mkv") => "동영상".into(),
        _ => format!("파일: {name}"),
    }
}

/// How often a room copied by KakaoTalk holds each of these messages, whoever wrote it: the name of
/// the account is not always known, or only as OCR read it. A long one counts by its beginning when
/// KakaoTalk copied no more.
pub fn count(rows: &[Record], sent: &[String]) -> Vec<usize> {
    let plain = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let same = |copied: &str, sent: &str| {
        let whole = plain(sent);
        plain(copied) == whole
            || may_be_cut(copied)
                && whole.starts_with(plain(copied).trim_end_matches('.'))
    };
    sent.iter()
        .map(|sent| {
            let sent = shown(sent);
            rows.iter()
                .filter(|(row, _)| {
                    matches!(row, Row::Message { texts, .. }
                        if texts.iter().any(|text| same(text, &sent)))
                })
                .count()
        })
        .collect()
}

/// KakaoTalk copies some long messages only up to about 500 characters and "...".
pub fn may_be_cut(text: &str) -> bool {
    text.trim_end().ends_with("...") && text.chars().count() >= 480
}

/// About how high a row is on the screen, in pixels at 100 %: a copy does not tell.
fn height(row: &Row, width: f64) -> f64 {
    let Row::Message { texts, .. } = row else { return 40.0 };
    let line = (width / 16.0).max(10.0);
    #[allow(clippy::cast_precision_loss)] // A message is short.
    let lines = |text: &String| (text.chars().count() as f64 / line).ceil().max(1.0);
    texts
        .iter()
        .map(|text| if text == "[사진]" { 150.0 } else { 29.0 + 17.0 * lines(text) })
        .sum()
}

/// Take the rows from the newest upward until the asked part is complete, and say why it ended
/// there. Nothing when older rows are needed. `at_start`: nothing older exists.
pub fn fill(
    scan: &mut Scan,
    rows: Vec<Record>,
    width: f64,
    today: Day,
    at_start: bool,
) -> Option<&'static str> {
    scan.rows.clear();
    scan.day = None;
    let mut top = 0.0;
    for (index, (row, day)) in rows.into_iter().enumerate().rev() {
        if scan.done() {
            return Some("");
        }
        if scan.full() {
            return Some("screen_limit");
        }
        let bottom = top;
        top += height(&row, width);
        scan.rows.push(PlacedRow { row, index, top, bottom });
        let Some(day) = day.filter(|_| scan.needs_day()) else { continue };
        scan.day = Some((scan.rows.len() - 1, day == today));
        // The first copied line is the date of the loaded part, whether or not that day
        // starts there: it tells the day of the messages below, not that they are all.
        if index == 0 && !at_start {
            if scan.done() && !(day == today && scan.reason() == Some("today_start")) {
                return Some("");
            }
            scan.day = None;
            scan.rows.pop();
            return None;
        }
    }
    if scan.done() {
        Some("")
    } else {
        at_start.then_some("history_start")
    }
}

#[cfg(windows)]
pub use live::{PROVIDER, read, times_shown};

#[cfg(windows)]
mod live {
    use super::{count, fill, may_be_cut, parse};
    use crate::{
        Window,
        history::{Sample, Scan},
        native::{self, RoomCopy},
    };
    use anyhow::Result;
    use std::{collections::BTreeMap, path::Path, time::Duration, time::Instant};

    pub const PROVIDER: &str = "kakaotalk-copy";
    const CUT_NOTE: &str = "a long message ends in \"...\": KakaoTalk may have copied only its beginning";
    const UNKNOWN: &str = "KakaoTalk copied the conversation in an unknown form; read one screen by OCR";

    /// `count` over the messages KakaoTalk has loaded in the room now; nothing when it cannot be
    /// copied.
    pub fn times_shown(window: &Window, sent: &[String]) -> Option<Vec<usize>> {
        // KakaoTalk copies nothing for the thread that has just sent it keys (5 of 5 times,
        // measured 2026-12-24), and answers a fresh one at once.
        let look = || RoomCopy::new(window).ok()?.text().ok()?.ok();
        let text = std::thread::scope(|scope| scope.spawn(look).join().ok().flatten())?;
        Some(count(&parse(&text, None)?, sent))
    }

    /// Read a room from KakaoTalk's own copy of it. The inner error is the reason to use OCR.
    /// `opened`: this run opened the room, and it may stand at its first unread message.
    #[expect(clippy::too_many_arguments, reason = "the read context of one command")]
    pub fn read(
        window: &Window,
        own: Option<&str>,
        dir: &Path,
        scope: &str,
        chat: &str,
        since: Option<u16>,
        incremental: bool,
        opened: bool,
        timings: &mut BTreeMap<&'static str, u128>,
    ) -> Result<std::result::Result<Sample, &'static str>> {
        let started = Instant::now();
        let mut room = match RoomCopy::new(window) {
            Ok(room) => room,
            Err(reason) => return Ok(Err(reason)),
        };
        let (width, view) = room.size();
        let (file, mut scan) = Scan::open(dir, scope, chat, since, incremental, view)?;
        let today = native::today();
        let mut text = match room.text()? {
            Ok(text) => text,
            Err(reason) => return Ok(Err(reason)),
        };
        if opened {
            for _ in 0..20 {
                room.scroll(false);
                std::thread::sleep(Duration::from_millis(120));
                let last = std::mem::take(&mut text);
                text = match room.text()? {
                    Ok(text) => text,
                    Err(reason) => return Ok(Err(reason)),
                };
                if text == last {
                    break;
                }
            }
        }
        let mut at_start = false;
        let stop = loop {
            let Some(rows) = parse(&text, own) else {
                return Ok(Err(UNKNOWN));
            };
            let count = rows.len();
            if let Some(stop) = fill(&mut scan, rows, width, today, at_start) {
                break stop;
            }
            // KakaoTalk loads 30 older messages about 60 ms after the top is reached.
            room.scroll(true);
            at_start = true;
            for wait in [80, 80, 160, 320, 640] {
                std::thread::sleep(Duration::from_millis(wait));
                text = match room.text()? {
                    Ok(text) => text,
                    Err(reason) => return Ok(Err(reason)),
                };
                if parse(&text, own).is_some_and(|rows| rows.len() > count) {
                    at_start = false;
                    break;
                }
            }
        };
        let waited = room.waited.as_millis();
        if waited > 0 {
            timings.insert("typing_wait", waited);
        }
        drop(room);
        timings.insert("history", started.elapsed().as_millis());
        Ok(scan.finish(file, stop, None)?.map_or(Err(UNKNOWN), |mut sample| {
            if sample.rows.iter().any(|row| may_be_cut(&row.text)) {
                sample.note = Some(CUT_NOTE);
            }
            Ok(sample)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(copied: &str) -> Vec<(String, String, String)> {
        parse(copied, Some("나 자신"))
            .unwrap()
            .into_iter()
            .filter_map(|(row, _)| match row {
                Row::Message { from, time, mut texts } => Some((
                    match from {
                        Sender::Name(name) => name,
                        other => format!("{other:?}"),
                    },
                    time.unwrap(),
                    texts.remove(0),
                )),
                _ => None,
            })
            .collect()
    }
    fn expect(copied: &str, wanted: &[(&str, &str, &str)]) {
        let wanted: Vec<_> =
            wanted.iter().map(|(a, b, c)| ((*a).into(), (*b).into(), (*c).into())).collect();
        assert_eq!(rows(copied), wanted);
    }

    // The form KakaoTalk 26.11.0.5380 copied on 2026-12-24.
    #[test]
    fn records_names_and_line_breaks() {
        expect(
            "2026년 12월 24일 목요일\r\n[민수 / 클코] [오전 9:05] 첫 줄 \n\n둘째  줄\r\n[나 자신] [오후 12:10] 네\r\n",
            &[("민수 / 클코", "오전 9:05", "첫 줄 둘째  줄"), ("Me", "오후 12:10", "네")],
        );
        // Brackets in a name and in a text, and a CRLF inside a text.
        expect(
            "[[팀] 영희] [오전 9:05] [공지] [오전 10:00] 회의\r\n둘째 줄\r\n\r\n넷째 줄\r\n[민수] [오전 9:06] \r\n",
            &[
                ("[팀] 영희", "오전 9:05", "[공지] [오전 10:00] 회의 둘째 줄 넷째 줄"),
                ("민수", "오전 9:06", "[알 수 없는 메시지]"),
            ],
        );
    }

    #[test]
    fn a_sent_message_is_found_whole_in_one_row() {
        let copied = "[나 자신] [오후 6:01] 첫 줄\n둘째 줄\r\n[민수] [오후 6:01] 네\r\n[나 자신] [오후 6:02] 파일: 표 1.pdf\r\n";
        let rows = parse(copied, Some("나 자신")).unwrap();
        let sent = ["첫 줄\n둘째 줄", "네", "파일: 표 1.pdf", "첫 줄"].map(String::from);
        assert_eq!(count(&rows, &sent), [1, 1, 1, 0]);
        assert_eq!(file_message("표 1.pdf"), sent[2]);
        assert_eq!(file_message("그림.PNG"), "사진");
        let long = "가나다라 ".repeat(200);
        let cut: String = long.chars().take(500).collect();
        let rows = parse(&format!("[나 자신] [오후 6:03] {cut}...\r\n"), Some("나 자신")).unwrap();
        assert_eq!(count(&rows, &[long]), [1]);
    }

    #[test]
    fn notices_are_not_messages() {
        expect(
            "[민수] [오전 9:05] 안녕\r\n영희님이 들어왔습니다.\r\n메시지가 삭제되었습니다.\r\n민수님이 영희님을 초대했습니다.\r\n[민수] [오전 9:06] 영희님이 나갔습니다.\r\n",
            &[("민수", "오전 9:05", "안녕"), ("민수", "오전 9:06", "영희님이 나갔습니다.")],
        );
    }

    #[test]
    fn pictures_and_files_as_on_a_mac() {
        for (copied, wanted) in [
            ("사진", "[사진]"),
            ("이모티콘", "[이모티콘]"),
            ("동영상", "[동영상]"),
            ("파일: 표 (1).pdf", "[파일] 표 (1).pdf"),
            ("사진 보내줘", "사진 보내줘"),
        ] {
            expect(&format!("[a] [오전 9:05] {copied}\r\n"), &[("a", "오전 9:05", wanted)]);
        }
        assert!(may_be_cut(&format!("{}...", "가".repeat(500))));
        assert!(!may_be_cut("음...") && !may_be_cut(&"가".repeat(600)));
    }

    #[test]
    fn another_form_is_left_to_ocr() {
        assert!(parse("", None).is_none());
        assert!(parse("2026년 12월 24일 목요일\r\n", None).is_none());
        assert!(parse("Thursday, December 24, 2026\r\n[Min] [9:05 AM] hi\r\n", None).is_none());
    }

    const TODAY: Day = (2026, 12, 24);
    fn copied(numbers: std::ops::Range<usize>) -> String {
        let row = |n: usize| format!("[s{}] [오전 {}:{:02}] m{n}\r\n", n % 3, 9 + n / 60, n % 60);
        numbers.map(row).collect()
    }
    fn part(scan: &mut Scan, text: &str, at_start: bool) -> Option<&'static str> {
        fill(scan, parse(text, None).unwrap(), 700.0, TODAY, at_start)
    }

    #[test]
    fn a_boundary_inside_the_loaded_rows_needs_no_scrolling() {
        let date = "2026년 12월 24일 목요일\r\n";
        // The day is known from the first line, though it does not start there.
        let mut since = Scan::test(Some(9 * 60 + 50), false, 400.0);
        assert_eq!(part(&mut since, &format!("{date}{}", copied(30..60)), false), Some(""));
        assert_eq!(since.reason(), Some("since"));
        // Everything loaded is later than the asked time: older rows are needed.
        assert_eq!(part(&mut since, &format!("{date}{}", copied(55..70)), false), None);
        assert_eq!(part(&mut since, &format!("{date}{}", copied(55..70)), true), Some(""));
        // A plain read of today goes up to midnight or the limit.
        let mut plain = Scan::test(None, false, 400.0);
        assert_eq!(part(&mut plain, &format!("{date}{}", copied(30..60)), false), None);
        let yesterday = format!("2026년 12월 23일 수요일\r\n{}{date}{}", copied(0..20), copied(20..40));
        assert_eq!(part(&mut plain, &yesterday, false), Some(""));
        assert_eq!(plain.reason(), Some("today_start"));
        assert_eq!(part(&mut plain, &copied(0..200), false), Some("screen_limit"));
        // The newest messages are of an earlier day: one screen of them is all.
        let quiet = format!("2026년 12월 5일 토요일\r\n{}", copied(0..20));
        assert_eq!(part(&mut plain, &quiet, false), Some(""));
    }
}

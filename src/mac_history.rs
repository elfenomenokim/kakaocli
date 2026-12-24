use crate::{
    Settings, Window,
    history::{Day, Row, Sample, Scan, divider},
    native::{self, RoomRows},
    ocr,
};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeMap, path::Path, process::Command, time::Instant};

pub const PROVIDER: &str = "kakaotalk-accessibility";
/// Note of a read that had to fall back to the one visible screen.
pub const SCREEN_NOTE: &str = "KakaoTalk gave no message text; read one screen by OCR";

fn today() -> Result<Day> {
    let result = Command::new("/bin/date").arg("+%Y-%m-%d").output()?;
    ensure!(result.status.success(), "could not read the local date");
    divider(std::str::from_utf8(&result.stdout)?).context("could not parse the local date")
}
/// The date of a divider, recognized from its own strip of the window: KakaoTalk tells no text
/// for it. `Ok(None)` when the strip holds no date, `Err` with the reason when it cannot be read.
fn divider_day(
    rows: &mut RoomRows,
    index: usize,
    window: &Window,
    settings: &Settings,
) -> std::result::Result<Option<Day>, &'static str> {
    for _ in 0..3 {
        rows.show(index).map_err(|_| "scroll_unavailable")?;
        let place = rows.place(index);
        let frame = native::capture_history(window).map_err(|_| "capture_unavailable")?;
        let Some(place) = place.filter(|_| place == rows.place(index)) else {
            continue; // The conversation moved meanwhile.
        };
        let strip = ocr::strip(&frame, window, place.origin.y, place.size.height);
        let lines =
            ocr::native_lines(&strip, settings.native_ocr_timeout_ms).ok_or(ocr::NATIVE_TIMEOUT)?;
        return Ok(lines.iter().find_map(|line| divider(&line.text)));
    }
    Err("scroll_unavailable")
}
/// Read a room from the text of its rows. Nothing when KakaoTalk exposes no message there.
#[expect(clippy::too_many_arguments, reason = "the read context of one command")]
pub fn read(
    window: &Window,
    settings: &Settings,
    dir: &Path,
    scope: &str,
    chat: &str,
    since: Option<u16>,
    incremental: bool,
    timings: &mut BTreeMap<&'static str, u128>,
) -> Result<Option<Sample>> {
    let started = Instant::now();
    let Some(mut rows) = RoomRows::new(window) else {
        return Ok(None);
    };
    let Some(view) = rows.view_height().filter(|height| *height > 0.0) else {
        return Ok(None);
    };
    let (file, mut scan) = Scan::open(dir, scope, chat, since, incremental, view)?;
    let scrolls = rows.begin();
    let mut note = None;
    let stop = loop {
        if scan.done() {
            break "";
        }
        if scan.full() {
            break "screen_limit";
        }
        let Some(row) = rows.next() else {
            if rows.at_start() {
                break "history_start";
            }
            match rows.load_older() {
                Ok(true) if scrolls => continue,
                Ok(false) => break "unjoined_screen",
                _ => break "scroll_unavailable",
            }
        };
        let index = row.index;
        let divider = row.row == Row::Divider && scan.needs_day();
        scan.rows.push(row);
        if divider {
            let started = Instant::now();
            let day = divider_day(&mut rows, index, window, settings);
            timings.insert("divider", started.elapsed().as_millis());
            match day {
                Ok(Some(day)) => scan.day = Some((scan.rows.len() - 1, day == today()?)),
                Ok(None) => {}
                Err(reason) => {
                    note = Some(reason);
                    break reason;
                }
            }
        }
    };
    rows.finish()?;
    timings.insert("history", started.elapsed().as_millis());

    scan.finish(file, stop, note)
}

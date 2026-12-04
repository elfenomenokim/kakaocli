use crate::{Message, normal, ocr};
use anyhow::{Context, Result, bail, ensure};
use quick_xml::{Reader, events::Event};
use std::{
    collections::BTreeMap,
    io::Read,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const PACKAGE: &str = "com.kakao.talk";
fn adb(args: &[&str]) -> Result<String> {
    let mut child = Command::new("adb")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("adb could not start")?;
    let pipe = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(8 * 1024 * 1024)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(22);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("adb timed out");
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    ensure!(status.success(), "adb command failed");
    Ok(String::from_utf8(reader.join().map_err(|_| {
        anyhow::anyhow!("adb output reader failed")
    })??)?)
}
fn adb_bytes(args: &[&str]) -> Result<Vec<u8>> {
    let mut child = Command::new("adb")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("adb could not start")?;
    let pipe = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(64 * 1024 * 1024)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(22);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("adb timed out");
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    ensure!(status.success(), "adb command failed");
    Ok(reader.join().map_err(|_| anyhow::anyhow!("adb output reader failed"))??)
}

pub fn installed() -> bool {
    adb(&["version"]).is_ok()
}
pub struct Device(String);
impl Device {
    pub fn open(serial: Option<&str>) -> Result<Self> {
        let env = std::env::var("ANDROID_SERIAL").ok();
        let want = serial.or(env.as_deref());
        let listed = adb(&["devices"])?;
        let mut devices = listed.lines().filter_map(|line| {
            let (id, status) = line.split_once('\t')?;
            if status.trim() == "device" && want.is_none_or(|s| s == id) {
                Some(id)
            } else {
                None
            }
        });
        let id = devices
            .next()
            .context("no matching authorized adb device; see the Android guide")?;
        ensure!(
            devices.next().is_none(),
            "multiple adb devices; pass --serial"
        );
        Ok(Self(id.into()))
    }
    pub fn serial(&self) -> &str {
        &self.0
    }
    fn exec(&self, args: &[&str]) -> Result<String> {
        let mut full = vec!["-s", self.serial(), "exec-out"];
        full.extend_from_slice(args);
        adb(&full)
    }
    pub fn version(&self) -> Option<String> {
        let r = self.exec(&["dumpsys", "package", PACKAGE]).ok()?;
        r.lines()
            .find_map(|l| l.trim().strip_prefix("versionName="))
            .map(str::to_string)
    }
    pub fn status(&self) -> Result<serde_json::Value> {
        let proc = self.exec(&["pidof", PACKAGE])?;
        Ok(serde_json::json!({"running":!proc.trim().is_empty(),"screen_locked":null}))
    }
    fn nodes(&self) -> Result<Vec<Node>> {
        self.parse_nodes(true)
    }
    /// The system share sheet belongs to other packages; the picker does not.
    fn all_nodes(&self) -> Result<Vec<Node>> {
        self.parse_nodes(false)
    }
    fn parse_nodes(&self, app_only: bool) -> Result<Vec<Node>> {
        // Measured on an Android tablet: /proc/self/fd/1 streaming 3.6 s, dump-to-file plus cat
        // 3.5 s, /dev/tty writes to the device's own terminal and returns no XML.
        let raw = self.exec(&["uiautomator", "dump", "/proc/self/fd/1"])?;
        let start = raw
            .find("<hierarchy")
            .context("Android did not stream its UI; unlock it and open KakaoTalk")?;
        let end = raw
            .find("</hierarchy>")
            .context("truncated Android UI hierarchy")?
            + "</hierarchy>".len();
        ensure!(end > start, "invalid Android UI hierarchy");
        let mut reader = Reader::from_str(&raw[start..end]);
        let mut out = Vec::new();
        loop {
            match reader
                .read_event()
                .map_err(|_| anyhow::anyhow!("invalid Android UI hierarchy"))?
            {
                Event::Empty(tag) | Event::Start(tag) if tag.name().as_ref() == b"node" => {
                    let mut n = Node::default();
                    let mut package = false;
                    let mut desc = String::new();
                    for attr in tag.attributes().flatten() {
                        let val = attr
                            .decode_and_unescape_value(reader.decoder())
                            .map_err(|_| anyhow::anyhow!("invalid UI attribute"))?;
                        match attr.key.as_ref() {
                            b"package" => package = val == PACKAGE,
                            b"text" => n.text = val.trim().into(),
                            b"content-desc" => desc = val.trim().into(),
                            b"bounds" => n.rect = bounds(&val).unwrap_or_default(),
                            b"class" => n.edit = val.ends_with("EditText"),
                            b"selected" => n.selected = val == "true",
                            b"resource-id" => {
                                n.id = val.rsplit('/').next().unwrap_or_default().into()
                            }
                            _ => (),
                        }
                    }
                    if n.text.is_empty() {
                        n.text = desc;
                        n.desc_only = true;
                    }
                    if (package || !app_only) && n.rect[2] > n.rect[0] && n.rect[3] > n.rect[1] {
                        out.push(n);
                    }
                }
                Event::Eof => break,
                _ => (),
            }
        }
        ensure!(
            !out.is_empty(),
            "open KakaoTalk on an unlocked Android device"
        );
        Ok(out)
    }
    pub fn chats(&self) -> Result<Vec<String>> {
        self.prepare()?;
        // Read the Chats tab, not whichever tab the app was left on.
        let nodes = self.tab_nodes(false)?;
        let rooms: Vec<String> = nodes
            .iter()
            .filter(|n| {
                !n.text.is_empty()
                    && (n.id.contains("chatroom_name")
                        || n.id.contains("chat_room_name")
                        || n.id.contains("chatroom_title")
                        || n.id == "chat_name"
                        // Tablets name the row title node simply "name".
                        || n.id == "name")
            })
            .map(|n| n.text.clone())
            .collect();
        if !rooms.is_empty() {
            return Ok(rooms);
        }
        // Tablet and split layouts expose room titles without known resource ids:
        // take the left text column below the filter chips, minus times and chrome.
        let width = nodes.iter().map(|n| n.rect[2]).max().unwrap_or(1);
        let height = nodes.iter().map(|n| n.rect[3]).max().unwrap_or(1);
        let (left, top) = list_bounds(&nodes, width, height);
        let mut fallback: Vec<String> = Vec::new();
        let mut candidates: Vec<&Node> = Vec::new();
        for n in &nodes {
            if n.edit || n.desc_only || n.text.is_empty() || ocr::is_time(&n.text) {
                continue;
            }
            if n.rect[0] < left || n.rect[0] > width * 38 / 100 || n.rect[1] < top {
                continue;
            }
            if matches!(n.text.as_str(), "채팅" | "전체" | "안읽음" | "통화" | "Chats")
                || n.text.chars().all(|c| c.is_ascii_digit())
                || (n.text.ends_with('일') && n.text.contains('월'))
            {
                continue;
            }
            candidates.push(n);
        }
        // A row's preview line sits ~35 px under its title; keep one title per row band.
        candidates.sort_by_key(|n| n.rect[1]);
        let mut last_y: Option<i32> = None;
        for n in candidates {
            if last_y.is_some_and(|y| n.rect[1] - y < 60) {
                continue;
            }
            if !fallback.contains(&n.text) {
                fallback.push(n.text.clone());
            }
            last_y = Some(n.rect[1]);
        }
        let header = nodes
            .iter()
            .any(|n| matches!(n.text.as_str(), "채팅" | "Chats"));
        ensure!(
            // One stray text column is not a room list; the header or several rows are.
            header || fallback.len() >= 2,
            "open the Chats tab on Android"
        );
        ensure!(
            !fallback.is_empty(),
            "no visible chat rows recognized on this Android layout"
        );
        Ok(fallback)
    }
    pub fn read(&self, chat: &str) -> Result<Vec<Message>> {
        // Reading may start from the home screen or a sleeping phone.
        self.prepare()?;
        let mut nodes = self.nodes()?;
        let mut height = nodes.iter().map(|n| n.rect[3]).max().unwrap_or(1);
        let mut width = nodes.iter().map(|n| n.rect[2]).max().unwrap_or(1);
        if !room_header_open(&nodes, chat, height) {
            self.open_by_title(chat)?;
            nodes = self.nodes()?;
            height = nodes.iter().map(|n| n.rect[3]).max().unwrap_or(1);
            width = nodes.iter().map(|n| n.rect[2]).max().unwrap_or(1);
        }
        ensure!(
            self.room_open_verified(chat, &nodes, height),
            "open the exact chat on Android before reading"
        );
        // Business and channel rooms have no input box; then the screen bottom bounds
        // the conversation instead.
        let lower = nodes
            .iter()
            .filter(|n| n.edit)
            .map(|n| n.rect[1])
            .max()
            .unwrap_or(height - 1);
        // A split view keeps the chat list in the left pane; only the room's pane counts.
        let room_pane = nodes
            .iter()
            .filter(|n| n.rect[1] < height / 5 && normal(&n.text) == chat)
            .map(|n| n.rect[0])
            .max();
        // A room open in the right pane means bubbles live past the half-width line,
        // even when its header node is missing from the dump.
        let right_pane_bubbles = nodes.iter().any(|n| {
            !n.edit && !n.text.is_empty() && n.rect[0] >= width * 7 / 10 && n.rect[1] >= height / 8
        });
        let pane_left = match room_pane {
            Some(x) if x >= width / 2 => Some(width / 2),
            _ if right_pane_bubbles => Some(width / 2),
            _ => None,
        };
        nodes.sort_by_key(|n| (n.rect[1], n.rect[0]));
        let mut times: Vec<(i32, String)> = Vec::new();
        let mut rows: Vec<(i32, Message)> = Vec::new();
        for n in nodes.into_iter().filter(|n| {
            !n.edit
                && !n.text.is_empty()
                && n.rect[1] >= height / 12
                && n.rect[3] <= lower
                && pane_left.is_none_or(|left| n.rect[0] >= left)
        }) {
            if ocr::is_time(&n.text) {
                if pane_left.is_none() {
                    times.push((n.rect[1], n.text));
                }
            } else if n.id.contains("message")
                || n.id.contains("chatting")
                || n.id.contains("bubble")
            {
                let (sender, text) = if let Some((s, t)) = n
                    .text
                    .split_once(": ")
                    .filter(|(s, _)| s.chars().count() <= 24)
                {
                    (Some(s.into()), t.into())
                } else {
                    let side = if n.rect[2] >= width * 8 / 10 {
                        Some("me".into())
                    } else if n.rect[0] <= width / 3 {
                        Some("other".into())
                    } else {
                        None
                    };
                    (side, n.text)
                };
                rows.push((
                    n.rect[1],
                    Message {
                        sender,
                        time: None,
                        text,
                    },
                ));
            }
        }
        ensure!(
            !rows.is_empty(),
            "no visible message nodes recognized on Android"
        );
        // A time label sits beside its bubble, so pair by distance, not by parse order.
        for (y, row) in &mut rows {
            row.time = times
                .iter()
                .map(|(ty, t)| ((ty - *y).abs(), t.clone()))
                .filter(|(d, _)| *d <= 70)
                .min_by_key(|(d, _)| *d)
                .map(|(_, t)| t);
        }
        if let Ok(lines) = self.screen()
            && (pane_left.is_some() || rows.iter().any(|(_, r)| r.time.is_none()))
        {
            // The dump may leave the stamp out of its node set; the pixels still show it.
            let stamps: Vec<(i32, String)> = lines
                .iter()
                .filter(|l| ocr::is_time(&l.text))
                .filter(|l| pane_left.is_none() || (l.rect[0] + l.rect[2] / 2.0) >= 0.5)
                .map(|l| {
                    let y = ((l.rect[1] + l.rect[3] / 2.0) * height as f32) as i32;
                    (y, l.text.clone())
                })
                .collect();
            for (y, row) in rows.iter_mut().filter(|(_, r)| r.time.is_none()) {
                row.time = stamps
                    .iter()
                    .map(|(ty, t)| ((ty - *y).abs(), t.clone()))
                    .filter(|(d, _)| *d <= 70)
                    .min_by_key(|(d, _)| *d)
                    .map(|(_, t)| t);
            }
        }
        Ok(rows.into_iter().map(|(_, row)| row).collect())
    }

    /// Text lines with normalized boxes from a phone screenshot plus the crate's OCR.
    fn screen(&self) -> Result<Vec<ocr::Line>> {
        let png = adb_bytes(&["-s", self.serial(), "exec-out", "screencap", "-p"])?;
        ocr::png_lines(&png, 12_000)
    }
    fn tap_line(&self, lines: &[ocr::Line], want: impl Fn(&str) -> bool) -> Result<bool> {
        let Some(line) = lines.iter().find(|l| want(&l.text)) else {
            return Ok(false);
        };
        let (w, h) = self.size();
        let x = ((line.rect[0] + line.rect[2] / 2.0) * w as f32) as i32;
        let y = ((line.rect[1] + line.rect[3] / 2.0) * h as f32) as i32;
        self.tap(x, y)?;
        Ok(true)
    }
    /// Wake the phone and clear a non-secure keyguard; a secure one stops the caller.
    fn wake(&self) -> Result<()> {
        let power = self.shell("dumpsys power | grep -m1 mWakefulness=").unwrap_or_default();
        if power.contains("Asleep") || power.contains("Dozing") {
            self.shell("input keyevent KEYCODE_WAKEUP")?;
            std::thread::sleep(Duration::from_millis(600));
        }
        let guard = self.shell("dumpsys window | grep -m1 isKeyguardShowing").unwrap_or_default();
        if guard.to_lowercase().contains("true") {
            let policy = self.shell("dumpsys window policy | grep -m1 secure=").unwrap_or_default();
            ensure!(
                !policy.to_lowercase().contains("secure=true"),
                "the phone is locked; unlock it before sending"
            );
            let (w, h) = self.size();
            self.shell(&format!("input swipe {} {} {} {}", w / 2, h * 4 / 5, w / 2, h / 5))?;
            std::thread::sleep(Duration::from_millis(500));
            let still = self.shell("dumpsys window | grep -m1 isKeyguardShowing").unwrap_or_default();
            ensure!(
                !still.to_lowercase().contains("true"),
                "the phone is locked; unlock it before sending"
            );
        }
        Ok(())
    }
    fn focus(&self) -> String {
        self.shell("dumpsys window | grep -m1 mCurrentFocus")
            .unwrap_or_default()
    }
    /// Wait for the screen to settle instead of sleeping a fixed 2 s.
    fn wait_for(&self, budget_ms: u64, ready: impl Fn(&str) -> bool) {
        let start = Instant::now();
        while start.elapsed().as_millis() < budget_ms as u128 {
            if ready(&self.focus()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    }
    fn tap(&self, x: i32, y: i32) -> Result<()> {
        let xs = x.to_string();
        let ys = y.to_string();
        adb(&["-s", self.serial(), "shell", "input", "tap", &xs, &ys])?;
        Ok(())
    }
    fn shell(&self, command: &str) -> Result<String> {
        adb(&["-s", self.serial(), "shell", command])
    }
    /// Open one room from the list; a tablet split view needs the row's avatar area.
    fn open_room(&self, chat: &str) -> Result<()> {
        let nodes = self.nodes()?;
        let row = nodes
            .iter()
            .find(|n| !n.edit && normal(&n.text) == chat)
            .context("the chat list has no room with that exact title")?;
        self.tap(mid_x(row), mid_y(row))?;
        std::thread::sleep(Duration::from_millis(1400));
        if !self.nodes()?.iter().any(|n| n.edit) {
            self.tap((row.rect[0] - 60).max(0), mid_y(row))?;
            std::thread::sleep(Duration::from_millis(1400));
        }
        ensure!(
            self.nodes()?.iter().any(|n| n.edit),
            "the room did not open"
        );
        Ok(())
    }
    /// Send one line into a room through KakaoTalk's own share activity.
    ///
    /// RecentExcludeIntentFilterActivity is Kakao's room picker; starting it with an
    /// explicit component skips the system share sheet, whose room shortcuts send at once
    /// to a bound room. The picker is multi-select: tap the room, then its 보내기 button.
    pub fn send(&self, chat: &str, text: &str) -> Result<SendReport> {
        let start = Instant::now();
        let mut timing = BTreeMap::new();
        self.prepare()?;
        let picker = self.open_picker(text)?;
        timing.insert("picker", start.elapsed().as_millis());
        let (w, h) = self.size();
        // The room row is the title line; the line beneath it is that room's preview.
        let row = picker
            .iter()
            .find(|n| !n.edit && room_title_matches(&normal(&n.text), chat))
            .context("the share picker has no room with that exact title")?;
        let x = (row.rect[0] + row.rect[2]) / 2;
        let y = (row.rect[1] + row.rect[3]) / 2;
        self.tap(x, y)?;
        std::thread::sleep(Duration::from_millis(400));
        // The selected room opens a submit panel; its 보내기 button is structural.
        // A coordinate is only the fallback: `wm size` is portrait on a landscape
        // tablet, so a bottom-centre guess can land off-screen.
        let after = self.nodes()?;
        let submit = after
            .iter()
            .find(|n| n.id == "submit_button" || n.text.ends_with("보내기"));
        let (sx, sy) = submit.map_or_else(
            || {
                let width = after.iter().map(|n| n.rect[2]).max().unwrap_or(w);
                let height = after.iter().map(|n| n.rect[3]).max().unwrap_or(h);
                (width / 2, height - 63)
            },
            |n| (mid_x(n), mid_y(n)),
        );
        self.tap(sx, sy)?;
        std::thread::sleep(Duration::from_millis(1200));
        timing.insert("send", start.elapsed().as_millis());
        let appeared = self.appeared(chat, text).unwrap_or(false);
        timing.insert("verify", start.elapsed().as_millis());
        Ok(SendReport {
            text: text.into(),
            route: "kakao-picker".into(),
            appeared,
            timing_ms: timing,
        })
    }
    /// My own chat goes through the same picker row, so there is one route only.
    pub fn send_self(&self, chat: &str, text: &str) -> Result<SendReport> {
        self.send(chat, text)
    }
    /// Wake the phone and bring KakaoTalk up; every verb starts here.
    fn prepare(&self) -> Result<()> {
        self.wake()?;
        if !self.focus().contains(PACKAGE) {
            self.shell("monkey -p com.kakao.talk -c android.intent.category.LAUNCHER 1")?;
            std::thread::sleep(Duration::from_millis(2500));
        }
        Ok(())
    }
    /// The header check the dump cannot always make: pixels confirm the room title.
    fn room_open_verified(&self, chat: &str, nodes: &[Node], height: i32) -> bool {
        if room_header_open(nodes, chat, height) {
            return true;
        }
        let Ok(lines) = self.screen() else {
            return false;
        };
        // Split view keeps the chat list on the left, so the room header sits right of
        // the half line; a phone's single panel uses the full width.
        let width = nodes.iter().map(|n| n.rect[2]).max().unwrap_or(1);
        let split = nodes
            .iter()
            .any(|n| !n.edit && n.rect[0] >= width / 2 && n.rect[1] >= height / 10)
            && nodes
                .iter()
                .any(|n| !n.edit && n.rect[0] < width * 4 / 10 && n.rect[1] >= height / 10);
        lines.iter().any(|l| {
            let top_band = l.rect[1] < 0.14;
            let right_pane = !split || l.rect[0] >= 0.4;
            top_band && right_pane && room_title_matches(&normal(&l.text), chat)
        })
    }
    /// Bring one room to the front from the chat list, matching the picker's title rules.
    fn open_by_title(&self, chat: &str) -> Result<()> {
        let mut list = self.tab_nodes(false)?;
        let (width, height) = (
            list.iter().map(|n| n.rect[2]).max().unwrap_or(1),
            list.iter().map(|n| n.rect[3]).max().unwrap_or(1),
        );
        let mut found = row_rows(&list, width, height, &[], false)
            .iter()
            .map(|(_, name)| name.clone())
            .find(|name| room_title_matches(&normal(name), chat));
        // Rooms below the first screen need scrolling; stop when the list stops moving.
        let mut last_top: Option<String> = None;
        for _ in 0..6 {
            if found.is_some() {
                break;
            }
            let top = row_rows(&list, width, height, &[], false)
                .first()
                .map(|(_, name)| name.clone());
            if top.is_some() && top == last_top {
                break;
            }
            last_top = top;
            self.shell(&format!(
                "input swipe {} {} {} {}",
                width / 2,
                height * 78 / 100,
                width / 2,
                height * 30 / 100
            ))?;
            std::thread::sleep(Duration::from_millis(700));
            list = self.nodes()?;
            found = row_rows(&list, width, height, &[], false)
                .iter()
                .map(|(_, name)| name.clone())
                .find(|name| room_title_matches(&normal(name), chat));
        }
        let Some(title) = found else {
            return Ok(());
        };
        let Some(row) = list.iter().find(|n| !n.edit && normal(&n.text) == *title) else {
            return Ok(());
        };
        self.tap((row.rect[0] + row.rect[2]) / 2, (row.rect[1] + row.rect[3]) / 2)?;
        std::thread::sleep(Duration::from_millis(1500));
        let mut nodes = self.nodes()?;
        if !room_header_open(&nodes, chat, height) {
            // The tablet split view opens a room from the row's avatar area.
            self.tap((row.rect[0] - 60).max(0), (row.rect[1] + row.rect[3]) / 2)?;
            std::thread::sleep(Duration::from_millis(1500));
            nodes = self.nodes()?;
        }
        ensure!(
            self.room_open_verified(chat, &nodes, height),
            "the room did not open; its header is not on screen"
        );
        Ok(())
    }
    /// Open Kakao's picker with this payload and return its nodes.
    ///
    /// CLEAR_TASK gives a fresh instance each time: a picker left open by an earlier
    /// attempt keeps that attempt's text, and tapping it would send the wrong message.
    fn open_picker(&self, text: &str) -> Result<Vec<Node>> {
        let escaped = text.replace('\'', r"'\''");
        self.shell(&format!(
            "am start -a android.intent.action.SEND -t text/plain -n {}/.activity.RecentExcludeIntentFilterActivity -f 0x10008000 --es android.intent.extra.TEXT '{}'",
            PACKAGE, escaped
        ))?;
        std::thread::sleep(Duration::from_millis(1300));
        let nodes = self.nodes()?;
        ensure!(picker_on_screen(&nodes), "Kakao's share picker did not open");
        Ok(nodes)
    }
    /// Full read-back when the screen check is not enough.
    fn messages_of(&self, chat: &str) -> Result<Vec<Message>> {
        match self.read(chat) {
            Ok(rows) => Ok(rows),
            Err(_) => {
                self.open_room(chat)?;
                self.read(chat)
            }
        }
    }
    /// A share send leaves the room or the chat list on screen; check both, then read.
    fn appeared(&self, chat: &str, text: &str) -> Result<bool> {
        if let Ok(lines) = self.screen()
            && lines.iter().any(|l| l.text.contains(text))
        {
            return Ok(true);
        }
        Ok(self
            .messages_of(chat)
            .map(|m| m.iter().any(|x| x.text.contains(text)))
            .unwrap_or(false))
    }
    /// Friend names visible on the Friends tab, in list order.
    pub fn friends(&self) -> Result<Vec<String>> {
        self.prepare()?;
        self.tab_names(true)
    }
    /// Chat-list room titles in last-activity order (the normal 채팅 tab).
    pub fn recent_chats(&self) -> Result<Vec<String>> {
        self.prepare()?;
        self.tab_names(false)
    }
    /// KakaoTalk 오픈채팅: the joined open-chat rooms, taken from the chat list rows
    /// that carry an open-chat marker.
    pub fn open_chats(&self) -> Result<Vec<String>> {
        self.prepare()?;
        let nodes = self.tab_nodes(false)?;
        let width = nodes.iter().map(|n| n.rect[2]).max().unwrap_or(1);
        let height = nodes.iter().map(|n| n.rect[3]).max().unwrap_or(1);
        // The marker is an icon: the dump only exposes it when it carries a description.
        let marks: Vec<i32> = nodes
            .iter()
            .filter(|n| {
                // Only the row's icon column or an explicit marker id counts; a message
                // preview that merely mentions 오픈 must not tag the room.
                let key = format!("{} {}", n.text, n.id).to_lowercase();
                // The rail tabs (x < width/12) describe themselves with 오픈채팅 too;
                // a room's badge sits in the row's icon column, right of the rail.
                let icon_column = n.rect[0] >= width / 12 && n.rect[0] <= width / 4;
                let marker_id = n.id.to_lowercase();
                (icon_column || marker_id.contains("open") || marker_id.contains("badge"))
                    && (key.contains("open") || key.contains("오픈"))
                    && !n.text.contains("탭")
                    && n.rect[1] >= height / 10
            })
            .map(|n| n.rect[1])
            .collect();
        if !marks.is_empty() {
            let skip = [
                "채팅", "전체", "안읽음", "통화", "오픈채팅", "Open Chat",
            ];
            let rows = row_rows(&nodes, width, height, &skip, false);
            return Ok(rows
                .into_iter()
                .filter(|(y, _)| marks.iter().any(|m| (m - y).abs() <= 60))
                .map(|(_, name)| name)
                .collect());
        }
        // Tablets keep joined Open Chats in the 지금 tab. Its rows carry a member
        // count beside the room title; the Chats tab shows only open-chat badges.
        let Some(tab) = nodes
            .iter()
            .find(|n| n.text.starts_with("지금 탭") && n.rect[0] <= width / 20)
        else {
            return Ok(Vec::new());
        };
        self.tap(mid_x(tab), mid_y(tab))?;
        std::thread::sleep(Duration::from_millis(700));
        let nodes = self.nodes()?;
        let mut rooms: Vec<String> = Vec::new();
        for name in nodes.iter().filter(|n| n.id == "name" && !n.text.is_empty()) {
            let open = nodes
                .iter()
                .any(|m| m.id == "members_count" && (m.rect[1] - name.rect[1]).abs() <= 60);
            if open && !rooms.contains(&name.text) {
                rooms.push(name.text.clone());
            }
        }
        Ok(rooms)
    }
    /// Names of rows in the left list column, in screen order.
    fn rows(&self, friends: bool) -> Result<Vec<String>> {
        let nodes = self.tab_nodes(friends)?;
        let width = nodes.iter().map(|n| n.rect[2]).max().unwrap_or(1);
        let height = nodes.iter().map(|n| n.rect[3]).max().unwrap_or(1);
        let skip = [
            "채팅", "전체", "안읽음", "통화", "친구", "소식", "추천친구", "채널",
            "가나다순", "친구추가순", "카카오톡에 친구 초대하기", "친구 관리", "나",
        ];
        Ok(row_rows(&nodes, width, height, &skip, false)
            .into_iter()
            .map(|(_, name)| name)
            .collect())
    }
    fn tab_names(&self, friends: bool) -> Result<Vec<String>> {
        self.rows(friends)
    }
    /// Bring the Friends or Chats tab to the front and return its node set.
    fn tab_nodes(&self, friends: bool) -> Result<Vec<Node>> {
        let mut nodes = self.nodes()?;
        let tab_label = if friends { "친구" } else { "채팅" };
        let is_tab = |nodes: &[Node], friends: bool| -> bool {
            // A tablet rail marks its selected tab directly.
            let rail = if friends { "친구 탭" } else { "채팅 탭" };
            if nodes.iter().any(|n| n.text.starts_with(rail) && n.selected) {
                return true;
            }
            if friends {
                let marker = ["추천친구", "채널", "친구추가순"];
                return marker.iter().all(|m| nodes.iter().any(|n| n.text == *m));
            }
            let width = nodes.iter().map(|n| n.rect[2]).max().unwrap_or(1);
            let height = nodes.iter().map(|n| n.rect[3]).max().unwrap_or(1);
            let (left, top) = list_bounds(nodes, width, height);
            let _ = left;
            let chips: Vec<&Node> = nodes
                .iter()
                .filter(|n| matches!(n.text.as_str(), "전체" | "안읽음"))
                .collect();
            let all = chips.len() >= 2;
            let same_row = chips.iter().any(|a| {
                chips
                    .iter()
                    .any(|b| a.text != b.text && (a.rect[1] - b.rect[1]).abs() <= 8)
            });
            let top_ok = chips.iter().any(|n| n.rect[1] < height / 3 + top);
            all && same_row && top_ok
        };
        if is_tab(&nodes, friends) {
            if !friends {
                nodes = self.select_all_chats(nodes)?;
            }
            return Ok(nodes);
        }
        // A tablet exposes the left rail as content-desc text ("친구 탭"/"채팅 탭"),
        // with the selected tab marked. Use it before any coordinate guess.
        let rail: Option<&Node> = nodes.iter().find(|n| {
            let is_rail = n.rect[0] <= nodes.iter().map(|x| x.rect[2]).max().unwrap_or(1) / 20;
            is_rail
                && (n.text.starts_with(&format!("{tab_label} 탭"))
                    || (n.text == tab_label && n.selected))
        });
        if let Some(tab) = rail {
            self.tap(mid_x(tab), mid_y(tab))?;
            std::thread::sleep(Duration::from_millis(700));
            nodes = self.nodes()?;
            ensure!(
                is_tab(&nodes, friends),
                "could not open the {tab_label} tab on Android"
            );
            if !friends {
                nodes = self.select_all_chats(nodes)?;
            }
            return Ok(nodes);
        }
        let (w, h) = self.size();
        let spots: [(i32, i32); 2] = if friends {
            // Phone bottom bar.
            [(w * 375 / 10000, h * 406 / 1000), (w * 10 / 100, h - 130)]
        } else {
            [(w * 375 / 10000, h * 458 / 1000), (w * 30 / 100, h - 130)]
        };
        let mut on_tab = is_tab(&nodes, friends);
        for (x, y) in spots {
            if on_tab {
                break;
            }
            self.tap(x, y)?;
            std::thread::sleep(Duration::from_millis(700));
            nodes = self.nodes()?;
            on_tab = is_tab(&nodes, friends);
        }
        ensure!(
            on_tab,
            "could not open the {} tab",
            if friends { "Friends" } else { "Chats" }
        );
        if !friends {
            nodes = self.select_all_chats(nodes)?;
        }
        Ok(nodes)
    }
    /// The Chats tab can open on a saved folder. A room list needs the 전체 chip;
    /// tap it only when another chip in the same chip row is the selected one.
    /// Folder names are user data, so the rule uses geometry and `selected`, not
    /// a literal name list.
    fn select_all_chats(&self, nodes: Vec<Node>) -> Result<Vec<Node>> {
        let Some(all) = nodes.iter().find(|n| n.text == "전체" && !n.selected) else {
            return Ok(nodes);
        };
        let band = all.rect[1];
        let other_selected = nodes.iter().any(|n| {
            n.selected
                && n.text != "전체"
                && (n.rect[1] - band).abs() <= 8
                && n.rect[0] >= all.rect[0]
        });
        if !other_selected {
            return Ok(nodes);
        }
        self.tap(mid_x(all), mid_y(all))?;
        std::thread::sleep(Duration::from_millis(700));
        self.nodes()
    }
    fn size(&self) -> (i32, i32) {
        let r = self.shell("wm size").unwrap_or_default();
        let mut w = 1080;
        let mut h = 1920;
        if let Some(part) = r.split("Physical size:").nth(1)
            && let Some((a, b)) = part.trim().split_once('x')
        {
            w = a.trim().parse().unwrap_or(w);
            h = b.trim().parse().unwrap_or(h);
        }
        (w, h)
    }
}

pub struct SendReport {
    pub text: String,
    pub route: String,
    pub appeared: bool,
    pub timing_ms: BTreeMap<&'static str, u128>,
}

/// True when the room's own header is on screen (the input box alone is not enough).
fn room_header_open(nodes: &[Node], chat: &str, height: i32) -> bool {
    nodes
        .iter()
        .any(|n| n.rect[1] < height / 5 && normal(&n.text) == chat)
}

fn picker_on_screen(nodes: &[Node]) -> bool {
    nodes
        .iter()
        .any(|n| n.text.contains("공유하고 싶은 친구") || n.text == "최근 공유")
}

/// Room titles may carry a short badge after the name.
fn room_title_matches(title: &str, chat: &str) -> bool {
    if title == chat {
        return true;
    }
    match title.strip_prefix(chat) {
        Some(rest) => {
            !rest.is_empty()
                && rest.chars().count() <= 8
                && !rest.chars().any(|c| c.is_alphabetic() && !c.is_numeric())
        }
        None => false,
    }
}

/// The plain KakaoTalk app row's tap y, or None when only a room shortcut is listed.
///
/// The chooser's shortcut row repeats the app name as its title and names the room in a
/// subtitle directly beneath, so the neighbouring node decides.
fn plain_app_y(nodes: &[Node], screen_h: i32) -> Option<i32> {
    let in_sheet = |n: &&Node| n.rect[1] > screen_h / 2;
    for node in nodes.iter().filter(in_sheet) {
        let text = normal(&node.text);
        if text != "카카오톡" || node.text.contains('>') || node.text.contains("나에게") {
            continue;
        }
        let shortcut = nodes.iter().filter(in_sheet).any(|sub| {
            sub.rect[1] > node.rect[1]
                && sub.rect[1] - node.rect[1] <= 45
                && (sub.rect[0] - node.rect[0]).abs() <= 24
                && (sub.text.contains("나에게") || sub.text.contains('>'))
        });
        if !shortcut {
            return Some((node.rect[1] + node.rect[3]) / 2);
        }
    }
    None
}

/// Find the target room in shared text lines: exact, then name plus a short badge.
fn room_line<'a>(lines: &'a [ocr::Line], chat: &str) -> Option<&'a ocr::Line> {
    if let Some(line) = lines.iter().find(|l| normal(&l.text) == chat) {
        return Some(line);
    }
    lines.iter().find(|l| {
        let text = normal(&l.text);
        let Some(rest) = text.strip_prefix(chat) else {
            return false;
        };
        !rest.is_empty()
            && rest.chars().count() <= 8
            && !rest.chars().any(|c| c.is_alphabetic() && !c.is_numeric())
    })
}

/// Text rows in the left list column, one per row band, with their top y.
/// The list column's left and top margins. A tablet's left rail is app chrome,
/// so its rows start closer to the edge and at the very top.
fn list_bounds(nodes: &[Node], width: i32, height: i32) -> (i32, i32) {
    let rail = nodes
        .iter()
        .filter(|n| n.text.contains("탭") && n.rect[0] <= width / 20)
        .map(|n| n.rect[2])
        .max()
        .unwrap_or(0);
    if rail > 0 {
        (rail + width / 60, 0)
    } else {
        (width / 8, height / 10)
    }
}
fn row_rows(nodes: &[Node], width: i32, height: i32, skip: &[&str], long_ok: bool) -> Vec<(i32, String)> {
    let (left, top) = list_bounds(nodes, width, height);
    let mut candidates: Vec<&Node> = nodes
        .iter()
        .filter(|n| {
            !n.edit
                && !n.desc_only
                && !n.text.is_empty()
                && n.rect[0] >= left
                && n.rect[0] <= width * 38 / 100
                && n.rect[1] >= top
                && !skip.contains(&n.text.as_str())
                && !ocr::is_time(&n.text)
                && !n.text.chars().all(|c| c.is_ascii_digit())
                && !(n.text.ends_with('일') && n.text.contains('월'))
                && (long_ok || n.text.chars().count() <= 24)
                && !n.text.contains("광고")
        })
        .collect();
    candidates.sort_by_key(|n| n.rect[1]);
    let mut rows: Vec<(i32, String)> = Vec::new();
    let mut last_y: Option<i32> = None;
    for n in candidates {
        if last_y.is_some_and(|y| n.rect[1] - y < 60) {
            continue;
        }
        if !rows.iter().any(|(_, t)| *t == n.text) {
            rows.push((n.rect[1], n.text.clone()));
        }
        last_y = Some(n.rect[1]);
    }
    rows
}
fn mid_x(n: &Node) -> i32 {
    (n.rect[0] + n.rect[2]) / 2
}
fn mid_y(n: &Node) -> i32 {
    (n.rect[1] + n.rect[3]) / 2
}

#[derive(Default)]
struct Node {
    text: String,
    id: String,
    rect: [i32; 4],
    edit: bool,
    selected: bool,
    /// The text came from content-desc (a container or icon summary), not a label.
    desc_only: bool,
}
fn bounds(s: &str) -> Option<[i32; 4]> {
    let mut coords = s
        .split(['[', ']', ','])
        .filter(|t| !t.is_empty())
        .map(str::parse::<i32>);
    Some([
        coords.next()?.ok()?,
        coords.next()?.ok()?,
        coords.next()?.ok()?,
        coords.next()?.ok()?,
    ])
}

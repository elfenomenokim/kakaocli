use crate::{Message, digest, normal, ocr, save, state_file};
use anyhow::{Context, Result, bail, ensure};
use quick_xml::{Reader, events::Event};
use std::{
    collections::BTreeMap,
    io::Read,
    path::Path,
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
    pub fn status(&self, cache_dir: &Path, refresh_account: bool) -> Result<serde_json::Value> {
        let proc = self.exec(&["pidof", PACKAGE])?;
        let running = !proc.trim().is_empty();
        let mut status = serde_json::json!({"running": running, "screen_locked": null,
            "signed_in": null, "account": null});
        let live_account = self.exec(&["dumpsys", "account"]).ok().and_then(|dump| {
            let mut names = dump.lines().filter_map(|line| {
                let account = line.trim().strip_prefix("Account {name=")?;
                let (name, kind) = account.split_once(", type=")?;
                (kind.trim_end_matches('}') == "com.kakao.sdk.kakaotalk.sso.account")
                    .then_some(name)
            });
            let name = names.next()?;
            if names.next().is_some() { return None; }
            Some(serde_json::json!({"email": name, "source": "android_account_manager", "read_at": now_seconds()}))
        });
        let account = if refresh_account && running {
            match self.account() {
                Some((name, email, phone)) => {
                    let value = serde_json::json!({
                        "name": name,
                        "email": email,
                        "phone": phone,
                        "source": "settings_profile",
                        "read_at": now_seconds(),
                    });
                    remember_account(cache_dir, self.serial(), &value);
                    Some(value)
                }
                None => live_account.clone().or_else(|| cached_account(cache_dir, self.serial())),
            }
        } else {
            live_account.or_else(|| cached_account(cache_dir, self.serial()))
        };
        if let Some(account) = account {
            if account["source"] != "cache" {
                status["signed_in"] = serde_json::json!(true);
            }
            status["account"] = account;
        }
        Ok(status)
    }
    /// The signed-in account from KakaoTalk's own Settings profile block.
    ///
    /// Read-only: opens 더보기 → 전체 설정, reads the name, account line and
    /// registered email, then goes back and restores the tab that was shown.
    /// Nothing is typed. A locked phone or a missing profile block answers
    /// `None` instead of a guess.
    fn account(&self) -> Option<(Option<String>, Option<String>, Option<String>)> {
        self.prepare().ok()?;
        let (w, h) = self.size();
        let mut nodes = self.nodes().ok()?;
        if more_tab(&nodes, w, h).is_none() {
            // A cold launch or a room hides the tab bar. Wait out the launch
            // before sending Back, so Back never leaves a starting app.
            match self.wait_for(2500, |nodes| more_tab(nodes, w, h).is_some()) {
                Some(ready) => nodes = ready,
                None => {
                    self.shell("input keyevent KEYCODE_BACK").ok()?;
                    nodes = self.wait_for(2500, |nodes| more_tab(nodes, w, h).is_some())?;
                }
            }
        }
        let previous = selected_tab(&nodes);
        let more = more_tab(&nodes, w, h)?;
        self.tap(mid_x(more), mid_y(more)).ok()?;
        let found = self.settings_account(w, h);
        if let Some(label) = previous
            && let Ok(nodes) = self.nodes()
            && let Some(tab) = nodes.iter().find(|n| tab_label(&n.text) == Some(label))
        {
            let _ = self.tap(mid_x(tab), mid_y(tab));
        }
        found
    }
    /// Read the 전체 설정 screen's profile block and come back to the More tab.
    fn settings_account(
        &self,
        w: i32,
        h: i32,
    ) -> Option<(Option<String>, Option<String>, Option<String>)> {
        // The dump itself takes about a second, so a fixed sleep can read the
        // screen before the transition ends. Poll for the expected title instead.
        let more = self.wait_for(2500, |nodes| nodes.iter().any(|n| n.text == "더보기"))?;
        let gear = settings_button(&more, w, h)?;
        let (x, y) = (mid_x(gear), mid_y(gear));
        self.tap(x, y).ok()?;
        let settings = self.wait_for(4000, |nodes| settings_screen(nodes, h))?;
        let found = profile_account(&settings, h);
        self.shell("input keyevent KEYCODE_BACK").ok()?;
        std::thread::sleep(Duration::from_millis(700));
        if let Ok(nodes) = self.nodes()
            && !nodes.iter().any(|n| n.text == "더보기")
        {
            // A phone-verification sheet took the first Back.
            let _ = self.shell("input keyevent KEYCODE_BACK");
            std::thread::sleep(Duration::from_millis(700));
        }
        found
    }
    /// Dump until `done` accepts the screen or the timeout passes.
    fn wait_for(&self, timeout_ms: u64, done: impl Fn(&[Node]) -> bool) -> Option<Vec<Node>> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            if let Ok(nodes) = self.nodes()
                && done(&nodes)
            {
                return Some(nodes);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    fn nodes(&self) -> Result<Vec<Node>> {
        self.parse_nodes(true)
    }
    fn parse_nodes(&self, app_only: bool) -> Result<Vec<Node>> {
        let raw = self.exec(&["uiautomator", "dump", "/proc/self/fd/1"])?;
        parse_xml(&raw, app_only)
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
                    // Screen height is below 2^24 on every supported phone or tablet.
                    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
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
        if tab_selected(&nodes, friends) {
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
                tab_selected(&nodes, friends),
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
        let mut on_tab = tab_selected(&nodes, friends);
        for (x, y) in spots {
            if on_tab {
                break;
            }
            self.tap(x, y)?;
            std::thread::sleep(Duration::from_millis(700));
            nodes = self.nodes()?;
            on_tab = tab_selected(&nodes, friends);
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
        let Some(i) = chip_all_index(&nodes) else {
            return Ok(nodes);
        };
        let all = &nodes[i];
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

/// A locked or closed phone answers from the account this device last showed.
/// The desktop account cache uses the same seven-day bound.
const ACCOUNT_CACHE_SECONDS: u64 = 7 * 24 * 60 * 60;

fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn account_cache_key(serial: &str) -> String {
    format!("android-{}-account.json", digest(serial.as_bytes()))
}

fn remember_account(dir: &Path, serial: &str, value: &serde_json::Value) {
    let Ok(raw) = serde_json::to_string(value) else {
        return;
    };
    if let Ok(mut f) = state_file(dir, &account_cache_key(serial)) {
        let _ = save(&mut f, &raw);
    }
}

/// The last successful profile read for this device, if it is under seven days
/// old. The value is marked `cached` so a caller can tell it was not read now.
fn cached_account(dir: &Path, serial: &str) -> Option<serde_json::Value> {
    let mut raw = String::new();
    std::fs::File::open(dir.join(account_cache_key(serial)))
        .ok()?
        .take(8192)
        .read_to_string(&mut raw)
        .ok()?;
    let mut value: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let read_at = value["read_at"].as_u64()?;
    if now_seconds().saturating_sub(read_at) >= ACCOUNT_CACHE_SECONDS {
        return None;
    }
    value["cached"] = serde_json::json!(true);
    value["source"] = serde_json::json!("cache");
    Some(value)
}

/// The bottom bar or left rail entry for 더보기 (a tab, not the toolbar menu).
fn more_tab(nodes: &[Node], width: i32, height: i32) -> Option<&Node> {
    nodes.iter().find(|n| {
        (n.text == "더보기" || n.text.starts_with("더보기 탭"))
            && (n.rect[2] <= width / 10 || n.rect[3] >= height * 90 / 100)
    })
}

/// The tab a rail or bottom-bar node carries ("더보기 탭 업데이트 됨" → "더보기").
fn tab_label(text: &str) -> Option<&'static str> {
    ["친구", "채팅", "지금", "쇼핑", "더보기"]
        .into_iter()
        .find(|label| text == *label || text.starts_with(&format!("{label} 탭")))
}

/// The selected tab's label, so an account read can put the same tab back.
fn selected_tab(nodes: &[Node]) -> Option<&'static str> {
    nodes
        .iter()
        .find(|n| n.selected && tab_label(&n.text).is_some())
        .and_then(|n| tab_label(&n.text))
}

/// The 전체 설정 button in the More screen's top bar.
fn settings_button(nodes: &[Node], width: i32, height: i32) -> Option<&Node> {
    nodes.iter().find(|n| {
        n.text.starts_with("전체 설정") && n.rect[1] < height / 10 && n.rect[0] > width / 2
    })
}

/// True when the open screen is KakaoTalk's 설정 screen (its title sits in the top bar).
fn settings_screen(nodes: &[Node], height: i32) -> bool {
    nodes
        .iter()
        .any(|n| n.text == "설정" && !n.desc_only && n.rect[3] < height / 10)
}

/// An account id line: an email, or a phone number with at least seven digits.
fn is_account_id(s: &str) -> bool {
    let s = s.trim();
    if s.contains('@') && !s.contains(char::is_whitespace) && s.chars().any(char::is_alphanumeric) {
        return true;
    }
    let digits = s.chars().filter(char::is_ascii_digit).count();
    digits >= 7 && s.chars().all(|c| c.is_ascii_digit() || " +-()".contains(c))
}

/// The profile block at the top of KakaoTalk's Settings screen: the display name
/// and the account id line (email or phone) directly under it. Both are required,
/// so a promo card with unrelated text cannot be mistaken for an account.
fn profile_account(
    nodes: &[Node],
    height: i32,
) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let mut ids: Vec<usize> = (0..nodes.len())
        .filter(|&i| {
            let n = &nodes[i];
            !n.desc_only && is_account_id(&n.text) && n.rect[1] < height * 40 / 100
        })
        .collect();
    ids.sort_by_key(|&i| nodes[i].rect[1]);
    let (name, id) = ids.into_iter().find_map(|i| {
        let id = &nodes[i];
        let j = nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                !n.desc_only
                    && !is_account_id(&n.text)
                    && !matches!(n.text.as_str(), "설정" | "검색" | "관리" | "이전")
                    && n.rect[0].abs_diff(id.rect[0]) <= 30
                    && n.rect[3] <= id.rect[1]
                    && id.rect[1] - n.rect[3] < 80
            })
            .max_by_key(|(_, n)| n.rect[3])
            .map(|(j, _)| j)?;
        Some((&nodes[j], id))
    })?;
    let email = profile_email(nodes).or_else(|| id.text.contains('@').then(|| id.text.clone()));
    let phone = (!id.text.contains('@')).then(|| id.text.clone());
    Some((Some(name.text.clone()), email, phone))
}

/// The registered email under the 카카오계정 row, when the account has one.
fn profile_email(nodes: &[Node]) -> Option<String> {
    let label = nodes.iter().find(|n| n.text == "카카오계정")?;
    nodes
        .iter()
        .filter(|n| {
            !n.desc_only
                && n.text.contains('@')
                && n.rect[1] >= label.rect[3] - 4
                && n.rect[1] < label.rect[3] + 160
        })
        .min_by_key(|n| n.rect[1])
        .map(|n| n.text.clone())
}
fn chip_all_index(nodes: &[Node]) -> Option<usize> {
    let i = nodes.iter().position(|n| n.text == "전체" && !n.selected)?;
    let all = &nodes[i];
    nodes
        .iter()
        .enumerate()
        .any(|(j, n)| {
            j != i
                && n.selected
                && n.text != "전체"
                && (n.rect[1] - all.rect[1]).abs() <= 8
                && n.rect[0] >= all.rect[0]
        })
        .then_some(i)
}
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
fn tab_selected(nodes: &[Node], friends: bool) -> bool {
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

}

fn parse_xml(raw: &str, app_only: bool) -> Result<Vec<Node>> {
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

#[cfg(test)]
mod tests {
    use super::*;

    const TABLET_CHATS: &str = include_str!("android_fixtures/tablet_chats.xml");
    const TABLET_FRIENDS: &str = include_str!("android_fixtures/tablet_friends.xml");
    const PHONE_SETTINGS: &str = r#"<hierarchy>
        <node package="com.kakao.talk" text="설정" bounds="[147,135][221,187]" />
        <node package="com.kakao.talk" text="홍길동" bounds="[229,286][471,335]" />
        <node package="com.kakao.talk" text="+82 10-0000-0000" bounds="[229,348][463,382]" />
        <node package="com.kakao.talk" text="카카오계정" bounds="[84,450][236,498]" />
        <node package="com.kakao.talk" text="sample@example.com" bounds="[84,512][372,548]" />
    </hierarchy>"#;
    const PHONE_MORE: &str = r#"<hierarchy>
        <node package="com.kakao.talk" content-desc="전체 설정" bounds="[740,100][842,183]" />
    </hierarchy>"#;

    #[test]
    fn tablet_chat_tab_and_folder_chip_come_from_the_dump() {
        let nodes = parse_xml(TABLET_CHATS, true).unwrap();
        assert!(tab_selected(&nodes, false), "채팅 탭 rail is selected");
        assert!(!tab_selected(&nodes, true));
        let all = chip_all_index(&nodes).expect("안읽음 is selected, so 전체 needs a tap");
        assert_eq!(nodes[all].text, "전체");
    }

    #[test]
    fn tablet_friends_tab_is_selected_without_a_folder_tap() {
        let nodes = parse_xml(TABLET_FRIENDS, true).unwrap();
        assert!(tab_selected(&nodes, true), "친구 탭 rail is selected");
        assert!(!tab_selected(&nodes, false));
        assert!(chip_all_index(&nodes).is_none());
    }

    #[test]
    fn one_chip_is_not_a_chats_tab() {
        let xml = r#"<hierarchy>
            <node package="com.kakao.talk" text="전체" bounds="[154,155][260,222]" selected="true" />
        </hierarchy>"#;
        let nodes = parse_xml(xml, true).unwrap();
        assert!(!tab_selected(&nodes, false));
    }

    #[test]
    fn settings_profile_block_is_the_account() {
        let nodes = parse_xml(PHONE_SETTINGS, true).unwrap();
        assert!(settings_screen(&nodes, 2316));
        let (name, email, phone) = profile_account(&nodes, 2316).unwrap();
        assert_eq!(name.as_deref(), Some("홍길동"));
        assert_eq!(phone.as_deref(), Some("+82 10-0000-0000"));
        assert_eq!(email.as_deref(), Some("sample@example.com"));
    }

    #[test]
    fn more_screen_has_no_account_but_reaches_settings() {
        let nodes = parse_xml(PHONE_MORE, true).unwrap();
        assert!(profile_account(&nodes, 2316).is_none());
        assert!(settings_button(&nodes, 904, 2316).is_some());
        assert!(!settings_screen(&nodes, 2316));
    }

    #[test]
    fn phone_tab_bar_is_found_and_restored_by_its_label() {
        let xml = r#"<hierarchy>
            <node package="com.kakao.talk" content-desc="친구 탭" bounds="[26,2141][194,2267]" selected="false" />
            <node package="com.kakao.talk" content-desc="채팅 탭" bounds="[197,2141][365,2267]" selected="true" />
            <node package="com.kakao.talk" content-desc="더보기 탭 업데이트 됨" bounds="[710,2141][878,2267]" selected="false" />
        </hierarchy>"#;
        let nodes = parse_xml(xml, true).unwrap();
        let more = more_tab(&nodes, 904, 2316).unwrap();
        assert_eq!(more.text, "더보기 탭 업데이트 됨");
        assert_eq!(selected_tab(&nodes), Some("채팅"));
    }

    #[test]
    fn android_account_cache_round_trips_and_expires() {
        let dir = std::env::temp_dir().join(format!(
            "kakaocli-android-account-test-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let value = serde_json::json!({
            "name": "홍길동", "email": null, "phone": "+82 10-0000-0000",
            "source": "settings_profile", "read_at": now_seconds(),
        });
        remember_account(&dir, "100.0.0.1:5555", &value);
        let cached = cached_account(&dir, "100.0.0.1:5555").unwrap();
        assert_eq!(cached["name"], "홍길동");
        assert_eq!(cached["cached"], true);
        assert!(cached_account(&dir, "100.0.0.2:5555").is_none());
        let old = serde_json::json!({
            "name": "홍길동", "read_at": now_seconds() - ACCOUNT_CACHE_SECONDS - 1,
        });
        remember_account(&dir, "old:5555", &old);
        assert!(cached_account(&dir, "old:5555").is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn email_account_line_is_not_stored_as_a_phone() {
        let xml = r#"<hierarchy>
            <node package="com.kakao.talk" text="설정" bounds="[147,135][221,187]" />
            <node package="com.kakao.talk" text="홍길동" bounds="[229,286][471,335]" />
            <node package="com.kakao.talk" text="sample@example.com" bounds="[229,348][463,382]" />
        </hierarchy>"#;
        let nodes = parse_xml(xml, true).unwrap();
        let (name, email, phone) = profile_account(&nodes, 2316).unwrap();
        assert_eq!(name.as_deref(), Some("홍길동"));
        assert_eq!(email.as_deref(), Some("sample@example.com"));
        assert!(phone.is_none());
        assert!(is_account_id("+82 10-0000-0000"));
        assert!(!is_account_id("0원"));
        assert!(!is_account_id("최대 6% 적립 받기"));
    }
}

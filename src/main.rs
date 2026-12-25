#![deny(unsafe_code)]

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use unicode_normalization::UnicodeNormalization;

mod account;
mod android;
mod index;
mod keys;
mod login;
mod mcp;
#[cfg(any(target_os = "macos", windows, test))]
mod history;
#[cfg(target_os = "macos")]
mod mac_history;
#[cfg(any(windows, test))]
mod win_history;
#[cfg(test)]
mod readback_fixtures;
// SAFETY: the two OS modules are the only FFI boundary; each `unsafe` block is
// justified at its call site. Everything outside them compiles with
// `unsafe_code` denied.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
#[path = "ffi/macos.rs"]
mod native;
#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
#[path = "ffi/windows.rs"]
mod native;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[allow(unsafe_code)]
#[path = "ffi/unsupported.rs"]
mod native;
mod ocr;
mod provider;
mod setup;
mod timing;
#[cfg_attr(
    not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(
            target_os = "windows",
            target_env = "msvc",
            any(target_arch = "aarch64", target_arch = "x86_64")
        ),
        all(
            target_os = "linux",
            target_env = "gnu",
            any(target_arch = "aarch64", target_arch = "x86_64")
        ),
    )),
    path = "rapidocr_unavailable.rs"
)]
mod rapidocr;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Use an attached Android device over ADB (lists, reads, share-picker sends).
    #[arg(long, global = true)]
    android: bool,
    /// Exact adb device serial (or use ANDROID_SERIAL).
    #[arg(long, global = true, requires = "android")]
    serial: Option<String>,
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Disable local RapidOCR and its model downloads.
    #[arg(long, global = true)]
    no_rapidocr: bool,
    /// Do not use Gemini to transcribe this conversation.
    #[arg(long, global = true)]
    no_gemini: bool,
    /// Accepted for compatibility only; nothing waits for the screen to be idle.
    #[arg(long, global = true, value_parser = clap::value_parser!(u64).range(1..))]
    idle_seconds: Option<u64>,
    #[arg(long, global = true, value_enum, default_value_t = Format::Text, conflicts_with = "json")]
    format: Format,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    verb: Verb,
}

#[derive(Clone, Copy, ValueEnum, PartialEq)]
enum Format {
    Text,
    Json,
    Jsonl,
}

#[derive(Subcommand)]
enum Verb {
    /// Detect this machine and write a first-run config.
    Setup {
        /// Detection and the proposed config only; write nothing.
        #[arg(long)]
        check: bool,
        /// Accept every default without asking.
        #[arg(long)]
        yes: bool,
    },
    /// Manage optional provider credentials.
    Keys {
        #[command(subcommand)]
        action: keys::Action,
    },
    Status {
        /// Read the Android account from the phone screen (moves the screen).
        #[arg(long)]
        refresh_account: bool,
    },
    /// Inspect or confirm KakaoTalk desktop sign-in without entering credentials.
    Login {
        /// Accept a verified prompt that signs out another computer.
        #[arg(long)]
        confirm_logout: bool,
        /// Bring KakaoTalk to the front to press its verified sign-in prompts (the
        /// other-device confirmation, the signed-out notice). Only on a computer nobody is using.
        #[arg(long)]
        activate: bool,
        /// Time to wait for sign-in or phone approval.
        #[arg(long, default_value_t = 45, value_parser = clap::value_parser!(u64).range(1..=300))]
        wait_seconds: u64,
    },
    /// Cache local KakaoTalk room and friend names.
    Index {
        #[arg(long)]
        refresh: bool,
    },
    /// List chat rooms: open windows, then the cached Chats list (newest first).
    Chats {
        /// Re-read the Chats and Friends lists in KakaoTalk before answering.
        #[arg(long)]
        refresh: bool,
    },
    /// List friends on the Android KakaoTalk screen.
    Friends,
    /// List joined Open Chat rooms on the Android KakaoTalk screen.
    OpenChats,
    Read {
        #[arg(long)]
        chat: String,
        #[arg(long)]
        since_last: bool,
        /// macOS and Windows: stop at this local time today (24-hour HH:MM).
        #[arg(long, value_parser = parse_since)]
        since: Option<u16>,
        /// Report new messages until interrupted.
        #[arg(long)]
        watch: bool,
        #[arg(long, requires = "watch", default_value_t = 5, value_parser = clap::value_parser!(u64).range(5..))]
        interval: u64,
    },
    Send {
        #[arg(long)]
        chat: String,
        /// The message; line breaks stay inside one message (macOS and Windows).
        #[arg(long, required_unless_present = "file")]
        text: Option<String>,
        /// Windows: a file to give KakaoTalk; repeat it for more. Files go before the text.
        #[arg(long, value_name = "PATH")]
        file: Vec<PathBuf>,
        /// Prepare the message in the room and stop: nothing is sent, the person presses 전송.
        #[arg(long)]
        draft: bool,
        /// Use the Android self-chat route with the exact self-chat title from --chat.
        #[arg(long = "self")]
        self_chat: bool,
        /// Print the proposed text without touching KakaoTalk or the clipboard.
        #[arg(long)]
        dry_run: bool,
        /// Internal wrapper: fail rather than re-open after its guarded wait.
        #[arg(long, hide = true)]
        require_open: bool,
    },
    Start,
    Quit,
    Doctor,
    /// Serve these commands to an AI app (Claude, Codex) as an MCP server on stdin and stdout.
    Mcp {
        /// Offer sending too. It also needs send_enabled = true in config.toml.
        #[arg(long)]
        allow_send: bool,
    },
}

fn parse_since(text: &str) -> std::result::Result<u16, String> {
    if let Some((h, m)) = text.split_once(':')
        && h.len() == 2
        && m.len() == 2
        && h.bytes().chain(m.bytes()).all(|b| b.is_ascii_digit())
        && let (Ok(h), Ok(m)) = (h.parse::<u16>(), m.parse::<u16>())
        && h < 24
        && m < 60
    {
        return Ok(h * 60 + m);
    }
    Err("expected local time in 24-hour HH:MM format".into())
}

#[derive(Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Settings {
    key_files: Vec<PathBuf>,
    #[serde(skip)]
    keys: keys::Keys,
    send_enabled: bool,
    agent_only: bool,
    #[serde(skip)]
    no_gemini: bool,
    /// Kept so an existing config.toml still parses; the idle rule it configured is gone.
    #[allow(dead_code)]
    idle_seconds: u64,
    native_ocr_timeout_ms: u64,
    send_interval_seconds: u64,
    send_burst: u32,
    rapidocr_enabled: bool,
    rapidocr_model_dir: Option<PathBuf>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            key_files: Vec::new(),
            keys: keys::Keys::default(),
            send_enabled: false,
            agent_only: false,
            no_gemini: false,
            idle_seconds: 120,
            native_ocr_timeout_ms: 2000,
            send_interval_seconds: 3,
            send_burst: 3,
            rapidocr_enabled: true,
            rapidocr_model_dir: None,
        }
    }
}
impl Settings {
    fn load(path: &Path, optional: bool) -> Result<Self> {
        let s: Self = match std::fs::read_to_string(path) {
            Ok(raw) => toml::from_str(&raw)
                .map_err(|_| anyhow::anyhow!("invalid config: {}", path.display()))?,
            Err(e) if optional && e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
        };
        ensure!(
            s.send_interval_seconds >= 1 && (1..=100).contains(&s.send_burst),
            "send_interval_seconds must be positive and send_burst must be 1–100"
        );
        ensure!(
            (1..=60_000).contains(&s.native_ocr_timeout_ms),
            "native_ocr_timeout_ms must be 1–60000"
        );
        Ok(s)
    }
}

#[derive(Clone, Debug, Serialize)]
struct Window {
    #[serde(skip)]
    id: usize,
    #[serde(skip)]
    pid: u32,
    title: String,
    #[serde(skip)]
    rect: [i32; 4], // x, y, width, height (native display coordinates)
    #[serde(skip)]
    front: bool,
}

struct Profile {
    platform: &'static str,
    version: &'static str,
    input_y: Option<f64>,
    main: &'static [&'static str],
    login: &'static [&'static str],
    login_sheets: &'static [&'static str],
}
static MAIN: &[&str] = &["카카오톡", "KakaoTalk", "친구", "Friends", "채팅", "Chats"];
static LOGIN: &[&str] = &["로그인", "Login", "Log in", "Sign in"];
static LOGIN_SHEETS: &[&str] = &["다른 기기에서 로그인", "Log out from another device"];
static PROFILES: &[Profile] = &[
    Profile {
        platform: "windows",
        version: "26.10.0.5364",
        input_y: Some(0.885),
        main: MAIN,
        login: LOGIN,
        login_sheets: LOGIN_SHEETS,
    },
    // 26.11 keeps 26.10's layout: tabs at the same sidebar fractions and the composer at
    // the same height (measured on a home desktop, 2026-12-19).
    Profile {
        platform: "windows",
        version: "26.11.0.5380",
        input_y: Some(0.885),
        main: MAIN,
        login: LOGIN,
        login_sheets: LOGIN_SHEETS,
    },
    Profile {
        platform: "windows",
        version: "*",
        input_y: None,
        main: MAIN,
        login: LOGIN,
        login_sheets: LOGIN_SHEETS,
    },
    // macOS also requires exact AX window / composer / draft readback before Return.
    Profile {
        platform: "macos",
        version: "*",
        input_y: Some(0.93),
        main: MAIN,
        login: LOGIN,
        login_sheets: LOGIN_SHEETS,
    },
];
fn profile(version: Option<&str>) -> &'static Profile {
    let os = std::env::consts::OS;
    PROFILES
        .iter()
        .find(|p| p.platform == os && Some(p.version) == version)
        .or_else(|| {
            PROFILES
                .iter()
                .find(|p| p.platform == os && p.version == "*")
        })
        .unwrap_or(&PROFILES[1])
}
fn is_room(p: &Profile, title: &str) -> bool {
    !title.trim().is_empty()
        && !p.main.contains(&title)
        && !p.login.contains(&title)
        && !login::lock_title(title)
        && !p.login_sheets.iter().any(|s| title.starts_with(s))
}
fn normal(s: &str) -> String {
    s.trim().nfc().collect()
}
/// Comparison form: case, accent and whitespace insensitive.
pub(crate) fn fold(s: &str) -> String {
    let lowered = normal(s).to_lowercase();
    let plain: String = lowered
        .nfd()
        .filter(|c| !('\u{0300}'..='\u{036f}').contains(c))
        .collect();
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn exact_room(p: &Profile, chat: &str, w: &Window, read_only: bool) -> bool {
    if !is_room(p, &w.title) {
        return false;
    }
    let title = fold(&w.title);
    let chat = fold(chat);
    if title == chat {
        return true;
    }
    if !read_only {
        return false;
    }
    title
        .strip_prefix(&chat)
        .and_then(|t| t.strip_prefix(" ("))
        .and_then(|t| t.strip_suffix(')'))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}
fn read_target(
    p: &Profile,
    _settings: &Settings,
    chat: &str,
    windows: Vec<Window>,
) -> Result<Window> {
    let mut matches = windows.into_iter().filter(|w| exact_room(p, chat, w, true));
    let target = matches.next().context(
        "no open room has that exact title; open it in KakaoTalk (a separate window) and retry",
    )?;
    ensure!(
        matches.next().is_none(),
        "multiple windows have that title; close duplicates"
    );
    Ok(target)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Message {
    sender: Option<String>,
    time: Option<String>,
    text: String,
}

fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn out(f: Format, value: &Value) -> Result<()> {
    let mut stdout = std::io::stdout().lock();
    match f {
        Format::Json => writeln!(stdout, "{}", serde_json::to_string_pretty(value)?)?,
        Format::Jsonl => writeln!(stdout, "{value}")?,
        Format::Text => text_out(&mut stdout, value)?,
    }
    stdout.flush()?;
    Ok(())
}
fn text_out(stdout: &mut impl Write, value: &Value) -> Result<()> {
    if let Some(rows) = value["messages"].as_array() {
        for r in rows {
            writeln!(
                stdout,
                "{} {}: {}",
                r["time"].as_str().unwrap_or("--:--"),
                r["sender"].as_str().unwrap_or("?"),
                visible_text(r["text"].as_str().unwrap_or_default())
            )?;
        }
    } else if let Some(rows) = value["chats"].as_array() {
        for row in rows {
            writeln!(stdout, "{}", visible_text(row.as_str().unwrap_or_default()))?;
        }
    } else {
        for (k, v) in value.as_object().context("output must be an object")? {
            if k == "providers" {
                if let Some(providers) = v.as_object() {
                    for (name, provider) in providers {
                        provider_out(stdout, name, provider)?;
                    }
                }
            } else if k == "native_ocr" {
                provider_out(stdout, k, v)?;
            } else if !v.is_null() {
                writeln!(
                    stdout,
                    "{k}: {}",
                    v.as_str()
                        .map(visible_text)
                        .unwrap_or_else(|| v.to_string())
                )?;
            }
        }
    }
    if let Some(screens) = value["screens_read"].as_u64() {
        writeln!(
            stdout,
            "read: {screens} screen(s), {} messages, {}–{} ({})",
            value["count"].as_u64().unwrap_or(0),
            value["first_time"].as_str().unwrap_or("--:--"),
            value["last_time"].as_str().unwrap_or("--:--"),
            value["stop_reason"].as_str().unwrap_or("unknown")
        )?;
    }
    if let Some(note) = value["note"].as_str() {
        writeln!(stdout, "note: {}", visible_text(note))?;
    }
    Ok(())
}
fn provider_out(stdout: &mut impl Write, name: &str, provider: &Value) -> Result<()> {
    let available = if provider["present"] == true {
        "present"
    } else {
        "absent"
    };
    let adb = if name == "adb" && provider["device_attached"] != true {
        " (no matching device attached)"
    } else {
        ""
    };
    let source = provider["key_source"]
        .as_str()
        .map(|s| format!(" ({s})"))
        .unwrap_or_default();
    writeln!(
        stdout,
        "{name}: {available}{adb}{source} — {}",
        provider["improves"].as_str().unwrap_or_default()
    )?;
    Ok(())
}
fn visible_text(s: &str) -> String {
    s.chars()
        .flat_map(|c| {
            if c.is_control() {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}
fn data_path() -> Result<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
    };
    Ok(app_dir(&base.context("cannot locate per-user data dir")?))
}
/// Our folder under `base`. The tool was called kakaocli until 0.1.13, and a folder from then stays in use.
pub(crate) fn app_dir(base: &Path) -> PathBuf {
    let (new, old) = (base.join("katokbridge"), base.join("kakaocli"));
    if !new.exists() && old.is_dir() { old } else { new }
}
fn state_file(dir: &Path, key: &str) -> Result<std::fs::File> {
    std::fs::create_dir_all(dir)?;
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let f = opts.open(dir.join(key))?;
    f.try_lock()
        .map_err(|_| anyhow::anyhow!("another katokbridge command holds this state"))?;
    Ok(f)
}
fn save(f: &mut std::fs::File, s: &str) -> Result<()> {
    std::io::Seek::rewind(f)?;
    f.write_all(s.as_bytes())?;
    f.set_len(s.len() as u64)?;
    f.sync_data()?;
    Ok(())
}
fn snapshot_new(
    dir: &Path,
    scope: &str,
    chat: &str,
    rows: Vec<Message>,
) -> Result<(Vec<Message>, bool)> {
    if rows.is_empty() {
        return Ok((rows, true));
    }
    use std::io::Read;
    let key = digest(format!("{scope}\0{chat}").as_bytes());
    let mut f = state_file(dir, &format!("last-{key}"))?;
    let mut old = String::new();
    (&mut f).take(65).read_to_string(&mut old)?;
    let hashes: Vec<_> = rows
        .iter()
        .map(|r| digest(&serde_json::to_vec(r).expect("serializable message")))
        .collect();
    let pos = hashes.iter().rposition(|h| *h == old);
    let anchor_found = old.is_empty() || pos.is_some();
    if anchor_found {
        save(&mut f, hashes.last().unwrap())?;
    }
    Ok((
        if anchor_found {
            rows.into_iter().skip(pos.map_or(0, |p| p + 1)).collect()
        } else {
            vec![]
        },
        anchor_found,
    ))
}
/// Line ends as `\n`: a shell gives CRLF, a RichEdit CR.
pub(crate) fn lines_as_lf(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}
fn sendable(text: &str) -> bool {
    !text.trim().is_empty()
        && text.encode_utf16().count() <= 4000
        && !text.chars().any(|c| c.is_control() && c != '\n')
}
/// The absolute path of a file that has content and can be read.
fn readable_file(path: &Path) -> Result<PathBuf> {
    use std::io::Read;
    let shown = path.display();
    let mut first = [0];
    ensure!(path.is_file(), "no such file: {shown}; nothing was touched");
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut first))
        .with_context(|| format!("cannot read {shown}; nothing was touched"))?;
    ensure!(n == 1, "the file is empty: {shown}; nothing was touched");
    Ok(std::path::absolute(path)?)
}

/// How long a desktop send waits for the room to show the new bubble.
const DELIVERY_TIMEOUT: Duration = Duration::from_millis(2500);
/// The same for files, which are uploaded first.
#[cfg(windows)]
const FILE_TIMEOUT: Duration = Duration::from_secs(10);

struct Delivery {
    verified: bool,
    note: &'static str,
    waited_ms: u128,
}

/// What the room held of the messages before they were sent, by KakaoTalk's own copy (Windows).
struct RoomBefore {
    sent: Vec<String>,
    before: Vec<usize>,
}
impl RoomBefore {
    #[cfg(windows)]
    fn new(w: &Window, sent: Vec<String>) -> Option<Self> {
        let before = win_history::times_shown(w, &sent)?;
        Some(Self { sent, before })
    }
    #[cfg(not(windows))]
    fn new(_: &Window, _: Vec<String>) -> Option<Self> {
        None
    }
    /// Whether the room holds every message in addition to what it held; nothing when it gives no copy.
    fn arrived(&self, w: &Window, limit: Duration) -> Option<bool> {
        let started = Instant::now();
        let mut seen = None;
        loop {
            std::thread::sleep(Duration::from_millis(300));
            #[cfg(windows)]
            let now = win_history::times_shown(w, &self.sent);
            #[cfg(not(windows))]
            let now = { let _ = (w, &self.sent); None::<Vec<usize>> };
            if let Some(now) = now {
                let new = |i: usize| self.sent.iter().filter(|s| **s == self.sent[i]).count();
                let all = (0..now.len()).all(|i| now[i] >= self.before[i] + new(i));
                seen = Some(all);
            }
            if seen == Some(true) || started.elapsed() >= limit {
                return seen;
            }
        }
    }
}

/// True when the newest bubble on our side of the room is the exact sent text.
/// Whitespace is ignored because OCR assembles a wrapped line with a space or,
/// for a word split at the boundary, none; the characters must otherwise match.
fn newest_own_line_is(rows: &[Message], sent: &str) -> bool {
    let canon = |s: &str| -> String {
        normal(s)
            .chars()
            .filter(|c| !c.is_whitespace() && !c.is_control())
            .collect()
    };
    let sent = canon(sent);
    !sent.is_empty()
        && rows
            .iter()
            .rev()
            .find(|r| r.sender.as_deref() == Some("me"))
            .is_some_and(|r| canon(&r.text) == sent)
}

/// Read the visible room back after Return and report delivery only when a
/// frame that differs from the pre-send capture shows the sent text as the
/// newest own line. Local OCR only, and bounded by `DELIVERY_TIMEOUT`; any
/// other outcome stays unverified with the reason in `note`.
/// On Windows KakaoTalk's own copy of the room is asked first, and OCR only when it gives none.
fn verify_delivery(
    settings: &Settings,
    p: &Profile,
    w: &Window,
    text: &str,
    baseline: Option<&str>,
    copied: Option<&RoomBefore>,
) -> Delivery {
    let started = Instant::now();
    let unverified = |note| Delivery {
        verified: false,
        note,
        waited_ms: started.elapsed().as_millis(),
    };
    if let Some(copied) = copied
        && let Some(seen) = copied.arrived(w, DELIVERY_TIMEOUT)
    {
        return Delivery {
            verified: seen,
            note: if seen { "seen_in_room_copy" } else { "no_new_message_seen" },
            waited_ms: started.elapsed().as_millis(),
        };
    }
    let Some(baseline) = baseline else {
        return unverified("read_back_unavailable");
    };
    let mut local = settings.clone();
    local.no_gemini = true;
    local.rapidocr_enabled = false;
    let mut last = "no_new_message_seen";
    loop {
        std::thread::sleep(Duration::from_millis(300));
        let Ok(frame) = native::capture(w) else {
            return unverified("read_back_unavailable");
        };
        if digest(frame.as_raw()) != baseline {
            match ocr::read(frame, w, &local, p, &mut BTreeMap::new()) {
                Ok((rows, _, _)) if newest_own_line_is(&rows, text) => {
                    return Delivery {
                        verified: true,
                        note: "newest_own_line",
                        waited_ms: started.elapsed().as_millis(),
                    };
                }
                Ok(_) => last = "newest_own_line_differs",
                Err(_) => last = "read_back_ocr_failed",
            }
        }
        if started.elapsed() >= DELIVERY_TIMEOUT {
            return unverified(last);
        }
    }
}

/// Enter was given to Windows and it is not known whether it arrived.
#[cfg(windows)]
#[derive(Debug)]
struct MaybeSent;
#[cfg(windows)]
impl std::fmt::Display for MaybeSent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Enter may have been pressed; look at the room before you send the text again")
    }
}
/// The files are out, so an error of the text must not read as if nothing had happened.
#[cfg(windows)]
fn text_failed_after_files(seen: bool, cause: &anyhow::Error) -> anyhow::Error {
    let files = if seen {
        "the files were sent"
    } else {
        "the files were given to KakaoTalk to send, but not seen in the room"
    };
    let text = if cause.is::<MaybeSent>() {
        "it is not known whether the text was sent"
    } else {
        "the text was not"
    };
    anyhow::anyhow!("{files}; {text}: {cause:#}. Do not send the files again without a look at the room")
}

/// Take the rate slots for this many messages at once, or none of them.
fn use_send_slots(dir: &Path, s: &Settings, messages: u32) -> Result<std::fs::File> {
    use std::io::Read;
    ensure!(
        messages <= s.send_burst,
        "send_burst = {} never allows files and a text in one call; send the files and the text apart; nothing was sent",
        s.send_burst
    );
    let mut f = state_file(dir, "send-rate")?;
    let mut raw = String::new();
    (&mut f).take(128).read_to_string(&mut raw)?;
    let now = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis())?;
    let period = s.send_interval_seconds.saturating_mul(1000);
    let earliest = if raw.is_empty() {
        0
    } else {
        raw.parse::<u64>().context("invalid send-rate state")?
    };
    let next = now.max(earliest).saturating_add(period.saturating_mul(messages.into()));
    ensure!(
        next.saturating_sub(now) <= period.saturating_mul(s.send_burst.into()),
        "send rate limit reached; nothing was sent; wait before sending again"
    );
    save(&mut f, &next.to_string())?;
    Ok(f)
}

fn run() -> Result<()> {
    let mut cli = Cli::parse();
    let fmt = if cli.json { Format::Json } else { cli.format };
    let dir = data_path()?;
    let path = cli
        .config
        .clone()
        .unwrap_or_else(|| dir.join("config.toml"));
    let setup_mode = matches!(cli.verb, Verb::Setup { .. });
    let mut settings = Settings::load(&path, cli.config.is_none() || setup_mode)?;
    settings.rapidocr_enabled &= !cli.no_rapidocr;
    settings.no_gemini = cli.no_gemini;
    let index_dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let store = keys::Store::new(&path, &settings.key_files);
    if let Verb::Setup { check, yes } = cli.verb {
        let code = setup::run(check, yes, &path, &settings, &store)?;
        std::process::exit(code);
    }
    if let Verb::Mcp { allow_send } = cli.verb {
        if allow_send && !settings.send_enabled {
            eprintln!("katokbridge: sending stays off; set send_enabled = true in {}", path.display());
        }
        let mut options = Vec::<std::ffi::OsString>::new();
        for (on, flag) in [
            (cli.android, "--android"),
            (cli.no_rapidocr, "--no-rapidocr"),
            (cli.no_gemini, "--no-gemini"),
        ] {
            if on {
                options.push(flag.into());
            }
        }
        if let Some(serial) = cli.serial {
            options.extend(["--serial".into(), serial.into()]);
        }
        if let Some(config) = cli.config {
            options.extend(["--config".into(), config.into()]);
        }
        return mcp::serve(options, !cli.android, allow_send && settings.send_enabled);
    }
    if let Verb::Keys { action } = cli.verb {
        return out(fmt, &store.run(action)?);
    }
    if matches!(cli.verb, Verb::Read { .. } | Verb::Doctor) {
        settings.keys = store.load();
    }
    if matches!(&cli.verb, Verb::Read { since: Some(_), .. }) {
        ensure!(
            !cli.android && cfg!(any(target_os = "macos", windows)),
            "--since is available on macOS and Windows desktop reads only"
        );
    }
    if !cli.android {
        desktop_ready(&cli.verb)?;
    }
    // The person's request is the permission. Nothing here waits for the screen
    // to be idle; --idle-seconds stays accepted so old callers keep working.
    let idle = 0;
    if let Verb::Send {
        chat,
        text,
        file,
        draft,
        dry_run: true,
        self_chat,
        ..
    } = &cli.verb
    {
        ensure!(!self_chat || cli.android, "--self requires --android");
        let mut value = json!({"dry_run": true, "chat": chat, "would_paste": text,
            "send_enabled": settings.send_enabled, "self": self_chat, "platform": if cli.android { "android" } else { std::env::consts::OS }});
        if !file.is_empty() {
            value["would_attach"] = json!(file);
        }
        if *draft {
            value["draft"] = json!(true);
        }
        return out(fmt, &value);
    }
    if let Verb::Login {
        confirm_logout,
        activate,
        wait_seconds,
    } = cli.verb
    {
        ensure!(!cli.android, "sign into KakaoTalk on the Android device");
        return out(
            fmt,
            &login::run(
                profile(native::version().as_deref()),
                &store,
                confirm_logout,
                idle,
                wait_seconds,
                activate,
            )?,
        );
    }
    if matches!(cli.verb, Verb::Doctor) {
        let mut checks = native::doctor();
        checks.insert(
            "providers".into(),
            provider::doctor(&settings, cli.serial.as_deref()),
        );
        checks.insert("ocr_order".into(), json!(ocr::provider_order(&settings)));
        checks.insert(
            "android_read_order".into(),
            json!(["android-uiautomator", native::OCR_NAME]),
        );
        let desktop_login = login::status(profile(native::version().as_deref()));
        let android_login =
            match android::Device::open(cli.serial.as_deref()).and_then(|device| device.status(&dir, false)) {
                Ok(status) if status["running"] == true => "unconfirmed",
                Ok(_) => "not_running",
                Err(_) => "unavailable",
            };
        checks.insert(
            "login".into(),
            json!({"desktop": desktop_login, "android": android_login}),
        );
        checks.insert("config".into(), json!(path));
        checks.insert("send_enabled".into(), json!(settings.send_enabled));
        checks.insert(
            "idle_gate".into(),
            json!("off: reads, room opening and sends never wait for an idle screen"),
        );
        checks.insert("foreground".into(), native::foreground_probe());
        checks.insert("agent_only".into(), json!(settings.agent_only));
        checks.insert(
            "kakao_credentials_source".into(),
            json!(store.kakao().map(|(_, source)| source)),
        );
        #[cfg(target_os = "macos")]
        checks.insert(
            "native_ocr_timeout_ms".into(),
            json!(settings.native_ocr_timeout_ms),
        );
        return out(fmt, &json!(checks));
    }
    let platform = if cli.android {
        "android"
    } else {
        std::env::consts::OS
    };
    if cli.android && matches!(cli.verb, Verb::Start | Verb::Quit) {
        bail!("launch and close KakaoTalk on the phone");
    }
    if let Verb::Send {
        chat,
        text,
        file,
        draft,
        self_chat,
        ..
    } = &mut cli.verb
    {
        ensure!(!*self_chat || cli.android, "--self requires --android");
        ensure!(
            settings.send_enabled || *draft,
            "send is disabled; set send_enabled = true in config.toml"
        );
        if let Some(text) = text {
            *text = lines_as_lf(text);
            ensure!(
                sendable(text),
                "send needs a nonempty text of at most 4000 UTF-16 units, without control characters other than line breaks"
            );
            ensure!(
                !cli.android || !text.contains('\n'),
                "an Android send takes one line; send several lines from a Mac or Windows PC"
            );
        }
        ensure!(
            !cli.android || !*draft && file.is_empty(),
            "--draft and --file need KakaoTalk on a PC; an Android send does not have them"
        );
        ensure!(
            file.is_empty() || cfg!(windows),
            "--file works on Windows only; nothing was touched"
        );
        for path in file.iter_mut() {
            *path = readable_file(path)?;
        }
        ensure!(
            file.iter().all(|f| f.parent() == file[0].parent()),
            "KakaoTalk takes files of one folder at a time; put them in one folder or send each folder apart; nothing was touched"
        );
        ensure!(!normal(chat).is_empty(), "chat must not be empty");
    }
    ensure!(
        cli.android || !matches!(cli.verb, Verb::Friends | Verb::OpenChats),
        "friends and open-chats currently require --android"
    );
    let adb = if cli.android {
        Some(android::Device::open(cli.serial.as_deref())?)
    } else {
        None
    };
    let version = match &adb {
        Some(d) => d.version(),
        None => native::version(),
    };
    let p = profile(version.as_deref());
    if adb.is_none() && matches!(cli.verb, Verb::Read { .. } | Verb::Send { .. }) {
        let t = Instant::now();
        login::continue_if_needed(p, &store, idle, matches!(cli.verb, Verb::Read { .. }))?;
        timing::lap("login_check", t);
    }
    match cli.verb {
        Verb::Status { refresh_account } => {
            let status = if let Some(d) = &adb {
                d.status(&dir, refresh_account)?
            } else {
                let windows = native::windows();
                let (session_locked, out_of_sight) = app_session_view();
                let locked = session_locked
                    .or_else(|| native::idle_state().ok().map(|(unlocked, _)| !unlocked));
                let running = native::running() || windows.as_ref().is_ok_and(|v| !v.is_empty());
                let win = windows.as_ref().ok();
                let rooms = win.map(|v| v.iter().filter(|w| is_room(p, &w.title)).count());
                let login_title = win.is_some_and(|v| {
                    v.iter().any(|w| {
                        p.login.contains(&w.title.as_str())
                            || p.login_sheets.iter().any(|s| w.title.starts_with(s))
                    })
                });
                // Outside the app's Windows session, even the sign-in form is invisible.
                let blind = running && out_of_sight;
                let login_probe = login::status(p);
                let probe = login_probe["login_state"].as_str().unwrap_or("unconfirmed");
                let login_state = if blind {
                    "unknown"
                } else {
                    let login_form = login_title || native::login_required() || hidden_sign_in_form();
                    let mut chat_visible = rooms.is_some_and(|count| count > 0);
                    // An OCR miss on the header isn't a logout. Use the native
                    // list in the same app without opening a room or moving tabs.
                    #[cfg(any(windows, target_os = "macos"))]
                    if !chat_visible && !login_form && probe == "unconfirmed" {
                        chat_visible = win.is_some_and(|windows| {
                            windows.iter().any(|w| {
                                p.main.contains(&w.title.as_str()) && native::chat_list_shown(w)
                            })
                        });
                    }
                    login::desktop_state(probe, login_form, chat_visible)
                };
                let app_locked = login_state == "locked";
                let mut fields = json!({"running": running, "screen_locked": locked,
                    "login_window_detected": if blind { Value::Null } else {
                        json!(login_state == "signed_out")
                    },
                    "login_state": login_state,
                    "window_count": win.map(Vec::len), "open_room_count": rooms,
                    "window_error": windows.err().map(|e| e.to_string()), "send_layout_known": true,
                    "send_ready": !app_locked});
                if app_locked {
                    fields["instruction"] = json!(login::LOCK_MESSAGE);
                }
                if blind {
                    fields["login_unknown_reason"] = json!(
                        "KakaoTalk runs in another Windows session; run status in that session"
                    );
                }
                fields
            };
            let mut status = status;
            status["platform"] = json!(platform);
            status["version"] = json!(version);
            if adb.is_none() {
                if let Some(installed) = native::installed_version() {
                    let pending = version.as_deref() != Some(installed.as_str());
                    status["installed_version"] = json!(installed);
                    status["upgrade_pending"] = json!(pending);
                }
                let account = account::detect(index_dir, p.main, idle);
                let login_sheet = status["login_window_detected"].as_bool() == Some(true);
                let probe_signed = matches!(
                    status["login_state"].as_str(),
                    Some("signed_in" | "locked")
                );
                let running = status["running"].as_bool() == Some(true);
                let known = account["email"].is_string() || account["phone"].is_string();
                // The login probe outranks the stored-account guess: a sign-in form
                // is signed out even though the last account is still on disk. With
                // no probe answer, a running app with a stored account and no login
                // form is signed in (Windows can be tray-only with no window).
                status["signed_in"] = if status["login_state"] == "unknown" {
                    Value::Null
                } else if login_sheet {
                    json!(false)
                } else if probe_signed
                    || account["source"] == "more_pane"
                    || (platform == "windows" && running && known)
                {
                    json!(true)
                } else {
                    Value::Null
                };
                status["account"] = account;
            }
            out(fmt, &status)?;
        }
        Verb::Friends | Verb::OpenChats => {
            let device = adb.as_ref().context("select Android with --android")?;
            let result = if matches!(cli.verb, Verb::Friends) {
                json!({"friends": device.friends()?, "scope": "visible"})
            } else {
                json!({"open_chats": device.open_chats()?, "scope": "visible"})
            };
            out(fmt, &result)?;
        }
        Verb::Index { refresh } => {
            let android_index = adb
                .as_ref()
                .map(|d| index_dir.join(format!("android-{}", digest(d.serial().as_bytes()))));
            let index_dir = android_index.as_deref().unwrap_or(index_dir);
            let cached = if refresh {
                None
            } else {
                index::Index::read(index_dir)?
            };
            let reused = cached.is_some();
            let state = match cached {
                Some(value) => value,
                None => match &adb {
                    Some(device) => index::refresh_android(index_dir, device)?,
                    None => index::refresh(index_dir, p, &settings, idle)?,
                },
            };
            out(
                fmt,
                &json!({"cached": reused, "scanned": state.views(),
                "chats": state.count(index::Pane::Chat), "friends": state.count(index::Pane::Friend),
                "open_chats": state.count(index::Pane::OpenChat), "open_windows": state.count(index::Pane::Open)}),
            )?;
        }
        Verb::Chats { refresh } => {
            let mut note = None;
            let mut value = if let Some(d) = &adb {
                let rooms: BTreeSet<String> = d.chats()?.into_iter().collect();
                json!({"chats": rooms, "scope": "visible"})
            } else {
                let windows = native::windows()?;
                let mut rooms = Vec::new();
                for w in windows.iter().filter(|w| is_room(p, &w.title)) {
                    push_unique(&mut rooms, w.title.clone());
                }
                let open = rooms.len();
                // With no room window open the cached Chats list still answers, in
                // KakaoTalk's own order (newest first); --refresh re-reads it.
                let cached = if refresh {
                    Some(index::refresh(index_dir, p, &settings, idle)?)
                } else {
                    index::Index::read(index_dir).unwrap_or(None)
                };
                let listed = cached
                    .as_ref()
                    .map(index::Index::chat_names)
                    .unwrap_or_default();
                let listed_any = !listed.is_empty();
                for name in listed {
                    push_unique(&mut rooms, name);
                }
                let mut scope = match (listed_any, refresh) {
                    (true, true) => "open_windows_and_chat_list",
                    (true, false) => "open_windows_and_index",
                    (false, _) => "open_windows",
                };
                if !listed_any {
                    let visible = windows
                        .iter()
                        .find(|w| {
                            matches!(
                                w.title.as_str(),
                                "카카오톡" | "KakaoTalk" | "채팅" | "Chats"
                            )
                        })
                        .and_then(|w| native::capture(w).ok())
                        .and_then(|f| {
                            let result = ocr::native_lines(&f, settings.native_ocr_timeout_ms);
                            if result.is_none() {
                                note = Some(ocr::NATIVE_TIMEOUT);
                            }
                            result
                        })
                        .map(ocr::chat_names)
                        .unwrap_or_default();
                    if !visible.is_empty() {
                        scope = "open_windows_and_visible_rows";
                    }
                    for name in visible {
                        push_unique(&mut rooms, name);
                    }
                }
                json!({"chats": rooms, "scope": scope, "open_windows": open})
            };
            if let Some(note) = note {
                value["note"] = json!(note);
            }
            out(fmt, &value)?;
        }
        Verb::Start | Verb::Quit => {
            native::guard(0)?;
            let starting = matches!(cli.verb, Verb::Start);
            if starting {
                native::start()?;
            } else {
                native::quit()?;
            }
            out(
                fmt,
                &json!({"requested": if starting { "start" } else { "quit" }}),
            )?;
        }
        Verb::Read {
            chat,
            since_last,
            #[cfg(not(any(target_os = "macos", windows)))]
                since: _,
            #[cfg(any(target_os = "macos", windows))]
            since,
            watch,
            interval,
        } => {
            let chat = normal(&chat);
            ensure!(!chat.is_empty(), "chat must not be empty");
            let watch_fmt = if watch && fmt == Format::Json {
                Format::Jsonl
            } else {
                fmt
            };
            let scope = adb
                .as_ref()
                .map(|d| format!("android:{}", d.serial()))
                .unwrap_or_else(|| platform.into());
            let mut frame_hash = None;
            let mut resolved = None::<String>;
            let mut room_route = None;
            let mut last_note = None;
            let mut first = true;
            // A room this invocation opened for the read is closed again afterwards, also
            // when the read fails; a window the person already had open is left alone.
            let mut opened_here = CloseOnDrop(None);
            loop {
                let start = Instant::now();
                let mut phase = BTreeMap::new();
                #[cfg_attr(not(any(target_os = "macos", windows)), allow(unused_mut))]
                let mut coverage = None::<(usize, &'static str, bool)>;
                #[cfg_attr(not(any(target_os = "macos", windows)), allow(unused_mut))]
                let mut scope = scope.clone();
                #[cfg_attr(not(windows), allow(unused_mut))]
                let mut busy = false;
                let sample = if let Some(d) = &adb {
                    let ret = d.read(&chat)?;
                    phase.insert("uiautomator", start.elapsed().as_millis());
                    Some((ret, "android-uiautomator", None))
                } else {
                    let target = if let Some(title) = &resolved {
                        #[cfg_attr(not(windows), allow(unused_mut))]
                        let mut open = native::windows()?;
                        #[cfg(windows)]
                        open.extend(native::minimized());
                        read_target(p, &settings, title, open)?
                    } else {
                        let (window, route, source) =
                            index::resolve(p, &settings, index_dir, &chat, idle, true)?;
                        // An `open_` route means the room was already open before this run.
                        if !route.starts_with("open_") {
                            opened_here.0 = Some(window.clone());
                            // Windows 26.11 shows a just-opened room blank for a moment; a
                            // capture then read no text at all (2026-12-19).
                            #[cfg(windows)]
                            native::wait_drawn(&window);
                        }
                        resolved = Some(normal(&window.title));
                        room_route = Some((route, source));
                        window
                    };
                    phase.insert("locate", start.elapsed().as_millis());
                    phase.extend(timing::take());
                    #[cfg(target_os = "macos")]
                    let by_text = mac_history::read(
                        &target,
                        &settings,
                        &dir,
                        &scope,
                        resolved.as_deref().unwrap_or(&chat),
                        since,
                        since_last || watch,
                        &mut phase,
                    )?
                    .map(|sample| {
                        coverage = Some((sample.screens, sample.stop, sample.anchor_found));
                        (sample.rows, mac_history::PROVIDER, sample.note)
                    });
                    // The picture tells whether anything is new; a minimized room has none.
                    #[cfg(windows)]
                    let seen = watch
                        .then(|| native::capture(&target).ok())
                        .flatten()
                        .map(|frame| digest(frame.as_raw()));
                    #[cfg(windows)]
                    let unchanged = seen.is_some() && seen == frame_hash;
                    #[cfg(windows)]
                    let own = if room_route.is_some_and(|(_, source)| source == "self") {
                        Some(target.title.clone())
                    } else {
                        index::Index::own_name(index_dir)
                    };
                    #[cfg(windows)]
                    let mut reason = None;
                    #[cfg(windows)]
                    let by_text = if unchanged {
                        None
                    } else {
                        match win_history::read(
                            &target,
                            own.as_deref(),
                            &dir,
                            &scope,
                            resolved.as_deref().unwrap_or(&chat),
                            since,
                            since_last || watch,
                            first && opened_here.0.is_some(),
                            &mut phase,
                        )? {
                            Ok(sample) => {
                                frame_hash = seen;
                                coverage = Some((sample.screens, sample.stop, sample.anchor_found));
                                Some((sample.rows, win_history::PROVIDER, sample.note))
                            }
                            // The person is typing: the next round reads the same picture again.
                            Err(native::TYPING) if watch => {
                                busy = true;
                                None
                            }
                            Err(why) => {
                                reason = Some(why);
                                rapidocr::warm(&settings);
                                None
                            }
                        }
                    };
                    #[cfg(not(any(target_os = "macos", windows)))]
                    let by_text = None;
                    #[cfg(not(windows))]
                    let unchanged = false;
                    if by_text.is_some() || unchanged || busy {
                        by_text
                    } else {
                        // OCR needs a picture: a minimized room is shown behind the others for it.
                        #[cfg(windows)]
                        let shown = native::Shown::new(&target);
                        #[cfg(windows)]
                        let target = shown.as_ref().map_or(&target, |(_, window)| window).clone();
                        let capture_start = Instant::now();
                        let frame = native::capture(&target)?;
                        phase.insert("capture", capture_start.elapsed().as_millis());
                        let hash = digest(frame.as_raw());
                        #[cfg(any(target_os = "macos", windows))]
                        scope.push_str(":screen"); // Its cursor is another kind of hash.
                        if watch && frame_hash.as_ref() == Some(&hash) {
                            None
                        } else {
                            #[allow(unused_mut)]
                            let mut sample = ocr::read(frame, &target, &settings, p, &mut phase)?;
                            // No result on timeout: retry this image on the next watch sample.
                            if !sample.0.is_empty() {
                                frame_hash = Some(hash);
                            }
                            #[cfg(target_os = "macos")]
                            sample.2.get_or_insert(mac_history::SCREEN_NOTE);
                            #[cfg(windows)]
                            if let Some(why) = reason {
                                sample.2.get_or_insert(why);
                            }
                            Some(sample)
                        }
                    }
                };
                #[cfg(windows)]
                let sample = sample
                    .map(|(rows, by, note)| (rows, by, note.or_else(native::unchecked_note)));
                if let Some((mut rows, provider, note)) = sample {
                    let mut anchor_found = coverage.is_none_or(|(_, _, found)| found);
                    let chat = resolved.as_deref().unwrap_or(&chat);
                    if coverage.is_none() && (since_last || watch) {
                        (rows, anchor_found) = snapshot_new(&dir, &scope, chat, rows)?;
                    }
                    let missed_cursor = (since_last || watch) && !anchor_found;
                    if first
                        || !rows.is_empty()
                        || missed_cursor
                        || (note.is_some() && note != last_note)
                    {
                        phase.insert("total", start.elapsed().as_millis());
                        let mut value = json!({"chat": chat, "platform": platform, "provider": provider,
                            "messages": rows, "count": rows.len(), "timing_ms": phase, "anchor_found": anchor_found});
                        if let Some((screens, stop, _)) = coverage {
                            value["screens_read"] = json!(screens);
                            value["first_time"] =
                                json!(rows.iter().find_map(|r| r.time.as_deref()));
                            value["last_time"] =
                                json!(rows.iter().rev().find_map(|r| r.time.as_deref()));
                            value["stop_reason"] = json!(stop);
                        }
                        if let Some(note) = note {
                            value["note"] = json!(note);
                        }
                        if let Some((route, source)) = room_route {
                            value["room_resolution"] = json!(route);
                            value["room_match"] = json!(source);
                        }
                        out(watch_fmt, &value)?;
                        if missed_cursor {
                            bail!(
                                "previous line is not visible; no new messages emitted and cursor unchanged"
                            );
                        }
                    }
                    last_note = note;
                }
                first &= busy;
                if !watch {
                    break;
                }
                std::thread::sleep(Duration::from_secs(interval));
            }
            drop(opened_here);
        }
        Verb::Send {
            chat,
            text,
            file,
            draft,
            self_chat,
            require_open,
            ..
        } => {
            let chat = normal(&chat);
            let text = text.unwrap_or_default();
            if let Some(device) = &adb {
                let _slot = use_send_slots(&dir, &settings, 1)?;
                let report = if self_chat {
                    device.send_self(&chat, &text)?
                } else {
                    device.send(&chat, &text)?
                };
                return out(
                    fmt,
                    &json!({"chat": chat, "text": report.text, "route": report.route,
                    "appeared": report.appeared, "timing_ms": report.timing_ms}),
                );
            }
            // Files and a text are two messages: both slots are there before KakaoTalk is touched, so
            // the limit cannot stop the text after the files went.
            let slots = if draft || file.is_empty() {
                None
            } else {
                Some(use_send_slots(&dir, &settings, 1 + u32::from(!text.is_empty()))?)
            };
            // A minimized room is open: it comes back as it is, without a search.
            #[cfg(windows)]
            if !native::windows()?.iter().any(|w| exact_room(p, &chat, w, false)) {
                let mut same = native::minimized()
                    .into_iter()
                    .filter(|w| exact_room(p, &chat, w, false));
                if let Some(room) = same.next() {
                    ensure!(same.next().is_none(), native::SAME_NAME);
                    native::restore(&room)?;
                }
            }
            let mut exact = native::windows()?
                .into_iter()
                .filter(|w| exact_room(p, &chat, w, false));
            let w = match exact.next() {
                Some(w) => {
                    ensure!(
                        exact.next().is_none(),
                        "multiple windows have that exact title; refusing to send"
                    );
                    #[cfg(windows)]
                    ensure!(
                        !native::minimized().iter().any(|w| exact_room(p, &chat, w, false)),
                        native::SAME_NAME
                    );
                    w
                }
                None => {
                    ensure!(!require_open, "the verified room is no longer open; nothing sent");
                    // Send needs the room open, so open it the same way read does
                    // (indexed row click) and keep the exact-title guard afterwards.
                    let opened = index::resolve(p, &settings, &dir, &chat, idle, false)?.0;
                    ensure!(
                        exact_room(p, &chat, &opened, false),
                        "KakaoTalk opened a different room; open the exact chat before sending"
                    );
                    // Opening possibly raised the room, so re-read the window list
                    // and require the same exact title before typing.
                    let mut matches = native::windows()?
                        .into_iter()
                        .filter(|w| exact_room(p, &chat, w, false));
                    let only = matches.next().context("opened room disappeared")?;
                    ensure!(
                        matches.next().is_none(),
                        "multiple windows have that exact title; refusing to send"
                    );
                    ensure!(only.id == opened.id, "opened room changed; refusing to send");
                    opened
                }
            };
            native::guard(idle)?;
            let mut value = json!({"chat": chat});
            #[cfg(windows)]
            let mut files_sent = None;
            #[cfg(windows)]
            if !file.is_empty() {
                let names: Vec<String> = file
                    .iter()
                    .filter_map(|f| Some(f.file_name()?.to_string_lossy().into_owned()))
                    .collect();
                let copied = if draft {
                    None
                } else {
                    let sent = names.iter().map(|name| win_history::file_message(name)).collect();
                    RoomBefore::new(&w, sent)
                };
                let dialog = native::attach(&w, &file, idle)?;
                value["files"] = json!(names);
                value["dialog_file_count"] = json!(dialog.count);
                value["dialog_file_names"] = json!(dialog.names);
                if draft {
                    value["drafted"] = json!(true);
                    value["enter_dispatched"] = json!(false);
                    value["text_pending"] = json!(!text.is_empty());
                    value["note"] = json!(if text.is_empty() {
                        "nothing was sent; KakaoTalk's file dialog is open and waits for its send button"
                    } else {
                        "nothing was sent; KakaoTalk's file dialog is open and waits for its send button. The text is still to do: run send --draft with the text alone after that"
                    });
                    return out(fmt, &value);
                }
                dialog.send().map_err(|e| match text.is_empty() {
                    true => e,
                    false => anyhow::anyhow!("{e:#}. The text was not sent"),
                })?;
                let seen = copied.and_then(|copied| copied.arrived(&w, FILE_TIMEOUT));
                value["files_dispatched"] = json!(true);
                value["files_verified"] = json!(seen == Some(true));
                value["files_note"] = json!(match seen {
                    Some(true) => "seen_in_room_copy",
                    Some(false) => "no_new_message_seen",
                    None => "read_back_unavailable",
                });
                if text.is_empty() {
                    return out(fmt, &value);
                }
                files_sent = Some(seen == Some(true));
            }
            value["text"] = json!(text);
            if draft {
                native::send(&w, &text, true, idle)?;
                value["drafted"] = json!(true);
                value["enter_dispatched"] = json!(false);
                value["note"] =
                    json!("nothing was sent; the text is in the message field of the room");
                return out(fmt, &value);
            }
            let _slots = match slots {
                Some(slots) => slots,
                None => use_send_slots(&dir, &settings, 1)?,
            };
            let copied = RoomBefore::new(&w, vec![text.clone()]);
            // A delivery claim needs a before/after difference: capture the room
            // before Return and accept a read-back only from a frame that changed.
            let baseline = native::capture(&w).ok().map(|f| digest(f.as_raw()));
            let sent = native::send(&w, &text, false, idle);
            #[cfg(windows)]
            let sent = sent.map_err(|e| match files_sent {
                Some(seen) => text_failed_after_files(seen, &e),
                None => e,
            });
            sent?;
            let delivery =
                verify_delivery(&settings, p, &w, &text, baseline.as_deref(), copied.as_ref());
            value["enter_dispatched"] = json!(true);
            value["delivery_verified"] = json!(delivery.verified);
            value["delivery_note"] = json!(delivery.note);
            value["delivery_wait_ms"] = json!(delivery.waited_ms);
            out(fmt, &value)?;
        }
        Verb::Doctor | Verb::Keys { .. } | Verb::Login { .. } | Verb::Mcp { .. } | Verb::Setup { .. } => {
            unreachable!()
        }
    }
    Ok(())
}

/// Closes the room a read opened when the read ends, however it ends. Best effort: a
/// read is not turned into a failure by a window KakaoTalk already closed.
struct CloseOnDrop(Option<Window>);
impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if let Some(window) = self.0.take() {
            let _ = native::close_window(&window);
        }
    }
}

/// Windows: the lock state of KakaoTalk's session, and whether that session is not this
/// process's own (its windows cannot be seen from here). Elsewhere nothing is known here.
fn app_session_view() -> (Option<bool>, bool) {
    #[cfg(windows)]
    return native::app_session()
        .map_or((None, false), |(session, shared)| (native::session_locked(session), !shared));
    #[cfg(not(windows))]
    (None, false)
}

/// A sign-in form KakaoTalk keeps hidden in the tray (Windows); other platforms show theirs.
fn hidden_sign_in_form() -> bool {
    #[cfg(windows)]
    return native::sign_in_form_present();
    #[cfg(not(windows))]
    false
}

/// Add a room name once, comparing the folded form.
fn push_unique(rooms: &mut Vec<String>, name: String) {
    let key = fold(&name);
    if !key.is_empty() && !rooms.iter().any(|r| fold(r) == key) {
        rooms.push(name);
    }
}

/// Report a missing or stopped desktop app instead of returning an empty list.
fn desktop_ready(verb: &Verb) -> Result<()> {
    if !matches!(
        verb,
        Verb::Chats { .. }
            | Verb::Friends
            | Verb::OpenChats
            | Verb::Read { .. }
            | Verb::Send { .. }
            | Verb::Index { .. }
    ) {
        return Ok(());
    }
    if native::running() {
        return Ok(());
    }
    let hint = if adb_attached() {
        " An Android device is attached; add --android to use it."
    } else {
        ""
    };
    ensure!(
        native::installed(),
        "KakaoTalk is not installed on this computer; install it first{hint}"
    );
    anyhow::bail!("KakaoTalk is not running; start it with `katokbridge start`{hint}")
}
fn adb_attached() -> bool {
    std::process::Command::new("adb")
        .arg("devices")
        .output()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|line| line.ends_with("\tdevice"))
        })
        .unwrap_or(false)
}
fn main() {
    #[cfg(target_os = "macos")]
    if std::env::args_os().nth(1).as_deref()
        == Some(std::ffi::OsStr::new(native::VISION_WORKER_ARG))
    {
        std::process::exit(native::vision_worker_main().unwrap_or(1));
    }
    if let Err(e) = run() {
        eprintln!("katokbridge: {}", visible_text(&format!("{e:#}")));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_ignores_case_accents_and_spacing() {
        assert_eq!(fold("El Fenómeno"), fold("el  fenomeno"));
        assert_eq!(fold("홍길동"), fold(" 홍길동 "));
        assert_ne!(fold("Fenomeno"), fold("Fenok"));
    }

    #[test]
    fn folded_window_collision_is_refused_even_if_one_is_front() {
        let window = |title: &str, front| Window {
            id: 1,
            pid: 1,
            title: title.into(),
            rect: [0, 0, 500, 500],
            front,
        };
        let windows = vec![window("Café", true), window("Cafe", false)];
        assert!(read_target(&PROFILES[0], &Settings::default(), "cafe", windows).is_err());
    }

    #[test]
    fn read_back_verifies_only_the_newest_own_bubble() {
        let cases = [
            (readback_fixtures::MAC_WRAPPED_LINE, "회의는 3시에 회의실 B에서 합니다", true),
            (readback_fixtures::MAC_REPLY_AFTER, "지금 갑니다", true),
            (readback_fixtures::MAC_OLDER_IDENTICAL, "네", false),
            (readback_fixtures::MAC_OTHER_SAID_IT, "테스트 통과", false),
            (readback_fixtures::WINDOWS_SPACED_WRAP, "배포는 내일 아침에 합니다", true),
            (readback_fixtures::WINDOWS_UNKNOWN_SIDE, "참석합니다", false),
        ];
        for (raw, sent, want) in cases {
            let rows: Vec<Message> = serde_json::from_str(raw).expect("capture rows");
            assert_eq!(newest_own_line_is(&rows, sent), want, "sent: {sent}");
        }
        assert!(!newest_own_line_is(&[], "anything"));
        assert!(!newest_own_line_is(&serde_json::from_str::<Vec<Message>>(readback_fixtures::MAC_REPLY_AFTER).unwrap(), "  "));
    }

    #[test]
    fn files_and_text_take_both_slots_or_none() {
        let dir = std::env::temp_dir().join(format!("kakaocli-slots-test-{}", std::process::id()));
        let limits = |send_burst| Settings { send_interval_seconds: 60, send_burst, ..Settings::default() };
        let never = use_send_slots(&dir, &limits(1), 2).unwrap_err().to_string();
        assert!(never.contains("apart"), "{never}");
        // The refusals took nothing: after one message a pair no longer fits, a single one does.
        drop(use_send_slots(&dir, &limits(2), 1).unwrap());
        assert!(use_send_slots(&dir, &limits(2), 2).is_err());
        drop(use_send_slots(&dir, &limits(2), 1).unwrap());
        assert!(use_send_slots(&dir, &limits(2), 1).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn config_parses_and_rejects_invalid_values() {
        let dir = std::env::temp_dir().join(format!("kakaocli-config-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");

        std::fs::write(&path, "idle_seconds = 30\nsend_burst = 2\n").unwrap();
        let parsed = Settings::load(&path, false).unwrap();
        assert_eq!(parsed.idle_seconds, 30);
        assert_eq!(parsed.send_burst, 2);

        std::fs::write(&path, "send_burst = 0\n").unwrap();
        assert!(Settings::load(&path, false).is_err());

        // The idle rule is gone, so an older config that set any value still loads.
        std::fs::write(&path, "idle_seconds = 0\n").unwrap();
        assert_eq!(Settings::load(&path, false).unwrap().idle_seconds, 0);

        std::fs::write(&path, "idle_seconds = 30\nnot_a_key = true\n").unwrap();
        assert!(Settings::load(&path, false).is_err());

        std::fs::write(&path, "not toml").unwrap();
        assert!(Settings::load(&path, false).is_err());

        std::fs::remove_dir_all(&dir).ok();
    }
}

use crate::{Profile, Window, is_room, native};
use anyhow::{Context, Result};
use serde_json::{Value, json};

pub const APP_LOCKED: &str = "app_locked";
pub const LOCK_MESSAGE: &str = "카톡 잠김";

pub fn lock_title(title: &str) -> bool {
    matches!(
        title.trim(),
        "잠금모드" | "잠금 모드" | "Lock Mode" | "Lock mode" | "Locked"
    )
}

// The sign-in form also offers "잠금모드로 자동로그인". Only recognize a
// current lock, never that preference, a password hint or a secure edit alone.
#[cfg(any(windows, target_os = "macos", test))]
pub fn lock_text(compact: &str) -> bool {
    [
        "잠금모드상태입니다",
        "잠금모드입니다",
        "잠금모드를해제",
        "잠금모드해제",
        "잠금해제를위해",
        "잠금상태입니다",
        "카카오톡이잠겨",
        "kakaotalkislocked",
        "unlockkakaotalk",
        "enterlockmodepassword",
        "enterpintounlock",
        "enterpasswordtounlock",
    ]
    .iter()
    .any(|phrase| compact.contains(phrase))
}

#[cfg(any(windows, target_os = "macos", test))]
pub fn lock_prompt(title: &str, lines: &[crate::ocr::Line], compact: &str) -> bool {
    if [
        "qr코드로그인",
        "로그아웃되었습니다",
        "loggedout",
        "loginwithqr",
    ]
    .iter()
    .any(|s| compact.contains(s))
    {
        return false;
    }
    lock_title(title)
        || lock_text(compact)
        || (lines.iter().any(|l| lock_title(&l.text))
            && ["pin", "비밀번호", "password"]
                .iter()
                .any(|s| compact.contains(s)))
}

/// Require both the native PIN row and a current lock heading. A sign-in
/// preference or an account/password pair is not a lock prompt.
#[cfg(any(windows, test))]
pub fn split_pin_prompt(secure_edits: usize, plain_edits: usize, heading: &str) -> bool {
    if secure_edits != 4 || plain_edits != 0 {
        return false;
    }
    let compact = heading.to_lowercase().replace(char::is_whitespace, "");
    // Windows OCR read the real heading's "입니다" as "임 니 다". Accept that
    // exact variant only beside the verified four secure numeric edits.
    lock_text(&compact) || compact.contains("잠금모드상태임니다")
}

/// A four-cell PIN is one horizontal row. Win32 enumeration order need not
/// match the order of the digits, including on monitors left of the primary.
#[cfg(any(windows, test))]
pub fn pin_row<T>(mut cells: [(T, [i32; 4]); 4], bounds: [i32; 4]) -> Option<[T; 4]> {
    cells.sort_by_key(|(_, r)| r[0]);
    let [left, top, width, height] = bounds;
    let [_, y0, _, h0] = cells[0].1;
    let mut edge = left;
    for &(_, [x, y, w, h]) in &cells {
        if w <= 0
            || h <= 0
            || x < edge
            || y < top
            || y.checked_add(h)? > top.checked_add(height)?
            || (y - y0).abs() > h0 / 4
            || (h - h0).abs() > h0 / 4
        {
            return None;
        }
        edge = x.checked_add(w)?;
    }
    (edge <= left.checked_add(width)?).then(|| cells.map(|(field, _)| field))
}

struct State {
    name: &'static str,
    confirm: Option<(Window, [f64; 2])>,
    form: Option<Window>,
}
impl State {
    fn new(name: &'static str) -> Self {
        Self {
            name,
            confirm: None,
            form: None,
        }
    }
    fn json(&self) -> Value {
        let instruction = match self.name {
            APP_LOCKED => LOCK_MESSAGE,
            "other_device_confirmation_required" => {
                "Use login --confirm-logout to sign out the other computer and continue here."
            }
            "device_verification_required" => "Approve this computer in KakaoTalk on your phone.",
            "credentials_required" => {
                "Run katokbridge keys set kakao, configure key_files, or sign in directly in KakaoTalk."
            }
            "unconfirmed" => "Inspect the KakaoTalk window and run login again after sign-in.",
            _ => "",
        };
        json!({"login_state": self.name, "signed_in": matches!(self.name, "signed_in" | APP_LOCKED), "instruction": instruction})
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn probe(p: &Profile) -> State {
    if !native::running() {
        return State::new("not_running");
    }
    let Ok(mut windows) = native::login_windows() else {
        return State::new("unconfirmed");
    };
    // On macOS the main window changes title without changing its window ID.
    if let Some(w) = windows.iter().find(|w| lock_title(&w.title)) {
        return State {
            form: Some(w.clone()),
            ..State::new(APP_LOCKED)
        };
    }
    if cfg!(target_os = "macos") {
        windows.sort_by_key(|w| !p.login.contains(&w.title.as_str()));
    }
    let mut state = State::new("unconfirmed");
    for w in windows
        .iter()
        .filter(|w| {
            w.front || p.main.contains(&w.title.as_str()) || p.login.contains(&w.title.as_str())
        })
        .take(5)
    {
        if !w.title.is_empty()
            && !p.main.contains(&w.title.as_str())
            && !p.login.contains(&w.title.as_str())
            && !p.login_sheets.iter().any(|s| w.title.starts_with(s))
        {
            continue;
        }
        #[cfg(windows)]
        if native::split_pin_locked(w) {
            return State {
                form: Some(w.clone()),
                ..State::new(APP_LOCKED)
            };
        }
        #[cfg(target_os = "macos")]
        let controls = native::login_controls(w);
        #[cfg(windows)]
        let controls = None;
        let Some(lines) = controls.or_else(|| {
            native::capture(w)
                .ok()
                .and_then(|im| crate::ocr::native_lines(&im, 2000))
        }) else {
            if p.login.contains(&w.title.as_str()) {
                state = State {
                    form: Some(w.clone()),
                    ..State::new("credentials_required")
                };
            }
            continue;
        };
        let compact: String = lines
            .iter()
            .flat_map(|l| l.text.chars())
            .filter(|c| !c.is_whitespace())
            .collect::<String>()
            .to_lowercase();
        let has = |phrases: &[&str]| phrases.iter().any(|s| compact.contains(s));
        if has(&[
            "다른기기에서로그인",
            "alreadyloggedinonanotherdevice",
            "loggedinanotherdevice",
        ]) && has(&["로그아웃하고", "강제로그아웃", "logoutand", "signoutand"])
        {
            let mut buttons = lines.iter().filter(|line| {
                matches!(line.text.trim(), "확인" | "OK" | "Confirm")
                    && (cfg!(target_os = "macos") && p.login.contains(&w.title.as_str())
                        || line.rect[1] > 0.65)
            });
            let confirm = buttons
                .next()
                .filter(|_| buttons.next().is_none())
                .map(|b| {
                    (
                        w.clone(),
                        [
                            f64::from(b.rect[0] + b.rect[2] / 2.0),
                            f64::from(b.rect[1] + b.rect[3] / 2.0),
                        ],
                    )
                });
            return State {
                name: "other_device_confirmation_required",
                confirm,
                form: None,
            };
        }
        if has(&[
            "기기인증",
            "보안인증",
            "내pc인증",
            "deviceverification",
            "인증번호",
        ]) {
            return State::new("device_verification_required");
        }
        if lock_prompt(&w.title, &lines, &compact) {
            return State {
                form: Some(w.clone()),
                ..State::new(APP_LOCKED)
            };
        }
        if p.login.contains(&w.title.as_str())
            || has(&["비밀번호", "password", "qr코드로그인", "로그아웃되었습니다"])
        {
            if !w.title.is_empty() {
                return State {
                    form: Some(w.clone()),
                    ..State::new("credentials_required")
                };
            }
            state = State::new("credentials_required");
        }
        if lines.iter().any(|l| {
            l.rect[1] < 0.26 && matches!(l.text.trim(), "친구" | "채팅" | "Friends" | "Chats")
        }) {
            state = State::new("signed_in");
        }
    }
    if windows.iter().any(|w| is_room(p, &w.title)) {
        State::new("signed_in")
    } else {
        state
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn probe(_: &Profile) -> State {
    State::new("unsupported")
}

pub fn status(p: &Profile) -> Value {
    probe(p).json()
}

/// Status reports the session, not the next action of the interactive login
/// command. A real lock or login form outranks a window left open behind it.
pub fn desktop_state(probe: &str, login_form: bool, chat_visible: bool) -> &str {
    if probe == APP_LOCKED {
        "locked"
    } else if login_form
        || matches!(
            probe,
            "credentials_required"
                | "other_device_confirmation_required"
                | "device_verification_required"
        )
    {
        "signed_out"
    } else if chat_visible {
        "signed_in"
    } else {
        probe
    }
}
// Submit at most once. Only an observed return to the signed-in UI may
// resume a read; never turn an unsuccessful unlock into a sign-in attempt.
#[cfg(any(windows, target_os = "macos"))]
fn unlock(p: &Profile, state: State, store: &crate::keys::Store, idle: u64) -> Result<State> {
    let Some(window) = &state.form else {
        return Ok(state);
    };
    if !native::unlock(window, store, idle).context(LOCK_MESSAGE)? {
        return Ok(state);
    }
    let start = std::time::Instant::now();
    loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let next = probe(p);
        // On Windows 26.11 the chat list can be visible even when OCR misses its header.
        #[cfg(windows)]
        if next.name == "unconfirmed"
            && native::windows().is_ok_and(|windows| {
                windows.iter().any(|w| {
                    w.pid == window.pid
                        && p.main.contains(&w.title.as_str())
                        && native::chat_list_shown(w)
                })
            })
        {
            return Ok(State::new("signed_in"));
        }
        if !matches!(next.name, APP_LOCKED | "unconfirmed") {
            return Ok(next);
        }
        if start.elapsed() >= std::time::Duration::from_secs(4) {
            return Ok(next);
        }
    }
}

pub fn continue_if_needed(
    p: &Profile,
    store: &crate::keys::Store,
    idle: u64,
    read: bool,
) -> Result<()> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let Ok(windows) = native::windows() else {
            return Ok(());
        };
        if windows.is_empty()
            || !windows
                .iter()
                .any(|w| p.login.contains(&w.title.as_str()) || lock_title(&w.title))
                && (!cfg!(windows)
                    || windows.iter().any(|w| is_room(p, &w.title)) && !native::login_required())
        {
            return Ok(());
        }
        // Reading the main window by OCR took 0.6 s on every read; a visible chat list
        // with no password field already shows a signed-in app.
        #[cfg(windows)]
        if !windows.iter().any(|w| lock_title(&w.title))
            && windows
                .iter()
                .any(|w| p.main.contains(&w.title.as_str()) && native::chat_list_shown(w))
        {
            return Ok(());
        }
        let state = probe(p);
        if state.name == APP_LOCKED {
            anyhow::ensure!(
                read && unlock(p, state, store, idle)?.name == "signed_in",
                "{LOCK_MESSAGE}"
            );
            return Ok(());
        }
        if matches!(
            state.name,
            "credentials_required"
                | "other_device_confirmation_required"
                | "device_verification_required"
        ) {
            let result = run(p, store, false, idle, 45, false)?;
            anyhow::ensure!(
                result["login_state"] == "signed_in",
                "KakaoTalk sign-in needed; run katokbridge login: {}",
                result["instruction"]
                    .as_str()
                    .unwrap_or("complete sign-in in the app")
            );
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = (p, store, idle, read);
    Ok(())
}

pub fn run(
    p: &Profile,
    store: &crate::keys::Store,
    confirm_logout: bool,
    idle: u64,
    wait_seconds: u64,
    activate: bool,
) -> Result<Value> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        if !native::running() {
            native::guard(idle)?;
            native::start()?;
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        use std::time::{Duration, Instant};
        let start = Instant::now();
        let mut submitted = false;
        let mut confirmed = false;
        let mut verification = false;
        loop {
            let state = probe(p);
            match state.name {
                "signed_in" => return Ok(state.json()),
                APP_LOCKED => return Ok(unlock(p, state, store, idle)?.json()),
                "credentials_required" if !submitted && !confirmed => {
                    let Some((form, (creds, _))) = state.form.as_ref().zip(store.kakao()) else {
                        return Ok(state.json());
                    };
                    native::login_fill(form, &creds, idle, activate)?;
                    submitted = true;
                }
                "other_device_confirmation_required" if !confirm_logout => return Ok(state.json()),
                "other_device_confirmation_required" if !confirmed => {
                    let (window, xy) = state
                        .confirm
                        .as_ref()
                        .context("KakaoTalk's confirmation button is not verifiable")?;
                    native::login_click(window, *xy, if submitted { 0 } else { idle }, activate)?;
                    confirmed = true;
                }
                "device_verification_required" if !verification => {
                    eprintln!(
                        "katokbridge: approve this computer in KakaoTalk on your phone; waiting up to {wait_seconds} seconds"
                    );
                    verification = true;
                }
                _ if !submitted && !confirmed && !verification => return Ok(state.json()),
                _ => {}
            }
            if start.elapsed() >= Duration::from_secs(wait_seconds) {
                return Ok(state.json());
            }
            std::thread::sleep(Duration::from_millis(450));
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (p, store, confirm_logout, idle, wait_seconds, activate);
        anyhow::bail!("desktop login is supported on macOS and Windows only")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_prefers_the_live_session_to_an_inconclusive_header() {
        assert_eq!(desktop_state("unconfirmed", false, true), "signed_in");
        assert_eq!(desktop_state("unconfirmed", false, false), "unconfirmed");
        assert_eq!(desktop_state("unconfirmed", true, false), "signed_out");
        assert_eq!(desktop_state("signed_in", true, true), "signed_out");
        assert_eq!(desktop_state(APP_LOCKED, true, true), "locked");
        assert_eq!(
            desktop_state("credentials_required", false, false),
            "signed_out"
        );
        assert_eq!(desktop_state("not_running", false, false), "not_running");
    }

    #[test]
    fn split_pin_requires_one_ordered_row_inside_the_window() {
        let bounds = [-220, 0, 220, 300];
        let mut cells = [3, 1, 0, 2].map(|i| (i, [-200 + i * 40, 90, 34, 40]));
        assert_eq!(pin_row(cells, bounds), Some([0, 1, 2, 3]));
        for invalid in [
            [-160, 90, 34, 40],
            [-80, 140, 34, 40],
            [-25, 90, 34, 40],
            [-80, 90, 0, 0],
        ] {
            cells[0].1 = invalid;
            assert_eq!(pin_row(cells, bounds), None);
        }
    }

    #[test]
    fn lock_is_not_a_room_or_a_signed_out_session() {
        assert!(!is_room(crate::profile(None), "잠금모드"));
        assert!(lock_prompt("잠금모드", &[], ""));
        assert!(lock_prompt(
            "카카오톡",
            &[],
            "잠금모드상태입니다.비밀번호확인"
        ));
        assert!(lock_prompt("KakaoTalk", &[], "enterpintounlock"));
        let value = State::new(APP_LOCKED).json();
        assert_eq!(value["instruction"], "카톡 잠김");
        assert_eq!(value["signed_in"], true);
    }

    #[test]
    fn observed_windows_pin_screen_is_locked_not_signed_out() {
        let fixture: Value = serde_json::from_str(include_str!(
            "login_fixtures/windows_four_cell_lock.json"
        ))
        .unwrap();
        let locked = &fixture["lock"];
        let edits = locked["edits"].as_array().unwrap();
        assert!(edits.iter().all(|e| e["role"] == "Edit" && e["offscreen"] == false));
        assert_eq!(edits.iter().filter(|e| e["disabled"] == false).count(), 1);
        let heading = locked["heading"].as_str().unwrap();
        let native_ocr = locked["native_ocr"].as_str().unwrap();
        assert!(split_pin_prompt(edits.len(), 0, heading));
        assert!(split_pin_prompt(edits.len(), 0, native_ocr));
        assert!(!split_pin_prompt(0, 2, native_ocr));
        assert_eq!(desktop_state(APP_LOCKED, true, false), "locked");
        let sign_in = &fixture["sign_in_control"];
        let fields = usize::try_from(sign_in["edit_count"].as_u64().unwrap()).unwrap();
        let preference = sign_in["heading"].as_str().unwrap();
        assert!(!split_pin_prompt(fields - 1, 1, preference));
        assert!(!split_pin_prompt(fields - 1, 1, heading));
        assert!(!split_pin_prompt(edits.len(), 0, preference));
    }

    #[test]
    fn login_preferences_and_verification_are_not_locks() {
        for text in [
            "비밀번호잠금모드로자동로그인",
            "다른기기에서로그인하여로그아웃되었습니다",
            "보안인증번호",
            "loginwithqr",
            "password",
        ] {
            assert!(!lock_prompt("카카오톡", &[], text));
        }
        assert_eq!(
            State::new("credentials_required").json()["signed_in"],
            false
        );
    }
}

use crate::{Profile, Window, is_room, native};
use anyhow::{Context, Result};
use serde_json::{Value, json};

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
            "other_device_confirmation_required" => {
                "Use login --confirm-logout to sign out the other computer and continue here."
            }
            "device_verification_required" => "Approve this computer in KakaoTalk on your phone.",
            "credentials_required" => {
                "Run kakaocli keys set kakao, configure key_files, or sign in directly in KakaoTalk."
            }
            "unconfirmed" => "Inspect the KakaoTalk window and run login again after sign-in.",
            _ => "",
        };
        json!({"login_state": self.name, "signed_in": self.name == "signed_in", "instruction": instruction})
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
pub fn continue_if_needed(p: &Profile, store: &crate::keys::Store, idle: u64) -> Result<()> {
    #[cfg(any(windows, target_os = "macos"))]
    {
        let Ok(windows) = native::windows() else {
            return Ok(());
        };
        if windows.is_empty()
            || !windows.iter().any(|w| p.login.contains(&w.title.as_str()))
                && (!cfg!(windows) || windows.iter().any(|w| is_room(p, &w.title)))
        {
            return Ok(());
        }
        // Reading the main window by OCR took 0.6 s on every read; a visible chat list
        // with no password field already shows a signed-in app.
        #[cfg(windows)]
        if windows
            .iter()
            .any(|w| p.main.contains(&w.title.as_str()) && native::chat_list_shown(w))
        {
            return Ok(());
        }
        let state = probe(p);
        if matches!(
            state.name,
            "credentials_required"
                | "other_device_confirmation_required"
                | "device_verification_required"
        ) {
            let result = run(p, store, false, idle, 45, false)?;
            anyhow::ensure!(
                result["signed_in"] == true,
                "KakaoTalk sign-in needed; run kakaocli login: {}",
                result["instruction"]
                    .as_str()
                    .unwrap_or("complete sign-in in the app")
            );
        }
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = (p, store, idle);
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
                        "kakaocli: approve this computer in KakaoTalk on your phone; waiting up to {wait_seconds} seconds"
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

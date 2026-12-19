//! Which KakaoTalk account is signed in on this PC.
//!
//! The account is read from the app, never from a chat history: macOS reads the
//! 더보기 pane's profile block over Accessibility, returning to the pane it opened from;
//! Windows reads the account list the app stores beside its own user folders.
//! The last successful read is cached per config directory (one per device when
//! the CLI is installed on that device) so `status` answers when the app is
//! closed or the screen is busy.
use crate::{native, state_file};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{Read, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const CACHE: &str = "account.json";
const MAX_STALE_SECONDS: u64 = 7 * 24 * 60 * 60;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Account {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    read_at: u64,
}
impl Account {
    fn fresh(&self) -> bool {
        now().saturating_sub(self.read_at) < MAX_STALE_SECONDS
    }
    fn known(&self) -> bool {
        self.name.is_some() || self.email.is_some() || self.phone.is_some()
    }
    fn value(&self, cached: bool) -> Value {
        let mut value = json!({
            "name": self.name,
            "email": self.email,
            "phone": self.phone,
            "source": self.source,
            "read_at": self.read_at,
        });
        if cached {
            value["cached"] = json!(true);
        }
        value
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
fn read(dir: &Path) -> Option<Account> {
    let mut raw = String::new();
    std::fs::File::open(dir.join(CACHE))
        .ok()?
        .take(8192)
        .read_to_string(&mut raw)
        .ok()?;
    serde_json::from_str(&raw).ok()
}
fn write(dir: &Path, account: &Account) {
    let Ok(raw) = serde_json::to_string(account) else {
        return;
    };
    if let Ok(mut f) = state_file(dir, CACHE) {
        let _ = (|| -> std::io::Result<()> {
            f.set_len(0)?;
            f.write_all(raw.as_bytes())?;
            f.sync_data()
        })();
    }
}

/// The signed-in account's name from the last read, if any.
pub fn name(dir: &Path) -> Option<String> {
    read(dir)?.name.filter(|name| !name.trim().is_empty())
}

/// Report the signed-in account. Re-reads the app only when the cache is empty
/// or stale, so a status call does not touch the desktop every time.
pub fn detect(dir: &Path, main_titles: &[&str], idle: u64) -> Value {
    let cached = read(dir);
    if let Some(account) = &cached
        && account.fresh()
        && account.name.is_some()
    {
        return account.value(true);
    }
    let previous = cached.unwrap_or_default();
    let Some((name, email, phone, source)) = native::account(main_titles, idle) else {
        return if previous.known() {
            previous.value(true)
        } else {
            Value::Null
        };
    };
    let account = Account {
        name: name.or(previous.name),
        email: email.or(previous.email),
        phone: phone.or(previous.phone),
        source: Some(source.into()),
        read_at: now(),
    };
    write(dir, &account);
    account.value(false)
}

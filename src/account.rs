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
pub fn is_email(value: &str) -> bool {
    value.split_once('@').is_some_and(|(local, domain)| {
        !local.is_empty()
            && !domain.is_empty()
            && !domain.contains('@')
            && !value.chars().any(|c| c.is_whitespace() || c.is_control())
    })
}

pub fn is_phone(value: &str) -> bool {
    let number = value.strip_prefix('+').unwrap_or(value);
    number
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '(' | ')' | '.'))
        && (7..=15).contains(&number.bytes().filter(u8::is_ascii_digit).count())
}

// The last login token is an identifier, not necessarily the phone key in
// login_list.dat. Only a matching phone -> email pair identifies a second field.
#[cfg(any(windows, test))]
pub fn pc_login(last: &str, list: &str) -> Option<(Option<String>, Option<String>)> {
    let id = last.split('|').nth(1)?.trim();
    if is_email(id) {
        return Some((Some(id.to_owned()), None));
    }
    if !is_phone(id) {
        return None;
    }
    let mut tokens = list.split('|').map(str::trim);
    let email = tokens
        .find(|token| *token == id)
        .and_then(|_| tokens.next())
        .filter(|token| is_email(token))
        .map(str::to_owned);
    Some((email, Some(id.to_owned())))
}

impl Account {
    // Old caches can hold an email in phone, including on the cached-only path.
    fn normalized(mut self) -> Self {
        let email = self.email.take();
        let phone = self.phone.take();
        let fields = [email.as_deref(), phone.as_deref()];
        let mut contacts = fields.into_iter().flatten().map(str::trim);
        self.email = contacts.clone().find(|s| is_email(s)).map(str::to_owned);
        self.phone = contacts.find(|s| is_phone(s)).map(str::to_owned);
        self
    }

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
    serde_json::from_str(&raw).ok().map(Account::normalized)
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
    // Do not fill a missing contact from a different account's last login.
    let same = (email.is_some() && email == previous.email)
        || (phone.is_some() && phone == previous.phone);
    let previous = if same { previous } else { Account::default() };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pc_login_uses_the_identifier_format_not_its_position() {
        let mail = "user@example.test";
        let phone = "+1 (202) 555-0100";
        let list = format!("|{phone}|{mail}|");
        let (e, p) = pc_login(&format!("|{mail}|"), &list).unwrap();
        assert_eq!((e.as_deref(), p.as_deref()), (Some(mail), None));
        let (e, p) = pc_login(&format!("|{phone}|"), &list).unwrap();
        assert_eq!((e.as_deref(), p.as_deref()), (Some(mail), Some(phone)));
        assert!(pc_login("|invalid|", &list).is_none());
        assert!(pc_login("|not@|", &list).is_none());
    }

    #[test]
    fn stale_phone_slot_is_repaired_before_reuse() {
        let mut account = Account {
            phone: Some("user@example.test".into()),
            ..Account::default()
        }
        .normalized();
        assert!(account.phone.is_none());
        assert!(account.email.is_some());
        account.phone = Some("010-0000-0000".into());
        assert_eq!(account.clone().normalized().phone, account.phone);
    }
}

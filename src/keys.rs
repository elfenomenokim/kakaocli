use anyhow::{Context, Result, ensure};
use clap::{Subcommand, ValueEnum};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum Kind {
    Gemini,
    Jev,
    Kakao,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Gemini => "gemini",
            Self::Jev => "jev",
            Self::Kakao => "kakao",
        }
    }
}

#[derive(Subcommand)]
pub enum Action {
    /// Prompt for a key without echoing it.
    Set {
        #[arg(value_enum)]
        provider: Kind,
    },
    /// List effective key sources, not values.
    List,
    /// Remove a stored key; environment and configured files are not changed.
    Remove {
        #[arg(value_enum)]
        provider: Kind,
    },
}

#[derive(Clone)]
pub struct Credential {
    pub value: String,
    pub source: &'static str,
}

#[derive(Clone, Default)]
pub struct Keys {
    pub gemini: Option<Credential>,
    pub decision: Option<Credential>,
    pub jev: Option<Credential>,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct KakaoCredentials {
    pub id: String,
    pub password: String,
}
impl KakaoCredentials {
    fn valid(&self) -> bool {
        [&self.id, &self.password].into_iter().all(|s| {
            !s.trim().is_empty()
                && s.encode_utf16().count() <= 250
                && !s.chars().any(char::is_control)
        })
    }
}

pub struct Store {
    dir: PathBuf,
    files: Vec<PathBuf>,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

fn file_value(file: &Path, name: &str) -> Option<String> {
    let reader = BufReader::new(fs::File::open(file).ok()?);
    reader.lines().map_while(Result::ok).find_map(|line| {
        let (lhs, val) = line.trim().split_once('=')?;
        let lhs = lhs.strip_prefix("export ").unwrap_or(lhs).trim();
        if lhs != name {
            return None;
        }
        let val = val.trim();
        let val = val
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .or_else(|| val.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
            .unwrap_or(val)
            .trim();
        (!val.is_empty()).then(|| val.to_owned())
    })
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn entry(kind: Kind) -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new("katokbridge", kind.name())
}

/// Where the tool kept a key while it was called kakaocli (until 0.1.13).
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn old_entry(kind: Kind) -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new("kakaocli", kind.name())
}

fn secure_get(kind: Kind) -> Option<String> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        [entry(kind), old_entry(kind)]
            .into_iter()
            .find_map(|slot| slot.ok()?.get_password().ok().filter(|v| !v.trim().is_empty()))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = kind;
        None
    }
}

fn secure_set(kind: Kind, value: &str) -> bool {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        entry(kind)
            .and_then(|slot| slot.set_password(value))
            .is_ok()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = (kind, value);
        false
    }
}

fn secure_remove(kind: Kind) -> Result<bool> {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    {
        let mut removed = false;
        for slot in [entry(kind), old_entry(kind)] {
            match slot.and_then(|slot| slot.delete_credential()) {
                Ok(()) => removed = true,
                Err(keyring::Error::NoEntry) => {}
                Err(_) => anyhow::bail!("credential store could not confirm removal"),
            }
        }
        Ok(removed)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    {
        let _ = kind;
        Ok(false)
    }
}

fn private_get(path: &Path) -> Option<String> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > 8192 {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return None;
        }
    }
    fs::read_to_string(path)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[cfg(windows)]
fn make_private(path: &Path, file: &fs::File) -> Result<()> {
    crate::native::make_private_key_file(path, file)
}

#[cfg(unix)]
fn make_private(_: &Path, file: &fs::File) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(())
}

fn erase(path: &Path) -> Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Expand `~` against the given home and resolve relative paths against `dir`.
fn resolve_files(files: &[PathBuf], dir: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    files
        .iter()
        .flat_map(|file| {
            if let Ok(rest) = file.strip_prefix("~") {
                home.map(|home| home.join(rest))
            } else if file.is_absolute() {
                Some(file.clone())
            } else {
                Some(dir.join(file))
            }
        })
        .collect()
}

impl Store {
    pub fn new(config: &Path, files: &[PathBuf]) -> Self {
        let dir = config
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_owned();
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from);
        let files = resolve_files(files, &dir, home.as_deref());
        Self { dir, files }
    }

    fn fallback(&self, kind: Kind) -> PathBuf {
        self.dir.join(format!("key-{}", kind.name()))
    }

    pub fn load(&self) -> Keys {
        let from_files = |vars: &[&str]| {
            self.files
                .iter()
                .find_map(|path| vars.iter().find_map(|n| file_value(path, n)))
        };
        let from_env = |vars: &[&str]| vars.iter().find_map(|&n| env(n));
        let stored = |kind| {
            secure_get(kind)
                .map(|value| Credential {
                    value,
                    source: "credential_store",
                })
                .or_else(|| {
                    private_get(&self.fallback(kind)).map(|value| Credential {
                        value,
                        source: "private_file",
                    })
                })
        };
        let gemini_vars = ["GEMINI_API_KEY", "GEMINI_API_KEYS"];
        let jev_vars = ["TYPESAFE_API_KEY", "JEV_API_KEY"];
        let excluded = env("GEMINI_API_KEY_EXCLUDE")
            .or_else(|| from_files(&["GEMINI_API_KEY_EXCLUDE"]))
            .unwrap_or_default();
        let primary = |value: String| {
            value
                .split(',')
                .map(str::trim)
                .find(|v| !v.is_empty() && !excluded.split(',').any(|x| x.trim() == *v))
                .map(str::to_owned)
        };
        let gemini = gemini_vars
            .iter()
            .find_map(|name| env(name).and_then(primary))
            .map(|value| Credential {
                value,
                source: "environment",
            })
            .or_else(|| stored(Kind::Gemini))
            .or_else(|| {
                self.files
                    .iter()
                    .find_map(|path| {
                        gemini_vars
                            .iter()
                            .find_map(|name| file_value(path, name).and_then(primary))
                    })
                    .map(|value| Credential {
                        value,
                        source: "key_file",
                    })
            });
        let decision = env("GEMINI_DECISION_API_KEY")
            .map(|value| Credential {
                value,
                source: "environment",
            })
            .or_else(|| {
                gemini
                    .as_ref()
                    .filter(|v| v.source != "key_file")
                    .map(|v| Credential {
                        value: v.value.clone(),
                        source: v.source,
                    })
            })
            .or_else(|| {
                from_files(&["GEMINI_DECISION_API_KEY"]).map(|value| Credential {
                    value,
                    source: "key_file",
                })
            })
            .or_else(|| {
                gemini.as_ref().map(|v| Credential {
                    value: v.value.clone(),
                    source: v.source,
                })
            });
        let jev = from_env(&jev_vars)
            .map(|value| Credential {
                value,
                source: "environment",
            })
            .or_else(|| stored(Kind::Jev))
            .or_else(|| {
                from_files(&jev_vars).map(|value| Credential {
                    value,
                    source: "key_file",
                })
            });
        Keys {
            gemini,
            decision,
            jev,
        }
    }

    pub fn kakao(&self) -> Option<(KakaoCredentials, &'static str)> {
        let id_vars = ["KAKAOTALK_ID"];
        let password_vars = ["KAKAOTALK_PASSWORD"];
        let pair = |find: &dyn Fn(&str) -> Option<String>| -> Option<KakaoCredentials> {
            let creds = KakaoCredentials {
                id: id_vars.iter().find_map(|n| find(n))?,
                password: password_vars.iter().find_map(|n| find(n))?,
            };
            creds.valid().then_some(creds)
        };
        pair(&env)
            .map(|c| (c, "environment"))
            .or_else(|| {
                secure_get(Kind::Kakao)
                    .and_then(|s| serde_json::from_str::<KakaoCredentials>(&s).ok())
                    .filter(KakaoCredentials::valid)
                    .map(|c| (c, "credential_store"))
            })
            .or_else(|| {
                self.files
                    .iter()
                    .find_map(|f| pair(&|n| file_value(f, n)))
                    .map(|c| (c, "key_file"))
            })
    }

    #[cfg(any(windows, target_os = "macos"))]
    pub fn unlock_pin(&self) -> Option<String> {
        const KEY: &str = "KAKAOTALK_PIN";
        env(KEY)
            .or_else(|| self.files.iter().find_map(|f| file_value(f, KEY)))
            .filter(|pin| (4..=8).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit()))
    }

    /// A PIN and an account password are not interchangeable. Never try one
    /// as a fallback for the other, or for an unrecognized prompt.
    #[cfg(any(windows, target_os = "macos"))]
    pub fn unlock_secret(&self, prompt: &str) -> Option<String> {
        let prompt = prompt.to_lowercase().replace(char::is_whitespace, "");
        if prompt.contains("pin") || prompt.contains("간편비밀번호") {
            return self.unlock_pin();
        }
        if prompt.contains("비밀번호") || prompt.contains("password") {
            return self.kakao().map(|(creds, _)| creds.password);
        }
        None
    }

    pub fn run(&self, action: Action) -> Result<Value> {
        match action {
            Action::List => {
                let keys = self.load();
                Ok(json!({
                    "gemini":source(&keys.gemini).unwrap_or("missing"),
                    "gemini_decision":source(&keys.decision).unwrap_or("missing"),
                    "jev":source(&keys.jev).unwrap_or("missing"),
                    "kakao":self.kakao().map(|(_,s)| s).unwrap_or("missing")
                }))
            }
            Action::Set {
                provider: Kind::Kakao,
            } => {
                let creds = KakaoCredentials {
                    id: rpassword::prompt_password("Kakao account ID: ")?,
                    password: rpassword::prompt_password("Kakao password: ")?,
                };
                ensure!(
                    creds.valid(),
                    "invalid Kakao credentials: enter one nonempty line in each field"
                );
                ensure!(
                    secure_set(Kind::Kakao, &serde_json::to_string(&creds)?),
                    "Kakao credentials require a working OS credential store; use a configured key_file on a managed host"
                );
                Ok(json!({"provider":"kakao","stored":"credential_store"}))
            }
            Action::Set { provider } => {
                let value = rpassword::prompt_password(format!("{} API key: ", provider.name()))?;
                let value = value.trim();
                ensure!(
                    !value.is_empty()
                        && value.len() <= 8192
                        && !value.chars().any(char::is_control),
                    "invalid key: enter one nonempty line"
                );
                if secure_set(provider, value) {
                    erase(&self.fallback(provider))?;
                    Ok(json!({"provider":provider.name(),"stored":"credential_store"}))
                } else {
                    self.save_fallback(provider, value)?;
                    Ok(json!({"provider":provider.name(),"stored":"private_file"}))
                }
            }
            Action::Remove { provider } => {
                let local = erase(&self.fallback(provider))?;
                match secure_remove(provider) {
                    Ok(system) => Ok(json!({"provider":provider.name(),"removed":system || local})),
                    Err(_) if local => Ok(json!({"provider":provider.name(),"removed":true,
                        "note":"private file removed; system credential removal could not be confirmed"})),
                    Err(e) => Err(e),
                }
            }
        }
    }

    fn save_fallback(&self, kind: Kind, value: &str) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let stage = self
            .dir
            .join(format!(".key-{}.{}.part", kind.name(), std::process::id()));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&stage)?;
        let result = make_private(&stage, &file)
            .and_then(|()| file.write_all(value.as_bytes()).map_err(Into::into));
        drop(file);
        let result =
            result.and_then(|()| fs::rename(&stage, self.fallback(kind)).map_err(Into::into));
        if result.is_err() {
            let _ = fs::remove_file(stage);
        }
        result.context("could not store private fallback key")
    }
}

pub fn source(key: &Option<Credential>) -> Option<&'static str> {
    key.as_ref().map(|v| v.source)
}

pub fn hint(kind: Kind, purpose: &str) {
    static GEMINI: AtomicBool = AtomicBool::new(false);
    static JEV: AtomicBool = AtomicBool::new(false);
    let flag = match kind {
        Kind::Gemini => &GEMINI,
        Kind::Jev => &JEV,
        Kind::Kakao => return,
    };
    if !flag.swap(true, Ordering::Relaxed) {
        eprintln!(
            "katokbridge: a {} key can improve {purpose}; run katokbridge keys set {}",
            kind.name(),
            kind.name()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_files_resolve_relative_absolute_and_home() {
        let dir = Path::new("/config");
        let home = Path::new("/home/user");
        let files = vec![
            PathBuf::from("keys.env"),
            PathBuf::from("/etc/keys.env"),
            PathBuf::from("~/secrets/keys.env"),
            PathBuf::from("~missing/keys.env"),
        ];
        assert_eq!(
            resolve_files(&files, dir, Some(home)),
            vec![
                PathBuf::from("/config/keys.env"),
                PathBuf::from("/etc/keys.env"),
                PathBuf::from("/home/user/secrets/keys.env"),
                PathBuf::from("/config/~missing/keys.env"),
            ]
        );
        assert_eq!(
            resolve_files(&files, dir, None),
            vec![
                PathBuf::from("/config/keys.env"),
                PathBuf::from("/etc/keys.env"),
                PathBuf::from("/config/~missing/keys.env"),
            ]
        );
    }
}

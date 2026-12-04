//! First-run detection and a config written from the user's own answers.
//!
//! `kakaocli setup` never asks about a host it cannot see: it detects the
//! machine, offers only the paths that exist there, and treats every provider
//! key as optional. `--check` runs the same detection and prints the proposed
//! config without writing. `--yes` accepts every default.
use crate::{Settings, android, keys, login, native, rapidocr, state_file};
use anyhow::{Context, Result};
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
};

struct Detection {
    os: &'static str,
    arch: &'static str,
    desktop: bool,
    running: bool,
    version: Option<String>,
    permissions: Vec<(&'static str, bool)>,
    native_ocr: bool,
    rapidocr: bool,
    adb: bool,
    serials: Vec<String>,
    config: PathBuf,
    config_exists: bool,
    key_sources: [(&'static str, Option<&'static str>); 3],
}

fn detect(config: &Path, settings: &Settings, store: &keys::Store) -> Detection {
    let doctor = native::doctor();
    let permissions = ["screen_recording", "accessibility"]
        .into_iter()
        .filter_map(|name| doctor.get(name).and_then(|v| v.as_bool()).map(|v| (name, v)))
        .collect();
    let native_ocr = doctor
        .get("native_ocr")
        .and_then(|v| v.get("present"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let serials = adb_serials();
    let keys = store.load();
    Detection {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        desktop: native::version().is_some() || native::running(),
        running: native::running(),
        version: native::version(),
        permissions,
        native_ocr,
        rapidocr: rapidocr::available(settings),
        adb: android::installed(),
        serials,
        config: config.to_path_buf(),
        config_exists: config.is_file(),
        key_sources: [
            (
                "gemini",
                keys.gemini.as_ref().map(|key| key.source),
            ),
            ("jev", keys.jev.as_ref().map(|key| key.source)),
            ("kakao", store.kakao().map(|(_, source)| source)),
        ],
    }
}

fn adb_serials() -> Vec<String> {
    let Ok(output) = std::process::Command::new("adb").arg("devices").output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .skip(1)
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let serial = parts.next()?;
            (parts.next() == Some("device")).then(|| serial.to_string())
        })
        .collect()
}

fn source(source: Option<&str>) -> &str {
    source.unwrap_or("-")
}

fn print_detection(d: &Detection, settings: &Settings) {
    println!("platform: {} {}", d.os, d.arch);
    match &d.version {
        Some(version) => println!(
            "desktop: KakaoTalk {version} (running={})",
            d.running
        ),
        None => println!("desktop: no installed KakaoTalk"),
    }
    for (name, ok) in &d.permissions {
        println!("{name}: {}", if *ok { "granted" } else { "not granted" });
    }
    println!("native OCR: {}", if d.native_ocr { "yes" } else { "no" });
    println!("RapidOCR: {}", if d.rapidocr { "available" } else { "unavailable" });
    println!(
        "android: adb={} devices={}",
        if d.adb { "yes" } else { "no" },
        if d.serials.is_empty() {
            "-".to_string()
        } else {
            d.serials.join(", ")
        }
    );
    println!(
        "config: {} ({})",
        d.config.display(),
        if d.config_exists { "exists" } else { "new" }
    );
    println!(
        "keys: gemini={} jev={} kakao={}",
        source(d.key_sources[0].1),
        source(d.key_sources[1].1),
        source(d.key_sources[2].1)
    );
    println!(
        "current: send_enabled={} agent_only={} idle_seconds={}",
        settings.send_enabled, settings.agent_only, settings.idle_seconds
    );
}

fn toml_string(value: &Path) -> String {
    let raw = value.to_string_lossy();
    format!("'{}'", raw.replace('\'', "'\\''"))
}

fn config_text(
    settings: &Settings,
    send: bool,
    agent_only: bool,
    android_serial: Option<&str>,
) -> String {
    let mut out = String::new();
    out.push_str(&format!("send_enabled = {send}\n"));
    out.push_str(&format!("idle_seconds = {}\n", settings.idle_seconds));
    out.push_str(&format!("agent_only = {agent_only}\n"));
    out.push_str(&format!(
        "native_ocr_timeout_ms = {}\n",
        settings.native_ocr_timeout_ms
    ));
    out.push_str(&format!(
        "send_interval_seconds = {}\n",
        settings.send_interval_seconds
    ));
    out.push_str(&format!("send_burst = {}\n", settings.send_burst));
    out.push_str(&format!(
        "rapidocr_enabled = {}\n",
        settings.rapidocr_enabled
    ));
    if let Some(dir) = &settings.rapidocr_model_dir {
        out.push_str(&format!("rapidocr_model_dir = {}\n", toml_string(dir)));
    }
    if !settings.key_files.is_empty() {
        let files: Vec<String> = settings.key_files.iter().map(|p| toml_string(p)).collect();
        out.push_str(&format!("key_files = [{}]\n", files.join(", ")));
    }
    if let Some(serial) = android_serial {
        out.push_str(&format!("# android_serial = '{serial}'\n"));
    }
    out
}

fn write_config(config: &Path, text: &str) -> Result<()> {
    let dir = config.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = config
        .file_name()
        .context("config path has no file name")?
        .to_string_lossy()
        .into_owned();
    let mut file = state_file(dir, &name)?;
    crate::save(&mut file, text)?;
    Ok(())
}

fn read_line() -> Result<String> {
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line)? == 0 {
        std::process::exit(2);
    }
    Ok(line.trim().to_ascii_lowercase())
}

fn ask_yes(prompt: &str, default: bool) -> Result<bool> {
    let hint = if default { "[Y/n]" } else { "[y/N]" };
    print!("{prompt} {hint} ");
    std::io::stdout().flush()?;
    let answer = read_line()?;
    Ok(match answer.as_str() {
        "" => default,
        "y" | "yes" => true,
        "n" | "no" => false,
        _ => default,
    })
}

fn ask_choice(prompt: &str, choices: &[(&str, &str)], default: &str) -> Result<String> {
    let rendered: Vec<String> = choices
        .iter()
        .map(|(key, label)| format!("{key}={label}"))
        .collect();
    print!("{prompt} ({}) [{default}] ", rendered.join(", "));
    std::io::stdout().flush()?;
    let answer = read_line()?;
    if answer.is_empty() {
        return Ok(default.to_string());
    }
    Ok(answer)
}

#[allow(clippy::too_many_lines)]
pub fn run(
    check: bool,
    yes: bool,
    config: &Path,
    settings: &Settings,
    store: &keys::Store,
) -> Result<i32> {
    let d = detect(config, settings, store);
    print_detection(&d, settings);
    let both = d.desktop && !d.serials.is_empty();
    if check {
        let send = settings.send_enabled;
        let agent_only = settings.agent_only;
        println!("\nproposed config ({}):", config.display());
        print!(
            "{}",
            config_text(settings, send, agent_only, d.serials.first().map(String::as_str))
        );
        return Ok(0);
    }
    if !d.desktop && d.serials.is_empty() {
        println!(
            "\nNo KakaoTalk desktop app and no authorized Android device were found. \
             Install one (or connect a phone with USB debugging) and run setup again."
        );
        return Ok(1);
    }
    let (use_desktop, use_android) = if yes {
        (d.desktop, !d.serials.is_empty())
    } else if both {
        let choice = ask_choice(
            "Set up the desktop app, Android, or both?",
            &[("d", "desktop"), ("a", "android"), ("b", "both")],
            "b",
        )?;
        match choice.as_str() {
            "d" | "desktop" => (true, false),
            "a" | "android" => (false, true),
            _ => (true, true),
        }
    } else if d.desktop {
        println!("\nOnly the KakaoTalk desktop app was found.");
        (true, false)
    } else {
        println!("\nOnly an Android device was found.");
        (false, true)
    };
    // Default to the current answers so a second run is a keep-or-change pass.
    let mut send = settings.send_enabled;
    let mut agent_only = settings.agent_only;
    if use_desktop {
        for (name, ok) in &d.permissions {
            if !ok {
                eprintln!("warning: {name} is not granted; reads or input may fail until it is.");
            }
        }
        if d.version.is_none() {
            eprintln!("warning: KakaoTalk is not installed; the desktop path will fail until it is.");
        }
        if !yes {
            send = ask_yes("Enable sending messages?", settings.send_enabled)?;
            if send {
                agent_only = ask_yes(
                    "Is this a dedicated automation desktop (skip the idle wait)?",
                    settings.agent_only,
                )?;
            }
        }
        println!(
            "sending: {}; idle guard: {}",
            if send { "enabled" } else { "disabled" },
            if agent_only { "off (dedicated desktop)" } else { "on" }
        );
    }
    let mut android_serial = None;
    if use_android && !d.serials.is_empty() {
        android_serial = if d.serials.len() == 1 {
            Some(d.serials[0].clone())
        } else if yes {
            Some(d.serials[0].clone())
        } else {
            let default = d.serials[0].clone();
            print!("Default Android serial [{default}] ");
            std::io::stdout().flush()?;
            let answer = read_line()?;
            Some(if answer.is_empty() { default } else { answer })
        };
        println!(
            "Android default: {} (selection stays --serial/ANDROID_SERIAL)",
            android_serial.as_deref().unwrap_or("-")
        );
    }
    if !yes {
        if ask_yes("Add a Gemini key for hard-frame OCR?", false)? {
            store.run(keys::Action::Set {
                provider: keys::Kind::Gemini,
            })?;
        }
        if ask_yes("Add a Jev or Gemini Decision key for ambiguous names?", false)? {
            store.run(keys::Action::Set {
                provider: keys::Kind::Jev,
            })?;
        }
        if use_desktop && !d.desktop {
            eprintln!("warning: sign-in skipped; KakaoTalk is not installed.");
        } else if use_desktop && ask_yes("Sign in to KakaoTalk now?", true)? {
            match login::run(
                crate::profile(native::version().as_deref()),
                store,
                false,
                settings.idle_seconds,
                45,
            ) {
                Ok(result) => println!("sign-in: {}", result["login_state"].as_str().unwrap_or("unknown")),
                Err(error) => eprintln!("sign-in not completed: {error:#}"),
            }
        }
    } else {
        println!("non-interactive: keys and sign-in are left for `kakaocli keys set` and `kakaocli login`.");
    }
    let text = config_text(settings, send, agent_only, android_serial.as_deref());
    write_config(config, &text)?;
    println!("\nwrote {}", config.display());
    println!("\nnext:");
    if use_desktop {
        println!("  kakaocli doctor");
        println!("  kakaocli status");
        println!("  kakaocli read --chat \"Example chat\" --json");
    }
    if use_android {
        println!("  kakaocli --android chats");
        println!("  kakaocli --android read --chat \"Example chat\" --json");
    }
    if send {
        println!("  sending is enabled; try a dry run, then a self chat");
    } else if use_desktop {
        println!("  sending is off; set send_enabled = true in config.toml when ready");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn proposed_config_keeps_known_fields() {
        let settings = Settings::load(Path::new("/nonexistent/kakaocli/config.toml"), true).unwrap();
        let text = config_text(&settings, true, false, Some("SERIAL"));
        assert!(text.contains("send_enabled = true"));
        assert!(text.contains("agent_only = false"));
        assert!(text.contains("# android_serial = 'SERIAL'"));
    }
}

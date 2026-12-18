//! Config: `%ProgramData%\Hearth\config.toml` (machine defaults),
//! overridden field by field by `%LOCALAPPDATA%\Hearth\config.toml`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::util;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    GameMode,
    Desktop,
}

impl Mode {
    pub fn parse(s: &str) -> Option<Mode> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gamemode" | "game" => Some(Mode::GameMode),
            "desktop" => Some(Mode::Desktop),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::GameMode => "gamemode",
            Mode::Desktop => "desktop",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub start_in: Mode,
    pub hotkey: String,
    pub hdr_ensure_on: bool,
    pub watchdog_enabled: bool,
    pub max_restarts: u32,
    pub window_seconds: u64,
    /// Title of Steam's Big Picture window (exact match, case-insensitive).
    pub bp_title: String,
    /// Optional window class to match instead of / in addition to the title.
    pub bp_class: String,
    /// Exiting Big Picture inside Steam: reopen it (twice in a row = desktop)
    /// or go straight to the desktop.
    pub reopen_on_exit: bool,
    pub cover_enabled: bool,
    pub cover_timeout_seconds: u32,
    /// Longer limit for the first start after sign-in (cold Steam start, updates).
    pub cover_boot_timeout_seconds: u32,
    /// Show Hearth's own home screen (hearth-home.exe) in Game Mode
    /// instead of Steam Big Picture. Ignored if the home screen isn't installed.
    pub home_enabled: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            start_in: Mode::GameMode,
            hotkey: "Ctrl+Shift+F12".into(),
            hdr_ensure_on: true,
            watchdog_enabled: true,
            max_restarts: 3,
            window_seconds: 60,
            bp_title: "Steam Big Picture Mode".into(),
            bp_class: String::new(),
            reopen_on_exit: true,
            cover_enabled: true,
            cover_timeout_seconds: 15,
            cover_boot_timeout_seconds: 60,
            home_enabled: true,
        }
    }
}

#[derive(Deserialize, Default)]
struct Partial {
    start_in: Option<String>,
    hotkey: Option<String>,
    hdr: Option<PartialHdr>,
    watchdog: Option<PartialWatchdog>,
    steam: Option<PartialSteam>,
    cover: Option<PartialCover>,
    home: Option<PartialHome>,
}

#[derive(Deserialize, Default)]
struct PartialHome {
    enabled: Option<bool>,
}

#[derive(Deserialize, Default)]
struct PartialCover {
    enabled: Option<bool>,
    timeout_seconds: Option<u32>,
    boot_timeout_seconds: Option<u32>,
}

#[derive(Deserialize, Default)]
struct PartialHdr {
    ensure_on: Option<bool>,
}

#[derive(Deserialize, Default)]
struct PartialWatchdog {
    enabled: Option<bool>,
    max_restarts: Option<u32>,
    window_seconds: Option<u64>,
}

#[derive(Deserialize, Default)]
struct PartialSteam {
    window_title: Option<String>,
    window_class: Option<String>,
    on_exit: Option<String>,
}

pub fn machine_path() -> PathBuf {
    util::machine_dir().join("config.toml")
}

pub fn user_path() -> PathBuf {
    util::user_dir().join("config.toml")
}

fn read_partial(path: &Path) -> Option<Partial> {
    let text = fs::read_to_string(path).ok()?;
    match toml::from_str::<Partial>(&text) {
        Ok(p) => Some(p),
        Err(e) => {
            crate::log!("config: ignoring {} (parse error: {e})", path.display());
            None
        }
    }
}

fn merge(cfg: &mut Config, p: Partial) {
    if let Some(s) = p.start_in {
        match Mode::parse(&s) {
            Some(m) => cfg.start_in = m,
            None => crate::log!("config: unknown start_in {s:?}, keeping {:?}", cfg.start_in),
        }
    }
    if let Some(h) = p.hotkey {
        cfg.hotkey = h;
    }
    if let Some(h) = p.hdr {
        if let Some(v) = h.ensure_on {
            cfg.hdr_ensure_on = v;
        }
    }
    if let Some(w) = p.watchdog {
        if let Some(v) = w.enabled {
            cfg.watchdog_enabled = v;
        }
        if let Some(v) = w.max_restarts {
            cfg.max_restarts = v.max(1);
        }
        if let Some(v) = w.window_seconds {
            cfg.window_seconds = v.max(1);
        }
    }
    if let Some(s) = p.steam {
        if let Some(v) = s.window_title {
            cfg.bp_title = v;
        }
        if let Some(v) = s.window_class {
            cfg.bp_class = v;
        }
        if let Some(v) = s.on_exit {
            match v.trim().to_ascii_lowercase().as_str() {
                "reopen" => cfg.reopen_on_exit = true,
                "desktop" => cfg.reopen_on_exit = false,
                _ => crate::log!("config: unknown steam.on_exit {v:?}"),
            }
        }
    }
    if let Some(c) = p.cover {
        if let Some(v) = c.enabled {
            cfg.cover_enabled = v;
        }
        if let Some(v) = c.timeout_seconds {
            cfg.cover_timeout_seconds = v.clamp(1, 120);
        }
        if let Some(v) = c.boot_timeout_seconds {
            cfg.cover_boot_timeout_seconds = v.clamp(1, 300);
        }
    }
    if let Some(h) = p.home {
        if let Some(v) = h.enabled {
            cfg.home_enabled = v;
        }
    }
}

pub fn load() -> Config {
    let mut cfg = Config::default();
    if let Some(p) = read_partial(&machine_path()) {
        merge(&mut cfg, p);
    }
    if let Some(p) = read_partial(&user_path()) {
        merge(&mut cfg, p);
    }
    cfg
}

/// Set a top-level `key = "value"` line in a TOML file, keeping comments and
/// everything else. Creates the file if needed.
pub fn set_top_level_string(path: &Path, key: &str, value: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text = fs::read_to_string(path).unwrap_or_default();
    let new_line = format!("{key} = \"{value}\"");
    let mut out = Vec::new();
    let mut done = false;
    let mut in_table = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with('[') {
            if !done {
                // No top-level key before the first table: insert it here.
                out.push(new_line.clone());
                done = true;
            }
            in_table = true;
        }
        if !in_table && !done {
            if let Some(rest) = t.strip_prefix(key) {
                if rest.trim_start().starts_with('=') {
                    out.push(new_line.clone());
                    done = true;
                    continue;
                }
            }
        }
        out.push(line.to_string());
    }
    if !done {
        out.push(new_line);
    }
    let mut s = out.join("\r\n");
    s.push_str("\r\n");
    fs::write(path, s)
}

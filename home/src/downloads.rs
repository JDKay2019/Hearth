//! Downloads: one page for what Hearth installs (GOG, SteamCMD) and what Steam's
//! own client downloads, and the rules for when Hearth's own downloads may run:
//! hold while a game is played, only inside a night window, a speed limit.
//!
//! The rules are pure (`hold_for`, `in_window`, `reserve`) and tested. `gog.rs`
//! waits on `wait_while_held` and takes its pace from `reserve`; `steamcmd.rs`
//! suspends SteamCMD while `held()`. Steam's own client can't be paced from here
//! (its Downloads settings are not scriptable cleanly), so those rows only show.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Night windows the setting steps through: label, start and end hour (the end may be
/// before the start: the window runs past midnight). The first is "any time".
pub const WINDOWS: &[(&str, u8, u8)] = &[("Any time", 0, 0), ("11 pm \u{2013} 7 am", 23, 7), ("Midnight \u{2013} 8 am", 0, 8), ("1 am \u{2013} 7 am", 1, 7), ("2 am \u{2013} 6 am", 2, 6)];

/// Speed limits in KB/s the setting steps through (0: none).
pub const LIMITS: &[(&str, u64)] = &[("No limit", 0), ("2 MB/s", 2048), ("5 MB/s", 5120), ("10 MB/s", 10240), ("20 MB/s", 20480), ("50 MB/s", 51200)];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Policy {
    /// Hold Hearth's downloads while a game runs.
    pub pause_playing: bool,
    /// Index into `WINDOWS`.
    pub window: u8,
    /// Index into `LIMITS`.
    pub limit: u8,
}

impl Default for Policy {
    fn default() -> Self {
        Policy { pause_playing: false, window: 0, limit: 0 }
    }
}

/// Why downloads are held.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hold {
    Playing,
    Outside,
}

/// Is minute-of-day `now` inside the window from `start` to `end` hours? (0, 0: always.)
pub fn in_window(start: u8, end: u8, now: u32) -> bool {
    if start == end {
        return true;
    }
    let (s, e) = (start as u32 * 60, end as u32 * 60);
    if s < e {
        now >= s && now < e
    } else {
        now >= s || now < e
    }
}

/// Whether the downloads wait now, and why.
pub fn hold_for(p: &Policy, minute_of_day: u32, playing: bool) -> Option<Hold> {
    if p.pause_playing && playing {
        return Some(Hold::Playing);
    }
    let (_, s, e) = WINDOWS[(p.window as usize).min(WINDOWS.len() - 1)];
    (!in_window(s, e, minute_of_day)).then_some(Hold::Outside)
}

/// When a held download may start again, as "11 pm" style text for the status line.
pub fn window_start_text(p: &Policy) -> String {
    let (_, s, _) = WINDOWS[(p.window as usize).min(WINDOWS.len() - 1)];
    match s {
        0 => "midnight".into(),
        12 => "noon".into(),
        h if h < 12 => format!("{h} am"),
        h => format!("{} pm", h - 12),
    }
}

/// The pacing of a limit: a download of `bytes` may start at the returned instant, and
/// the next one at the instant after it. `next` is when the previous one is paid for.
pub fn reserve(next: Instant, now: Instant, bytes: u64, limit_kbps: u64) -> (Instant, Instant) {
    if limit_kbps == 0 {
        return (now, next.max(now));
    }
    let start = next.max(now);
    let cost = Duration::from_secs_f64(bytes as f64 / (limit_kbps as f64 * 1024.0));
    (start, start + cost)
}

static HOLD: AtomicU8 = AtomicU8::new(0);
static LIMIT_KBPS: AtomicU64 = AtomicU64::new(0);
static NEXT: Mutex<Option<Instant>> = Mutex::new(None);

pub fn set_hold(h: Option<Hold>) {
    HOLD.store(
        match h {
            None => 0,
            Some(Hold::Playing) => 1,
            Some(Hold::Outside) => 2,
        },
        Ordering::Relaxed,
    );
}

pub fn hold() -> Option<Hold> {
    match HOLD.load(Ordering::Relaxed) {
        1 => Some(Hold::Playing),
        2 => Some(Hold::Outside),
        _ => None,
    }
}

pub fn held() -> bool {
    hold().is_some()
}

pub fn set_limit_kbps(v: u64) {
    LIMIT_KBPS.store(v, Ordering::Relaxed);
}

/// Wait while downloads are held; false as soon as `stop` says so.
pub fn wait_while_held(stop: impl Fn() -> bool) -> bool {
    while held() {
        if stop() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    !stop()
}

/// Before fetching `bytes`: sleep as long as the speed limit asks (all downloads share it).
pub fn pace(bytes: u64, stop: impl Fn() -> bool) {
    let limit = LIMIT_KBPS.load(Ordering::Relaxed);
    if limit == 0 {
        return;
    }
    let now = Instant::now();
    let start = {
        let mut n = NEXT.lock().unwrap();
        let (start, next) = reserve(n.unwrap_or(now), now, bytes, limit);
        *n = Some(next);
        start
    };
    while Instant::now() < start && !stop() {
        std::thread::sleep((start - Instant::now()).min(Duration::from_millis(250)));
    }
}

/// Minutes since local midnight.
pub fn minute_of_day() -> u32 {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    t.wHour as u32 * 60 + t.wMinute as u32
}

/// Made-up rows for a test run (`--dl-sample`): the page without real downloads.
pub fn sample_rows() -> Vec<Row> {
    let r = |source, id: &str, name: &str, f: f32, status: &str, active| Row { source, id: id.into(), name: name.into(), fraction: f, done: (f * 4e9) as u64, total: 4_000_000_000, speed: if active { 12_000_000 } else { 0 }, status: status.into(), active };
    vec![
        r(Source::Gog, "1", "The Witcher 3", 0.42, "Installing 42% \u{00B7} 11.4 MB/s", true),
        r(Source::SteamCmd, "730", "Hades II", 0.1, "Installing \u{00B7} 0.4 GB of 4 GB", true),
        r(Source::Steam, "620", "Portal 2", 0.7, "Steam \u{00B7} 2.8 GB of 4 GB", true),
        r(Source::Gog, "2", "Disco Elysium", 0.5, "Paused at 50%", false),
    ]
}

// ----- settings -----

const K_PAUSE: &str = "dl_pause_playing";
const K_WINDOW: &str = "dl_window";
const K_LIMIT: &str = "dl_limit";

pub fn load() -> Policy {
    let n = |k: &str, max: usize| crate::prefs::guide(k).parse::<u8>().ok().filter(|v| (*v as usize) < max).unwrap_or(0);
    Policy { pause_playing: crate::prefs::guide(K_PAUSE) == "1", window: n(K_WINDOW, WINDOWS.len()), limit: n(K_LIMIT, LIMITS.len()) }
}

pub fn save(p: &Policy) {
    crate::prefs::set_guide(K_PAUSE, if p.pause_playing { "1" } else { "0" });
    crate::prefs::set_guide(K_WINDOW, &p.window.to_string());
    crate::prefs::set_guide(K_LIMIT, &p.limit.to_string());
}

/// Step an index through `n` choices, wrapping.
pub fn step(i: u8, dir: i32, n: usize) -> u8 {
    (i as i32 + dir).rem_euclid(n as i32) as u8
}

// ----- the list -----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Gog,
    SteamCmd,
    /// Steam's own client: shown, not controlled.
    Steam,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub source: Source,
    /// GOG product id, or the Steam appid.
    pub id: String,
    pub name: String,
    pub fraction: f32,
    pub done: u64,
    pub total: u64,
    pub speed: u64,
    pub status: String,
    pub active: bool,
}

/// What Hearth installs and what Steam downloads. `steam_name` names an appid.
pub fn rows(steam_name: impl Fn(u32) -> String) -> Vec<Row> {
    let mut v = Vec::new();
    for p in crate::gog::all() {
        let mut status = p.label();
        if p.speed > 0 && p.active() {
            status += &format!(" \u{00B7} {}/s", crate::gog::size_text(p.speed));
        }
        v.push(Row { source: Source::Gog, id: p.id.clone(), name: p.name.clone(), fraction: p.fraction(), done: p.done, total: p.total, speed: p.speed, status, active: p.active() });
    }
    for p in crate::steamcmd::all() {
        let status = crate::games::steam_line(&p);
        v.push(Row { source: Source::SteamCmd, id: p.appid.to_string(), name: p.name.clone(), fraction: p.fraction(), done: p.done, total: p.total, speed: 0, status, active: p.active() });
    }
    for (appid, done, total) in crate::library::steam_downloads() {
        if v.iter().any(|r| r.source == Source::SteamCmd && r.id == appid.to_string()) {
            continue;
        }
        let f = if total == 0 { 0.0 } else { (done as f64 / total as f64).clamp(0.0, 1.0) as f32 };
        let status = if total == 0 { "Queued in Steam".to_string() } else { format!("Steam \u{00B7} {} of {}", crate::gog::size_text(done), crate::gog::size_text(total)) };
        v.push(Row { source: Source::Steam, id: appid.to_string(), name: steam_name(appid), fraction: f, done, total, speed: 0, status, active: true });
    }
    v
}

/// The status a held download shows instead of its own.
pub fn held_note(h: Hold, p: &Policy) -> String {
    match h {
        Hold::Playing => "Held while you play".into(),
        Hold::Outside => format!("Held until {}", window_start_text(p)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_wraps_midnight() {
        assert!(in_window(23, 7, 23 * 60));
        assert!(in_window(23, 7, 3 * 60));
        assert!(!in_window(23, 7, 7 * 60));
        assert!(!in_window(23, 7, 12 * 60));
        assert!(in_window(1, 7, 60));
        assert!(!in_window(1, 7, 59));
        assert!(in_window(0, 0, 13 * 60));
    }

    #[test]
    fn hold_rules() {
        let mut p = Policy::default();
        assert_eq!(hold_for(&p, 600, true), None);
        p.pause_playing = true;
        assert_eq!(hold_for(&p, 600, true), Some(Hold::Playing));
        assert_eq!(hold_for(&p, 600, false), None);
        p.window = 1; // 11 pm - 7 am
        assert_eq!(hold_for(&p, 600, false), Some(Hold::Outside));
        assert_eq!(hold_for(&p, 23 * 60 + 5, false), None);
        assert_eq!(hold_for(&p, 23 * 60 + 5, true), Some(Hold::Playing));
        assert_eq!(window_start_text(&p), "11 pm");
    }

    #[test]
    fn pacing_spreads_downloads() {
        let t0 = Instant::now();
        // No limit: starts at once, nothing owed.
        assert_eq!(reserve(t0, t0, 10_000_000, 0).0, t0);
        // 1 MB/s: 1 MiB takes a second; the second chunk starts after the first.
        let (s1, n1) = reserve(t0, t0, 1024 * 1024, 1024);
        assert_eq!(s1, t0);
        assert_eq!(n1, t0 + Duration::from_secs(1));
        let (s2, n2) = reserve(n1, t0, 1024 * 1024, 1024);
        assert_eq!(s2, n1);
        assert_eq!(n2, t0 + Duration::from_secs(2));
        // Idle for a while: no credit is saved up.
        let later = t0 + Duration::from_secs(10);
        assert_eq!(reserve(n2, later, 1024 * 1024, 1024).0, later);
    }

    #[test]
    fn steps_wrap() {
        assert_eq!(step(0, -1, 5), 4);
        assert_eq!(step(4, 1, 5), 0);
    }
}

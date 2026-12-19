//! Clips of the game: the Xbox Game Bar's own recorder, started from Hearth.
//!
//! Decision (see the SteamOS parity plan): Hearth does not record video itself.
//! A second encoder running beside a game costs GPU time, and the Game Bar
//! already records through the GPU's hardware encoder, with "Record that"
//! (the last 30 seconds, kept in the background) and clips in Videos\Captures.
//! AMD's ReLive has no API Hearth can call. So this module only presses the Game
//! Bar's shortcuts (Win+Alt+G: save the last moments; Win+Alt+R: start / stop
//! a recording) and lists the clips it leaves behind. Screenshots stay Hearth's
//! own (`screenshot.rs`).

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// What can be asked of the Game Bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// Win+Alt+G: keep the last moments (needs "Record in the background").
    SaveLast,
    /// Win+Alt+R: start, or stop, a recording.
    Toggle,
}

pub const VK_LWIN: u16 = 0x5B;
pub const VK_MENU: u16 = 0x12;

/// The keys of an action (modifiers first).
pub fn keys(a: Act) -> [u16; 3] {
    match a {
        Act::SaveLast => [VK_LWIN, VK_MENU, b'G' as u16],
        Act::Toggle => [VK_LWIN, VK_MENU, b'R' as u16],
    }
}

/// What the PC offers, so tests can fake it.
pub trait Sys {
    /// Press the keys together.
    fn chord(&self, keys: &[u16]);
    /// Windows' "Capture what happened" / Game Bar switches: (captures allowed, background recording).
    fn gamebar(&self) -> (Option<bool>, Option<bool>);
}

/// What happened, for the note shown to the player.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Out {
    /// Test run: nothing pressed.
    Dry(&'static str),
    /// Game Bar captures are switched off in Windows.
    Off,
    /// Pressed; the text says what to expect.
    Sent(&'static str),
}

pub fn perform(sys: &dyn Sys, a: Act, dry: bool) -> Out {
    let what = match a {
        Act::SaveLast => "save the last moments",
        Act::Toggle => "start or stop recording",
    };
    if dry {
        return Out::Dry(what);
    }
    let (allowed, background) = sys.gamebar();
    if allowed == Some(false) {
        return Out::Off;
    }
    sys.chord(&keys(a));
    match a {
        Act::SaveLast if background == Some(false) => Out::Sent("Asked the Game Bar to save a clip. Background recording is off in Windows, so it may have nothing to keep"),
        Act::SaveLast => Out::Sent("Asked the Game Bar to save the last moments"),
        Act::Toggle => Out::Sent("Asked the Game Bar to start or stop recording"),
    }
}

/// The real thing: SendInput, and the Game Bar's registry switches.
pub struct Real;

impl Sys for Real {
    fn chord(&self, keys: &[u16]) {
        crate::remote::send_chord(keys);
    }

    fn gamebar(&self) -> (Option<bool>, Option<bool>) {
        (dword("Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR", "AppCaptureEnabled"), dword("Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR", "HistoricalCaptureEnabled"))
    }
}

fn dword(sub: &str, name: &str) -> Option<bool> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (k, n) = (w(sub), w(name));
    let mut v = 0u32;
    let mut len = 4u32;
    // SAFETY: both names are NUL-terminated and the buffer is the DWORD asked for.
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut _ as *mut _, &mut len) };
    (r == 0).then_some(v != 0)
}

/// Where the Game Bar keeps clips: the Videos folder's Captures.
pub fn clips_dir() -> PathBuf {
    let videos = crate::shell::known_folders().into_iter().find(|(n, _)| *n == "Videos").map(|(_, p)| p);
    videos.unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Videos")).join("Captures")
}

/// One clip in the gallery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub path: PathBuf,
    /// The game or window, as the Game Bar names the file ("Game 2026_12_19 20_15_03.mp4").
    pub title: String,
    pub when: u64,
    pub bytes: u64,
}

/// Clips newest first, at most `max`.
pub fn list(dir: &Path, max: usize) -> Vec<Clip> {
    let mut v: Vec<Clip> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4")))
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            let when = md.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
            let path = e.path();
            let title = title_of(&path.file_stem()?.to_string_lossy());
            Some(Clip { path, title, when, bytes: md.len() })
        })
        .collect();
    v.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.title.cmp(&b.title)));
    v.truncate(max);
    v
}

/// "Cyberpunk 2077 2026_12_19 20_15_03" -> "Cyberpunk 2077".
pub fn title_of(stem: &str) -> String {
    let words: Vec<&str> = stem.split(' ').collect();
    let n = words.len();
    let stamp = |w: &str| w.len() >= 8 && w.chars().all(|c| c.is_ascii_digit() || c == '_');
    let cut = if n >= 3 && stamp(words[n - 2]) && stamp(words[n - 1]) { n - 2 } else if n >= 2 && stamp(words[n - 1]) { n - 1 } else { n };
    if stamp(words[0]) {
        return stem.to_string();
    }
    let t = words[..cut].join(" ");
    if t.is_empty() { stem.to_string() } else { t }
}

/// "42 MB" / "1.3 GB".
pub fn size_text(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb >= 1000.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{:.0} MB", mb.max(1.0)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake {
        pressed: RefCell<Vec<Vec<u16>>>,
        bar: (Option<bool>, Option<bool>),
    }
    impl Sys for Fake {
        fn chord(&self, keys: &[u16]) {
            self.pressed.borrow_mut().push(keys.to_vec());
        }
        fn gamebar(&self) -> (Option<bool>, Option<bool>) {
            self.bar
        }
    }
    fn fake(bar: (Option<bool>, Option<bool>)) -> Fake {
        Fake { pressed: RefCell::new(vec![]), bar }
    }

    #[test]
    fn dry_run_presses_nothing() {
        let f = fake((Some(true), Some(true)));
        assert!(matches!(perform(&f, Act::SaveLast, true), Out::Dry(_)));
        assert!(f.pressed.borrow().is_empty());
    }

    #[test]
    fn presses_the_game_bar_keys() {
        let f = fake((Some(true), Some(true)));
        perform(&f, Act::SaveLast, false);
        perform(&f, Act::Toggle, false);
        assert_eq!(*f.pressed.borrow(), vec![vec![VK_LWIN, VK_MENU, 0x47], vec![VK_LWIN, VK_MENU, 0x52]]);
    }

    #[test]
    fn captures_switched_off_presses_nothing() {
        let f = fake((Some(false), Some(true)));
        assert_eq!(perform(&f, Act::Toggle, false), Out::Off);
        assert!(f.pressed.borrow().is_empty());
    }

    #[test]
    fn unknown_switches_still_press_and_warn_when_background_is_off() {
        let f = fake((None, None));
        assert!(matches!(perform(&f, Act::SaveLast, false), Out::Sent(_)));
        let f = fake((Some(true), Some(false)));
        match perform(&f, Act::SaveLast, false) {
            Out::Sent(t) => assert!(t.contains("Background recording is off")),
            o => panic!("{o:?}"),
        }
        assert_eq!(f.pressed.borrow().len(), 1);
    }

    #[test]
    fn titles_lose_the_time_stamp() {
        assert_eq!(title_of("Cyberpunk 2077 2026_12_19 20_15_03"), "Cyberpunk 2077");
        assert_eq!(title_of("Desktop 2026_12_19 20_15_03"), "Desktop");
        assert_eq!(title_of("holiday"), "holiday");
        assert_eq!(title_of("2026_12_19 20_15_03"), "2026_12_19 20_15_03");
    }

    #[test]
    fn sizes() {
        assert_eq!(size_text(0), "1 MB");
        assert_eq!(size_text(42 * 1_048_576), "42 MB");
        assert_eq!(size_text(1_572_864_000), "1.5 GB");
    }

    #[test]
    fn lists_only_mp4_newest_first() {
        let d = std::env::temp_dir().join(format!("hearth-clips-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("A 2026_01_01 10_00_00.mp4"), b"x").unwrap();
        std::fs::write(d.join("note.txt"), b"x").unwrap();
        let v = list(&d, 5);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].title, "A");
        assert!(list(&d.join("none"), 5).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}

//! Watching a game start (App::launch_tick): the launch animation stays up
//! until the game's own window is in front, however long that takes; and a
//! game window left behind the home screen is brought to the front.
//!
//! A launcher (Steam's "Launching..." window, REDlauncher, Galaxy) often takes
//! the front first, so "something else is in front" is not "the game is up".
//! The game is up when a big window from the game's folder has been in front
//! for a moment, or (folder unknown, or the game runs from elsewhere) when an
//! unknown full-screen window has held the front for a while.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Look this often.
pub const EVERY: Duration = Duration::from_millis(500);
/// The game's window must stay in front this long (a splash that closes again isn't the game).
const STEADY: Duration = Duration::from_millis(1500);
/// An unknown full-screen window in front this long counts as the game.
const OTHER_STEADY: Duration = Duration::from_secs(10);
/// No game after this long: give up (the controller can end it sooner).
pub const TIMEOUT: Duration = Duration::from_secs(90);
/// After the game is up: still bring it back if the home screen takes the front.
const SETTLE: Duration = Duration::from_secs(30);
/// Bringing the game to the front: at most this often, and this many times.
const FRONT_GAP: Duration = Duration::from_secs(2);
const FRONT_MAX: u32 = 5;

/// What is on the screen now (`look` fills it in; tests make their own).
#[derive(Clone, Copy, Default, Debug)]
pub struct Look {
    /// The home screen (or another window of ours) has the focus.
    pub ours: bool,
    /// The desktop or taskbar has it (nothing else took it).
    pub desktop: bool,
    /// The window in front is a big one from the game's folder.
    pub game_in_front: bool,
    /// The game's biggest window, if it has one (in front or not).
    pub game_window: Option<usize>,
    /// The window in front: full screen, not ours, not a launcher's, not from the game's folder.
    pub other_full: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Wait,
    /// The game is up: the animation can go.
    Up(&'static str),
    /// Bring this window (the game's) to the front.
    Front(usize),
    /// Watching is over.
    Over(&'static str),
}

pub struct Watch {
    pub name: String,
    pub dir: Option<PathBuf>,
    pub start: Instant,
    pub next: Instant,
    /// Launchers' folders (launchers::launcher_dirs), looked up once.
    pub launcher_dirs: Vec<PathBuf>,
    in_front_since: Option<Instant>,
    other_since: Option<(usize, Instant)>,
    up_at: Option<Instant>,
    fronted: u32,
    last_front: Option<Instant>,
}

impl Watch {
    pub fn new(name: String, dir: Option<PathBuf>, now: Instant) -> Watch {
        Watch { name, dir, start: now, next: now, launcher_dirs: Vec::new(), in_front_since: None, other_since: None, up_at: None, fronted: 0, last_front: None }
    }

    /// Still waiting for the game (not yet up).
    pub fn launching(&self) -> bool {
        self.up_at.is_none()
    }

    fn may_front(&self, now: Instant) -> bool {
        self.fronted < FRONT_MAX && self.last_front.is_none_or(|t| now - t >= FRONT_GAP)
    }

    /// One look at the screen: what to do now.
    pub fn step(&mut self, now: Instant, l: &Look) -> Step {
        if self.up_at.is_some_and(|up| now - up >= SETTLE) {
            return Step::Over("settled");
        }
        // The game's window is up, but the home screen (or the bare desktop)
        // has the front: Windows gave it back when a launcher or splash closed.
        if let (true, Some(w)) = (l.ours || l.desktop, l.game_window) {
            if self.may_front(now) {
                self.fronted += 1;
                self.last_front = Some(now);
                return Step::Front(w);
            }
        }
        if self.up_at.is_some() {
            return Step::Wait;
        }
        if l.game_in_front {
            let since = *self.in_front_since.get_or_insert(now);
            if now - since >= STEADY {
                self.up_at = Some(now);
                return Step::Up("the game is in front");
            }
        } else {
            self.in_front_since = None;
        }
        match l.other_full {
            Some(w) => {
                let since = match self.other_since {
                    Some((o, t)) if o == w => t,
                    _ => {
                        self.other_since = Some((w, now));
                        now
                    }
                };
                if now - since >= OTHER_STEADY {
                    self.up_at = Some(now);
                    return Step::Up("a full-screen window is in front");
                }
            }
            None => self.other_since = None,
        }
        if now - self.start >= TIMEOUT {
            return Step::Over("timed out");
        }
        Step::Wait
    }
}

/// Launchers and Windows' own windows: never the game.
const NOT_GAMES: &[&str] = &[
    "steam.exe", "steamwebhelper.exe", "gameoverlayui.exe", "gameoverlayui64.exe",
    "galaxyclient.exe", "galaxyclient helper.exe", "gog galaxy notifications renderer.exe",
    "redlauncher.exe", "epicgameslauncher.exe", "epicwebhelper.exe",
    "upc.exe", "uplaywebcore.exe", "ubisoftconnect.exe", "eadesktop.exe", "eabackgroundservice.exe",
    "battle.net.exe", "agent.exe", "xboxpcapp.exe", "gamebar.exe",
    "explorer.exe", "searchhost.exe", "startmenuexperiencehost.exe", "shellexperiencehost.exe",
    "applicationframehost.exe", "textinputhost.exe", "lockapp.exe", "hearth.exe", "hearth-home.exe",
];

/// Is `exe` (a full path) one of the programs that are never the game?
pub fn not_a_game(exe: &str, launcher_dirs: &[PathBuf]) -> bool {
    let lower = exe.to_lowercase();
    let name = lower.rsplit('\\').next().unwrap_or("");
    name.is_empty()
        || NOT_GAMES.contains(&name)
        || launcher_dirs.iter().any(|d| {
            let d = d.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string() + "\\";
            lower.starts_with(&d)
        })
}

/// Is `exe` (a full path) inside `dir`?
pub fn in_dir(exe: &str, dir: &Path) -> bool {
    let d = dir.to_string_lossy().to_lowercase().replace('/', "\\").trim_end_matches('\\').to_string() + "\\";
    exe.to_lowercase().starts_with(&d)
}

/// Big enough to be the game: at least 40% of the monitor each way (a
/// splash or anti-cheat window is smaller).
pub fn big(r: [i32; 4], m: [i32; 4]) -> bool {
    let (w, h) = (r[2] - r[0], r[3] - r[1]);
    let (mw, mh) = (m[2] - m[0], m[3] - m[1]);
    mw > 0 && mh > 0 && w * 5 >= mw * 2 && h * 5 >= mh * 2
}

/// The full path of a window's program ("" if it may not be read).
fn window_exe(h: usize) -> (u32, String) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h as _, &mut pid);
        let ph = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if ph.is_null() {
            return (pid, String::new());
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let exe = if QueryFullProcessImageNameW(ph, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) != 0 { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() };
        CloseHandle(ph);
        (pid, exe)
    }
}

/// The window's box and its monitor's (left, top, right, bottom).
fn rects(h: usize) -> ([i32; 4], [i32; 4]) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(h as _, &mut r);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(h as _, MONITOR_DEFAULTTONEAREST), &mut mi);
        let m = mi.rcMonitor;
        ([r.left, r.top, r.right, r.bottom], [m.left, m.top, m.right, m.bottom])
    }
}

fn class_of(h: usize) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW(h as _, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Look at the screen for a game from `dir` (None: its folder isn't known).
pub fn look(dir: Option<&Path>, launcher_dirs: &[PathBuf]) -> Look {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, IsWindowVisible};
    let mut l = Look::default();
    // Never a launcher's folder: its window isn't the game's.
    let dir = dir.filter(|d| !crate::launchers::is_launcher_dir(d, launcher_dirs));
    if dir.is_some() {
        l.game_window = crate::live::game_window(dir, 0);
    }
    let fg = unsafe { GetForegroundWindow() } as usize;
    if fg == 0 {
        l.desktop = true;
        return l;
    }
    let (pid, exe) = window_exe(fg);
    if pid == std::process::id() {
        l.ours = true;
        return l;
    }
    let class = class_of(fg);
    if exe.to_lowercase().ends_with("\\explorer.exe") && ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&class.as_str()) {
        l.desktop = true;
        return l;
    }
    let shown = unsafe { IsWindowVisible(fg as _) != 0 && IsIconic(fg as _) == 0 };
    let (r, m) = rects(fg);
    if dir.is_some_and(|d| shown && !exe.is_empty() && in_dir(&exe, d)) {
        l.game_in_front = big(r, m);
        return l;
    }
    let full = r[0] <= m[0] && r[1] <= m[1] && r[2] >= m[2] && r[3] >= m[3];
    if shown && full && !not_a_game(&exe, launcher_dirs) {
        l.other_full = Some(fg);
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(w: &Watch, ms: u64) -> Instant {
        w.start + Duration::from_millis(ms)
    }

    #[test]
    fn a_launcher_in_front_is_not_the_game() {
        let mut w = Watch::new("G".into(), None, Instant::now());
        // Steam's "Launching..." window, then REDlauncher: neither counts.
        for ms in (0..60_000).step_by(500) {
            assert_eq!(w.step(at(&w, ms), &Look::default()), Step::Wait);
        }
        assert_eq!(w.step(at(&w, 90_000), &Look::default()), Step::Over("timed out"));
    }

    #[test]
    fn up_once_the_game_holds_the_front() {
        let mut w = Watch::new("G".into(), None, Instant::now());
        let game = Look { game_in_front: true, game_window: Some(7), ..Look::default() };
        // A moment in front (a splash that closes) is not enough.
        assert_eq!(w.step(at(&w, 1000), &game), Step::Wait);
        assert_eq!(w.step(at(&w, 1500), &Look::default()), Step::Wait);
        assert_eq!(w.step(at(&w, 2000), &game), Step::Wait);
        assert_eq!(w.step(at(&w, 3000), &game), Step::Wait);
        assert_eq!(w.step(at(&w, 3500), &game), Step::Up("the game is in front"));
        assert!(!w.launching());
        // Long after: done watching.
        assert_eq!(w.step(at(&w, 3500 + 30_000), &game), Step::Over("settled"));
    }

    #[test]
    fn the_game_left_behind_the_home_screen_is_brought_front() {
        let mut w = Watch::new("G".into(), None, Instant::now());
        let behind = Look { ours: true, game_window: Some(7), ..Look::default() };
        assert_eq!(w.step(at(&w, 12_000), &behind), Step::Front(7));
        // Not again straight away, and not forever.
        assert_eq!(w.step(at(&w, 12_500), &behind), Step::Wait);
        let mut fronts = 1;
        for ms in (13_000..60_000).step_by(500) {
            if w.step(at(&w, ms), &behind) == Step::Front(7) {
                fronts += 1;
            }
        }
        assert_eq!(fronts, FRONT_MAX);
        // No game window yet: nothing to bring.
        let mut w = Watch::new("G".into(), None, Instant::now());
        assert_eq!(w.step(at(&w, 1000), &Look { ours: true, ..Look::default() }), Step::Wait);
        assert_eq!(w.step(at(&w, 1000), &Look { desktop: true, game_window: Some(3), ..Look::default() }), Step::Front(3));
    }

    #[test]
    fn after_the_game_is_up_it_is_still_brought_back() {
        let mut w = Watch::new("G".into(), None, Instant::now());
        let game = Look { game_in_front: true, game_window: Some(7), ..Look::default() };
        w.step(at(&w, 1000), &game);
        assert_eq!(w.step(at(&w, 2500), &game), Step::Up("the game is in front"));
        // Its first window closes, the home screen gets the front, the real one comes up behind.
        assert_eq!(w.step(at(&w, 14_000), &Look { ours: true, ..Look::default() }), Step::Wait);
        assert_eq!(w.step(at(&w, 16_000), &Look { ours: true, game_window: Some(9), ..Look::default() }), Step::Front(9));
    }

    #[test]
    fn an_unknown_full_screen_window_counts_after_a_while() {
        let mut w = Watch::new("G".into(), None, Instant::now());
        let other = |h| Look { other_full: Some(h), ..Look::default() };
        assert_eq!(w.step(at(&w, 1000), &other(5)), Step::Wait);
        // A different window starts the wait again.
        assert_eq!(w.step(at(&w, 8000), &other(6)), Step::Wait);
        assert_eq!(w.step(at(&w, 17_000), &other(6)), Step::Wait);
        assert_eq!(w.step(at(&w, 18_000), &other(6)), Step::Up("a full-screen window is in front"));
    }

    #[test]
    fn launchers_and_folders() {
        let dirs = vec![PathBuf::from("C:\\Program Files (x86)\\GOG Galaxy")];
        assert!(not_a_game("C:\\Program Files (x86)\\Steam\\bin\\cef\\cef.win7x64\\steamwebhelper.exe", &[]));
        assert!(not_a_game("D:\\Games\\Cyberpunk 2077\\REDprelauncher\\REDlauncher.exe", &[]));
        assert!(not_a_game("C:\\Program Files (x86)\\GOG Galaxy\\GalaxyClient.exe", &dirs));
        assert!(not_a_game("C:\\Program Files (x86)\\GOG Galaxy\\Games\\x.exe", &dirs));
        assert!(!not_a_game("D:\\SteamLibrary\\steamapps\\common\\Crimson Desert\\bin64\\CrimsonDesert.exe", &dirs));
        assert!(in_dir("D:\\SteamLibrary\\steamapps\\common\\Crimson Desert\\bin64\\CrimsonDesert.exe", Path::new("d:/SteamLibrary/steamapps/common/Crimson Desert/")));
        assert!(!in_dir("D:\\SteamLibrary\\steamapps\\common\\Crimson Desert2\\a.exe", Path::new("D:\\SteamLibrary\\steamapps\\common\\Crimson Desert")));
    }

    #[test]
    fn big_windows() {
        let m = [0, 0, 2560, 1440];
        assert!(big([0, 0, 2560, 1440], m));
        assert!(big([640, 360, 1920, 1080], m)); // 1280x720 windowed
        assert!(!big([980, 540, 1580, 900], m)); // a 600x360 splash
        assert!(big([2560, 0, 5120, 1440], [2560, 0, 5120, 1440]));
    }
}

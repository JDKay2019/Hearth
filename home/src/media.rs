//! Music and video playing in other apps (Spotify, a browser…), through
//! Windows' media controls: what's playing, play / pause, next, previous.

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Now {
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    PlayPause,
    Next,
    Previous,
}

fn com() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

fn session() -> Option<Session> {
    com();
    Manager::RequestAsync().ok()?.join().ok()?.GetCurrentSession().ok()
}

/// What's playing now (blocking: call from a worker).
pub fn now() -> Option<Now> {
    let s = session()?;
    let p = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let title = p.Title().map(|t| t.to_string()).unwrap_or_default();
    let artist = p.Artist().map(|t| t.to_string()).unwrap_or_default();
    let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == Status::Playing);
    let app = s.SourceAppUserModelId().map(|a| app_name(&a.to_string())).unwrap_or_default();
    (!title.is_empty() || !app.is_empty()).then_some(Now { title, artist, app, playing })
}

/// Play / pause, next or previous in the app playing (blocking).
pub fn send(c: Cmd) -> bool {
    let Some(s) = session() else { return false };
    let op = match c {
        Cmd::PlayPause => s.TryTogglePlayPauseAsync(),
        Cmd::Next => s.TrySkipNextAsync(),
        Cmd::Previous => s.TrySkipPreviousAsync(),
    };
    op.and_then(|o| o.join()).unwrap_or(false)
}

/// A readable app name from its id ("Spotify.exe", "SpotifyAB.SpotifyMusic_zpd…!Spotify", "Chrome").
fn app_name(aumid: &str) -> String {
    let s = aumid.rsplit('!').next().unwrap_or(aumid);
    let s = s.rsplit(['\\', '/']).next().unwrap_or(s);
    let s = s.strip_suffix(".exe").or_else(|| s.strip_suffix(".EXE")).unwrap_or(s);
    let s = if s.eq_ignore_ascii_case("app") { aumid.split(['_', '!']).next().unwrap_or(s).rsplit('.').next().unwrap_or(s) } else { s };
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn app_names() {
        assert_eq!(super::app_name("Spotify.exe"), "Spotify");
        assert_eq!(super::app_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
        assert_eq!(super::app_name("Chrome"), "Chrome");
        assert_eq!(super::app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"), "Microsoft.ZuneMusic");
        assert_eq!(super::app_name("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"), "Photos");
    }
}

// ----- A cached "now playing", read on a worker while a page shows it -----

static NOW: std::sync::Mutex<Option<Now>> = std::sync::Mutex::new(None);
static WANTED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Keep `current()` fresh (once a second) for the next ten seconds; call each
/// frame the Music page shows. `repaint` is called when it changes.
pub fn watch(repaint: impl Fn() + Send + 'static) {
    let mut w = WANTED.lock().unwrap();
    let running = w.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(10));
    *w = Some(std::time::Instant::now());
    drop(w);
    if running {
        return;
    }
    std::thread::spawn(move || loop {
        let n = now();
        let changed = *NOW.lock().unwrap() != n;
        *NOW.lock().unwrap() = n;
        if changed {
            repaint();
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        if WANTED.lock().unwrap().is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(10)) {
            return;
        }
    });
}

pub fn current() -> Option<Now> {
    NOW.lock().unwrap().clone()
}

/// Send a command on a worker.
pub fn send_async(c: Cmd) {
    std::thread::spawn(move || {
        send(c);
    });
}

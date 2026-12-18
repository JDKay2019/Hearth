//! The web browser: which are installed, which one the home screen uses
//! (Settings › Interface › Web browser; Windows' default unless chosen), and
//! opening it full screen.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

use crate::launchers::{reg_str, reg_subkeys};
use crate::{prefs, system};

const START: &str = "https://www.google.com";

#[derive(Clone, Debug, PartialEq)]
pub struct Browser {
    /// Its key under StartMenuInternet (saved as the choice).
    pub id: String,
    pub name: String,
    pub exe: PathBuf,
}

impl Browser {
    fn exe_name(&self) -> String {
        self.exe.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
    }
}

/// Browsers registered with Windows (Settings › Default apps lists the same).
pub fn installed() -> Vec<Browser> {
    let mut v: Vec<Browser> = Vec::new();
    for (root, base) in [
        (HKEY_CURRENT_USER, "SOFTWARE\\Clients\\StartMenuInternet"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\Clients\\StartMenuInternet"),
        (HKEY_LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\Clients\\StartMenuInternet"),
    ] {
        for id in reg_subkeys(root, base) {
            if id.eq_ignore_ascii_case("IEXPLORE.EXE") {
                continue;
            }
            let key = format!("{base}\\{id}");
            let Some(cmd) = reg_str(root, &format!("{key}\\shell\\open\\command"), "") else { continue };
            let exe = PathBuf::from(cmd.trim().trim_matches('"').split("\" ").next().unwrap_or("").trim_matches('"'));
            if !exe.is_file() || v.iter().any(|b| b.exe == exe) {
                continue;
            }
            let full = reg_str(root, &key, "").unwrap_or_else(|| id.clone());
            // Short enough for a settings row: "Microsoft Edge" -> "Edge", "Google Chrome" -> "Chrome".
            let name = full.trim_start_matches("Microsoft ").trim_start_matches("Google ").trim_start_matches("Mozilla ").to_string();
            v.push(Browser { id, name, exe });
        }
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

/// Windows' default browser, if it is one of `list`.
pub fn windows_default(list: &[Browser]) -> Option<Browser> {
    let prog = reg_str(
        HKEY_CURRENT_USER,
        "Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\UserChoice",
        "ProgId",
    )?
    .to_ascii_lowercase();
    let exe = [
        ("msedge", "msedge.exe"),
        ("chrome", "chrome.exe"),
        ("brave", "brave.exe"),
        ("firefox", "firefox.exe"),
        ("opera", "opera.exe"),
        ("vivaldi", "vivaldi.exe"),
    ]
    .iter()
    .find(|(p, _)| prog.starts_with(p))
    .map(|(_, e)| *e)?;
    list.iter().find(|b| b.exe_name() == exe).cloned()
}

/// The browser the home screen opens.
pub fn chosen() -> Option<Browser> {
    let list = installed();
    let id = prefs::browser();
    list.iter().find(|b| !id.is_empty() && b.id == id).cloned().or_else(|| windows_default(&list)).or_else(|| list.first().cloned())
}

/// Open it full screen on a start page; the home screen comes back when it closes.
pub fn open() -> bool {
    let Some(b) = chosen() else {
        // Nothing registered: let Windows open the page however it can.
        return Command::new("explorer.exe").arg(START).spawn().is_ok();
    };
    let name = b.exe_name();
    let args: Vec<&str> = match name.as_str() {
        "firefox.exe" => vec!["-new-window", START],
        "msedge.exe" | "chrome.exe" | "brave.exe" | "vivaldi.exe" | "opera.exe" => vec!["--new-window", "--start-fullscreen", START],
        _ => vec![START],
    };
    if Command::new(&b.exe).args(&args).spawn().is_err() {
        return false;
    }
    system::log(&format!("browser: opened {}", b.name));
    system::watch_opened_app(vec![name.clone()], true, false);
    make_fullscreen(name);
    true
}

/// `--start-fullscreen` is ignored when the browser was already running (in
/// the background, too). Once its window is in front, press F11 unless it
/// already covers the screen.
fn make_fullscreen(exe_name: String) {
    let _ = std::thread::Builder::new().name("browser-fs".into()).spawn(move || {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(250));
            let Some(h) = system::foreground_of(&exe_name) else { continue };
            // Let it finish opening (and apply --start-fullscreen if it will).
            std::thread::sleep(Duration::from_millis(800));
            if system::foreground_of(&exe_name) != Some(h) {
                continue;
            }
            if !system::covers_monitor(h) {
                system::log("browser: not full screen; pressing F11");
                system::press_key(windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F11);
            }
            return;
        }
    });
}

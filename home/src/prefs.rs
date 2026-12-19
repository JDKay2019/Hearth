//! The home screen's own settings (%LOCALAPPDATA%\Hearth\home.ini), and
//! the one Hearth setting it changes on your behalf ([hdr] ensure_on).

use std::path::PathBuf;

fn dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth"))
}

/// Hearth's data folder, for the lists' own files.
pub fn data_dir() -> Option<PathBuf> {
    dir()
}

fn ini() -> Option<PathBuf> {
    dir().map(|d| d.join("home.ini"))
}

fn read_key(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

/// `key = value` in a flat ini text: replace the line, or append one.
fn with_key(text: &str, key: &str, value: &str) -> String {
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| match l.split_once('=') {
            Some((k, _)) if k.trim() == key => {
                found = true;
                format!("{key}={value}")
            }
            _ => l.to_string(),
        })
        .collect();
    if !found {
        out.push(format!("{key}={value}"));
    }
    out.join("\n") + "\n"
}

/// The settings file as it stands: "" if there is none yet, None if it exists
/// but can't be read just now (being written by another home screen). Tries
/// for a moment before giving up.
fn load_ini() -> Option<String> {
    let p = ini()?;
    for _ in 0..20 {
        match std::fs::read(&p) {
            Ok(b) => return Some(String::from_utf8_lossy(&b).into_owned()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(String::new()),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(25)),
        }
    }
    None
}

fn read_ini() -> String {
    load_ini().unwrap_or_default()
}

/// Change one setting, keeping all the others. A file that can't be read is
/// left alone (writing it back would keep only this setting), and the new file
/// is written beside it and swapped in, so it is never seen half-written.
fn write_key(key: &str, value: &str) {
    let Some(p) = ini() else { return };
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let Some(text) = load_ini() else {
        crate::system::log(&format!("prefs: home.ini couldn't be read; {key} not saved"));
        return;
    };
    let tmp = p.with_extension(format!("ini.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, with_key(&text, key, value)).is_err() || std::fs::rename(&tmp, &p).is_err() {
        let _ = std::fs::remove_file(&tmp);
        crate::system::log(&format!("prefs: {key} not saved"));
    }
}

/// Settings › AI guide (guide.rs holds the names; API keys are not here).
pub fn guide(key: &str) -> String {
    read_key(&read_ini(), key).unwrap_or_default()
}

pub fn set_guide(key: &str, v: &str) {
    write_key(key, v);
}

/// Performance overlay: 0 off, 1 FPS, 2 basic, 3 full, 4 custom.
pub fn overlay() -> u8 {
    read_key(&read_ini(), "overlay").and_then(|v| v.parse().ok()).unwrap_or(0).min(4)
}

/// The overlay's look and custom metrics (overlay::Config::text).
pub fn overlay_style() -> String {
    read_key(&read_ini(), "overlay_style").unwrap_or_default()
}

pub fn set_overlay_style(v: &str) {
    write_key("overlay_style", v);
}

pub fn set_overlay(level: u8) {
    write_key("overlay", &level.to_string());
}

/// The web browser the home screen opens (its StartMenuInternet key; "" = Windows default).
/// Button prompts: "" (the input in use), "Xbox", "PlayStation" or "Keyboard".
pub fn prompts() -> String {
    read_key(&read_ini(), "prompts").unwrap_or_default()
}

pub fn set_prompts(v: &str) {
    write_key("prompts", v);
}

/// Navigation sounds (on unless turned off).
pub fn sounds() -> bool {
    read_key(&read_ini(), "sounds").as_deref() != Some("0")
}

pub fn set_sounds(on: bool) {
    write_key("sounds", if on { "1" } else { "0" });
}

/// The accent colour: "" (from the game's art) or a named colour (theme.rs).
pub fn accent() -> String {
    read_key(&read_ini(), "accent").unwrap_or_default()
}

pub fn set_accent(name: &str) {
    write_key("accent", name);
}

pub fn browser() -> String {
    read_key(&read_ini(), "browser").unwrap_or_default()
}

pub fn set_browser(id: &str) {
    write_key("browser", id);
}

/// When a non-Steam game was last started from the home screen (Unix time).
pub fn last_played(game: &str) -> u64 {
    read_key(&read_ini(), &format!("played.{game}")).and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn record_played(game: &str, when: u64) {
    write_key(&format!("played.{game}"), &when.to_string());
}

/// Start this launcher hidden with Game Mode? `default` when never set.
pub fn preload(launcher: &str, default: bool) -> bool {
    read_key(&read_ini(), &format!("preload.{launcher}")).map_or(default, |v| v == "1")
}

pub fn set_preload(launcher: &str, on: bool) {
    write_key(&format!("preload.{launcher}"), if on { "1" } else { "0" });
}

pub fn load_ui_scale() -> f32 {
    ini()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| read_key(&t, "ui_scale"))
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|v| (0.75..=2.0).contains(v))
        .unwrap_or(1.0)
}

pub fn save_ui_scale(v: f32) {
    write_key("ui_scale", &format!("{v:.2}"));
}

/// Set `[hdr] ensure_on` in a TOML text, keeping everything else.
fn with_hdr(text: &str, on: bool) -> String {
    let line = format!("ensure_on = {on}");
    let mut out: Vec<String> = Vec::new();
    let mut in_hdr = false;
    let mut done = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') {
            if in_hdr && !done {
                out.push(line.clone());
                done = true;
            }
            in_hdr = t == "[hdr]";
        } else if in_hdr && !done && t.split('=').next().is_some_and(|k| k.trim() == "ensure_on") {
            out.push(line.clone());
            done = true;
            continue;
        }
        out.push(l.to_string());
    }
    if in_hdr && !done {
        out.push(line.clone());
        done = true;
    }
    if !done {
        if out.last().is_some_and(|l| !l.trim().is_empty()) {
            out.push(String::new());
        }
        out.push("[hdr]".into());
        out.push(line);
    }
    out.join("\n") + "\n"
}

/// Hearth switches HDR on at every sign-in unless told otherwise: keep it
/// in step with the HDR choice made here (per-user config, overrides machine).
pub fn set_manager_hdr(on: bool) {
    let Some(d) = dir() else { return };
    let p = d.join("config.toml");
    let _ = std::fs::create_dir_all(&d);
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let _ = std::fs::write(&p, with_hdr(&old, on));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_keys() {
        assert_eq!(with_key("", "ui_scale", "1.25"), "ui_scale=1.25\n");
        assert_eq!(with_key("a=1\nui_scale=1.00\n", "ui_scale", "0.90"), "a=1\nui_scale=0.90\n");
        assert_eq!(read_key("a=1\nui_scale = 1.10\n", "ui_scale").as_deref(), Some("1.10"));
    }

    #[test]
    fn hdr_toml() {
        assert_eq!(with_hdr("", false), "[hdr]\nensure_on = false\n");
        assert_eq!(with_hdr("hotkey = \"F1\"\n", false), "hotkey = \"F1\"\n\n[hdr]\nensure_on = false\n");
        assert_eq!(
            with_hdr("[hdr]\nensure_on = true\n[cover]\nenabled = true\n", false),
            "[hdr]\nensure_on = false\n[cover]\nenabled = true\n"
        );
        assert_eq!(with_hdr("[hdr]\n[cover]\nenabled = true\n", true), "[hdr]\nensure_on = true\n[cover]\nenabled = true\n");
    }
}

/// Which of Hearth's two HDR profiles is in use ("" = none).
pub fn hdr_profile() -> String {
    read_key(&read_ini(), "hdr_profile").unwrap_or_default()
}

pub fn set_hdr_profile(name: &str) {
    write_key("hdr_profile", name);
}

/// The driver refused to turn on AMD Fluid Motion Frames (its global switch
/// isn't offered on this driver): show it as not available.
pub fn afmf_refused() -> bool {
    read_key(&read_ini(), "afmf_refused").is_some_and(|v| v == "1")
}

pub fn set_afmf_refused() {
    write_key("afmf_refused", "1");
}

/// Favourite games (app ids), for the Favourites tab.
pub fn favourites() -> std::collections::HashSet<u32> {
    read_key(&read_ini(), "favourites")
        .map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_default()
}

pub fn set_favourites(f: &std::collections::HashSet<u32>) {
    let mut v: Vec<u32> = f.iter().copied().collect();
    v.sort_unstable();
    write_key("favourites", &v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
}

/// Desktop switching: slide between virtual desktops (prototype) instead of minimizing.
/// The session manager reads this key too.
pub fn virtual_desktop() -> bool {
    // Slide needs the session manager's console desktop.
    !crate::system::portable() && read_key(&read_ini(), "virtual_desktop").is_some_and(|v| v == "1")
}

pub fn set_virtual_desktop(on: bool) {
    write_key("virtual_desktop", if on { "1" } else { "0" });
}

/// Apps section: categories you chose for apps (app id → category).
/// Stored as `cat>id` entries joined by '|'.
pub fn app_categories() -> std::collections::HashMap<String, String> {
    read_key(&read_ini(), "app_categories")
        .map(|v| v.split('|').filter_map(|e| e.split_once('>')).map(|(c, id)| (id.to_string(), c.to_string())).collect())
        .unwrap_or_default()
}

pub fn set_app_categories(m: &std::collections::HashMap<String, String>) {
    let mut v: Vec<String> = m.iter().filter(|(id, c)| !id.contains('|') && !c.contains(['|', '>'])).map(|(id, c)| format!("{c}>{id}")).collect();
    v.sort();
    write_key("app_categories", &v.join("|"));
}

/// Apps pinned to the Apps section's Favourites (app ids joined by '|').
pub fn app_pins() -> std::collections::HashSet<String> {
    read_key(&read_ini(), "app_pins").map(|v| v.split('|').filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

pub fn set_app_pins(p: &std::collections::HashSet<String>) {
    let mut v: Vec<&str> = p.iter().map(String::as_str).filter(|id| !id.contains('|')).collect();
    v.sort_unstable();
    write_key("app_pins", &v.join("|"));
}

/// Where GOG games installed by Hearth go (empty: chosen automatically).
pub fn gog_dir() -> String {
    read_key(&read_ini(), "gog_dir").unwrap_or_default()
}

pub fn set_gog_dir(v: &str) {
    write_key("gog_dir", v);
}

/// Games hidden from the library (their keys), as favourites are kept.
pub fn hidden() -> std::collections::HashSet<u32> {
    read_key(&read_ini(), "hidden").map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()).unwrap_or_default()
}

pub fn set_hidden(h: &std::collections::HashSet<u32>) {
    let mut v: Vec<u32> = h.iter().copied().collect();
    v.sort_unstable();
    write_key("hidden", &v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","));
}

/// Steam: the library folder new games install to (empty: the one with the
/// most free space), and whether Hearth installs them (SteamCMD) or
/// Steam's own install window does.
pub fn steam_dir() -> String {
    read_key(&read_ini(), "steam_dir").unwrap_or_default()
}

pub fn set_steam_dir(v: &str) {
    write_key("steam_dir", v);
}

pub fn steam_installs_here() -> bool {
    read_key(&read_ini(), "steam_installer").is_some_and(|v| v == "hearth" || v == "consolemode")
}

pub fn set_steam_installs_here(on: bool) {
    write_key("steam_installer", if on { "hearth" } else { "steam" });
}

/// The home screen's finding: what All games shows, and the rows' order (find.rs keys).
pub fn library_show() -> String {
    read_key(&read_ini(), "library_show").unwrap_or_default()
}

pub fn set_library_show(v: &str) {
    write_key("library_show", v);
}

pub fn library_sort() -> String {
    read_key(&read_ini(), "library_sort").unwrap_or_default()
}

pub fn set_library_sort(v: &str) {
    write_key("library_sort", v);
}

/// The launch animation (launchfx::STYLES; Zoom unless changed).
pub fn launch_anim() -> u8 {
    read_key(&read_ini(), "launch_anim").and_then(|v| v.parse().ok()).unwrap_or(1).min(3)
}

pub fn set_launch_anim(v: u8) {
    write_key("launch_anim", &v.to_string());
}

/// The running game's live picture on the Resume card (on unless turned off).
pub fn live_picture() -> bool {
    read_key(&read_ini(), "live_picture").as_deref() != Some("0")
}

pub fn set_live_picture(on: bool) {
    write_key("live_picture", if on { "1" } else { "0" });
}

/// The splash screen style (splash::STYLES; Ring unless changed). hearth.exe
/// reads the same key for its cover.
pub fn splash_style() -> u8 {
    crate::splash::saved_style(&read_ini())
}

pub fn set_splash_style(v: u8) {
    write_key("splash", &v.to_string());
}

/// Achievement popups over a running game (on unless turned off).
pub fn ach_popup() -> bool {
    read_key(&read_ini(), "ach_popup").as_deref() != Some("0")
}

pub fn set_ach_popup(on: bool) {
    write_key("ach_popup", if on { "1" } else { "0" });
}

/// Settings › Interface › High contrast (off unless turned on).
pub fn high_contrast() -> bool {
    read_key(&read_ini(), "high_contrast").as_deref() == Some("1")
}

pub fn set_high_contrast(on: bool) {
    write_key("high_contrast", if on { "1" } else { "0" });
}

/// Settings › Interface › Reduce motion (off unless turned on).
pub fn reduce_motion() -> bool {
    read_key(&read_ini(), "reduce_motion").as_deref() == Some("1")
}

pub fn set_reduce_motion(on: bool) {
    write_key("reduce_motion", if on { "1" } else { "0" });
}

/// Sleep when idle: seconds of no input before the PC sleeps (0 = off, the default).
pub fn idle_sleep_secs() -> u64 {
    read_key(&read_ini(), "idle_sleep").and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn set_idle_sleep_secs(secs: u64) {
    write_key("idle_sleep", &secs.to_string());
}

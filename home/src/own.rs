//! "Your games": games that aren't from a launcher's library. Two kinds:
//! the non-Steam games added to Steam (read from its shortcuts.vdf, started
//! through Steam so its controller settings and overlay apply), and programs
//! or apps added here, from Files (an .exe) or the Apps section (a Start menu app).

use crate::library::{Game, Launch, Source};
use crate::launchers::key_for;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// ----- games added here -----

/// A game added here: its name, and an .exe path or "app:<Start menu app id>".
#[derive(Clone, Debug, PartialEq)]
pub struct Added {
    pub name: String,
    pub target: String,
}

impl Added {
    pub fn key(&self) -> u32 {
        key_for(Source::Own, &self.target.to_lowercase())
    }
}

/// The list, read once; in test runs changes stay in memory.
static ADDED: Mutex<Option<Vec<Added>>> = Mutex::new(None);

fn file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth").join("own-games.txt"))
}

/// One game a line: name, a tab, the target.
fn parse(text: &str) -> Vec<Added> {
    text.lines()
        .filter_map(|l| {
            let (name, target) = l.split_once('\t')?;
            let (name, target) = (name.trim(), target.trim());
            (!name.is_empty() && !target.is_empty()).then(|| Added { name: name.into(), target: target.into() })
        })
        .collect()
}

fn with_list<T>(f: impl FnOnce(&mut Vec<Added>) -> T) -> T {
    let mut g = ADDED.lock().unwrap_or_else(|e| e.into_inner());
    let list = g.get_or_insert_with(|| file().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse(&t)).unwrap_or_default());
    f(list)
}

fn save(list: &[Added]) {
    if crate::system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) || cfg!(test) {
        return;
    }
    let Some(p) = file() else { return };
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let text: String = list.iter().map(|a| format!("{}\t{}\r\n", a.name.replace(['\t', '\r', '\n'], " "), a.target)).collect();
    let tmp = p.with_extension(format!("txt.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, text).is_err() || std::fs::rename(&tmp, &p).is_err() {
        let _ = std::fs::remove_file(&tmp);
        crate::system::log("own games: the list couldn't be saved");
    }
}

pub fn added() -> Vec<Added> {
    with_list(|l| l.clone())
}

/// Add a game; false if it's already there.
pub fn add(name: &str, target: &str) -> bool {
    with_list(|l| {
        if l.iter().any(|a| a.target.eq_ignore_ascii_case(target)) {
            return false;
        }
        l.push(Added { name: name.trim().into(), target: target.into() });
        save(l);
        true
    })
}

/// The game added here with this key, if it is one.
pub fn find(key: u32) -> Option<Added> {
    with_list(|l| l.iter().find(|a| a.key() == key).cloned())
}

pub fn remove(key: u32) {
    with_list(|l| {
        l.retain(|a| a.key() != key);
        save(l);
    })
}

pub fn rename(key: u32, name: &str) {
    with_list(|l| {
        if let Some(a) = l.iter_mut().find(|a| a.key() == key) {
            a.name = name.trim().into();
        }
        save(l);
    })
}

/// A name for a program: its description from the exe, else its file name.
pub fn name_for_exe(path: &Path) -> String {
    crate::shell::exe_description(path)
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())
}

// ----- Steam's non-Steam games -----

/// A non-Steam game added to Steam.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcut {
    pub appid: u32,
    pub name: String,
    pub exe: String,
    pub start_dir: String,
    pub last_played: u64,
    pub hidden: bool,
}

impl Shortcut {
    /// Steam's game id for it (steam://rungameid/...).
    pub fn game_id(&self) -> u64 {
        ((self.appid as u64) << 32) | 0x0200_0000
    }
}

/// Read a binary shortcuts.vdf: a map of maps, each field a type byte (0 map,
/// 1 string, 2 32-bit number, 8 end of map), a name and its value.
pub fn parse_shortcuts(data: &[u8]) -> Vec<Shortcut> {
    struct R<'a> {
        d: &'a [u8],
        i: usize,
    }
    impl R<'_> {
        fn byte(&mut self) -> Option<u8> {
            let b = *self.d.get(self.i)?;
            self.i += 1;
            Some(b)
        }
        fn cstr(&mut self) -> Option<String> {
            let end = self.d[self.i..].iter().position(|b| *b == 0)? + self.i;
            let s = String::from_utf8_lossy(&self.d[self.i..end]).into_owned();
            self.i = end + 1;
            Some(s)
        }
        fn u32(&mut self) -> Option<u32> {
            let b = self.d.get(self.i..self.i + 4)?;
            self.i += 4;
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        /// Skip the rest of a map.
        fn skip_map(&mut self) -> Option<()> {
            loop {
                match self.byte()? {
                    8 => return Some(()),
                    0 => {
                        self.cstr()?;
                        self.skip_map()?;
                    }
                    1 => {
                        self.cstr()?;
                        self.cstr()?;
                    }
                    2 => {
                        self.cstr()?;
                        self.u32()?;
                    }
                    _ => return None,
                }
            }
        }
    }
    let mut r = R { d: data, i: 0 };
    let mut out = Vec::new();
    // 00 "shortcuts" { 00 "0" { ... } 00 "1" { ... } 08 } 08
    if r.byte() != Some(0) || r.cstr().is_none() {
        return out;
    }
    while let Some(t) = r.byte() {
        if t != 0 || r.cstr().is_none() {
            break; // 08: the end of the list
        }
        let mut s = Shortcut { appid: 0, name: String::new(), exe: String::new(), start_dir: String::new(), last_played: 0, hidden: false };
        let ok = (|| -> Option<()> {
            loop {
                match r.byte()? {
                    8 => return Some(()),
                    0 => {
                        r.cstr()?;
                        r.skip_map()?;
                    }
                    1 => {
                        let k = r.cstr()?.to_lowercase();
                        let v = r.cstr()?;
                        match k.as_str() {
                            "appname" => s.name = v,
                            "exe" => s.exe = v.trim().trim_matches('"').to_string(),
                            "startdir" => s.start_dir = v.trim().trim_matches('"').to_string(),
                            _ => {}
                        }
                    }
                    2 => {
                        let k = r.cstr()?.to_lowercase();
                        let v = r.u32()?;
                        match k.as_str() {
                            "appid" => s.appid = v,
                            "lastplaytime" => s.last_played = v as u64,
                            "ishidden" => s.hidden = v != 0,
                            _ => {}
                        }
                    }
                    _ => return None,
                }
            }
        })();
        if ok.is_none() {
            break;
        }
        if !s.name.trim().is_empty() && s.appid != 0 {
            out.push(s);
        }
    }
    out
}

/// Every Steam account's non-Steam games on this PC, with each account's art folder.
fn shortcuts() -> Vec<(Shortcut, PathBuf)> {
    let Some(root) = crate::library::steam_root() else { return Vec::new() };
    let mut out: Vec<(Shortcut, PathBuf)> = Vec::new();
    let Ok(users) = std::fs::read_dir(root.join("userdata")) else { return out };
    for u in users.flatten() {
        let config = u.path().join("config");
        let Ok(data) = std::fs::read(config.join("shortcuts.vdf")) else { continue };
        for s in parse_shortcuts(&data) {
            if !out.iter().any(|(o, _)| o.appid == s.appid) {
                out.push((s, config.join("grid")));
            }
        }
    }
    out
}

/// Art Steam keeps for a non-Steam game: grid/<appid>p (cover), <appid> (wide),
/// <appid>_hero and <appid>_logo, as .png or .jpg.
fn grid_art(grid: &Path, appid: u32, suffix: &str) -> Option<PathBuf> {
    ["png", "jpg", "jpeg", "webp"].iter().map(|e| grid.join(format!("{appid}{suffix}.{e}"))).find(|p| p.is_file())
}

// ----- as games -----

/// Your games, for the library.
pub fn games() -> Vec<Game> {
    let mut v = Vec::new();
    let mut exes: Vec<String> = Vec::new();
    for a in added() {
        let (launch, dir, installed) = match a.target.strip_prefix("app:") {
            Some(id) => (Launch::App { aumid: id.to_string() }, None, true),
            None => {
                let exe = PathBuf::from(&a.target);
                let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
                exes.push(a.target.to_lowercase());
                let ok = exe.is_file();
                (Launch::Exe { exe, dir: dir.clone() }, Some(dir), ok)
            }
        };
        if !installed {
            continue; // on a drive that isn't plugged in, say: back when it is
        }
        v.push(Game { appid: a.key(), source: Source::Own, launch, dir, name: a.name.clone(), last_played: 0, needs_update: false, header: None, cover: None, hero: None, logo: None, installed: true });
    }
    let launcher_dirs = crate::launchers::launcher_dirs();
    for (s, grid) in shortcuts() {
        if s.hidden || exes.contains(&s.exe.to_lowercase()) {
            continue;
        }
        let dir = shortcut_dir(&s.exe, &s.start_dir).filter(|d| !crate::launchers::is_launcher_dir(d, &launcher_dirs));
        v.push(Game {
            appid: key_for(Source::Own, &format!("steam:{}", s.appid)),
            source: Source::Own,
            launch: Launch::SteamShortcut { game_id: s.game_id() },
            dir: dir.filter(|d| d.is_dir()),
            name: s.name.clone(),
            last_played: s.last_played,
            needs_update: false,
            header: grid_art(&grid, s.appid, ""),
            cover: grid_art(&grid, s.appid, "p"),
            hero: grid_art(&grid, s.appid, "_hero"),
            logo: grid_art(&grid, s.appid, "_logo"),
            installed: true,
        });
    }
    v
}

/// The folder a non-Steam game runs from, to watch it and find its window:
/// the exe's own folder. Its "Start in" folder only when the exe has no folder
/// of its own: GOG Galaxy writes its own folder there for the games it adds.
fn shortcut_dir(exe: &str, start_dir: &str) -> Option<PathBuf> {
    let from_exe = Path::new(exe).parent().filter(|p| p.is_absolute()).map(Path::to_path_buf);
    from_exe.or_else(|| (!start_dir.is_empty()).then(|| PathBuf::from(start_dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_dir_is_the_exes_folder() {
        // As GOG Galaxy writes it: the game's exe, Galaxy's own folder to start in.
        assert_eq!(
            shortcut_dir("D:\\Games\\Cyberpunk 2077\\REDprelauncher.exe", "C:\\Program Files (x86)\\GOG Galaxy\\"),
            Some(PathBuf::from("D:\\Games\\Cyberpunk 2077"))
        );
        assert_eq!(shortcut_dir("game.exe", "D:\\Games\\X"), Some(PathBuf::from("D:\\Games\\X")));
        assert_eq!(shortcut_dir("game.exe", ""), None);
    }

    fn field_str(out: &mut Vec<u8>, k: &str, v: &str) {
        out.push(1);
        out.extend(k.as_bytes());
        out.push(0);
        out.extend(v.as_bytes());
        out.push(0);
    }

    fn field_num(out: &mut Vec<u8>, k: &str, v: u32) {
        out.push(2);
        out.extend(k.as_bytes());
        out.push(0);
        out.extend(v.to_le_bytes());
    }

    #[test]
    fn reads_steams_shortcuts() {
        let mut d = vec![0];
        d.extend(b"shortcuts\0");
        for (i, (name, hidden)) in [("RetroArch", 0), ("Hidden one", 1)].iter().enumerate() {
            d.push(0);
            d.extend(format!("{i}\0").as_bytes());
            field_num(&mut d, "appid", 0xC000_0001 + i as u32);
            field_str(&mut d, "AppName", name);
            field_str(&mut d, "Exe", "\"C:\\RetroArch\\retroarch.exe\"");
            field_str(&mut d, "StartDir", "\"C:\\RetroArch\\\"");
            field_num(&mut d, "IsHidden", *hidden);
            field_num(&mut d, "LastPlayTime", 1_700_000_000);
            d.push(0);
            d.extend(b"tags\0");
            field_str(&mut d, "0", "Emulators");
            d.push(8);
            d.push(8);
        }
        d.extend([8, 8]);
        let v = parse_shortcuts(&d);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].name, "RetroArch");
        assert_eq!(v[0].exe, "C:\\RetroArch\\retroarch.exe");
        assert_eq!(v[0].start_dir, "C:\\RetroArch\\");
        assert_eq!(v[0].last_played, 1_700_000_000);
        assert!(!v[0].hidden && v[1].hidden);
        assert_eq!(v[0].game_id(), (0xC000_0001u64 << 32) | 0x0200_0000);
        // Cut short: what was whole is kept, no panic.
        assert!(parse_shortcuts(&d[..d.len() / 2]).len() <= 1);
        assert!(parse_shortcuts(&[]).is_empty());
    }

    #[test]
    fn reads_the_added_list() {
        let v = parse("RetroArch\tC:\\RetroArch\\retroarch.exe\r\nbad line\r\nPlex\tapp:Plex.Plex_abc!App\r\n");
        assert_eq!(v.len(), 2);
        assert_eq!(v[1].target, "app:Plex.Plex_abc!App");
    }
}

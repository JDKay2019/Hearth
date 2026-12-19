//! Installed games. Steam's are read straight from Steam's files (no network,
//! no Steam API); other launchers are in launchers.rs.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Which launcher a game belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Steam,
    Gog,
    Epic,
    Ubisoft,
    Ea,
    BattleNet,
    Xbox,
    /// Your games: added here, or non-Steam games added to Steam (own.rs).
    Own,
}

/// How to start a game.
#[derive(Clone, Debug)]
pub enum Launch {
    Steam(u32),
    /// GOG id, game folder, and the exe to run when Galaxy isn't installed.
    Gog { id: String, dir: PathBuf, exe: PathBuf, args: String },
    /// `com.epicgames.launcher://apps/...` id (namespace:item:app).
    Epic { uri_id: String },
    Ubisoft { id: String },
    /// A Store (Xbox app) game: its app id, opened through shell:AppsFolder.
    App { aumid: String },
    /// A game started by its own exe (EA, Battle.net: the exe hands over to its launcher).
    Exe { exe: PathBuf, dir: PathBuf },
    /// A non-Steam game added to Steam: started through Steam (steam://rungameid/...).
    SteamShortcut { game_id: u64 },
}

#[derive(Clone, Debug)]
pub struct Game {
    /// Unique key: the Steam app id, or a hash for other launchers (high bit set).
    pub appid: u32,
    pub source: Source,
    pub launch: Launch,
    /// Install folder (used to tell when a non-Steam game has exited).
    pub dir: Option<PathBuf>,
    pub name: String,
    /// Unix time; 0 = never played.
    pub last_played: u64,
    pub needs_update: bool,
    /// Wide tile art (library_header.jpg / header.jpg).
    pub header: Option<PathBuf>,
    /// Portrait cover for the library grid (Steam library_capsule.jpg, GOG vertical cover).
    pub cover: Option<PathBuf>,
    /// Full-width background art.
    pub hero: Option<PathBuf>,
    /// Transparent title logo.
    pub logo: Option<PathBuf>,
    /// False for a game you own that isn't installed (A installs it through its launcher).
    pub installed: bool,
}

/// Steam tools that aren't games.
const HIDDEN_APPS: &[u32] = &[
    228980,  // Steamworks Common Redistributables
    1070560, // Steam Linux Runtime 1.0
    1391110, // Steam Linux Runtime 2.0
    1628350, // Steam Linux Runtime 3.0
    1493710, // Proton Experimental
    1826330, // Proton EasyAntiCheat Runtime
    1161040, // Proton BattlEye Runtime
];

/// Split a VDF/ACF text file into quoted tokens and braces.
pub(crate) fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                let mut s = String::new();
                while let Some(c) = chars.next() {
                    match c {
                        '\\' => {
                            if let Some(n) = chars.next() {
                                s.push(match n {
                                    'n' => '\n',
                                    't' => '\t',
                                    other => other,
                                });
                            }
                        }
                        '"' => break,
                        other => s.push(other),
                    }
                }
                out.push(s);
            }
            '{' | '}' => out.push(c.to_string()),
            '/' if chars.peek() == Some(&'/') => {
                // comment to end of line
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Top-level (depth 1) key/value pairs of an ACF file.
fn acf_fields(text: &str) -> Vec<(String, String)> {
    let t = tokens(text);
    let mut out = Vec::new();
    let mut depth = 0;
    let mut i = 0;
    while i < t.len() {
        match t[i].as_str() {
            "{" => depth += 1,
            "}" => depth -= 1,
            _ => {
                if depth == 1 && i + 1 < t.len() && t[i + 1] != "{" && t[i + 1] != "}" {
                    out.push((t[i].clone(), t[i + 1].clone()));
                    i += 1;
                }
            }
        }
        i += 1;
    }
    out
}

pub fn steam_root() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let key: Vec<u16> = "Software\\Valve\\Steam\0".encode_utf16().collect();
    let val: Vec<u16> = "SteamPath\0".encode_utf16().collect();
    let mut buf = [0u16; 520];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            val.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut _,
            &mut len,
        )
    };
    let from_reg = if r == 0 {
        let n = buf.iter().position(|&c| c == 0).unwrap_or(0);
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..n]).replace('/', "\\")))
    } else {
        None
    };
    from_reg
        .filter(|p| p.is_dir())
        .or_else(|| Some(PathBuf::from("C:\\Program Files (x86)\\Steam")).filter(|p| p.is_dir()))
}

fn library_paths(root: &Path) -> Vec<PathBuf> {
    let mut out = vec![root.to_path_buf()];
    if let Ok(text) = fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
        let t = tokens(&text);
        for w in t.windows(2) {
            if w[0].eq_ignore_ascii_case("path") {
                let p = PathBuf::from(&w[1]);
                if !out.iter().any(|o| o.to_string_lossy().eq_ignore_ascii_case(&p.to_string_lossy())) {
                    out.push(p);
                }
            }
        }
    }
    out
}

/// Look for one of `names` in librarycache\<appid>\ or one level below it
/// (newer Steam builds put files in hashed subfolders).
fn find_art(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    for n in names {
        let p = dir.join(n);
        if p.is_file() {
            return Some(p);
        }
    }
    let subdirs: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    for n in names {
        for d in &subdirs {
            let p = d.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

/// An installed Steam game's folder (steamapps\common\<installdir>), from its app manifest.
pub fn steam_game_dir(appid: u32) -> Option<PathBuf> {
    let root = steam_root()?;
    library_paths(&root).into_iter().find_map(|lib| {
        let apps = lib.join("steamapps");
        let text = fs::read_to_string(apps.join(format!("appmanifest_{appid}.acf"))).ok()?;
        let f = acf_fields(&text);
        let dir = f.iter().find(|(k, _)| k.eq_ignore_ascii_case("installdir")).map(|(_, v)| v.as_str())?;
        if dir.is_empty() || dir.contains(['\\', '/', ':']) || dir == ".." {
            return None;
        }
        Some(apps.join("common").join(dir)).filter(|d| d.is_dir())
    })
}

/// Installed Steam games.
pub fn scan_steam() -> Vec<Game> {
    let Some(root) = steam_root() else { return Vec::new() };
    let cache = root.join("appcache").join("librarycache");
    let mut seen = HashSet::new();
    let mut games = Vec::new();
    for lib in library_paths(&root) {
        let Ok(entries) = fs::read_dir(lib.join("steamapps")) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(bytes) = fs::read(e.path()) else { continue };
            let text = String::from_utf8_lossy(&bytes);
            let f = acf_fields(&text);
            let get = |k: &str| f.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str());
            let Some(appid) = get("appid").and_then(|v| v.parse::<u32>().ok()) else { continue };
            let flags: u32 = get("StateFlags").and_then(|v| v.parse().ok()).unwrap_or(0);
            if flags & 4 == 0 || HIDDEN_APPS.contains(&appid) || !seen.insert(appid) {
                continue;
            }
            let title = get("name").unwrap_or("Unknown game").to_string();
            let lower = title.to_ascii_lowercase();
            if lower.contains("redistributable") || lower.starts_with("proton ") || lower.starts_with("steam linux runtime") {
                continue;
            }
            let dir = cache.join(appid.to_string());
            games.push(Game {
                appid,
                source: Source::Steam,
                launch: Launch::Steam(appid),
                dir: None,
                name: title,
                last_played: get("LastPlayed").and_then(|v| v.parse().ok()).unwrap_or(0),
                needs_update: flags & 2 != 0,
                header: find_art(&dir, &["library_header.jpg", "header.jpg"]),
                hero: find_art(&dir, &["library_hero.jpg", "library_hero_blur.jpg"]),
                cover: find_art(&dir, &["library_capsule.jpg", "library_600x900.jpg", "library_600x900_2x.jpg"]),
                logo: find_art(&dir, &["logo.png"]),
                installed: true,
            });
        }
    }
    games.sort_by(|a, b| b.last_played.cmp(&a.last_played).then_with(|| a.name.cmp(&b.name)));
    games
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_acf() {
        let t = r#""AppState"
{
	"appid"		"730"
	"name"		"Counter-Strike 2"
	"StateFlags"		"6"
	"InstalledDepots"
	{
		"731" { "manifest" "1" }
	}
	"LastPlayed"		"1786043445"
}"#;
        let f = acf_fields(t);
        assert!(f.contains(&("appid".into(), "730".into())));
        assert!(f.contains(&("LastPlayed".into(), "1786043445".into())));
        assert!(!f.iter().any(|(k, _)| k == "manifest"));
    }
    #[test]
    fn parses_library_paths() {
        let t = tokens(r#""libraryfolders" { "0" { "path" "D:\\Games" } }"#);
        assert!(t.windows(2).any(|w| w[0] == "path" && w[1] == "D:\\Games"));
    }
}


// ----- games you own that aren't installed -----

fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn cstr(b: &[u8], p: &mut usize) -> String {
    let start = *p;
    while *p < b.len() && b[*p] != 0 {
        *p += 1;
    }
    let s = String::from_utf8_lossy(&b[start..*p]).into_owned();
    *p += 1;
    s
}

/// common/name and common/type.
fn kv_name_type(d: &[u8], strings: Option<&[String]>) -> (Option<String>, Option<String>) {
    let mut f = kv_common(d, strings, &["name", "type"]).into_iter();
    (f.next().flatten(), f.next().flatten())
}

/// The wanted string keys of "common" (name, type, controller_support ...) from
/// one app's binary key-values in appinfo.vdf, in the order asked.
fn kv_common(d: &[u8], strings: Option<&[String]>, keys: &[&str]) -> Vec<Option<String>> {
    let (mut p, mut depth, mut in_common) = (0usize, 0usize, false);
    let mut found: Vec<Option<String>> = vec![None; keys.len()];
    while p < d.len() && found.iter().any(|f| f.is_none()) {
        let t = d[p];
        p += 1;
        if t == 8 || t == 11 {
            if depth == 0 {
                break;
            }
            if depth == 2 && in_common {
                break; // the end of "common"
            }
            depth -= 1;
            continue;
        }
        let key = match strings {
            Some(tab) => {
                let Some(i) = u32_at(d, p) else { break };
                p += 4;
                tab.get(i as usize).cloned().unwrap_or_default()
            }
            None => cstr(d, &mut p),
        };
        match t {
            0 => {
                depth += 1;
                if depth == 2 && key == "common" {
                    in_common = true;
                }
            }
            1 => {
                let v = cstr(d, &mut p);
                if in_common && depth == 2 {
                    if let Some(i) = keys.iter().position(|k| *k == key) {
                        found[i] = Some(v);
                    }
                }
            }
            2 | 3 | 4 | 6 => p += 4,
            7 | 10 => p += 8,
            5 => {
                while p + 1 < d.len() && (d[p] != 0 || d[p + 1] != 0) {
                    p += 2;
                }
                p += 2;
            }
            _ => break,
        }
    }
    found
}

/// `read` of each wanted app's key-values in Steam's appcache\appinfo.vdf.
fn appinfo<T>(b: &[u8], want: &HashSet<u32>, read: &dyn Fn(&[u8], Option<&[String]>) -> Option<T>) -> Vec<(u32, T)> {
    let mut out = Vec::new();
    let Some(magic) = u32_at(b, 0) else { return out };
    let (mut pos, strings): (usize, Option<Vec<String>>) = match magic {
        // v29+: keys are indexes into a string table at the end.
        0x0756_4429 => {
            let Some(off) = b.get(8..16).map(|s| u64::from_le_bytes(s.try_into().unwrap()) as usize) else { return out };
            let Some(n) = u32_at(b, off) else { return out };
            let mut p = off + 4;
            let tab = (0..n).map(|_| cstr(b, &mut p)).collect();
            (16, Some(tab))
        }
        0x0756_4428 => (8, None),
        _ => return out,
    };
    while let (Some(appid), Some(size)) = (u32_at(b, pos), u32_at(b, pos + 4)) {
        if appid == 0 {
            break;
        }
        let end = (pos + 8 + size as usize).min(b.len());
        // After the size: state, last update, token, sha1, change number, sha1 (60 bytes).
        if want.contains(&appid) && pos + 68 < end {
            if let Some(t) = read(&b[pos + 68..end], strings.as_deref()) {
                out.push((appid, t));
            }
        }
        pos = end;
    }
    out
}

/// Newer Steam clients split appinfo into appcache/appinfo/appinfo_NN.vdf
/// (magic 0x0756442A): a header, a table of 80-byte entries (app id at +8, size
/// at +16), the key-name table, then each app's 20-byte hash and key-values.
fn appinfo_shard<T>(b: &[u8], want: &HashSet<u32>, read: &dyn Fn(&[u8], Option<&[String]>) -> Option<T>) -> Vec<(u32, T)> {
    let mut out = Vec::new();
    if u32_at(b, 0) != Some(0x0756_442A) {
        return out;
    }
    let (Some(n), Some(tbl), Some(nstr), Some(kv)) = (u32_at(b, 0x10), u32_at(b, 0x14), u32_at(b, 0x18), u32_at(b, 0x20)) else { return out };
    let (n, tbl, nstr, kv) = (n as usize, tbl as usize, nstr as usize, kv as usize);
    if n == 0 || tbl % n != 0 || kv > b.len() {
        return out;
    }
    let stride = tbl / n;
    let mut p = 0x24 + tbl + 8;
    let strings: Vec<String> = (0..nstr).map(|_| cstr(b, &mut p)).collect();
    let mut pos = b.len() - kv;
    for i in 0..n {
        let e = 0x24 + i * stride;
        let (Some(appid), Some(size)) = (u32_at(b, e + 8), u32_at(b, e + 16)) else { break };
        let end = (pos + size as usize).min(b.len());
        if want.contains(&appid) && pos + 20 < end {
            if let Some(t) = read(&b[pos + 20..end], Some(&strings)) {
                out.push((appid, t));
            }
        }
        pos = end;
    }
    out
}

/// `read` for the wanted apps, from the single appinfo.vdf or the newer sharded cache.
fn appinfo_all<T>(root: &Path, want: &HashSet<u32>, read: &dyn Fn(&[u8], Option<&[String]>) -> Option<T>) -> Vec<(u32, T)> {
    match fs::read(root.join("appcache").join("appinfo.vdf")) {
        Ok(bytes) => appinfo(&bytes, want, read),
        Err(_) => {
            let Ok(rd) = fs::read_dir(root.join("appcache").join("appinfo")) else { return Vec::new() };
            rd.flatten().filter_map(|e| fs::read(e.path()).ok()).flat_map(|b| appinfo_shard(&b, want, read)).collect()
        }
    }
}

/// Which of these Steam games say they work with a controller (full or partial support).
pub fn steam_controller_support(ids: &HashSet<u32>) -> HashSet<u32> {
    let Some(root) = steam_root() else { return HashSet::new() };
    let read = |d: &[u8], s: Option<&[String]>| kv_common(d, s, &["controller_support"]).into_iter().next().flatten();
    appinfo_all(&root, ids, &read).into_iter().filter(|(_, v)| v.eq_ignore_ascii_case("full") || v.eq_ignore_ascii_case("partial")).map(|(id, _)| id).collect()
}

/// Steam games in your library that aren't installed: the apps Steam keeps
/// library artwork for, that its app cache says are games.
pub fn steam_owned(installed: &HashSet<u32>) -> Vec<Game> {
    let Some(root) = steam_root() else { return Vec::new() };
    let cache = root.join("appcache").join("librarycache");
    let want: HashSet<u32> = fs::read_dir(&cache)
        .map(|rd| rd.flatten().filter_map(|e| e.file_name().to_string_lossy().parse::<u32>().ok()).collect())
        .unwrap_or_default();
    let want: HashSet<u32> = want.into_iter().filter(|id| !installed.contains(id) && !HIDDEN_APPS.contains(id)).collect();
    let read = |d: &[u8], s: Option<&[String]>| match kv_name_type(d, s) {
        (Some(n), Some(t)) => Some((n, t)),
        _ => None,
    };
    let found: Vec<(u32, (String, String))> = appinfo_all(&root, &want, &read);
    found
        .into_iter()
        .map(|(id, (n, t))| (id, n, t))
        .filter(|(_, _, t)| t.eq_ignore_ascii_case("game"))
        // Betas and playtests: usually closed, and not installable any more.
        .filter(|(_, n, _)| {
            let l = n.to_lowercase();
            !(l.ends_with(" beta") || l.contains("open beta") || l.contains("closed beta") || l.contains("playtest") || l.contains("test server") || l.ends_with(" pts"))
        })
        .map(|(appid, name, _)| {
            let dir = cache.join(appid.to_string());
            Game {
                appid,
                source: Source::Steam,
                launch: Launch::Steam(appid),
                dir: None,
                name,
                last_played: 0,
                needs_update: false,
                header: find_art(&dir, &["library_header.jpg", "header.jpg"]),
                hero: find_art(&dir, &["library_hero.jpg", "library_hero_blur.jpg"]),
                cover: find_art(&dir, &["library_capsule.jpg", "library_600x900.jpg", "library_600x900_2x.jpg"]),
                logo: find_art(&dir, &["logo.png"]),
                installed: false,
            }
        })
        .collect()
}

/// The vertical cover address GOG Galaxy keeps for a game (its "originalImages" piece).
pub fn gog_cover_url(id: &str) -> Option<String> {
    use rusqlite::{Connection, OpenFlags};
    let uri = "file:///C:/ProgramData/GOG.com/Galaxy/storage/galaxy-2.0.db?immutable=1";
    let c = Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let v: String = c
        .query_row(
            "SELECT gp.value FROM GamePieces gp JOIN GamePieceTypes t ON t.id = gp.gamePieceTypeId WHERE gp.releaseKey = ?1 AND t.type = 'originalImages' LIMIT 1",
            [format!("gog_{id}")],
            |r| r.get(0),
        )
        .ok()?;
    let j: serde_json::Value = serde_json::from_str(&v).ok()?;
    j.get("verticalCover").and_then(|u| u.as_str()).filter(|u| u.starts_with("http")).map(str::to_string)
}

/// GOG games you own (GOG Galaxy's library database), as (id, title); DLC left out.
pub fn gog_owned() -> Vec<(String, String)> {
    use rusqlite::{Connection, OpenFlags};
    // immutable=1: read without taking locks, so Galaxy is never disturbed.
    let uri = "file:///C:/ProgramData/GOG.com/Galaxy/storage/galaxy-2.0.db?immutable=1";
    let Ok(c) = Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX) else {
        return Vec::new();
    };
    let piece = |t: &str| {
        format!("(SELECT gp.value FROM GamePieces gp JOIN GamePieceTypes t ON t.id = gp.gamePieceTypeId WHERE gp.releaseKey = lr.releaseKey AND t.type = '{t}' LIMIT 1)")
    };
    let sql = format!("SELECT lr.releaseKey, {}, {}, {} FROM LibraryReleases lr WHERE lr.releaseKey LIKE 'gog_%'", piece("title"), piece("parent"), piece("meta"));
    let Ok(mut s) = c.prepare(&sql) else { return Vec::new() };
    let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?, r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?)));
    let mut out: Vec<(String, String)> = Vec::new();
    for (key, title, parent, meta) in rows.into_iter().flatten().flatten() {
        if parent.is_some_and(|p| p.contains("gog_")) {
            continue; // DLC
        }
        // Goodies (discount codes and the like) have no developer or genre.
        let meta = meta.and_then(|m| serde_json::from_str::<serde_json::Value>(&m).ok());
        let empty = |k: &str| meta.as_ref().and_then(|m| m.get(k)).and_then(|x| x.as_array()).is_none_or(|a| a.is_empty());
        if empty("developers") && empty("genres") {
            continue;
        }
        let title = title.and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).and_then(|j| j.get("title").and_then(|x| x.as_str()).map(str::to_string));
        let id = key.trim_start_matches("gog_").to_string();
        if let Some(t) = title.filter(|t| !t.is_empty()) {
            if !out.iter().any(|(i, _)| *i == id) {
                out.push((id, t));
            }
        }
    }
    out
}

#[cfg(test)]
mod owned_tests {
    use super::*;

    #[test]
    fn reads_binary_kv() {
        // appinfo { common { name "Half" type "Game" } }, keys from a string table.
        let tab = vec!["appinfo".to_string(), "common".into(), "name".into(), "type".into()];
        let mut d = vec![0u8];
        d.extend(0u32.to_le_bytes());
        d.push(0);
        d.extend(1u32.to_le_bytes());
        d.push(2);
        d.extend(9u32.to_le_bytes()); // an int to skip (unknown key)
        d.extend(5i32.to_le_bytes());
        d.push(1);
        d.extend(2u32.to_le_bytes());
        d.extend(b"Half\0");
        d.push(1);
        d.extend(3u32.to_le_bytes());
        d.extend(b"Game\0");
        d.extend([8, 8, 8]);
        assert_eq!(kv_name_type(&d, Some(&tab)), (Some("Half".into()), Some("Game".into())));
    }

    #[test]
    #[ignore]
    fn probe_controller_support() {
        let ids: HashSet<u32> = scan_steam().iter().map(|g| g.appid).collect();
        let pad = steam_controller_support(&ids);
        println!("installed {} games, with controller support {}", ids.len(), pad.len());
    }

    #[test]
    #[ignore]
    fn probe_this_pc() {
        let installed: HashSet<u32> = scan_steam().iter().map(|g| g.appid).collect();
        let s = steam_owned(&installed);
        println!("steam owned, not installed: {}", s.len());
        for g in s.iter().take(8) {
            println!("  {} {}", g.appid, g.name);
        }
        let g = gog_owned();
        println!("gog owned: {}  {:?}", g.len(), g.iter().take(5).collect::<Vec<_>>());
    }
}

// ----- Steam downloads in progress -----

static STEAM_DL: std::sync::Mutex<Option<HashMap<u32, (u64, u64)>>> = std::sync::Mutex::new(None);
static STEAM_DONE: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
static STEAM_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a Steam download started since last asked (the All tab shows it).
pub fn take_steam_started() -> bool {
    STEAM_STARTED.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// Watch Steam's install records for downloads (every two seconds while one
/// runs, five otherwise); `repaint` is called when something changed.
pub fn watch_steam_downloads(repaint: impl Fn() + Send + 'static) {
    std::thread::spawn(move || loop {
        // Not while a game is played: Steam's records are read again on return.
        if crate::system::RESTING.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_secs(1));
            continue;
        }
        let now = read_steam_downloads();
        let mut g = STEAM_DL.lock().unwrap();
        let before = g.take().unwrap_or_default();
        let gone: Vec<u32> = before.keys().filter(|k| !now.contains_key(k)).copied().collect();
        if now.keys().any(|k| !before.contains_key(k)) {
            STEAM_STARTED.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        let changed = before != now;
        let busy = !now.is_empty();
        *g = Some(now);
        drop(g);
        if !gone.is_empty() {
            STEAM_DONE.lock().unwrap().extend(gone);
        }
        if changed {
            repaint();
        }
        std::thread::sleep(std::time::Duration::from_secs(if busy { 2 } else { 5 }));
    });
}

/// A Steam download in progress: (bytes done, bytes in all; 0 while queued).
pub fn steam_download(appid: u32) -> Option<(u64, u64)> {
    STEAM_DL.lock().unwrap().as_ref().and_then(|m| m.get(&appid).copied())
}

/// All Steam downloads in progress: (appid, done, total), by appid.
pub fn steam_downloads() -> Vec<(u32, u64, u64)> {
    let mut v: Vec<_> = STEAM_DL.lock().unwrap().as_ref().map(|m| m.iter().map(|(k, (d, t))| (*k, *d, *t)).collect()).unwrap_or_default();
    v.sort_by_key(|x| x.0);
    v
}

/// Steam downloads that stopped since last asked (finished, or cancelled).
pub fn take_steam_done() -> Vec<u32> {
    std::mem::take(&mut *STEAM_DONE.lock().unwrap())
}

/// Installs and updates Steam is downloading or unpacking, from appmanifest_*.acf.
fn read_steam_downloads() -> HashMap<u32, (u64, u64)> {
    let mut out = HashMap::new();
    let Some(root) = steam_root() else { return out };
    let mut log: Option<String> = None;
    for lib in library_paths(&root) {
        let Ok(entries) = fs::read_dir(lib.join("steamapps")) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !(name.starts_with("appmanifest_") && name.ends_with(".acf")) {
                continue;
            }
            let Ok(bytes) = fs::read(e.path()) else { continue };
            if let Some((id, (mut done, total))) = download_state(&String::from_utf8_lossy(&bytes)) {
                // Steam rewrites the manifest only now and then: estimate from
                // its download log (the rate, every minute) meanwhile.
                if total > 0 && done < total {
                    let text = log.get_or_insert_with(|| log_tail(&root.join("logs").join("content_log.txt")));
                    if let Some(est) = log_progress(text, id, local_now()) {
                        done = done.max(est.min(total / 100 * 99));
                    }
                }
                out.insert(id, (done, total));
            }
        }
    }
    out
}

/// The last megabyte of Steam's content log.
fn log_tail(p: &Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = fs::File::open(p) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(1 << 20)));
    let mut b = Vec::new();
    let _ = f.read_to_end(&mut b);
    String::from_utf8_lossy(&b).into_owned()
}

/// Seconds for a "[YYYY-MM-DD HH:MM:SS]" log stamp (local time; only differences matter).
fn log_secs(line: &str) -> Option<i64> {
    let s = line.strip_prefix('[')?.get(..19)?;
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    Some(civil_secs(n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?))
}

fn civil_secs(y: i64, m: i64, d: i64, h: i64, mi: i64, s: i64) -> i64 {
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d;
    ((days * 24 + h) * 60 + mi) * 60 + s
}

fn local_now() -> i64 {
    let mut t: windows_sys::Win32::Foundation::SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t) };
    civil_secs(t.wYear as i64, t.wMonth as i64, t.wDay as i64, t.wHour as i64, t.wMinute as i64, t.wSecond as i64)
}

/// Bytes downloaded, estimated from the log: where the last "update started"
/// for the app began, plus the logged rate over the time since (paused: none).
fn log_progress(text: &str, appid: u32, now: i64) -> Option<u64> {
    let tag = format!("AppID {appid} update started : download ");
    let pos = text.rfind(&tag)?;
    let line_start = text[..pos].rfind('\n').map_or(0, |i| i + 1);
    let mut t = log_secs(&text[line_start..])?;
    let mut bytes = text[pos + tag.len()..].split('/').next()?.trim().parse::<u64>().ok()? as f64;
    let mut rate = 0.0;
    let me = format!("AppID {appid} ");
    for line in text[pos..].lines().skip(1) {
        let Some(ts) = log_secs(line) else { continue };
        if let Some(r) = line.split("Current download rate: ").nth(1) {
            let mbps: f64 = r.trim().trim_end_matches("Mbps").trim().parse().unwrap_or(0.0);
            bytes += mbps * 125_000.0 * (ts - t).max(0) as f64;
            t = ts;
            rate = mbps;
        } else if line.contains("update started") && !line.contains(&me) {
            // Another download took over: ours stopped.
            bytes += rate * 125_000.0 * (ts - t).max(0) as f64;
            t = ts;
            rate = 0.0;
        } else if line.contains(&me) && (line.contains("Paused") || line.contains("canceled") || line.contains("Fully Installed")) {
            bytes += rate * 125_000.0 * (ts - t).max(0) as f64;
            t = ts;
            rate = 0.0;
        }
    }
    bytes += rate * 125_000.0 * (now - t).clamp(0, 90) as f64;
    Some(bytes as u64)
}

/// One manifest's download, if it has one: not fully installed, or an update running.
fn download_state(text: &str) -> Option<(u32, (u64, u64))> {
    let f = acf_fields(text);
    let get = |k: &str| f.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).and_then(|(_, v)| v.parse::<u64>().ok());
    let id = get("appid")? as u32;
    let flags = get("StateFlags").unwrap_or(0);
    let (dl, to_dl) = (get("BytesDownloaded").unwrap_or(0), get("BytesToDownload").unwrap_or(0));
    let (st, to_st) = (get("BytesStaged").unwrap_or(0), get("BytesToStage").unwrap_or(0));
    let installing = flags & 4 == 0 && flags != 0;
    // An update counts once Steam has started it (1024; 256 running), not while it waits.
    let updating = flags & 4 != 0 && flags & (256 | 1024) != 0 && to_dl > 0 && dl < to_dl;
    if !(installing || updating) || HIDDEN_APPS.contains(&id) {
        return None;
    }
    Some((id, if to_dl > 0 && dl < to_dl { (dl, to_dl) } else { (st, to_st) }))
}

#[cfg(test)]
mod download_tests {
    #[test]
    fn reads_download_state() {
        let m = |flags: u32, dl: u64, to: u64| format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"570\"\n\t\"StateFlags\"\t\t\"{flags}\"\n\t\"BytesToDownload\"\t\t\"{to}\"\n\t\"BytesDownloaded\"\t\t\"{dl}\"\n}}\n");
        assert_eq!(super::download_state(&m(1026, 50, 200)), Some((570, (50, 200))));
        assert_eq!(super::download_state(&m(4, 0, 0)), None);
        assert_eq!(super::download_state(&m(1028, 10, 100)), Some((570, (10, 100))));
        assert_eq!(super::download_state(&m(6, 0, 0)), None);
    }

    #[test]
    fn estimates_from_log() {
        let log = "[2026-12-13 18:49:42] AppID 7 update started : download 1000/9000000000, store 0/0\n[2026-12-13 18:50:42] Current download rate: 80.000 Mbps\n[2026-12-13 18:51:42] AppID 7 state changed : Update Paused,\n";
        let t0 = super::log_secs("[2026-12-13 18:49:42]").unwrap();
        // 60 s at 80 Mbps = 600 MB, then 60 s more at that rate, then paused.
        assert_eq!(super::log_progress(log, 7, t0 + 600), Some(1000 + 1_200_000_000));
        assert_eq!(super::log_progress(log, 8, t0), None);
        assert_eq!(super::log_secs("[2026-12-14 00:00:00]").unwrap() - super::log_secs("[2026-12-13 23:59:59]").unwrap(), 1);
    }
}

#[cfg(test)]
mod probe_downloads {
    #[test]
    #[ignore]
    fn steam_downloads_here() {
        eprintln!("{:?}", super::read_steam_downloads());
    }
}

// ----- For SteamCMD installs -----

/// Steam's library folders (the main one first).
pub fn steam_libraries() -> Vec<PathBuf> {
    steam_root().map(|r| library_paths(&r)).unwrap_or_default()
}

/// The 64-bit Steam id of the account Steam signed in with last (loginusers.vdf).
pub fn steam_id64() -> Option<String> {
    let text = fs::read_to_string(steam_root()?.join("config").join("loginusers.vdf")).ok()?;
    id64_of(&text)
}

fn id64_of(text: &str) -> Option<String> {
    let t = tokens(text);
    let (mut cur, mut first, mut recent) = (None::<String>, None::<String>, None::<String>);
    for (i, w) in t.iter().enumerate() {
        if w.len() == 17 && w.starts_with("7656119") && w.bytes().all(|b| b.is_ascii_digit()) {
            cur = Some(w.clone());
            first.get_or_insert_with(|| w.clone());
        } else if w.eq_ignore_ascii_case("MostRecent") && t.get(i + 1).is_some_and(|v| v == "1") {
            recent = cur.clone();
        }
    }
    recent.or(first)
}

/// The account Steam signed in with last (loginusers.vdf, "MostRecent").
pub fn steam_account() -> Option<String> {
    let text = fs::read_to_string(steam_root()?.join("config").join("loginusers.vdf")).ok()?;
    account_of(&text)
}

fn account_of(text: &str) -> Option<String> {
    let t = tokens(text);
    let (mut cur, mut first, mut recent) = (None::<String>, None::<String>, None::<String>);
    for w in t.windows(2) {
        if w[0].eq_ignore_ascii_case("AccountName") {
            cur = Some(w[1].clone());
            first.get_or_insert_with(|| w[1].clone());
        } else if w[0].eq_ignore_ascii_case("MostRecent") && w[1] == "1" {
            recent = cur.clone();
        }
    }
    recent.or(first)
}

/// A game's install folder name, from Steam's app info ("config" › "installdir").
pub fn steam_installdir(appid: u32) -> Option<String> {
    let b = fs::read(steam_root()?.join("appcache").join("appinfo.vdf")).ok()?;
    let magic = u32_at(&b, 0)?;
    let (mut pos, strings): (usize, Option<Vec<String>>) = match magic {
        0x0756_4429 => {
            let off = b.get(8..16).map(|s| u64::from_le_bytes(s.try_into().unwrap()) as usize)?;
            let n = u32_at(&b, off)?;
            let mut p = off + 4;
            (16, Some((0..n).map(|_| cstr(&b, &mut p)).collect()))
        }
        0x0756_4428 => (8, None),
        _ => return None,
    };
    while let (Some(id), Some(size)) = (u32_at(&b, pos), u32_at(&b, pos + 4)) {
        if id == 0 {
            return None;
        }
        let end = (pos + 8 + size as usize).min(b.len());
        if id == appid && pos + 68 < end {
            return kv_string(&b[pos + 68..end], strings.as_deref(), "config", "installdir").filter(|s| !s.is_empty() && !s.contains(['\\', '/', ':']) && s != "..");
        }
        pos = end;
    }
    None
}

/// One string two levels down (section › key) in a binary key-value block.
fn kv_string(d: &[u8], strings: Option<&[String]>, section: &str, want: &str) -> Option<String> {
    let (mut p, mut depth, mut inside) = (0usize, 0usize, false);
    while p < d.len() {
        let t = d[p];
        p += 1;
        if t == 8 || t == 11 {
            if depth == 0 {
                break;
            }
            if depth == 2 {
                inside = false;
            }
            depth -= 1;
            continue;
        }
        let key = match strings {
            Some(tab) => {
                let i = u32_at(d, p)?;
                p += 4;
                tab.get(i as usize).cloned().unwrap_or_default()
            }
            None => cstr(d, &mut p),
        };
        match t {
            0 => {
                depth += 1;
                if depth == 2 && key == section {
                    inside = true;
                }
            }
            1 => {
                let v = cstr(d, &mut p);
                if inside && depth == 2 && key == want {
                    return Some(v);
                }
            }
            2 | 3 | 4 | 6 => p += 4,
            7 | 10 => p += 8,
            5 => {
                while p + 1 < d.len() && (d[p] != 0 || d[p + 1] != 0) {
                    p += 2;
                }
                p += 2;
            }
            _ => break,
        }
    }
    None
}

#[cfg(test)]
mod steamcmd_support_tests {
    #[test]
    fn picks_most_recent_account() {
        let v = "\"users\"\n{\n\t\"1\"\n\t{\n\t\t\"AccountName\"\t\t\"alpha\"\n\t\t\"MostRecent\"\t\t\"0\"\n\t}\n\t\"2\"\n\t{\n\t\t\"AccountName\"\t\t\"beta\"\n\t\t\"MostRecent\"\t\t\"1\"\n\t}\n}\n";
        assert_eq!(super::account_of(v).as_deref(), Some("beta"));
        assert_eq!(super::account_of("\"users\" { \"1\" { \"AccountName\" \"solo\" } }").as_deref(), Some("solo"));
    }

    #[test]
    #[ignore]
    fn probe_installdir_here() {
        eprintln!("account {:?}", super::steam_account().map(|a| a.len()));
        eprintln!("cs2 {:?} crimson {:?}", super::steam_installdir(730), super::steam_installdir(3321460));
        eprintln!("libraries {:?}", super::steam_libraries());
    }
}

//! Achievements and play time for the game card, read from what the launchers
//! keep on this PC (no sign-in):
//!
//! - Steam: `appcache\stats\UserGameStatsSchema_<appid>.bin` (names,
//!   descriptions, icons) and `UserGameStats_<account>_<appid>.bin` (what is
//!   unlocked, and when), both in Steam's binary key-value format; play time
//!   from `userdata\<account>\config\localconfig.vdf`. Icons come from
//!   Steam's public image server.
//! - GOG: Galaxy's database (`Achievements`, `LocalizedAchievements`,
//!   `UserAchievements`, `GameTimes`).
//!
//! Loading runs on its own thread; icons are downloaded once into
//! `%LOCALAPPDATA%\Hearth\art\ach`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

use crate::library::{self, Game, Launch, Source};

#[derive(Clone, Debug, Default)]
pub struct Ach {
    pub name: String,
    pub desc: String,
    /// Hidden until unlocked (the card shows "Hidden achievement").
    pub hidden: bool,
    /// Unix time it was unlocked.
    pub unlocked: Option<u64>,
    /// Share of players who have it, in percent (Steam's global stats, GOG Galaxy).
    pub rarity: Option<f32>,
    /// The game's own id for it (Steam: matches the global stats).
    api: String,
    /// The icon file, once downloaded (colour; the card greys locked ones).
    pub icon: Option<PathBuf>,
    url: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Info {
    /// Minutes played, if the launcher records it.
    pub minutes: Option<u64>,
    pub achs: Vec<Ach>,
    /// This launcher's achievements can be read at all.
    pub supported: bool,
    /// Steam cloud saves for the game, if it has any (card: "Cloud saves").
    pub cloud: Option<crate::cloud::Status>,
}

impl Info {
    pub fn unlocked(&self) -> usize {
        self.achs.iter().filter(|a| a.unlocked.is_some()).count()
    }
}

/// Start loading for `g`. The receiver gets the info at once (icons that are
/// already on disk), then again once missing icons have been downloaded.
pub fn load(g: &Game, ctx: eframe::egui::Context) -> Receiver<Info> {
    let (tx, rx) = channel();
    let g = g.clone();
    let _ = std::thread::Builder::new().name("achievements".into()).spawn(move || {
        let mut info = match &g.launch {
            Launch::Steam(appid) => steam(*appid),
            Launch::Gog { id, .. } => gog(id),
            _ => Info::default(),
        };
        sort(&mut info.achs);
        let dir = icon_dir();
        for a in &mut info.achs {
            if let (Some(u), Some(d)) = (&a.url, &dir) {
                let p = d.join(icon_name(g.source, u));
                if p.is_file() {
                    a.icon = Some(p);
                }
            }
        }
        if let Launch::Steam(appid) = &g.launch {
            if let Some(r) = steam_rarity(*appid, false) {
                apply_rarity(&mut info.achs, &r);
            }
        }
        let missing = info.achs.iter().any(|a| a.icon.is_none() && a.url.is_some());
        if tx.send(info.clone()).is_err() {
            return;
        }
        ctx.request_repaint();
        // Fresh global percentages (once a day per game).
        if let Launch::Steam(appid) = &g.launch {
            if info.achs.iter().any(|a| a.rarity.is_none()) {
                if let Some(r) = steam_rarity(*appid, true) {
                    apply_rarity(&mut info.achs, &r);
                    if tx.send(info.clone()).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
        }
        if !missing {
            return;
        }
        let Some(d) = dir else { return };
        let _ = std::fs::create_dir_all(&d);
        // Eight downloads at a time; the card is updated as icons arrive.
        let queue: Vec<(usize, String, PathBuf)> = info
            .achs
            .iter()
            .enumerate()
            .filter(|(_, a)| a.icon.is_none())
            .filter_map(|(i, a)| a.url.clone().map(|u| (i, d.join(icon_name(g.source, &u)), u)))
            .map(|(i, p, u)| (i, u, p))
            .collect();
        let queue = std::sync::Arc::new(std::sync::Mutex::new(queue));
        let (done_tx, done_rx) = channel::<(usize, PathBuf)>();
        for _ in 0..8 {
            let (q, done) = (queue.clone(), done_tx.clone());
            let _ = std::thread::Builder::new().name("ach-icon".into()).spawn(move || loop {
                let Some((i, u, p)) = q.lock().ok().and_then(|mut q| q.pop()) else { return };
                if crate::launchers::art::download(&u, &p) && done.send((i, p)).is_err() {
                    return;
                }
            });
        }
        drop(done_tx);
        let mut got = 0;
        let mut last = std::time::Instant::now();
        loop {
            let r = done_rx.recv_timeout(std::time::Duration::from_millis(300));
            if let Ok((i, p)) = &r {
                info.achs[*i].icon = Some(p.clone());
                got += 1;
            }
            let finished = matches!(r, Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
            if finished || last.elapsed() >= std::time::Duration::from_millis(300) {
                last = std::time::Instant::now();
                if tx.send(info.clone()).is_err() {
                    // The card was closed: the threads finish what they took, nothing more is sent.
                    if let Ok(mut q) = queue.lock() {
                        q.clear();
                    }
                    return;
                }
                ctx.request_repaint();
            }
            if finished {
                break;
            }
        }
        crate::system::log(&format!("achievements: {} icons downloaded for {}", got, g.name));
    });
    rx
}

/// Steam's global unlock percentages for a game, by achievement id: from the
/// cache (`fetch` false), or fetched (public, no account) when the cache is a day old.
fn steam_rarity(appid: u32, fetch: bool) -> Option<std::collections::HashMap<String, f32>> {
    let path = icon_dir()?.join(format!("steam-{appid}-rarity.json"));
    let fresh = path.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|age| age < std::time::Duration::from_secs(86400));
    let bytes = if fetch && !fresh {
        let url = format!("https://api.steampowered.com/ISteamUserStats/GetGlobalAchievementPercentagesForApp/v0002/?gameid={appid}&format=json");
        let b = crate::launchers::art::get(&url)?;
        let _ = std::fs::create_dir_all(path.parent()?);
        let _ = std::fs::write(&path, &b);
        b
    } else if !fetch {
        std::fs::read(&path).ok()?
    } else {
        return None;
    };
    parse_rarity(&bytes)
}

fn parse_rarity(bytes: &[u8]) -> Option<std::collections::HashMap<String, f32>> {
    let j: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let list = j.pointer("/achievementpercentages/achievements")?.as_array()?;
    Some(
        list.iter()
            .filter_map(|a| {
                let name = a.get("name")?.as_str()?.to_string();
                let p = a.get("percent")?;
                let p = p.as_f64().or_else(|| p.as_str().and_then(|s| s.parse().ok()))? as f32;
                Some((name, p))
            })
            .collect(),
    )
}

fn apply_rarity(achs: &mut [Ach], r: &std::collections::HashMap<String, f32>) {
    for a in achs {
        if let Some(p) = r.get(&a.api) {
            a.rarity = Some(*p);
        }
    }
}

/// Xbox-style tiers: ("Common", …) for a percentage.
pub fn rarity_tier(p: f32) -> &'static str {
    if p < 5.0 {
        "Ultra rare"
    } else if p < 25.0 {
        "Rare"
    } else if p < 50.0 {
        "Uncommon"
    } else {
        "Common"
    }
}

/// Unlocked first (newest first), then locked, hidden ones last.
fn sort(v: &mut [Ach]) {
    v.sort_by(|a, b| {
        let rank = |x: &Ach| if x.unlocked.is_some() { 0 } else if x.hidden { 2 } else { 1 };
        rank(a).cmp(&rank(b)).then_with(|| b.unlocked.cmp(&a.unlocked))
    });
}

fn icon_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth").join("art").join("ach"))
}

fn icon_name(source: Source, url: &str) -> String {
    // FNV-1a of the address: stable and short.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let ext = if url.to_ascii_lowercase().ends_with(".png") { "png" } else { "jpg" };
    format!("{}-{h:016x}.{ext}", format!("{source:?}").to_lowercase())
}

// ----- Steam -----

/// Steam's binary key-value format: a type byte, a NUL-terminated key, then
/// the value; 0 opens a section, 8 closes one.
#[derive(Debug, Clone)]
enum Kv {
    Map(Vec<(String, Kv)>),
    Str(String),
    Int(i64),
}

impl Kv {
    fn get(&self, k: &str) -> Option<&Kv> {
        match self {
            Kv::Map(m) => m.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v),
            _ => None,
        }
    }
    fn entries(&self) -> &[(String, Kv)] {
        match self {
            Kv::Map(m) => m,
            _ => &[],
        }
    }
    fn int(&self) -> Option<i64> {
        match self {
            Kv::Int(i) => Some(*i),
            Kv::Str(s) => s.trim().parse().ok(),
            Kv::Map(_) => None,
        }
    }
    /// Text: a plain string, or the English one of a localized set.
    fn text(&self) -> Option<String> {
        match self {
            Kv::Str(s) => Some(s.clone()),
            Kv::Map(m) => self
                .get("english")
                .and_then(|e| e.text())
                .or_else(|| m.iter().find(|(k, _)| k != "token").and_then(|(_, v)| v.text())),
            Kv::Int(i) => Some(i.to_string()),
        }
    }
}

fn parse_kv(d: &[u8]) -> Option<Kv> {
    fn cstr(d: &[u8], p: &mut usize) -> Option<String> {
        let end = d[*p..].iter().position(|&b| b == 0)? + *p;
        let s = String::from_utf8_lossy(&d[*p..end]).to_string();
        *p = end + 1;
        Some(s)
    }
    fn map(d: &[u8], p: &mut usize, depth: u32) -> Option<Vec<(String, Kv)>> {
        let mut out = Vec::new();
        if depth > 32 {
            return None;
        }
        while *p < d.len() {
            let t = d[*p];
            *p += 1;
            if t == 8 {
                return Some(out);
            }
            let k = cstr(d, p)?;
            let v = match t {
                0 => Kv::Map(map(d, p, depth + 1)?),
                1 => Kv::Str(cstr(d, p)?),
                2 | 3 | 4 | 6 => {
                    let b = d.get(*p..*p + 4)?;
                    *p += 4;
                    let raw = [b[0], b[1], b[2], b[3]];
                    if t == 3 { Kv::Int(f32::from_le_bytes(raw) as i64) } else { Kv::Int(i32::from_le_bytes(raw) as i64) }
                }
                7 | 10 => {
                    let b = d.get(*p..*p + 8)?;
                    *p += 8;
                    Kv::Int(i64::from_le_bytes(b.try_into().ok()?))
                }
                _ => return None,
            };
            out.push((k, v));
        }
        Some(out)
    }
    let mut p = 0;
    map(d, &mut p, 0).map(Kv::Map)
}

/// The Steam account folders in userdata, most recently used first.
pub(crate) fn steam_accounts(root: &Path) -> Vec<String> {
    let mut v: Vec<(std::time::SystemTime, String)> = std::fs::read_dir(root.join("userdata"))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    name.parse::<u64>().ok()?;
                    let t = e.path().join("config").join("localconfig.vdf").metadata().and_then(|m| m.modified()).ok()?;
                    Some((t, name))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(_, n)| n).collect()
}

/// Minutes played from localconfig.vdf: the `"<appid>"` section that has a "Playtime".
fn steam_minutes(text: &str, appid: u32) -> Option<u64> {
    let key = format!("\"{appid}\"");
    let lines: Vec<&str> = text.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        if l.trim() != key || lines.get(i + 1).map(|n| n.trim()) != Some("{") {
            continue;
        }
        let mut depth = 0;
        for l in &lines[i + 1..] {
            let t = l.trim();
            if t == "{" {
                depth += 1;
            } else if t == "}" {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            } else if depth == 1 {
                let parts: Vec<&str> = t.split('"').filter(|s| !s.trim().is_empty()).collect();
                if parts.len() == 2 && parts[0] == "Playtime" {
                    return parts[1].parse().ok();
                }
            }
        }
    }
    None
}

/// Steam's play minutes for every game, from the most recent account's localconfig.vdf.
pub fn steam_playtimes() -> std::collections::HashMap<u32, u64> {
    let Some(root) = library::steam_root() else { return Default::default() };
    let Some(acc) = steam_accounts(&root).into_iter().next() else { return Default::default() };
    std::fs::read_to_string(root.join("userdata").join(acc).join("config").join("localconfig.vdf")).map(|t| crate::lists::playtimes(&t)).unwrap_or_default()
}

/// Play time and (unlocked, total) achievements from local files only: no downloads.
pub fn brief(g: &Game) -> (Option<u64>, Option<(usize, usize)>) {
    let info = match &g.launch {
        Launch::Steam(appid) => steam(*appid),
        Launch::Gog { id, .. } => gog(id),
        _ => return (None, None),
    };
    (info.minutes, (!info.achs.is_empty()).then(|| (info.unlocked(), info.achs.len())))
}

/// (name, unlocked) for each of a Steam game's achievements, from local files only.
pub fn steam_snapshot(appid: u32) -> Vec<(String, bool)> {
    steam(appid).achs.into_iter().map(|a| (a.name, a.unlocked.is_some())).collect()
}

/// When Steam last wrote this game's progress file: cheap to poll, so the
/// snapshot is read only after it changes.
pub fn steam_stamp(appid: u32) -> Option<std::time::SystemTime> {
    let root = library::steam_root()?;
    let stats = root.join("appcache").join("stats");
    steam_accounts(&root).iter().filter_map(|a| stats.join(format!("UserGameStats_{a}_{appid}.bin")).metadata().and_then(|m| m.modified()).ok()).max()
}

fn steam(appid: u32) -> Info {
    let mut info = Info { supported: true, ..Default::default() };
    let Some(root) = library::steam_root() else { return info };
    let accounts = steam_accounts(&root);
    info.cloud = crate::cloud::read(appid, &root, &accounts);
    if let Some(acc) = accounts.first() {
        if let Ok(t) = std::fs::read_to_string(root.join("userdata").join(acc).join("config").join("localconfig.vdf")) {
            info.minutes = steam_minutes(&t, appid);
        }
    }
    let stats = root.join("appcache").join("stats");
    let Some(schema) = std::fs::read(stats.join(format!("UserGameStatsSchema_{appid}.bin"))).ok().and_then(|d| parse_kv(&d)) else {
        return info;
    };
    // Progress: the newest account's file for this game.
    let user = accounts
        .iter()
        .find_map(|a| std::fs::read(stats.join(format!("UserGameStats_{a}_{appid}.bin"))).ok())
        .and_then(|d| parse_kv(&d));
    info.achs = steam_achs(&schema, user.as_ref(), appid);
    info
}

fn steam_achs(schema: &Kv, user: Option<&Kv>, appid: u32) -> Vec<Ach> {
    let mut out = Vec::new();
    let Some((_, game)) = schema.entries().first() else { return out };
    let cache = user.and_then(|u| u.get("cache"));
    for (stat_id, stat) in game.get("stats").map(|s| s.entries()).unwrap_or_default() {
        let Some(bits) = stat.get("bits") else { continue };
        let progress = cache.and_then(|c| c.get(stat_id));
        let data = progress.and_then(|p| p.get("data")).and_then(|d| d.int()).unwrap_or(0) as u32;
        for (bit, a) in bits.entries() {
            let Ok(b) = bit.parse::<u32>() else { continue };
            let disp = a.get("display");
            let field = |k: &str| disp.and_then(|d| d.get(k)).and_then(|v| v.text());
            let unlocked = (b < 32 && data & (1 << b) != 0).then(|| {
                progress.and_then(|p| p.get("AchievementTimes")).and_then(|t| t.get(bit)).and_then(|t| t.int()).unwrap_or(0).max(0) as u64
            });
            let icon = field("icon").filter(|s| !s.is_empty());
            out.push(Ach {
                name: field("name").unwrap_or_else(|| a.get("name").and_then(|n| n.text()).unwrap_or_default()),
                desc: field("desc").unwrap_or_default(),
                hidden: disp.and_then(|d| d.get("hidden")).and_then(|h| h.int()).unwrap_or(0) != 0,
                unlocked,
                icon: None,
                rarity: None,
                api: a.get("name").and_then(|n| n.text()).unwrap_or_default(),
                url: icon.map(|i| format!("https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/{appid}/{i}")),
            });
        }
    }
    out
}

// ----- GOG -----

fn gog(id: &str) -> Info {
    use rusqlite::{Connection, OpenFlags};
    let mut info = Info { supported: true, ..Default::default() };
    let uri = "file:///C:/ProgramData/GOG.com/Galaxy/storage/galaxy-2.0.db?immutable=1";
    let Ok(c) = Connection::open_with_flags(uri, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX) else {
        return info;
    };
    let key = format!("gog_{id}");
    info.minutes = c
        .query_row("SELECT MAX(minutesInGame) FROM GameTimes WHERE releaseKey = ?1", [&key], |r| r.get::<_, Option<i64>>(0))
        .ok()
        .flatten()
        .map(|m| m.max(0) as u64);
    let sql = "SELECT a.imageUnlockedUrl, a.isVisible, a.rarity,
        (SELECT l.name FROM LocalizedAchievements l WHERE l.gameReleaseKey = a.gameReleaseKey AND l.apikey = a.apikey ORDER BY l.isLocalized, l.languageId LIMIT 1),
        (SELECT l.description FROM LocalizedAchievements l WHERE l.gameReleaseKey = a.gameReleaseKey AND l.apikey = a.apikey ORDER BY l.isLocalized, l.languageId LIMIT 1),
        (SELECT u.unlockTime FROM UserAchievements u WHERE u.gameReleaseKey = a.gameReleaseKey AND u.apikey = a.apikey AND u.isUnlocked LIMIT 1)
        FROM Achievements a WHERE a.gameReleaseKey = ?1";
    let Ok(mut s) = c.prepare(sql) else { return info };
    let rows = s.query_map([&key], |r| {
        Ok((r.get::<_, Option<String>>(0)?, r.get::<_, Option<bool>>(1)?, r.get::<_, Option<f64>>(2)?, r.get::<_, Option<String>>(3)?, r.get::<_, Option<String>>(4)?, r.get::<_, Option<String>>(5)?))
    });
    for (url, visible, rarity, name, desc, time) in rows.into_iter().flatten().flatten() {
        info.achs.push(Ach {
            name: name.unwrap_or_default(),
            desc: desc.unwrap_or_default(),
            hidden: visible == Some(false),
            unlocked: time.map(|t| parse_time(&t).unwrap_or(0)),
            icon: None,
            rarity: rarity.map(|r| r as f32),
            api: String::new(),
            url: url.filter(|u| u.starts_with("http")),
        });
    }
    info
}

/// Unix seconds from a number or an ISO-8601 date ("2026-12-11 20:15:00", "…T…Z").
fn parse_time(t: &str) -> Option<u64> {
    let t = t.trim();
    if let Ok(n) = t.parse::<u64>() {
        return Some(if n > 10_000_000_000 { n / 1000 } else { n });
    }
    let num = |a: usize, b: usize| t.get(a..b).and_then(|s| s.parse::<i64>().ok());
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, s) = (num(11, 13).unwrap_or(0), num(14, 16).unwrap_or(0), num(17, 19).unwrap_or(0));
    let days = days_from_civil(y, mo, d);
    Some((days * 86400 + h * 3600 + mi * 60 + s).max(0) as u64)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// "11 Dec 2026" (UTC) for an unlock time; empty if unknown.
pub fn date_text(t: u64) -> String {
    if t == 0 {
        return String::new();
    }
    let z = (t / 86400) as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {y}", M[(m - 1) as usize])
}

/// "19.6 hours", "45 minutes".
pub fn play_text(minutes: u64) -> String {
    if minutes < 60 {
        format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" })
    } else {
        format!("{:.1} hours", minutes as f64 / 60.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rarity_from_steam_json() {
        let r = parse_rarity(br#"{"achievementpercentages":{"achievements":[{"name":"A","percent":"81.2"},{"name":"B","percent":3.5}]}}"#).unwrap();
        assert_eq!(r["A"], 81.2);
        assert_eq!(rarity_tier(r["B"]), "Ultra rare");
        assert_eq!(rarity_tier(17.9), "Rare");
        assert_eq!(rarity_tier(31.0), "Uncommon");
        assert_eq!(rarity_tier(61.0), "Common");
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(date_text(1789062984), "10 Sep 2026");
        assert_eq!(parse_time("2026-09-10 17:56:24"), Some(1789062984));
        assert_eq!(date_text(parse_time("2024-02-29T12:00:00Z").unwrap()), "29 Feb 2024");
        assert_eq!(parse_time("1789062984"), Some(1789062984));
    }

    #[test]
    fn binary_kv_and_bits() {
        // schema: { "1867240" { "stats" { "1" { "bits" { "0" {...} "1" {...} } } } } }
        fn s(t: u8, k: &str) -> Vec<u8> {
            let mut v = vec![t];
            v.extend_from_slice(k.as_bytes());
            v.push(0);
            v
        }
        let mut d = Vec::new();
        for k in ["1867240", "stats", "1", "bits"] {
            d.extend(s(0, k));
        }
        for (bit, name, hidden) in [("0", "First", 0i32), ("1", "Secret", 1)] {
            d.extend(s(0, bit));
            d.extend(s(0, "display"));
            d.extend(s(0, "name"));
            d.extend(s(1, "english"));
            d.extend(s(0, name)[1..].to_vec());
            d.extend(s(1, "token"));
            d.extend(b"X\0");
            d.push(8);
            d.extend(s(2, "hidden"));
            d.extend(hidden.to_le_bytes());
            d.extend(s(1, "icon"));
            d.extend(b"abc.jpg\0");
            d.push(8);
            d.push(8);
        }
        d.extend([8, 8, 8, 8, 8]);
        let schema = parse_kv(&d).unwrap();
        let mut u = Vec::new();
        u.extend(s(0, "cache"));
        u.extend(s(0, "1"));
        u.extend(s(2, "data"));
        u.extend(1i32.to_le_bytes());
        u.extend(s(0, "AchievementTimes"));
        u.extend(s(2, "0"));
        u.extend(1789062984i32.to_le_bytes());
        u.extend([8, 8, 8, 8]);
        let user = parse_kv(&u).unwrap();
        let a = steam_achs(&schema, Some(&user), 1867240);
        assert_eq!(a.len(), 2);
        assert_eq!(a[0].name, "First");
        assert_eq!(a[0].unlocked, Some(1789062984));
        assert!(a[1].hidden && a[1].unlocked.is_none());
        assert!(a[0].url.as_deref().unwrap().ends_with("/apps/1867240/abc.jpg"));
    }

    #[test]
    fn playtime_from_localconfig() {
        let t = "\t\t\"1867240\"\t\t\"3200\"\n\t\t\t\t\t\"1867240\"\n\t\t\t\t\t{\n\t\t\t\t\t\t\"LastPlayed\"\t\t\"1789323517\"\n\t\t\t\t\t\t\"Playtime\"\t\t\"1162\"\n\t\t\t\t\t}\n";
        assert_eq!(steam_minutes(t, 1867240), Some(1162));
        assert_eq!(play_text(1162), "19.4 hours");
        assert_eq!(play_text(45), "45 minutes");
    }

    /// Reads this PC's real files (cargo test -- --ignored --nocapture).
    #[test]
    #[ignore]
    fn probe_real() {
        for id in [1867240u32, 3751260, 730] {
            let i = steam(id);
            println!("{id}: {:?} min, {} of {}", i.minutes, i.unlocked(), i.achs.len());
            for a in i.achs.iter().take(3) {
                println!("  {} | {} | {:?} | {:?}", a.name, a.desc, a.unlocked.map(date_text), a.url);
            }
        }
    }
}

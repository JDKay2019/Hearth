//! Steam friends: who is online and what they are playing, from Steam's Web
//! API (ISteamUser/GetFriendList and GetPlayerSummaries) with the owner's own
//! Web API key. The key is typed in on the Friends page and kept encrypted for
//! this Windows user (DPAPI) in `%LOCALAPPDATA%\Hearth\steam-key.bin`.
//!
//! Loading runs on its own thread; the list is kept here and read by the menu.
//! Messaging and joining hand over to the Steam client (steam:// links).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Friend {
    pub id: String,
    pub name: String,
    /// Steam's persona state: 0 offline, 1 online, 2 busy, 3 away, 4 snooze,
    /// 5 looking to trade, 6 looking to play.
    pub state: u8,
    /// The game they are in, if any.
    pub game: Option<String>,
    pub appid: Option<u32>,
    /// A game server or lobby they are in, when Steam shares it (joinable).
    pub server: Option<String>,
    pub lobby: Option<String>,
    /// Unix time they were last online.
    pub last_off: u64,
    /// Unread chat messages (from Steam chat, when signed in there).
    pub unread: u32,
}

impl Friend {
    pub fn online(&self) -> bool {
        self.state != 0 || self.game.is_some()
    }

    /// "Playing Halo", "Online", "Away", "Last online 3 hours ago".
    pub fn status(&self, now: u64) -> String {
        if let Some(g) = &self.game {
            return format!("Playing {g}");
        }
        match self.state {
            0 if self.last_off > 0 => format!("Seen {}", ago(now.saturating_sub(self.last_off))),
            0 => "Offline".into(),
            2 => "Busy".into(),
            3 | 4 => "Away".into(),
            _ => "Online".into(),
        }
    }

    /// A steam:// link that joins their game, if Steam shared one.
    pub fn join_link(&self) -> Option<String> {
        if let (Some(app), Some(lobby)) = (self.appid, &self.lobby) {
            return Some(format!("steam://joinlobby/{app}/{lobby}/{}", self.id));
        }
        self.server.as_ref().map(|s| format!("steam://connect/{s}"))
    }
}

fn ago(secs: u64) -> String {
    let (n, unit) = match secs {
        s if s < 3600 => ((s / 60).max(1), "minute"),
        s if s < 86_400 => (s / 3600, "hour"),
        s if s < 86_400 * 60 => (s / 86_400, "day"),
        s => (s / (86_400 * 30), "month"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

#[derive(Default)]
struct Shared {
    list: Vec<Friend>,
    error: Option<String>,
    loading: bool,
    at: Option<Instant>,
}

fn shared() -> &'static Mutex<Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Shared::default()))
}

/// Friends as last loaded: playing first, then online, then offline; by name.
pub fn list() -> Vec<Friend> {
    shared().lock().map(|s| s.list.clone()).unwrap_or_default()
}

/// Why the last load failed, in words for the page.
pub fn error() -> Option<String> {
    shared().lock().ok().and_then(|s| s.error.clone())
}

pub fn loading() -> bool {
    shared().lock().is_ok_and(|s| s.loading)
}

/// Load the list again (on its own thread) if it is older than a minute, or
/// now with `force`. `wake` runs when it arrives.
pub fn refresh(force: bool, wake: impl Fn() + Send + 'static) {
    {
        let Ok(mut s) = shared().lock() else { return };
        if s.loading || (!force && s.at.is_some_and(|t| t.elapsed() < Duration::from_secs(60))) {
            return;
        }
        if crate::system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) && std::env::args().any(|a| a == "--friends-sample") {
            s.list = sorted(sample());
            s.at = Some(Instant::now());
            return;
        }
        s.loading = true;
    }
    let _ = std::thread::Builder::new().name("friends".into()).spawn(move || {
        let r = match (key(), crate::library::steam_id64()) {
            (None, _) => Err("No key".to_string()),
            (_, None) => Err("Steam hasn't signed in on this PC yet".to_string()),
            (Some(k), Some(me)) => fetch(&k, &me),
        };
        if let Ok(mut s) = shared().lock() {
            s.loading = false;
            s.at = Some(Instant::now());
            match r {
                Ok(v) => {
                    s.list = sorted(v);
                    s.error = None;
                }
                Err(e) => s.error = Some(e),
            }
        }
        wake();
    });
}

fn sorted(mut v: Vec<Friend>) -> Vec<Friend> {
    let rank = |f: &Friend| if f.game.is_some() { 0 } else if f.online() { 1 } else { 2 };
    v.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

// ----- The key -----

fn key_file() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth").join("steam-key.bin"))
}

fn key() -> Option<String> {
    let b = std::fs::read(key_file()?).ok()?;
    let k = String::from_utf8(crate::gog::unprotect(&b)?).ok()?;
    valid_key(&k).then_some(k)
}

pub fn has_key() -> bool {
    key().is_some()
}

/// Steam Web API keys are 32 hexadecimal characters.
pub fn valid_key(k: &str) -> bool {
    k.len() == 32 && k.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Keep the key (encrypted) and load the list with it. False if it can't be kept.
pub fn set_key(k: &str) -> bool {
    let k = k.trim().to_ascii_uppercase();
    let (Some(p), Some(enc)) = (key_file(), crate::gog::protect(k.as_bytes())) else { return false };
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let ok = std::fs::write(&p, enc).is_ok();
    if let Ok(mut s) = shared().lock() {
        s.at = None;
        s.error = None;
    }
    ok
}

pub fn remove_key() {
    if let Some(p) = key_file() {
        let _ = std::fs::remove_file(p);
    }
    if let Ok(mut s) = shared().lock() {
        *s = Shared::default();
    }
}

// ----- Steam's Web API -----

/// The body and HTTP status of a GET (curl, no window).
fn get(url: &str) -> Option<(u16, Vec<u8>)> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("curl.exe")
        .args(["-sL", "--max-time", "20", "-w", "\n%{http_code}", url])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    let mut body = out.stdout;
    let cut = body.iter().rposition(|b| *b == b'\n')?;
    let code = std::str::from_utf8(&body[cut + 1..]).ok()?.trim().parse().ok()?;
    body.truncate(cut);
    Some((code, body))
}

fn fetch(key: &str, me: &str) -> Result<Vec<Friend>, String> {
    let url = format!("https://api.steampowered.com/ISteamUser/GetFriendList/v1/?key={key}&steamid={me}&relationship=friend");
    let (code, body) = get(&url).ok_or("Steam can't be reached")?;
    match code {
        200 => {}
        401 => return Err("Steam says your friends list is private: set Friends List to Public in your Steam profile's privacy settings".into()),
        403 => return Err("Steam didn't accept the key: check it and add it again".into()),
        429 => return Err("Steam is busy: try again in a minute".into()),
        c => return Err(format!("Steam answered with an error ({c})")),
    }
    let ids = friend_ids(&body)?;
    let mut out = Vec::new();
    for chunk in ids.chunks(100) {
        let url = format!("https://api.steampowered.com/ISteamUser/GetPlayerSummaries/v2/?key={key}&steamids={}", chunk.join(","));
        let (code, body) = get(&url).ok_or("Steam can't be reached")?;
        if code != 200 {
            return Err(format!("Steam answered with an error ({code})"));
        }
        out.extend(summaries(&body));
    }
    Ok(out)
}

fn friend_ids(body: &[u8]) -> Result<Vec<String>, String> {
    let v: serde_json::Value = serde_json::from_slice(body).map_err(|_| "Steam's answer couldn't be read".to_string())?;
    Ok(v["friendslist"]["friends"].as_array().map(|a| a.iter().filter_map(|f| f["steamid"].as_str().map(String::from)).collect()).unwrap_or_default())
}

fn summaries(body: &[u8]) -> Vec<Friend> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(body) else { return Vec::new() };
    let s = |p: &serde_json::Value| p.as_str().filter(|t| !t.is_empty() && *t != "0").map(String::from);
    v["response"]["players"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    Some(Friend {
                        id: s(&p["steamid"])?,
                        name: s(&p["personaname"]).unwrap_or_else(|| "Steam friend".into()),
                        state: p["personastate"].as_u64().unwrap_or(0).min(6) as u8,
                        game: s(&p["gameextrainfo"]),
                        appid: s(&p["gameid"]).and_then(|g| g.parse().ok()),
                        server: s(&p["gameserverip"]).filter(|ip| !ip.starts_with("0.0.0.0")),
                        lobby: s(&p["lobbysteamid"]),
                        last_off: p["lastlogoff"].as_u64().unwrap_or(0),
                        unread: 0,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Made-up friends for windowed test runs (--friends-sample).
fn sample() -> Vec<Friend> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let f = |name: &str, state: u8, game: Option<&str>, off: u64| Friend {
        id: format!("7656119800000{:04}", name.len()),
        name: name.into(),
        state,
        game: game.map(String::from),
        appid: game.map(|_| 730),
        lobby: game.filter(|g| g.starts_with("Counter")).map(|_| "109775241000000000".into()),
        last_off: now.saturating_sub(off),
        ..Default::default()
    };
    vec![
        f("Ash", 1, Some("Counter-Strike 2"), 0),
        f("Morgan", 1, None, 0),
        f("Riley", 3, None, 0),
        f("Sam", 0, None, 3 * 3600),
        f("Jordan", 1, Some("Warframe"), 0),
        f("Casey", 0, None, 5 * 86_400),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_friends_and_status() {
        let ids = friend_ids(br#"{"friendslist":{"friends":[{"steamid":"76561198000000001","relationship":"friend","friend_since":1},{"steamid":"76561198000000002"}]}}"#).unwrap();
        assert_eq!(ids, ["76561198000000001", "76561198000000002"]);
        let v = summaries(br#"{"response":{"players":[
            {"steamid":"76561198000000001","personaname":"Ash","personastate":1,"gameextrainfo":"Counter-Strike 2","gameid":"730","lobbysteamid":"109775241","lastlogoff":100},
            {"steamid":"76561198000000002","personaname":"Sam","personastate":0,"lastlogoff":1000,"gameserverip":"0.0.0.0:0"}]}}"#);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].status(2000), "Playing Counter-Strike 2");
        assert_eq!(v[0].join_link().as_deref(), Some("steam://joinlobby/730/109775241/76561198000000001"));
        assert_eq!(v[1].status(1000 + 7200), "Seen 2 hours ago");
        assert_eq!(v[1].join_link(), None);
        let s = sorted(vec![v[1].clone(), v[0].clone()]);
        assert_eq!(s[0].name, "Ash");
        assert!(valid_key("0123456789ABCDEF0123456789abcdef"));
        assert!(!valid_key("not a key"));
    }
}

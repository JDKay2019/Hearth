//! Steam chat, drawn by the home screen itself.
//!
//! Steam's own web chat (steamcommunity.com/chat) runs in a WebView2 that is
//! never shown: it holds the connection to Steam, the sign-in and the message
//! history. A small script injected into it reports friends and messages here
//! (as JSON, over the WebView's IPC channel) and sends what the owner types.
//! Signing in happens on Steam's own sign-in page in the same hidden view: the
//! script reads the QR code image Steam draws (one pixel a square), and the
//! home screen draws it again, to scan with the Steam mobile app. No password, token or
//! cookie passes through Hearth: they stay inside the WebView, in
//! %LOCALAPPDATA%\Hearth\WebView, like the built-in browser's sign-ins.

use std::sync::Mutex;
use std::time::Instant;

use raw_window_handle::HasWindowHandle;
use wry::dpi::{PhysicalPosition, PhysicalSize};
use wry::{MemoryUsageLevel, Rect, WebContext, WebView, WebViewBuilder, WebViewExtWindows};

const CHAT: &str = "https://steamcommunity.com/chat/";

/// Where the hidden chat is.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Not started yet.
    Off,
    /// Steam's page is loading or connecting.
    Connecting,
    /// Not signed in: the QR code to scan (None until the page made one).
    SignIn(Option<Qr>),
    /// Signed in and connected.
    Ready,
    /// Signed in, but the connection to Steam dropped (it reconnects itself).
    Offline,
}

/// Steam's sign-in QR code: n by n squares, row by row, true for dark.
#[derive(Clone, Debug, PartialEq)]
pub struct Qr {
    pub n: usize,
    pub dark: Vec<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Friend {
    /// Steam account id (the low 32 bits of the SteamID64).
    pub id: u32,
    pub name: String,
    /// Persona state: 0 offline, 1 online, 2 busy, 3 away, 4 snooze, 5/6 looking to trade/play.
    pub state: u32,
    pub game: String,
    pub appid: u32,
    pub unread: u32,
    /// The last message in the conversation, and who wrote it.
    pub last: String,
    pub last_from: u32,
}

impl Friend {
    pub fn online(&self) -> bool {
        self.state != 0 && self.state != 7
    }

    pub fn status(&self) -> String {
        if !self.game.is_empty() && self.online() {
            return format!("Playing {}", self.game);
        }
        match self.state {
            0 | 7 => "Offline",
            2 => "Busy",
            3 | 4 => "Away",
            _ => "Online",
        }
        .to_string()
    }

    pub fn steam_id64(&self) -> u64 {
        76561197960265728 + self.id as u64
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Msg {
    /// Account id of the writer.
    pub from: u32,
    /// Unix time.
    pub time: u64,
    /// Plain text (Steam's BBCode tidied away).
    pub text: String,
    /// Sent from here, not yet confirmed by Steam.
    pub sending: bool,
    pub failed: bool,
}

struct State {
    status: Status,
    me: u32,
    friends: Vec<Friend>,
    /// The conversation being read (account id) and its messages.
    open: Option<u32>,
    msgs: Vec<Msg>,
    /// New messages that arrived while their conversation wasn't open: (name, text).
    news: Vec<(String, String)>,
}

static STATE: Mutex<State> = Mutex::new(State { status: Status::Off, me: 0, friends: Vec::new(), open: None, msgs: Vec::new(), news: Vec::new() });

pub fn status() -> Status {
    STATE.lock().unwrap().status.clone()
}

pub fn friends() -> Vec<Friend> {
    STATE.lock().unwrap().friends.clone()
}

pub fn friend(id: u32) -> Option<Friend> {
    STATE.lock().unwrap().friends.iter().find(|f| f.id == id).cloned()
}

pub fn me() -> u32 {
    STATE.lock().unwrap().me
}

/// The open conversation's messages (oldest first).
pub fn messages() -> Vec<Msg> {
    STATE.lock().unwrap().msgs.clone()
}

/// Messages that arrived in other conversations, for a notification.
pub fn take_news() -> Vec<(String, String)> {
    std::mem::take(&mut STATE.lock().unwrap().news)
}

/// The hidden chat page. Lives as long as the home screen, once started.
pub struct Engine {
    view: WebView,
    _context: WebContext,
    started: Instant,
    low: std::cell::Cell<bool>,
}

impl Engine {
    pub fn start(window: &impl HasWindowHandle, wake: impl Fn() + 'static) -> Result<Engine, String> {
        let dir = std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Hearth").join("WebView"));
        let mut context = WebContext::new(dir);
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_url(CHAT)
            .with_initialization_script(BRIDGE)
            .with_bounds(Rect { position: PhysicalPosition::new(0, 0).into(), size: PhysicalSize::new(1, 1).into() })
            .with_visible(false)
            .with_ipc_handler(move |req| {
                if handle(req.body()) {
                    wake();
                }
            })
            // Links in messages never open from the hidden page.
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .build_as_child(window)
            .map_err(|e| e.to_string())?;
        // A new WebView takes keyboard focus, and the home screen reads the
        // controller only while its window has it: give it straight back.
        let _ = view.focus_parent();
        set(|s| s.status = Status::Connecting);
        crate::system::log("steam chat: started");
        Ok(Engine { view, _context: context, started: Instant::now(), low: Default::default() })
    }

    /// Ask the page to use less memory (it keeps running), or as usual.
    pub fn set_low_memory(&self, low: bool) {
        if self.low.replace(low) != low {
            let level = if low { MemoryUsageLevel::Low } else { MemoryUsageLevel::Normal };
            let r = self.view.set_memory_usage_level(level);
            crate::system::log(&format!("steam chat: low memory {low} (ok: {})", r.is_ok()));
        }
    }

    /// Read one conversation (None: none). `active`: it is on screen, so its
    /// messages count as read.
    /// Read one conversation (None: none). `active`: it is on screen, so its
    pub fn open(&self, id: Option<u32>, active: bool) {
        set(|s| {
            if s.open != id {
                s.msgs.clear();
            }
            s.open = id;
        });
        let _ = self.view.evaluate_script(&format!("window.__cm && window.__cm.open({}, {active})", id.map_or("null".to_string(), |i| i.to_string())));
    }

    pub fn send(&self, id: u32, text: &str) {
        let t = serde_json::to_string(&escape(text)).unwrap_or_default();
        let _ = self.view.evaluate_script(&format!("window.__cm && window.__cm.send({id}, {t})"));
    }

    /// Keyboard focus back to the home screen's window (the hidden page took it).
    pub fn give_back_focus(&self) {
        let _ = self.view.focus_parent();
    }

    /// Start again from the chat page (after signing in elsewhere, or a stuck page).
    pub fn reload(&self) {
        if self.started.elapsed().as_secs() >= 2 {
            let _ = self.view.load_url(CHAT);
        }
    }
}

fn set(f: impl FnOnce(&mut State)) {
    let mut s = STATE.lock().unwrap();
    f(&mut s);
}

/// A message from the hidden page; true if anything changed.
fn handle(body: &str) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(body) else { return false };
    let str_of = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    let num = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    match v.get("k").and_then(|k| k.as_str()).unwrap_or("") {
        "signin" => set(|s| {
            if !matches!(s.status, Status::SignIn(_)) {
                s.status = Status::SignIn(None);
                s.friends.clear();
                s.msgs.clear();
                crate::system::log("steam chat: needs signing in");
            }
        }),
        "qrbits" => {
            let n = num(&v, "n") as usize;
            let bits = str_of(&v, "bits");
            // A QR code is 21 to 177 squares a side.
            if !(21..=177).contains(&n) || bits.len() != n * n || !bits.bytes().all(|b| b == b'0' || b == b'1') {
                return false;
            }
            let qr = Qr { n, dark: bits.bytes().map(|b| b == b'1').collect() };
            let mut s = STATE.lock().unwrap();
            if s.status == Status::SignIn(Some(qr.clone())) {
                return false;
            }
            s.status = Status::SignIn(Some(qr));
        }
        "loading" => set(|s| {
            if !matches!(s.status, Status::Connecting) {
                s.status = Status::Connecting;
            }
        }),
        "state" => {
            let on = v.get("on").and_then(|x| x.as_bool()).unwrap_or(false);
            let me = num(&v, "me") as u32;
            let mut friends: Vec<Friend> = v
                .get("friends")
                .and_then(|f| f.as_array())
                .map(|a| {
                    a.iter()
                        .map(|f| Friend {
                            id: num(f, "id") as u32,
                            name: str_of(f, "name"),
                            state: num(f, "state") as u32,
                            game: str_of(f, "game"),
                            appid: num(f, "appid") as u32,
                            unread: num(f, "unread") as u32,
                            last: plain(&str_of(f, "last")),
                            last_from: num(f, "lastFrom") as u32,
                        })
                        .filter(|f| f.id != 0)
                        .collect()
                })
                .unwrap_or_default();
            sort(&mut friends);
            set(|s| {
                if on && s.status != Status::Ready {
                    remember();
                }
                if matches!(s.status, Status::Connecting | Status::Offline | Status::Ready) || !s.friends.is_empty() || on {
                    s.status = if on { Status::Ready } else { Status::Offline };
                }
                for f in &friends {
                    let before = s.friends.iter().find(|o| o.id == f.id).map_or(0, |o| o.unread);
                    if f.unread > before && s.open != Some(f.id) && !s.friends.is_empty() {
                        s.news.push((f.name.clone(), f.last.clone()));
                    }
                }
                s.me = me;
                s.friends = friends;
            });
        }
        "msgs" => {
            let id = num(&v, "id") as u32;
            let msgs: Vec<Msg> = v
                .get("list")
                .and_then(|l| l.as_array())
                .map(|a| {
                    a.iter()
                        .map(|m| Msg {
                            from: num(m, "from") as u32,
                            time: num(m, "t"),
                            text: plain(&str_of(m, "text")),
                            sending: m.get("echo").and_then(|x| x.as_bool()).unwrap_or(false),
                            failed: num(m, "err") != 0,
                        })
                        .filter(|m| !m.text.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let mut s = STATE.lock().unwrap();
            if s.open != Some(id) || s.msgs == msgs {
                return false;
            }
            s.msgs = msgs;
        }
        _ => return false,
    }
    true
}

fn marker() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("Hearth").join("steam-chat.on"))
}

/// Signed in to the chat before: start it with the home screen, for new-message notes.
pub fn remembered() -> bool {
    marker().is_some_and(|m| m.exists())
}

fn remember() {
    if cfg!(test) {
        return;
    }
    if !crate::system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        if let Some(m) = marker() {
            let _ = std::fs::write(m, b"");
        }
    }
}

/// Made-up chat for windowed test runs (--chat-sample, --chat-sample=signin).
pub fn sample(signin: bool) {
    let now = crate::system::unix_now();
    let f = |id: u32, name: &str, state: u32, game: &str, unread: u32, last: &str| Friend { id, name: name.into(), state, game: game.into(), appid: 0, unread, last: last.into(), last_from: id };
    let mut s = STATE.lock().unwrap();
    if signin {
        // Finder squares in three corners, made-up squares elsewhere.
        let n: usize = 41;
        let dark = (0..n * n)
            .map(|i| {
                let (x, y) = (i % n, i / n);
                let finder = |cx: usize, cy: usize| {
                    let (dx, dy) = (x.abs_diff(cx), y.abs_diff(cy));
                    let d = dx.max(dy);
                    (d <= 3).then_some(d != 2)
                };
                finder(3, 3).or(finder(n - 4, 3)).or(finder(3, n - 4)).unwrap_or((x * 7 + y * 13 + x * y) % 5 < 2)
            })
            .collect();
        s.status = Status::SignIn(Some(Qr { n, dark }));
        return;
    }
    s.status = Status::Ready;
    s.me = 1;
    s.friends = vec![
        f(2, "Ash", 1, "Counter-Strike 2", 2, "you on tonight?"),
        f(3, "Morgan", 1, "", 0, "gg"),
        f(4, "Sam", 3, "", 0, ""),
        f(5, "Riley", 0, "", 0, "see you"),
    ];
    s.open = Some(2);
    let m = |from: u32, ago: u64, text: &str| Msg { from, time: now - ago, text: text.into(), sending: false, failed: false };
    s.msgs = vec![
        m(2, 7200, "did you finish the last act?"),
        m(1, 7100, "not yet, stuck on the bridge bit"),
        m(2, 7000, "ha, the trick is the lever behind the waterfall :steamhappy:"),
        m(1, 600, "found it, thanks!"),
        m(2, 120, "nice. want to play some CS later?"),
        m(2, 60, "you on tonight?"),
    ];
}

/// Unread first, then playing, then online, then by name.
fn sort(v: &mut [Friend]) {
    v.sort_by_key(|f| (f.unread == 0, !(f.online() && !f.game.is_empty()), !f.online(), f.name.to_lowercase()));
}

/// Text typed here, as Steam's BBCode (a "[" would start a tag).
fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('[', "\\[")
}

/// Steam's BBCode as plain text: emoticons as :name:, links as their text,
/// pictures and other embeds as a word in brackets.
pub fn plain(bb: &str) -> String {
    let mut out = String::new();
    let mut rest = bb;
    while let Some(i) = rest.find(['[', '\\']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if rest.starts_with('\\') {
            let mut c = rest[1..].chars();
            match c.next() {
                Some(ch) => {
                    out.push(ch);
                    rest = &rest[1 + ch.len_utf8()..];
                }
                None => rest = "",
            }
            continue;
        }
        let Some(end) = rest.find(']') else {
            out.push_str(rest);
            rest = "";
            break;
        };
        let tag = &rest[1..end];
        let name = tag.trim_start_matches('/').split([' ', '=']).next().unwrap_or("").to_ascii_lowercase();
        let closing = tag.starts_with('/');
        rest = &rest[end + 1..];
        let inner_until = |rest: &str, name: &str| -> (String, usize) {
            let close = format!("[/{name}]");
            match rest.to_ascii_lowercase().find(&close) {
                Some(j) => (rest[..j].to_string(), j + close.len()),
                None => (rest.to_string(), rest.len()),
            }
        };
        if closing {
            continue;
        }
        match name.as_str() {
            "emoticon" | "sticker" => {
                let (inner, n) = inner_until(rest, &name);
                let label = if name == "sticker" { tag.split("type=\"").nth(1).and_then(|t| t.split('"').next()).unwrap_or("sticker").to_string() } else { inner };
                out.push_str(&format!(":{}:", label.trim()));
                rest = &rest[n..];
            }
            "img" | "video" | "gameinvite" | "lobbyinvite" | "tradeoffer" | "giphy" | "random" | "flip" | "spoiler" => {
                let (inner, n) = inner_until(rest, &name);
                let word = match name.as_str() {
                    "img" | "giphy" => "(picture)".to_string(),
                    "video" => "(video)".to_string(),
                    "gameinvite" | "lobbyinvite" => "(game invite)".to_string(),
                    "tradeoffer" => "(trade offer)".to_string(),
                    "spoiler" => format!("(spoiler) {}", plain(&inner)),
                    _ => plain(&inner),
                };
                out.push_str(&word);
                rest = &rest[n..];
            }
            // url, b, i, u, quote, code...: keep the text inside.
            _ => {}
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// The script inside the hidden page. On Steam's sign-in page it reports the
/// QR code's squares; on the chat page it reports the friends list, the open
/// conversation, and sends messages. Steam's chat app is the page's own
/// `g_FriendsUIApp` (FriendStore, ChatStore).
const BRIDGE: &str = r#"
(() => {
  if (window.__cmBridge) return; window.__cmBridge = true;
  const post = o => { try { window.ipc.postMessage(JSON.stringify(o)); } catch (e) {} };
  const host = location.host, path = location.pathname;
  if (host.endsWith('steampowered.com') || (host === 'steamcommunity.com' && path.startsWith('/login'))) {
    post({ k: 'signin' });
    let lastBits = '';
    const grab = () => {
      try {
        const im = [...document.querySelectorAll('img')].find(x => /^data:image\/(gif|png)/.test(x.src) && x.complete && x.naturalWidth === x.naturalHeight && x.naturalWidth >= 21 && x.naturalWidth <= 177);
        if (!im) return;
        const n = im.naturalWidth, c = document.createElement('canvas');
        c.width = c.height = n;
        const g = c.getContext('2d');
        g.drawImage(im, 0, 0);
        const d = g.getImageData(0, 0, n, n).data;
        let bits = '';
        for (let i = 0; i < n * n; i++) bits += (d[i * 4 + 3] > 128 && d[i * 4] < 128) ? '1' : '0';
        if (bits !== lastBits) { lastBits = bits; post({ k: 'qrbits', n, bits }); }
      } catch (e) {}
    };
    setInterval(grab, 1000);
    return;
  }
  if (host !== 'steamcommunity.com' || !path.startsWith('/chat')) return;
  let open = null, active = false, lastState = '', lastMsgs = '';
  const app = () => window.g_FriendsUIApp;
  const tick = () => {
    const a = app();
    if (!a || !a.FriendStore || !a.ChatStore) { post({ k: 'loading' }); return; }
    try {
      const fs = a.FriendStore, cs = a.ChatStore;
      const cm = a.CMInterface || cs.CMInterface;
      const me = fs.self ? fs.self.accountid : 0;
      const friends = Array.from(fs.all_friends_accountids || []).map(id => {
        const f = fs.GetFriend(id); const p = (f && f.persona) || {};
        const c = cs.GetFriendChat(id, false);
        let last = '', lastFrom = 0;
        if (c) { try { last = c.GetLastMessage() || ''; lastFrom = c.accountid_last_message || 0; } catch (e) {} }
        let game = ''; try { game = p.GetCurrentGameName ? (p.GetCurrentGameName() || '') : ''; } catch (e) {}
        return { id, name: (f && f.display_name) || p.m_strPlayerName || '', state: p.m_ePersonaState | 0, game,
                 appid: p.m_unGamePlayedAppID | 0, unread: c ? (c.unread_message_count | 0) : 0, last, lastFrom };
      });
      const st = JSON.stringify({ k: 'state', on: !!(cm && cm.logged_on), me, friends });
      if (st !== lastState) { lastState = st; post(JSON.parse(st)); }
      if (open != null) {
        const c = cs.GetFriendChat(open, true);
        if (c) {
          if (!c.m_bChatLogsLoaded && c.LoadChatLogs) c.LoadChatLogs();
          if (active && c.unread_message_count && c.OnActivate) c.OnActivate();
          const list = (c.chat_messages || []).slice(-80).map(m => ({
            from: m.unAccountID | 0, t: m.rtTimestamp | 0, text: m.strMessage || '',
            echo: !!(m.BIsLocalEcho && m.BIsLocalEcho() && !(m.BHasServerAcknowledged && m.BHasServerAcknowledged())),
            err: (m.eErrorSending | 0) }));
          const ms = JSON.stringify({ k: 'msgs', id: open, list });
          if (ms !== lastMsgs) { lastMsgs = ms; post(JSON.parse(ms)); }
        }
      }
    } catch (e) { post({ k: 'loading' }); }
  };
  window.__cm = {
    open: (id, act) => { if (id !== open) lastMsgs = ''; open = id; active = act; tick(); },
    send: (id, text) => { const a = app(); if (!a) return; const c = a.ChatStore.GetFriendChat(id, true); if (c) c.SendChatMessage(text); setTimeout(tick, 100); },
  };
  setInterval(tick, 1000);
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bbcode_becomes_plain_text() {
        assert_eq!(plain("hello [emoticon]steamhappy[/emoticon] there"), "hello :steamhappy: there");
        assert_eq!(plain("look [url=https://x.y]here[/url]"), "look here");
        assert_eq!(plain("[img src=\"a.png\"][/img]"), "(picture)");
        assert_eq!(plain("a \\[b\\] c"), "a [b] c");
        assert_eq!(plain("[gameinvite appid=\"1\"][/gameinvite]"), "(game invite)");
        assert_eq!(escape("a [b] \\"), "a \\[b] \\\\");
        assert_eq!(plain(&escape("a [b] \\")), "a [b] \\");
    }

    #[test]
    fn reads_the_pages_reports() {
        assert!(handle(r#"{"k":"state","on":true,"me":5,"friends":[{"id":7,"name":"Ash","state":1,"game":"","appid":0,"unread":0,"last":"hi","lastFrom":7}]}"#));
        assert_eq!(status(), Status::Ready);
        assert_eq!(friend(7).map(|f| f.name), Some("Ash".into()));
        assert!(!handle(r#"{"k":"qrbits","n":3,"bits":"101010101"}"#));
        assert!(handle(&format!(r#"{{"k":"qrbits","n":21,"bits":"{}"}}"#, "10".repeat(220) + "1")));
        assert!(matches!(status(), Status::SignIn(Some(ref q)) if q.n == 21 && q.dark[0]));
    }
}

//! Collections you make, smart lists that fill themselves, the facts they use
//! (install sizes, controller support, play minutes) and Hearth's own play log.

use crate::library::{Game, Launch, Source};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// A home screen row that is a list: 0 = none, 1.. = a collection, `SMART_BASE`.. = a smart list.
pub type ListId = u16;
pub const SMART_BASE: ListId = 100;
const GIB: u64 = 1 << 30;
const DAY: u64 = 86_400;

// ----- Collections -----

#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub name: String,
    pub ids: Vec<u32>,
}

impl Collection {
    pub fn id(index: usize) -> ListId {
        (index + 1) as ListId
    }
}

/// A usable collection name: trimmed, one line, 40 characters at most.
pub fn clean_name(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().take(40).collect::<String>().trim().to_string()
}

/// "name<TAB>1,2,3" per line.
pub fn parse(text: &str) -> Vec<Collection> {
    text.lines()
        .filter_map(|l| {
            let (name, ids) = l.split_once('\t')?;
            let name = clean_name(name);
            (!name.is_empty()).then(|| Collection { name, ids: ids.split(',').filter_map(|x| x.trim().parse().ok()).collect() })
        })
        .collect()
}

pub fn render(cols: &[Collection]) -> String {
    cols.iter().map(|c| format!("{}\t{}\n", c.name, c.ids.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(","))).collect()
}

/// Add an empty collection; its index, or the existing one with that name (any case).
pub fn add(cols: &mut Vec<Collection>, name: &str) -> Option<usize> {
    let name = clean_name(name);
    if name.is_empty() {
        return None;
    }
    if let Some(i) = cols.iter().position(|c| c.name.eq_ignore_ascii_case(&name)) {
        return Some(i);
    }
    cols.push(Collection { name, ids: Vec::new() });
    Some(cols.len() - 1)
}

/// Put a game in a collection or take it out; true when it is in afterwards.
pub fn toggle(cols: &mut [Collection], index: usize, appid: u32) -> bool {
    let Some(c) = cols.get_mut(index) else { return false };
    match c.ids.iter().position(|x| *x == appid) {
        Some(i) => {
            c.ids.remove(i);
            false
        }
        None => {
            c.ids.push(appid);
            true
        }
    }
}

fn file(name: &str) -> Option<PathBuf> {
    crate::prefs::data_dir().map(|d| d.join(name))
}

pub fn load() -> Vec<Collection> {
    file("collections.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(cols: &[Collection]) {
    if let Some(p) = file("collections.txt") {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, render(cols));
    }
}

// ----- Smart lists -----

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Smart {
    Unplayed,
    Lately,
    Compact,
    Controller,
}

impl Smart {
    pub const ALL: [Smart; 4] = [Smart::Unplayed, Smart::Lately, Smart::Compact, Smart::Controller];

    pub fn name(self) -> &'static str {
        match self {
            Smart::Unplayed => "Unplayed",
            Smart::Lately => "Played this month",
            Smart::Compact => "Under 20 GB",
            Smart::Controller => "Controller support",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Smart::Unplayed => "Installed, not started yet",
            Smart::Lately => "Played in the last 30 days",
            Smart::Compact => "Installed, small on disk",
            Smart::Controller => "Steam games that say they work with a pad",
        }
    }

    pub fn id(self) -> ListId {
        SMART_BASE + Smart::ALL.iter().position(|s| *s == self).unwrap_or(0) as ListId
    }

    pub fn of(id: ListId) -> Option<Smart> {
        id.checked_sub(SMART_BASE).and_then(|i| Smart::ALL.get(i as usize).copied())
    }
}

/// What the smart lists and the sort orders know about the games, found in the
/// background from local files only.
#[derive(Clone, Default)]
pub struct Facts {
    /// Bytes on disk, by app id.
    pub size: HashMap<u32, u64>,
    /// Steam games with full or partial controller support.
    pub pad: HashSet<u32>,
    /// Steam's play time in minutes, by app id.
    pub steam_min: HashMap<u32, u64>,
    /// Minutes in Hearth's own play log, by app id.
    pub logged_min: HashMap<u32, u64>,
}

impl Facts {
    /// The most that Steam and the log say.
    pub fn minutes(&self, appid: u32) -> u64 {
        self.steam_min.get(&appid).copied().unwrap_or(0).max(self.logged_min.get(&appid).copied().unwrap_or(0))
    }
}

static FACTS: Mutex<Option<Facts>> = Mutex::new(None);
static DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn facts() -> Facts {
    FACTS.lock().ok().and_then(|f| f.clone()).unwrap_or_default()
}

fn update(f: impl FnOnce(&mut Facts)) {
    if let Ok(mut g) = FACTS.lock() {
        f(g.get_or_insert_with(Facts::default));
        DIRTY.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// True once after the background scan found something new.
pub fn take_dirty() -> bool {
    DIRTY.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// Is `g` in the smart list?
pub fn smart_wants(s: Smart, g: &Game, now: u64, f: &Facts) -> bool {
    match s {
        Smart::Unplayed => g.installed && g.source != Source::Own && g.last_played == 0 && f.minutes(g.appid) == 0,
        Smart::Lately => g.last_played > 0 && g.last_played + 30 * DAY >= now,
        Smart::Compact => g.installed && f.size.get(&g.appid).is_some_and(|b| *b < 20 * GIB),
        Smart::Controller => f.pad.contains(&g.appid),
    }
}

/// Is `g` in the list `id` (a collection or a smart list)?
pub fn member(id: ListId, g: &Game, cols: &[Collection], now: u64, f: &Facts) -> bool {
    match Smart::of(id) {
        Some(s) => smart_wants(s, g, now, f),
        None => cols.get((id as usize).wrapping_sub(1)).is_some_and(|c| c.ids.contains(&g.appid)),
    }
}

/// The list's name, for the row title.
pub fn list_name(id: ListId, cols: &[Collection]) -> String {
    match Smart::of(id) {
        Some(s) => s.name().to_string(),
        None => cols.get((id as usize).wrapping_sub(1)).map(|c| c.name.clone()).unwrap_or_default(),
    }
}

// ----- Finding the facts -----

/// Bytes in a folder tree, counting at most `limit` entries (a game folder has a few thousand files).
pub fn dir_size(root: &Path, limit: usize) -> u64 {
    let (mut total, mut seen) = (0u64, 0usize);
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > limit {
                return total;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                stack.push(e.path());
            } else {
                total += m.len();
            }
        }
    }
    total
}

fn sizes_file(text: &str) -> HashMap<u32, u64> {
    text.lines().filter_map(|l| l.split_once('\t').and_then(|(a, b)| Some((a.parse().ok()?, b.trim().parse().ok()?)))).collect()
}

static LAST_SCAN: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Look for the facts in the background: install sizes (not while a game is
/// running, and at most every ten minutes), controller support and play time.
pub fn scan(games: &[Game], busy: bool, ctx: eframe::egui::Context) {
    if crate::system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) && std::env::args().any(|a| a == "--lists-sample") {
        return; // sample facts are set by the test flag
    }
    if let Ok(mut l) = LAST_SCAN.lock() {
        if l.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(600)) {
            return;
        }
        *l = Some(std::time::Instant::now());
    }
    let list: Vec<(u32, Option<PathBuf>, bool, bool)> = games.iter().map(|g| (g.appid, g.dir.clone(), g.installed, matches!(g.launch, Launch::Steam(_)))).collect();
    std::thread::spawn(move || {
        let steam_ids: HashSet<u32> = list.iter().filter(|g| g.3).map(|g| g.0).collect();
        update(|f| f.logged_min = logged_minutes(&read_log()));
        update(|f| f.steam_min = crate::achievements::steam_playtimes());
        update(|f| f.pad = crate::library::steam_controller_support(&steam_ids));
        ctx.request_repaint();
        let cache = file("sizes.txt");
        if let Some(c) = cache.as_ref().and_then(|p| std::fs::read_to_string(p).ok()) {
            update(|f| f.size = sizes_file(&c));
            ctx.request_repaint();
        }
        if busy {
            return;
        }
        let mut sizes = HashMap::new();
        for (id, dir, installed, _) in &list {
            if let (true, Some(d)) = (*installed, dir) {
                sizes.insert(*id, dir_size(d, 400_000));
            }
        }
        if let Some(p) = cache {
            let _ = std::fs::write(p, sizes.iter().map(|(a, b)| format!("{a}\t{b}\n")).collect::<String>());
        }
        update(|f| f.size = sizes);
        ctx.request_repaint();
    });
}

/// Test run: made-up facts so the lists have something in them.
pub fn sample_facts(games: &[Game]) {
    update(|f| {
        for (i, g) in games.iter().enumerate() {
            f.size.insert(g.appid, if i % 2 == 0 { 8 * GIB } else { 60 * GIB });
            if i % 3 == 0 {
                f.pad.insert(g.appid);
            }
            f.steam_min.insert(g.appid, (i as u64 * 97) % 900);
        }
    });
}

// ----- Play log -----

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Unix time the game started.
    pub start: u64,
    pub secs: u64,
    pub appid: u32,
    pub name: String,
}

pub fn render_session(s: &Session) -> String {
    format!("{}\t{}\t{}\t{}\n", s.start, s.secs, s.appid, s.name.replace(['\t', '\n', '\r'], " "))
}

pub fn parse_sessions(text: &str) -> Vec<Session> {
    text.lines()
        .filter_map(|l| {
            let mut p = l.splitn(4, '\t');
            Some(Session { start: p.next()?.parse().ok()?, secs: p.next()?.parse().ok()?, appid: p.next()?.parse().ok()?, name: p.next()?.to_string() })
        })
        .collect()
}

pub fn read_log() -> Vec<Session> {
    let mut v = file("playlog.txt").and_then(|p| std::fs::read_to_string(p).ok()).map(|t| parse_sessions(&t)).unwrap_or_default();
    if v.len() > 5000 {
        v.drain(..v.len() - 5000);
    }
    v
}

/// One finished session (a minute or more) to the end of the log.
pub fn log_session(s: &Session) {
    if s.secs < 60 {
        return;
    }
    let Some(p) = file("playlog.txt") else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = f.write_all(render_session(s).as_bytes());
    }
    update(|f| f.logged_min = logged_minutes(&read_log()));
}

pub fn logged_minutes(log: &[Session]) -> HashMap<u32, u64> {
    let mut m: HashMap<u32, u64> = HashMap::new();
    for s in log {
        *m.entry(s.appid).or_default() += s.secs / 60;
    }
    m
}

/// "2 h 5 min", "45 min", "40 s".
pub fn dur(secs: u64) -> String {
    match secs {
        0..=59 => format!("{secs} s"),
        60..=3599 => format!("{} min", secs / 60),
        _ => {
            let (h, m) = (secs / 3600, secs % 3600 / 60);
            if m == 0 { format!("{h} h") } else { format!("{h} h {m} min") }
        }
    }
}

/// "today", "yesterday", "3 days ago".
pub fn ago(start: u64, now: u64) -> String {
    match now.saturating_sub(start) / DAY {
        0 => "today".into(),
        1 => "yesterday".into(),
        n if n < 60 => format!("{n} days ago"),
        n => format!("{} months ago", n / 30),
    }
}

pub struct Stats {
    pub week: u64,
    pub month: u64,
    pub all: u64,
    pub games_month: usize,
    /// (name, seconds) in the last 30 days, most first.
    pub top_month: Vec<(String, u64)>,
    /// Newest first.
    pub recent: Vec<Session>,
}

pub fn stats(log: &[Session], now: u64) -> Stats {
    let (mut week, mut month, mut all) = (0, 0, 0);
    let mut by: HashMap<u32, (String, u64)> = HashMap::new();
    for s in log {
        all += s.secs;
        if s.start + 30 * DAY >= now {
            month += s.secs;
            by.entry(s.appid).or_insert((s.name.clone(), 0)).1 += s.secs;
        }
        if s.start + 7 * DAY >= now {
            week += s.secs;
        }
    }
    let mut top: Vec<(String, u64)> = by.into_values().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let games_month = top.len();
    top.truncate(5);
    let mut recent: Vec<Session> = log.to_vec();
    recent.sort_by(|a, b| b.start.cmp(&a.start));
    recent.truncate(6);
    Stats { week, month, all, games_month, top_month: top, recent }
}

/// The Play time page's rows as (label, value, heading?).
pub fn stat_rows(st: &Stats, overall: &[(String, u64)], now: u64) -> Vec<(String, String, bool)> {
    let mut v = vec![("This week".to_string(), dur(st.week), false), ("This month".into(), dur(st.month), false)];
    v.push(("Games played this month".into(), st.games_month.to_string(), false));
    if st.all == 0 {
        v.push(("Hearth has not seen a game session yet".into(), String::new(), false));
    }
    if !st.top_month.is_empty() {
        v.push(("Most played this month".into(), String::new(), true));
        v.extend(st.top_month.iter().map(|(n, s)| (n.clone(), dur(*s), false)));
    }
    if !st.recent.is_empty() {
        v.push(("Latest sessions".into(), String::new(), true));
        v.extend(st.recent.iter().map(|s| (s.name.clone(), format!("{} \u{00B7} {}", dur(s.secs), ago(s.start, now)), false)));
    }
    if !overall.is_empty() {
        v.push(("Most played overall".into(), String::new(), true));
        v.extend(overall.iter().map(|(n, m)| (n.clone(), dur(m * 60), false)));
    }
    v
}

/// The `n` games with most minutes (Steam's count or Hearth's, whichever is more).
pub fn overall_top(games: &[Game], f: &Facts, n: usize) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = games.iter().map(|g| (g.name.clone(), f.minutes(g.appid))).filter(|(_, m)| *m > 0).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

/// Every `"<appid>" { ... "Playtime" "N" ... }` in Steam's localconfig.vdf.
pub fn playtimes(text: &str) -> HashMap<u32, u64> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut out = HashMap::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        let id = lines[i].strip_prefix('"').and_then(|l| l.strip_suffix('"')).and_then(|l| l.parse::<u32>().ok());
        if let (Some(id), "{") = (id, lines[i + 1]) {
            let mut depth = 0;
            for l in &lines[i + 1..] {
                if *l == "{" {
                    depth += 1;
                } else if *l == "}" {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                } else if depth == 1 {
                    let parts: Vec<&str> = l.split('"').filter(|s| !s.trim().is_empty()).collect();
                    if parts.len() == 2 && parts[0] == "Playtime" {
                        if let Ok(m) = parts[1].parse() {
                            out.insert(id, m);
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(id: u32, installed: bool, last: u64) -> Game {
        Game { appid: id, source: Source::Steam, launch: Launch::Steam(id), dir: None, name: format!("G{id}"), last_played: last, needs_update: false, header: None, cover: None, hero: None, logo: None, installed }
    }

    #[test]
    fn collections_round_trip() {
        let mut cols = Vec::new();
        let i = add(&mut cols, "  Couch co-op \n").unwrap();
        assert_eq!(cols[i].name, "Couch co-op");
        assert_eq!(add(&mut cols, "couch CO-OP"), Some(i));
        assert_eq!(add(&mut cols, "   "), None);
        assert!(toggle(&mut cols, i, 7));
        assert!(toggle(&mut cols, i, 9));
        assert!(!toggle(&mut cols, i, 7));
        let back = parse(&render(&cols));
        assert_eq!(back, cols);
        assert_eq!(back[0].ids, vec![9]);
        assert!(!toggle(&mut cols, 5, 1)); // no such collection
    }

    #[test]
    fn long_and_odd_names_are_cleaned() {
        assert_eq!(clean_name(&"x".repeat(80)).len(), 40);
        assert_eq!(clean_name("a\tb"), "ab");
    }

    #[test]
    fn smart_lists_pick_their_games() {
        let now = 100 * DAY;
        let mut f = Facts::default();
        f.size.insert(1, 5 * GIB);
        f.size.insert(2, 50 * GIB);
        f.pad.insert(2);
        f.steam_min.insert(3, 120);
        let (a, b, c) = (game(1, true, 0), game(2, true, now - DAY), game(3, true, 0));
        assert!(smart_wants(Smart::Unplayed, &a, now, &f));
        assert!(!smart_wants(Smart::Unplayed, &b, now, &f));
        assert!(!smart_wants(Smart::Unplayed, &c, now, &f), "Steam says it was played");
        assert!(smart_wants(Smart::Lately, &b, now, &f));
        assert!(!smart_wants(Smart::Lately, &game(4, true, now - 40 * DAY), now, &f));
        assert!(smart_wants(Smart::Compact, &a, now, &f));
        assert!(!smart_wants(Smart::Compact, &b, now, &f));
        assert!(!smart_wants(Smart::Compact, &c, now, &f), "size not known yet");
        assert!(smart_wants(Smart::Controller, &b, now, &f));
        assert!(!smart_wants(Smart::Unplayed, &game(5, false, 0), now, &f), "not installed");
    }

    #[test]
    fn list_ids_map_back() {
        for s in Smart::ALL {
            assert_eq!(Smart::of(s.id()), Some(s));
        }
        assert_eq!(Smart::of(3), None);
        let cols = vec![Collection { name: "A".into(), ids: vec![1] }, Collection { name: "B".into(), ids: vec![2] }];
        let f = Facts::default();
        assert!(member(Collection::id(1), &game(2, true, 0), &cols, 0, &f));
        assert!(!member(Collection::id(1), &game(1, true, 0), &cols, 0, &f));
        assert_eq!(list_name(Collection::id(0), &cols), "A");
        assert_eq!(list_name(Smart::Unplayed.id(), &cols), "Unplayed");
    }

    #[test]
    fn sessions_and_stats() {
        let now = 50 * DAY;
        let log = vec![
            Session { start: now - 2 * DAY, secs: 3600, appid: 1, name: "One".into() },
            Session { start: now - 10 * DAY, secs: 7200, appid: 2, name: "Two".into() },
            Session { start: now - 40 * DAY, secs: 600, appid: 2, name: "Two".into() },
            Session { start: now - DAY, secs: 1800, appid: 1, name: "One".into() },
        ];
        assert_eq!(parse_sessions(&log.iter().map(render_session).collect::<String>()), log);
        let st = stats(&log, now);
        assert_eq!((st.week, st.month, st.all, st.games_month), (5400, 12600, 13200, 2));
        assert_eq!(st.top_month[0], ("Two".to_string(), 7200));
        assert_eq!(st.recent[0].start, now - DAY);
        assert_eq!(logged_minutes(&log)[&2], 130);
        let rows = stat_rows(&st, &[("Big".into(), 600)], now);
        assert_eq!(rows[0], ("This week".to_string(), "1 h 30 min".to_string(), false));
        assert!(rows.iter().any(|r| r.2 && r.0 == "Most played overall"));
    }

    #[test]
    fn times_read_plainly() {
        assert_eq!(dur(40), "40 s");
        assert_eq!(dur(2700), "45 min");
        assert_eq!(dur(7200), "2 h");
        assert_eq!(ago(0, 2 * DAY), "2 days ago");
        assert_eq!(ago(DAY, DAY + 5), "today");
    }

    #[test]
    fn playtimes_from_localconfig() {
        let t = "\"apps\"\n{\n\t\"1867240\"\n\t{\n\t\t\"LastPlayed\"\t\t\"5\"\n\t\t\"Playtime\"\t\t\"1162\"\n\t}\n\t\"220\"\n\t{\n\t\t\"cloud\"\n\t\t{\n\t\t\t\"x\"\t\"1\"\n\t\t}\n\t\t\"Playtime\"\t\t\"7\"\n\t}\n\t\"9\"\n\t{\n\t\t\"LastPlayed\"\t\"1\"\n\t}\n}\n";
        let m = playtimes(t);
        assert_eq!(m.get(&1867240), Some(&1162));
        assert_eq!(m.get(&220), Some(&7));
        assert_eq!(m.get(&9), None);
    }

    #[test]
    fn folder_sizes_count_files() {
        let d = std::env::temp_dir().join(format!("hearth-size-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("a.bin"), vec![0u8; 1000]).unwrap();
        std::fs::write(d.join("sub").join("b.bin"), vec![0u8; 500]).unwrap();
        assert_eq!(dir_size(&d, 100), 1500);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(sizes_file("1\t10\nbad\n2\t20\n").len(), 2);
    }
}

//! Finding games in the library (Y on the home screen): search by name, which
//! games All games shows, and the order of the rows.

use crate::library::Game;

/// Which games the All games row shows.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Show {
    #[default]
    Installed,
    Everything,
    NotInstalled,
}

impl Show {
    pub const ALL: [Show; 3] = [Show::Installed, Show::Everything, Show::NotInstalled];

    pub fn name(self) -> &'static str {
        match self {
            Show::Installed => "Installed",
            Show::Everything => "Everything you own",
            Show::NotInstalled => "Not installed",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Show::Installed => "installed",
            Show::Everything => "all",
            Show::NotInstalled => "not-installed",
        }
    }

    pub fn from_key(k: &str) -> Show {
        Show::ALL.into_iter().find(|s| s.key() == k).unwrap_or_default()
    }

    pub fn wants(self, g: &Game, downloading: bool) -> bool {
        match self {
            Show::Installed => g.installed || downloading,
            Show::Everything => true,
            Show::NotInstalled => !g.installed,
        }
    }
}

/// The order of the rows (Recent games keeps its own).
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Sort {
    #[default]
    Recent,
    Name,
    Store,
    /// Most play time first (Steam's count or Hearth's own log).
    Played,
    /// Longest since played first (never played last).
    Neglected,
    /// Biggest on disk first.
    Size,
}

impl Sort {
    pub const ALL: [Sort; 6] = [Sort::Recent, Sort::Name, Sort::Store, Sort::Played, Sort::Neglected, Sort::Size];

    pub fn name(self) -> &'static str {
        match self {
            Sort::Recent => "Recently played",
            Sort::Name => "Name (A\u{2013}Z)",
            Sort::Store => "Store",
            Sort::Played => "Most played",
            Sort::Neglected => "Longest unplayed",
            Sort::Size => "Size on disk",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Sort::Recent => "recent",
            Sort::Name => "name",
            Sort::Store => "store",
            Sort::Played => "played",
            Sort::Neglected => "neglected",
            Sort::Size => "size",
        }
    }

    pub fn from_key(k: &str) -> Sort {
        Sort::ALL.into_iter().find(|s| s.key() == k).unwrap_or_default()
    }
}

/// The step after (or before) `v` in `all`, round and round.
pub fn step<T: Copy + PartialEq>(all: &[T], v: T, dir: i32) -> T {
    let i = all.iter().position(|x| *x == v).unwrap_or(0) as i32;
    all[(i + dir).rem_euclid(all.len() as i32) as usize]
}

/// What the home screen's finding is set to.
#[derive(Default)]
pub struct State {
    /// The search ("" = none).
    pub search: String,
    /// The search before the search box opened (B there puts it back).
    pub before: String,
    pub show: Show,
    pub sort: Sort,
}

impl State {
    pub fn load() -> State {
        State { show: Show::from_key(&crate::prefs::library_show()), sort: Sort::from_key(&crate::prefs::library_sort()), ..State::default() }
    }

    pub fn searching(&self) -> bool {
        !self.search.trim().is_empty()
    }
}

/// Lower case letters and digits, words split by single spaces ("Counter-Strike 2"
/// becomes "counter strike 2"; "Assassin's" becomes "assassins").
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in s.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        } else if !matches!(c, '\'' | '\u{2019}' | '.') {
            gap = true;
        }
    }
    out
}

/// How well a game's name matches the search; None: not at all. Lower is better:
/// the name starts with it, then every word of it starts a word of the name,
/// then the words' first letters ("cs2"), then anywhere in the name.
pub fn rank(name: &str, query: &str) -> Option<u8> {
    let (n, q) = (norm(name), norm(query));
    if q.is_empty() {
        return Some(0);
    }
    if n.starts_with(&q) {
        return Some(0);
    }
    let words: Vec<&str> = n.split(' ').collect();
    if q.split(' ').all(|qw| words.iter().any(|w| w.starts_with(qw))) {
        return Some(1);
    }
    let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
    let squashed: String = q.chars().filter(|c| *c != ' ').collect();
    if squashed.chars().count() >= 2 && initials.starts_with(&squashed) {
        return Some(2);
    }
    if n.contains(&q) || n.replace(' ', "").contains(&squashed) {
        return Some(3);
    }
    None
}

/// The name to sort by: "The Witcher 3" sorts under W.
fn sort_name(name: &str) -> String {
    let n = norm(name);
    n.strip_prefix("the ").map(str::to_string).unwrap_or(n)
}

/// Put a row in order: installed games first, then by `sort`. `store` gives a
/// game's launcher's place in the list of launchers; `metric` the minutes played
/// (Most played) or the bytes on disk (Size).
pub fn order(games: &mut [Game], sort: Sort, store: impl Fn(&Game) -> usize, metric: impl Fn(&Game) -> u64) {
    games.sort_by(|a, b| {
        b.installed.cmp(&a.installed).then_with(|| match sort {
            Sort::Recent => b.last_played.cmp(&a.last_played).then_with(|| sort_name(&a.name).cmp(&sort_name(&b.name))),
            Sort::Name => sort_name(&a.name).cmp(&sort_name(&b.name)),
            Sort::Store => store(a).cmp(&store(b)).then_with(|| b.last_played.cmp(&a.last_played)).then_with(|| sort_name(&a.name).cmp(&sort_name(&b.name))),
            Sort::Played | Sort::Size => metric(b).cmp(&metric(a)).then_with(|| sort_name(&a.name).cmp(&sort_name(&b.name))),
            // Played long ago first; the never-played go last, by name.
            Sort::Neglected => (a.last_played == 0).cmp(&(b.last_played == 0)).then_with(|| a.last_played.cmp(&b.last_played)).then_with(|| sort_name(&a.name).cmp(&sort_name(&b.name))),
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_compared_plainly() {
        assert_eq!(norm("Counter-Strike 2"), "counter strike 2");
        assert_eq!(norm("Assassin's Creed® Valhalla"), "assassins creed valhalla");
        assert_eq!(norm("  S.T.A.L.K.E.R. 2: Heart of Chornobyl "), "stalker 2 heart of chornobyl");
    }

    #[test]
    fn searches_rank_the_best_first() {
        assert_eq!(rank("Cyberpunk 2077", "cyber"), Some(0));
        assert_eq!(rank("The Witcher 3: Wild Hunt", "witcher"), Some(1));
        assert_eq!(rank("The Witcher 3: Wild Hunt", "wild witch"), Some(1));
        assert_eq!(rank("Counter-Strike 2", "cs2"), Some(2));
        assert_eq!(rank("Counter-Strike 2", "counterstrike"), Some(3));
        assert_eq!(rank("Blade & Sorcery", "sorc"), Some(1));
        assert_eq!(rank("Blade & Sorcery", "orcer"), Some(3));
        assert_eq!(rank("Mortal Kombat 1", "witcher"), None);
        assert_eq!(rank("Halo", "h"), Some(0));
    }

    #[test]
    fn settings_round_trip() {
        for s in Show::ALL {
            assert_eq!(Show::from_key(s.key()), s);
        }
        for s in Sort::ALL {
            assert_eq!(Sort::from_key(s.key()), s);
        }
        assert_eq!(Sort::from_key("nonsense"), Sort::Recent);
        assert_eq!(step(&Sort::ALL, Sort::Recent, -1), Sort::Size);
    }

    fn g(name: &str, last: u64, id: u32) -> Game {
        use crate::library::{Launch, Source};
        Game { appid: id, source: Source::Steam, launch: Launch::Steam(id), dir: None, name: name.into(), last_played: last, needs_update: false, header: None, cover: None, hero: None, logo: None, installed: true }
    }

    #[test]
    fn new_orders() {
        let names = |v: &[Game]| v.iter().map(|g| g.name.clone()).collect::<Vec<_>>();
        let mut v = vec![g("B", 50, 2), g("A", 0, 1), g("C", 10, 3)];
        order(&mut v, Sort::Neglected, |_| 0, |_| 0);
        assert_eq!(names(&v), ["C", "B", "A"]);
        order(&mut v, Sort::Played, |_| 0, |g| [0, 5, 90, 40][g.appid as usize]);
        assert_eq!(names(&v), ["B", "C", "A"]);
        order(&mut v, Sort::Size, |_| 0, |g| if g.appid == 1 { 9 } else { 1 });
        assert_eq!(names(&v), ["A", "B", "C"]);
    }
}

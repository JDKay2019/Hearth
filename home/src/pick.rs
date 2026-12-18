//! "What should I play?": Surprise me (a random installed game, leaning to
//! ones not played lately) and the AI guide's pick. Pure logic; the screen
//! part is in pickui.rs.
//!
//! What the guide is told about each game: name, store, play time, when it was
//! last played and how many achievements are unlocked (a count, never their
//! names). Genre is not in the library, so it is not sent. No screenshot is sent.

use std::collections::HashMap;

use crate::find::norm;
use crate::library::Game;

/// How much a game is wanted by Surprise me: never played counts most, then
/// the longer since it was played the more (up to a year).
pub fn weight(g: &Game, now: u64) -> f64 {
    if g.last_played == 0 {
        return 4.0;
    }
    let days = now.saturating_sub(g.last_played) as f64 / 86_400.0;
    1.0 + days.min(365.0) / 60.0
}

/// A game from `games` for `roll` (0 <= roll < 1), by weight; `skip` (the one
/// running, or the last pick) is left out unless it is the only one.
pub fn surprise(games: &[Game], now: u64, roll: f64, skip: Option<u32>) -> Option<usize> {
    let mut idx: Vec<usize> = (0..games.len()).filter(|i| Some(games[*i].appid) != skip).collect();
    if idx.is_empty() {
        idx = (0..games.len()).collect();
    }
    let total: f64 = idx.iter().map(|i| weight(&games[*i], now)).sum();
    let mut at = roll.clamp(0.0, 0.999_999) * total;
    for i in &idx {
        let w = weight(&games[*i], now);
        if at < w {
            return Some(*i);
        }
        at -= w;
    }
    idx.last().copied()
}

/// A roll from the clock (no random-number crate needed for this).
pub fn roll() -> f64 {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()) as u64;
    let mut x = n ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

pub fn ago(g: &Game, now: u64) -> String {
    if g.last_played == 0 {
        return "never played".into();
    }
    let d = now.saturating_sub(g.last_played) / 86_400;
    match d {
        0 => "played today".into(),
        1 => "played yesterday".into(),
        _ => format!("played {d} days ago"),
    }
}

pub const SYSTEM: &str = "You help a player choose which of their installed PC games to play next, shown on a TV. \
    Reply in plain text, exactly two lines. Line 1: PICK: followed by one game title copied exactly from the list. \
    Line 2: one short sentence (under 25 words) saying why, based only on the list (for example it is unplayed, or it has been a while). \
    Don't describe the plot, characters or anything that could spoil the game.";

/// The question: the candidates (at most `max`, never played first, then the longest unplayed).
/// Play time (minutes) and (unlocked, total) achievements, where known.
pub type Brief = (Option<u64>, Option<(usize, usize)>);

pub fn prompt(games: &[Game], now: u64, max: usize, brief: &HashMap<u32, Brief>) -> String {
    let mut v: Vec<&Game> = games.iter().collect();
    v.sort_by(|a, b| weight(b, now).total_cmp(&weight(a, now)));
    let mut s = String::from("My installed games (title | store | play time | last played | achievements):\n");
    for g in v.into_iter().take(max) {
        let (mins, ach) = brief.get(&g.appid).copied().unwrap_or_default();
        let played = mins.filter(|m| *m > 0).map_or("no play time recorded".to_string(), |m| format!("{} played in total", crate::achievements::play_text(m)));
        let ach = ach.map_or(String::new(), |(u, t)| format!(" | {u} of {t} achievements"));
        s.push_str(&format!("{} | {} | {} | {}{}\n", g.name, crate::launchers::Launcher::of(g.source).name(), played, ago(g, now), ach));
    }
    s.push_str("\nWhich one should I play now?");
    s
}

/// The game a reply picks, and its reason; None if no title in it is one of `games`.
pub fn parse(reply: &str, games: &[Game]) -> Option<(usize, String)> {
    let mut lines = reply.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next()?;
    let title = first.get(..5).filter(|p| p.eq_ignore_ascii_case("pick:")).map(|_| first[5..].trim())?;
    let title = title.trim_matches(|c| c == '"' || c == '*' || c == '\u{201C}' || c == '\u{201D}');
    let want = norm(title);
    let i = games.iter().position(|g| norm(&g.name) == want).or_else(|| (!want.is_empty()).then(|| games.iter().position(|g| norm(&g.name).contains(&want) || want.contains(&norm(&g.name)))).flatten())?;
    let reason: Vec<&str> = lines.collect();
    Some((i, reason.join(" ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Game, Launch, Source};

    fn game(id: u32, name: &str, last: u64) -> Game {
        Game { appid: id, source: Source::Steam, launch: Launch::Steam(0), dir: None, name: name.into(), last_played: last, needs_update: false, header: None, cover: None, hero: None, logo: None, installed: true }
    }

    #[test]
    fn unplayed_and_stale_count_more() {
        let now = 100 * 86_400;
        let (never, recent, old) = (game(1, "A", 0), game(2, "B", now - 86_400), game(3, "C", now - 90 * 86_400));
        assert!(weight(&never, now) > weight(&old, now));
        assert!(weight(&old, now) > weight(&recent, now));
    }

    #[test]
    fn surprise_follows_the_roll_and_skips() {
        let now = 1000 * 86_400;
        let v = vec![game(1, "A", now), game(2, "B", 0)];
        assert_eq!(surprise(&v, now, 0.0, None), Some(0));
        assert_eq!(surprise(&v, now, 0.99, None), Some(1));
        assert_eq!(surprise(&v, now, 0.0, Some(1)), Some(1));
        assert_eq!(surprise(&v[..1], now, 0.5, Some(1)), Some(0));
        assert_eq!(surprise(&[], now, 0.5, None), None);
    }

    #[test]
    fn the_question_lists_what_is_known() {
        let now = 10 * 86_400;
        let v = vec![game(1, "Hades II", 0), game(2, "Doom", now - 86_400)];
        let mut b = HashMap::new();
        b.insert(2, (Some(120), Some((3, 20))));
        let t = prompt(&v, now, 10, &b);
        assert!(t.contains("Hades II | Steam | no play time recorded | never played\n"));
        assert!(t.contains("Doom | Steam | 2.0 hours played in total | played yesterday | 3 of 20 achievements"));
        assert!(t.find("Hades II") < t.find("Doom"));
    }

    #[test]
    fn replies_are_matched_to_games() {
        let v = vec![game(1, "Cyberpunk 2077", 0), game(2, "Hades II", 0)];
        assert_eq!(parse("PICK: Hades II\nYou haven't played it yet.", &v), Some((1, "You haven't played it yet.".into())));
        assert_eq!(parse("pick: **cyberpunk 2077**\nOne.\nTwo.", &v).map(|p| p.0), Some(0));
        assert_eq!(parse("PICK: Doom\nx", &v), None);
        assert_eq!(parse("Try Hades II", &v), None);
    }
}

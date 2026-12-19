//! Notification history (the centre under Menu › Notifications) and the
//! achievement-unlock diff. Everything the home screen toasted or put over a
//! game is kept, newest first, for this session only.

use std::collections::HashSet;
use std::sync::Mutex;

pub const CAP: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub text: String,
    /// Unix seconds.
    pub at: u64,
}

static LOG: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Add to `log` (oldest first): the same text twice within 3 s is one entry; the oldest fall off.
pub fn push(log: &mut Vec<Entry>, text: &str, at: u64) {
    if text.trim().is_empty() || log.last().is_some_and(|e| e.text == text && at.saturating_sub(e.at) < 3) {
        return;
    }
    log.push(Entry { text: text.to_string(), at });
    if log.len() > CAP {
        log.remove(0);
    }
}

pub fn record(text: &str) {
    if let Ok(mut l) = LOG.lock() {
        push(&mut l, text, now());
    }
}

/// Newest first.
pub fn list() -> Vec<Entry> {
    LOG.lock().map(|l| l.iter().rev().cloned().collect()).unwrap_or_default()
}

pub fn clear() {
    if let Ok(mut l) = LOG.lock() {
        l.clear();
    }
}

/// "just now", "5 min ago", "2 h ago", "3 d ago".
pub fn ago(at: u64, now: u64) -> String {
    let s = now.saturating_sub(at);
    match s {
        0..=44 => "just now".into(),
        45..=3569 => format!("{} min ago", (s + 30) / 60),
        3570..=86_399 => format!("{} h ago", (s + 1800) / 3600),
        _ => format!("{} d ago", s / 86_400),
    }
}

pub fn ago_now(at: u64) -> String {
    ago(at, now())
}

/// Names that are unlocked now and were not before (`seen` = names unlocked at the last look).
pub fn new_unlocks(seen: &HashSet<String>, now: &[(String, bool)]) -> Vec<String> {
    now.iter().filter(|(n, u)| *u && !seen.contains(n)).map(|(n, _)| n.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_newest_and_caps() {
        let mut l = Vec::new();
        for i in 0..CAP + 5 {
            push(&mut l, &format!("n{i}"), 1000 + i as u64 * 10);
        }
        assert_eq!(l.len(), CAP);
        assert_eq!(l[0].text, "n5");
    }

    #[test]
    fn repeats_within_seconds_are_one() {
        let mut l = Vec::new();
        push(&mut l, "x", 100);
        push(&mut l, "x", 101);
        push(&mut l, "x", 200);
        push(&mut l, " ", 300);
        assert_eq!(l.len(), 2);
    }

    #[test]
    fn age_words() {
        assert_eq!(ago(100, 110), "just now");
        assert_eq!(ago(0, 300), "5 min ago");
        assert_eq!(ago(0, 7200), "2 h ago");
        assert_eq!(ago(0, 3 * 86_400 + 5), "3 d ago");
    }

    #[test]
    fn finds_only_new_unlocks() {
        let seen: HashSet<String> = ["A".to_string()].into();
        let now = vec![("A".into(), true), ("B".into(), true), ("C".into(), false)];
        assert_eq!(new_unlocks(&seen, &now), vec!["B".to_string()]);
    }
}

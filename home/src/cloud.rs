//! Steam cloud saves: what the files on disk say about one game, and whether
//! Steam is syncing right now. Steam has no public status API, so this is
//! inferred and worded carefully ("waiting", never "lost"):
//! - `userdata/<account>/<appid>/remotecache.vdf` lists the game's cloud files,
//!   each with a `syncstate` (1 in step, 2 cloud only, 3 changed here and not yet uploaded);
//! - `logs/cloud_log.txt` is written while Steam syncs, so a very recent change
//!   means a sync is probably running.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use crate::library;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// Files Steam keeps in the cloud for this game.
    pub files: usize,
    /// Files changed on this PC that Steam has not sent yet (`syncstate` 3, 4). Seen in real
    /// files: 1 = in step, 2 = kept in the cloud only (times 0), 3 = newer here than in the cloud.
    pub waiting: usize,
    /// Newest file time Steam recorded (unix seconds).
    pub newest: Option<u64>,
}

impl Status {
    /// The card's value: "Synced", "2 waiting".
    pub fn text(&self) -> String {
        match self.waiting {
            0 => "Synced".into(),
            n => format!("{n} waiting"),
        }
    }
}

/// Parse a `remotecache.vdf`.
pub fn parse(text: &str) -> Status {
    let t = library::tokens(text);
    let mut st = Status::default();
    let (mut depth, mut i) = (0, 0);
    let mut fields: HashMap<String, String> = HashMap::new();
    while i < t.len() {
        match t[i].as_str() {
            "{" => depth += 1,
            "}" => {
                if depth == 2 {
                    st.files += 1;
                    if fields.get("syncstate").is_some_and(|s| s == "3" || s == "4") {
                        st.waiting += 1;
                    }
                    if let Some(tm) = fields.get("time").and_then(|v| v.parse::<u64>().ok()).filter(|v| *v > 0) {
                        st.newest = Some(st.newest.map_or(tm, |n| n.max(tm)));
                    }
                    fields.clear();
                }
                depth -= 1;
            }
            _ if depth == 2 && i + 1 < t.len() && t[i + 1] != "{" && t[i + 1] != "}" => {
                fields.insert(t[i].clone(), t[i + 1].clone());
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    st
}

/// The newest signed-in account's cloud file list for `appid`, if the game has one.
pub fn read(appid: u32, root: &std::path::Path, accounts: &[String]) -> Option<Status> {
    let text = accounts.iter().find_map(|a| std::fs::read_to_string(root.join("userdata").join(a).join(appid.to_string()).join("remotecache.vdf")).ok())?;
    let st = parse(&text);
    (st.files > 0).then_some(st)
}

fn log_path() -> Option<PathBuf> {
    Some(library::steam_root()?.join("logs").join("cloud_log.txt"))
}

/// Steam's cloud log changed within `window` before `now`: a sync is likely running.
pub fn recent(modified: Option<SystemTime>, now: SystemTime, window: Duration) -> bool {
    modified.and_then(|m| now.duration_since(m).ok()).is_some_and(|age| age < window)
}

/// A sync is probably running (Steam has written its cloud log in the last 15 s).
pub fn syncing() -> bool {
    let m = log_path().and_then(|p| p.metadata().ok()).and_then(|m| m.modified().ok());
    recent(m, SystemTime::now(), Duration::from_secs(15))
}


/// Hold a sleep / shut down / game close back once while a sync seems to run:
/// true = warn and wait. A second try within 20 s goes through.
pub fn should_warn(syncing: bool, warned_ago: Option<Duration>) -> bool {
    syncing && !warned_ago.is_some_and(|a| a < Duration::from_secs(20))
}
#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
"730"
{
	"ChangeNumber"		"12"
	"ostype"		"-184"
	"save/a.sav"
	{
		"root"		"0"
		"size"		"100"
		"time"		"1700000100"
		"syncstate"		"1"
	}
	"save/b.sav"
	{
		"root"		"0"
		"time"		"1700000900"
		"syncstate"		"3"
	}
}
"#;

    #[test]
    fn counts_files_and_waiting() {
        let s = parse(SAMPLE);
        assert_eq!(s, Status { files: 2, waiting: 1, newest: Some(1700000900) });
        assert_eq!(s.text(), "1 waiting");
    }

    #[test]
    fn all_in_step_is_synced() {
        let s = parse(&SAMPLE.replace("\"3\"", "\"1\""));
        assert_eq!(s.text(), "Synced");
    }

    #[test]
    fn empty_file_has_no_files() {
        assert_eq!(parse("").files, 0);
    }

    #[test]
    fn recent_log_means_syncing() {
        let now = SystemTime::now();
        assert!(recent(Some(now - Duration::from_secs(3)), now, Duration::from_secs(15)));
        assert!(!recent(Some(now - Duration::from_secs(60)), now, Duration::from_secs(15)));
        assert!(!recent(None, now, Duration::from_secs(15)));
    }

    #[test]
    fn warns_once_then_lets_through() {
        assert!(should_warn(true, None));
        assert!(!should_warn(true, Some(Duration::from_secs(5))));
        assert!(should_warn(true, Some(Duration::from_secs(60))));
        assert!(!should_warn(false, None));
    }
}

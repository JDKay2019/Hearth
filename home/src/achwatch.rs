//! Achievement popups: while a Steam game runs, watch its local progress file
//! and report each newly unlocked achievement (the home screen shows it over
//! the game through `App::notify`). Nothing is downloaded.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

use crate::{achievements, notifs};

/// Start watching `appid`; the receiver gets achievement names as they unlock.
/// The thread ends when `running` no longer holds `appid`.
pub fn watch(appid: u32, running: Arc<AtomicU32>, ctx: eframe::egui::Context) -> Receiver<String> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("ach-watch".into()).spawn(move || {
        let mut seen: HashSet<String> = achievements::steam_snapshot(appid).into_iter().filter(|(_, u)| *u).map(|(n, _)| n).collect();
        let mut stamp = achievements::steam_stamp(appid);
        // One more look after the game closes: Steam may write the file last.
        let mut last_look = false;
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let alive = running.load(Ordering::Relaxed) == appid;
            if !alive && last_look {
                return;
            }
            last_look = !alive;
            let now = achievements::steam_stamp(appid);
            if now == stamp {
                continue;
            }
            stamp = now;
            let snap = achievements::steam_snapshot(appid);
            for name in notifs::new_unlocks(&seen, &snap) {
                seen.insert(name.clone());
                if tx.send(name).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    });
    rx
}

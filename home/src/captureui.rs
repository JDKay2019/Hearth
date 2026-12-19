//! The home screen's side of the Captures page (`capture.rs`) and the per-game
//! controller layout shortcut.

use super::*;

/// The Steam link that opens a game's controller layout (Steam's own configurator).
pub(crate) fn layout_url(appid: u32) -> String {
    format!("steam://controllerconfig/{appid}")
}

impl App {
    /// The newest clips (also the sample rows of a `--clips-sample` test run).
    pub(crate) fn load_clips(&mut self) {
        let test = system::TEST_MODE.load(Ordering::Relaxed);
        self.settings.clips = if test && std::env::args().any(|a| a == "--clips-sample") {
            ["Cyberpunk 2077", "Elden Ring", "Hades II", "A very long game title that has to be cut"]
                .iter()
                .enumerate()
                .map(|(i, t)| capture::Clip { path: std::path::PathBuf::from(format!("sample{i}.mp4")), title: (*t).into(), when: 1_800_000_000 - i as u64 * 3600, bytes: (180 + i as u64 * 340) * 1_048_576 })
                .collect()
        } else {
            capture::list(&capture::clips_dir(), 12)
        };
    }

    pub(crate) fn capture_action(&mut self, a: Action) {
        match a {
            Action::CapSave | Action::CapToggle => {
                let act = if a == Action::CapSave { capture::Act::SaveLast } else { capture::Act::Toggle };
                let dry = self.dry_run || system::TEST_MODE.load(Ordering::Relaxed);
                match capture::perform(&capture::Real, act, dry) {
                    capture::Out::Dry(what) => self.toast(format!("Test run: would {what}")),
                    capture::Out::Off => self.toast("Game captures are off in Windows (Settings \u{203A} Gaming \u{203A} Captures)".into()),
                    capture::Out::Sent(t) => {
                        system::log(&format!("capture: {act:?}"));
                        // The Game Bar answers over the game; leave the menu so it is not in the way.
                        self.menu = None;
                        self.notify(t.into());
                    }
                }
            }
            Action::CapFolder => {
                let dir = capture::clips_dir();
                if !dir.is_dir() {
                    self.toast("No captures folder yet: record something first".into());
                } else {
                    self.menu = None;
                    self.open_files();
                    if let Some(f) = &mut self.files {
                        f.go(dir);
                    }
                }
            }
            Action::CapClip(i) => {
                if let Some(c) = self.settings.clips.get(i as usize).cloned() {
                    if self.dry_run && !c.path.is_file() {
                        self.toast(format!("Test run: would play {}", c.title));
                    } else {
                        self.menu = None;
                        self.open_file(&c.path);
                    }
                }
            }
            Action::GameLayout => {
                let id = self.settings.game_pick;
                if self.dry_run {
                    self.toast(format!("Test run: would open {}", layout_url(id)));
                } else {
                    remote::expect_app();
                    if !shell::open(&layout_url(id), None) {
                        self.toast("Couldn't open Steam's controller layout".into());
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn layout_link() {
        assert_eq!(super::layout_url(1245620), "steam://controllerconfig/1245620");
    }
}

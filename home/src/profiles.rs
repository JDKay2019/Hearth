//! Game settings: AMD settings and the Windows power mode for one game,
//! applied when Hearth starts it (the driver reads most of them as a
//! game starts) and put back when it ends. What was there before is written
//! to a file first, so it is put back even after a crash or restart.

use crate::amd::{Amd, Knob};
use crate::profsys;
use std::path::PathBuf;
use std::sync::Mutex;

/// The settings a game can have, as named on its page.
pub const KNOBS: &[(Knob, &str)] = &[
    (Knob::FpsLimit, "Frame rate limit"),
    (Knob::Chill, "Radeon Chill"),
    (Knob::ChillMin, "Chill min FPS"),
    (Knob::ChillMax, "Chill max FPS"),
    (Knob::AntiLag, "Radeon Anti-Lag"),
    (Knob::VSync, "Vertical sync"),
    (Knob::Fsr, "AMD FSR upscaling"),
    (Knob::FsrFrameGen, "FSR frame generation"),
    (Knob::Afmf, "Fluid Motion Frames"),
    (Knob::Rsr, "Super Resolution"),
    (Knob::Boost, "Radeon Boost"),
    (Knob::Sharpening, "Image Sharpening"),
    (Knob::PowerLimit, "GPU power limit"),
    (Knob::MaxClock, "GPU max clock"),
];

fn knob_key(k: Knob) -> String {
    format!("{k:?}")
}

fn knob_from(s: &str) -> Option<Knob> {
    KNOBS.iter().map(|(k, _)| *k).find(|k| knob_key(*k) == s)
}

/// One game's settings: only what it changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    pub knobs: Vec<(Knob, i32)>,
    /// Windows power mode: 0 best efficiency, 1 balanced, 2 best performance.
    pub power: Option<usize>,
    /// Ryzen Master: all-core Curve Optimizer offset and power limit (watts).
    pub co: Option<i32>,
    pub ppt: Option<i32>,
    /// Screen: resolution and refresh rate (either alone keeps the usual other).
    pub res: Option<(u32, u32)>,
    pub hz: Option<u32>,
    pub hdr: Option<bool>,
    /// The audio output (an endpoint id) and its volume, percent.
    pub audio: Option<String>,
    pub vol: Option<u32>,
}

impl Profile {
    pub fn is_empty(&self) -> bool {
        self.knobs.is_empty() && self.power.is_none() && self.co.is_none() && self.ppt.is_none() && self.system_empty()
    }

    /// No screen or sound overrides.
    pub fn system_empty(&self) -> bool {
        self.res.is_none() && self.hz.is_none() && self.hdr.is_none() && self.audio.is_none() && self.vol.is_none()
    }

    pub fn knob(&self, k: Knob) -> Option<i32> {
        self.knobs.iter().find(|(x, _)| *x == k).map(|(_, v)| *v)
    }

    pub fn set_knob(&mut self, k: Knob, v: Option<i32>) {
        self.knobs.retain(|(x, _)| *x != k);
        if let Some(v) = v {
            self.knobs.push((k, v));
        }
    }

    /// "FpsLimit=60,Chill=1;power=2"
    fn text(&self) -> String {
        let knobs: Vec<String> = self.knobs.iter().map(|(k, v)| format!("{}={v}", knob_key(*k))).collect();
        let mut t = knobs.join(",");
        if let Some(p) = self.power {
            t.push_str(&format!(";power={p}"));
        }
        if let Some(v) = self.co {
            t.push_str(&format!(";co={v}"));
        }
        if let Some(v) = self.ppt {
            t.push_str(&format!(";ppt={v}"));
        }
        if let Some((w, h)) = self.res {
            t.push_str(&format!(";res={w}x{h}"));
        }
        if let Some(v) = self.hz {
            t.push_str(&format!(";hz={v}"));
        }
        if let Some(v) = self.hdr {
            t.push_str(&format!(";hdr={}", v as u8));
        }
        if let Some(v) = &self.audio {
            t.push_str(&format!(";audio={v}"));
        }
        if let Some(v) = self.vol {
            t.push_str(&format!(";vol={v}"));
        }
        t
    }

    fn parse(t: &str) -> Profile {
        let mut p = Profile::default();
        for part in t.split([',', ';']) {
            let Some((k, v)) = part.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            match k {
                "audio" => p.audio = (!v.is_empty()).then(|| v.to_string()),
                "res" => {
                    p.res = v
                        .split_once('x')
                        .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
                        .filter(|(w, h)| (320..=16384).contains(w) && (200..=16384).contains(h));
                }
                _ => {
                    let Ok(v) = v.parse::<i32>() else { continue };
                    match k {
                        "power" => p.power = (0..=2).contains(&v).then_some(v as usize),
                        "co" => p.co = (crate::cpu::CO_RANGE.0..=crate::cpu::CO_RANGE.1).contains(&v).then_some(v),
                        "ppt" => p.ppt = (crate::cpu::PPT_RANGE.0..=crate::cpu::PPT_RANGE.1).contains(&v).then_some(v),
                        "hz" => p.hz = (24..=1000).contains(&v).then_some(v as u32),
                        "hdr" => p.hdr = (0..=1).contains(&v).then_some(v == 1),
                        "vol" => p.vol = (0..=100).contains(&v).then_some(v as u32),
                        k => {
                            if let Some(k) = knob_from(k) {
                                p.set_knob(k, Some(v));
                            }
                        }
                    }
                }
            }
        }
        p
    }
}

fn dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("Hearth"))
}

fn test_run() -> bool {
    cfg!(test) || crate::system::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Every game's settings (game key, profile), read once; test runs keep changes in memory.
static ALL: Mutex<Option<Vec<(u32, Profile)>>> = Mutex::new(None);

fn parse_all(text: &str) -> Vec<(u32, Profile)> {
    text.lines()
        .filter_map(|l| {
            let (id, rest) = l.split_once('\t')?;
            let p = Profile::parse(rest);
            (!p.is_empty()).then_some((id.trim().parse().ok()?, p))
        })
        .collect()
}

fn with_all<T>(f: impl FnOnce(&mut Vec<(u32, Profile)>) -> T) -> T {
    let mut g = ALL.lock().unwrap_or_else(|e| e.into_inner());
    let all = g.get_or_insert_with(|| dir().and_then(|d| std::fs::read_to_string(d.join("game-settings.txt")).ok()).map(|t| parse_all(&t)).unwrap_or_default());
    f(all)
}

pub fn get(game: u32) -> Profile {
    with_all(|a| a.iter().find(|(id, _)| *id == game).map(|(_, p)| p.clone()).unwrap_or_default())
}

pub fn set(game: u32, p: Profile) {
    with_all(|a| {
        a.retain(|(id, _)| *id != game);
        if !p.is_empty() {
            a.push((game, p));
        }
        if test_run() {
            return;
        }
        let Some(d) = dir() else { return };
        let _ = std::fs::create_dir_all(&d);
        let text: String = a.iter().map(|(id, p)| format!("{id}\t{}\r\n", p.text())).collect();
        let (f, tmp) = (d.join("game-settings.txt"), d.join(format!("game-settings.txt.{}.tmp", std::process::id())));
        if std::fs::write(&tmp, text).is_err() || std::fs::rename(&tmp, &f).is_err() {
            let _ = std::fs::remove_file(&tmp);
            crate::system::log("game settings: not saved");
        }
    })
}

// ----- applying and putting back -----

fn restore_file() -> Option<PathBuf> {
    dir().map(|d| d.join("game-settings-restore.txt"))
}

/// Make a game's overrides the live settings: each one it has is set (noting
/// the usual value first, in a file, so it comes back even after a crash), and
/// any override it no longer has goes back to the usual value. Used when the
/// game starts and whenever its overrides change while it runs. Returns how
/// many settings changed (settings this PC doesn't have are skipped).
pub fn apply(amd: &Amd, p: &Profile) -> usize {
    apply_with(amd, p, true)
}

fn save_note(note: &Profile) {
    if let Some(f) = restore_file() {
        if note.is_empty() {
            let _ = std::fs::remove_file(f);
        } else {
            let _ = std::fs::write(f, note.text());
        }
    }
}

/// `apply`, with the screen mode left alone when `display_too` is false (a
/// game that is already running keeps its mode; the new one is used at its next launch).
pub fn apply_with(amd: &Amd, p: &Profile, display_too: bool) -> usize {
    if test_run() {
        return 0;
    }
    let mut note = pending().unwrap_or_default();
    if p.is_empty() && note.is_empty() {
        return 0;
    }
    let sys = (!p.system_empty() || !note.system_empty()).then(profsys::Real::new);
    if let Some(sys) = &sys {
        profsys::note(sys, p, &mut note, display_too);
    }
    let snap = amd.snapshot();
    let mut changed = 0;
    // Overrides dropped: back to the usual value.
    for (k, usual) in note.knobs.clone() {
        if p.knob(k).is_none() {
            if snap.knob(k).value != usual {
                amd.set(k, usual);
                changed += 1;
            }
            note.set_knob(k, None);
        }
    }
    if let (Some(usual), None) = (note.power, p.power) {
        if crate::system::power_mode() != Some(usual) {
            crate::system::set_power_mode(usual);
            changed += 1;
        }
        note.power = None;
    }
    // Overrides: note the usual value (once), then set.
    for (k, v) in &p.knobs {
        let st = snap.knob(*k);
        if !st.supported {
            continue;
        }
        if note.knob(*k).is_none() {
            note.set_knob(*k, Some(st.value));
        }
        if st.value != *v {
            changed += 1;
        }
    }
    let power_now = crate::system::power_mode();
    if let (Some(want), Some(now)) = (p.power, power_now) {
        if note.power.is_none() {
            note.power = Some(now);
        }
        if now != want {
            changed += 1;
        }
    }
    // Ryzen Master: the same, from the values last read (none yet: left alone).
    let cpu_now = crate::cpu::state();
    let mut cpu_sets: Vec<(crate::cpu::Setting, i32)> = Vec::new();
    for s in [crate::cpu::Setting::Co, crate::cpu::Setting::Ppt] {
        let (want, usual) = match s {
            crate::cpu::Setting::Co => (p.co, &mut note.co),
            crate::cpu::Setting::Ppt => (p.ppt, &mut note.ppt),
        };
        let now = cpu_now.get(s);
        match (want, *usual) {
            (None, Some(u)) => {
                if now != Some(u) {
                    cpu_sets.push((s, u));
                }
                *usual = None;
            }
            (Some(v), _) if now.is_some() && crate::cpu::available() => {
                if usual.is_none() {
                    *usual = now;
                }
                if now != Some(v) {
                    cpu_sets.push((s, v));
                }
            }
            _ => {}
        }
    }
    changed += cpu_sets.len();
    // The note is on disk before anything changes.
    save_note(&note);
    if let Some(sys) = &sys {
        changed += profsys::apply(sys, p, &mut note, display_too);
        save_note(&note);
    }
    for (k, v) in &p.knobs {
        let st = snap.knob(*k);
        if st.supported && st.value != *v {
            amd.set(*k, *v);
        }
    }
    if let (Some(want), Some(now)) = (p.power, power_now) {
        if now != want {
            crate::system::set_power_mode(want);
        }
    }
    for (s, v) in cpu_sets {
        crate::cpu::set(s, v, || {});
    }
    crate::system::log(&format!("game settings: applied [{}] (usual: [{}])", p.text(), note.text()));
    changed
}

/// Settings waiting to be put back, if a game's were applied.
pub fn pending() -> Option<Profile> {
    let t = std::fs::read_to_string(restore_file()?).ok()?;
    Some(Profile::parse(&t))
}

/// Put back what a game's settings replaced. True if there was anything.
pub fn restore(amd: &Amd) -> bool {
    if test_run() {
        return false;
    }
    let Some(before) = pending() else { return false };
    // The AMD settings must be readable first (just after start, they may not be yet).
    if !before.knobs.is_empty() && amd.snapshot().knobs.is_empty() {
        return false;
    }
    for (k, v) in &before.knobs {
        amd.set(*k, *v);
    }
    if let Some(i) = before.power {
        crate::system::set_power_mode(i);
    }
    if let Some(v) = before.co {
        crate::cpu::set(crate::cpu::Setting::Co, v, || {});
    }
    if let Some(v) = before.ppt {
        crate::cpu::set(crate::cpu::Setting::Ppt, v, || {});
    }
    if !before.system_empty() {
        profsys::restore(&profsys::Real::new(), &before);
    }
    if let Some(f) = restore_file() {
        let _ = std::fs::remove_file(f);
    }
    crate::system::log(&format!("game settings: put back {}", before.text()));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_round_trip() {
        let mut p = Profile::default();
        p.set_knob(Knob::FpsLimit, Some(60));
        p.set_knob(Knob::Afmf, Some(1));
        p.power = Some(2);
        let t = p.text();
        assert_eq!(t, "FpsLimit=60,Afmf=1;power=2");
        assert_eq!(Profile::parse(&t), p);
        p.set_knob(Knob::FpsLimit, None);
        assert_eq!(p.knob(Knob::FpsLimit), None);
        assert_eq!(Profile::parse("Nonsense=3,power=9,Chill=x"), Profile::default());
        // Screen and sound, and gpu tuning, survive the file.
        let mut q = Profile { res: Some((2560, 1440)), hz: Some(120), hdr: Some(false), audio: Some("{0.0.0.00000000}.{ab-12}".into()), vol: Some(35), ..Profile::default() };
        q.set_knob(Knob::PowerLimit, Some(-10));
        q.set_knob(Knob::MaxClock, Some(2800));
        assert_eq!(Profile::parse(&q.text()), q);
        assert!(!q.is_empty() && !q.system_empty());
        // Nonsense values are dropped, not guessed.
        assert_eq!(Profile::parse("res=10x10;hz=9999;hdr=5;vol=300;audio="), Profile::default());
        assert!(Profile { hdr: Some(true), ..Profile::default() }.knobs.is_empty());
        let all = parse_all("12\tFpsLimit=60\r\nbad\r\n13\t\r\n");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].0, 12);
    }
}

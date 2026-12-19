//! A game's display and sound settings: resolution, refresh rate, HDR, the
//! audio output and its volume. `profiles.rs` calls this when it applies and
//! puts back a game's settings. The system is behind `Sys` so the logic is
//! tested with a fake one (the tests never touch the real display or audio).
//!
//! What was there before is noted in the same restore file as the AMD
//! settings, so it comes back after a game ends, a crash or a restart. The
//! display mode is switched for this sign-in only (never saved), so even a
//! lost note is undone by "Put usual settings back now" (the saved mode).

use crate::display::{self, Mode};
use crate::profiles::Profile;

pub trait Sys {
    fn mode(&self) -> Option<Mode>;
    fn modes(&self) -> Vec<Mode>;
    fn set_mode(&self, m: Mode) -> bool;
    /// Back to the display's saved mode (the safe fallback).
    fn revert_mode(&self);
    fn hdr(&self) -> Option<bool>;
    fn set_hdr(&self, on: bool) -> bool;
    fn output(&self) -> Option<String>;
    fn outputs(&self) -> Vec<String>;
    fn set_output(&self, id: &str) -> bool;
    /// Volume of the default output, percent.
    fn volume(&self) -> Option<u32>;
    fn set_volume(&self, pct: u32) -> bool;
}

/// The real thing: the main display and the default audio output.
pub struct Real {
    screen: Option<display::Screen>,
}

impl Real {
    pub fn new() -> Real {
        Real { screen: display::screens().into_iter().next() }
    }

    pub fn device(&self) -> Option<String> {
        self.screen.as_ref().map(|s| s.device.clone())
    }
}

impl Sys for Real {
    fn mode(&self) -> Option<Mode> {
        display::current(&self.device()?)
    }
    fn modes(&self) -> Vec<Mode> {
        self.device().map(|d| display::modes(&d)).unwrap_or_default()
    }
    fn set_mode(&self, m: Mode) -> bool {
        self.device().is_some_and(|d| display::try_mode(&d, m).is_ok())
    }
    fn revert_mode(&self) {
        if let Some(d) = self.device() {
            display::revert_mode(&d);
        }
    }
    fn hdr(&self) -> Option<bool> {
        display::hdr(Some(self.screen.as_ref()?))
    }
    fn set_hdr(&self, on: bool) -> bool {
        self.screen.as_ref().is_some_and(|s| display::set_hdr(Some(s), on))
    }
    fn output(&self) -> Option<String> {
        crate::audio::default_output_id()
    }
    fn outputs(&self) -> Vec<String> {
        crate::audio::outputs().into_iter().map(|d| d.id).collect()
    }
    fn set_output(&self, id: &str) -> bool {
        crate::audio::set_default_output(id)
    }
    fn volume(&self) -> Option<u32> {
        crate::audio::volume().map(|(v, _)| (v * 100.0).round() as u32)
    }
    fn set_volume(&self, pct: u32) -> bool {
        crate::audio::set_volume(pct.min(100) as f32 / 100.0)
    }
}

/// The mode a game wants: its resolution and/or refresh rate on top of `base`
/// (the usual mode). A refresh rate the resolution doesn't have becomes the
/// nearest one it does (the higher one on a tie). None: the screen has no
/// mode at that resolution.
pub fn wanted_mode(res: Option<(u32, u32)>, hz: Option<u32>, base: Mode, modes: &[Mode]) -> Option<Mode> {
    let (w, h) = res.unwrap_or((base.w, base.h));
    let want = hz.unwrap_or(base.hz);
    let rates = display::rates(modes, w, h);
    let hz = if rates.contains(&want) {
        want
    } else {
        // `rates` runs highest first, so min_by_key keeps the higher of two equally near.
        *rates.iter().min_by_key(|r| r.abs_diff(want))?
    };
    Some(Mode { w, h, hz })
}

/// Note the usual values of what `p` will change, before anything changes
/// (the caller saves the note first, so a crash can't lose it).
pub fn note(sys: &dyn Sys, p: &Profile, note: &mut Profile, display_too: bool) {
    if display_too && (p.res.is_some() || p.hz.is_some()) && note.res.is_none() {
        if let Some(c) = sys.mode() {
            note.res = Some((c.w, c.h));
            note.hz = Some(c.hz);
        }
    }
    if p.hdr.is_some() && note.hdr.is_none() {
        note.hdr = sys.hdr();
    }
    if p.audio.is_some() && note.audio.is_none() {
        note.audio = sys.output();
    }
    if p.vol.is_some() && note.vol.is_none() {
        note.vol = sys.volume();
    }
}

/// Make a game's display and sound settings live. `note` holds the usual
/// values (filled in as they are first changed, emptied as they go back).
/// `display_too` is false while a game runs and its settings are edited: the
/// screen mode is left alone then (it changes at the next launch). Returns how
/// many settings changed.
pub fn apply(sys: &dyn Sys, p: &Profile, note: &mut Profile, display_too: bool) -> usize {
    let mut changed = 0;
    if display_too {
        let cur = sys.mode();
        let usual = note.res.zip(note.hz).map(|((w, h), hz)| Mode { w, h, hz });
        if p.res.is_none() && p.hz.is_none() {
            // Dropped: back to the usual mode.
            if let Some(u) = usual {
                if cur != Some(u) && !sys.set_mode(u) {
                    sys.revert_mode();
                }
                note.res = None;
                note.hz = None;
                changed += usize::from(cur != Some(u));
            }
        } else if let Some(base) = usual.or(cur) {
            match wanted_mode(p.res, p.hz, base, &sys.modes()) {
                Some(m) => {
                    if usual.is_none() {
                        note.res = Some((base.w, base.h));
                        note.hz = Some(base.hz);
                    }
                    if cur != Some(m) && sys.set_mode(m) {
                        changed += 1;
                    } else if cur != Some(m) {
                        crate::system::log(&format!("game settings: the screen refused {}x{} {} Hz", m.w, m.h, m.hz));
                    }
                }
                None => crate::system::log("game settings: no screen mode at that resolution; left alone"),
            }
        }
    }
    // HDR.
    match (p.hdr, note.hdr, sys.hdr()) {
        (None, Some(u), cur) => {
            if cur != Some(u) {
                sys.set_hdr(u);
                changed += 1;
            }
            note.hdr = None;
        }
        (Some(want), _, Some(cur)) => {
            if note.hdr.is_none() {
                note.hdr = Some(cur);
            }
            if cur != want && sys.set_hdr(want) {
                changed += 1;
            }
        }
        _ => {}
    }
    // The output (a device that isn't plugged in is skipped), then its volume.
    let outs = sys.outputs();
    match (&p.audio, note.audio.clone()) {
        (None, Some(u)) => {
            if outs.contains(&u) && sys.output().as_deref() != Some(&u) {
                sys.set_output(&u);
                changed += 1;
            }
            note.audio = None;
        }
        (Some(want), _) if outs.contains(want) => {
            let cur = sys.output();
            if note.audio.is_none() {
                note.audio = cur.clone();
            }
            if cur.as_ref() != Some(want) && sys.set_output(want) {
                changed += 1;
            }
        }
        _ => {}
    }
    match (p.vol, note.vol) {
        (None, Some(u)) => {
            sys.set_volume(u);
            note.vol = None;
            changed += 1;
        }
        (Some(want), _) => {
            // The usual volume is the usual output's: read it before the output moved.
            if note.vol.is_none() {
                note.vol = sys.volume();
            }
            if sys.volume() != Some(want) && sys.set_volume(want) {
                changed += 1;
            }
        }
        _ => {}
    }
    changed
}

/// Put back what `apply` noted: the output first (so the volume lands on the
/// usual device), then HDR and the display mode. The mode has a fallback: if
/// the screen refuses it, the saved mode. True if all of it went back.
pub fn restore(sys: &dyn Sys, before: &Profile) -> bool {
    let mut all = true;
    if let Some(id) = &before.audio {
        if sys.outputs().contains(id) {
            if sys.output().as_ref() != Some(id) {
                all &= sys.set_output(id);
            }
        } else {
            crate::system::log("game settings: the usual audio output isn't there; left alone");
        }
    }
    if let Some(v) = before.vol {
        sys.set_volume(v);
    }
    if let Some(on) = before.hdr {
        if sys.hdr().is_some_and(|c| c != on) {
            all &= sys.set_hdr(on);
        }
    }
    if let Some(((w, h), hz)) = before.res.zip(before.hz) {
        let u = Mode { w, h, hz };
        if sys.mode() != Some(u) && !sys.set_mode(u) {
            crate::system::log("game settings: the screen refused its usual mode; back to the saved one");
            sys.revert_mode();
        }
    }
    all
}

#[cfg(test)]
pub mod fake {
    use super::*;
    use std::cell::RefCell;

    pub struct Fake {
        pub mode: RefCell<Mode>,
        pub saved: Mode,
        pub modes: Vec<Mode>,
        pub hdr: RefCell<Option<bool>>,
        pub out: RefCell<String>,
        pub outs: Vec<String>,
        pub vol: RefCell<u32>,
        /// Modes the "screen" refuses.
        pub refuse: RefCell<Vec<Mode>>,
    }

    pub fn m(w: u32, h: u32, hz: u32) -> Mode {
        Mode { w, h, hz }
    }

    impl Fake {
        pub fn new() -> Fake {
            let usual = m(3840, 2160, 60);
            Fake {
                mode: RefCell::new(usual),
                saved: usual,
                modes: vec![m(3840, 2160, 120), m(3840, 2160, 60), m(2560, 1440, 120), m(2560, 1440, 60), m(1920, 1080, 60)],
                hdr: RefCell::new(Some(false)),
                out: RefCell::new("tv".into()),
                outs: vec!["tv".into(), "headset".into()],
                vol: RefCell::new(40),
                refuse: RefCell::new(Vec::new()),
            }
        }
    }

    impl Sys for Fake {
        fn mode(&self) -> Option<Mode> {
            Some(*self.mode.borrow())
        }
        fn modes(&self) -> Vec<Mode> {
            self.modes.clone()
        }
        fn set_mode(&self, x: Mode) -> bool {
            if self.refuse.borrow().contains(&x) || !self.modes.contains(&x) {
                return false;
            }
            *self.mode.borrow_mut() = x;
            true
        }
        fn revert_mode(&self) {
            *self.mode.borrow_mut() = self.saved;
        }
        fn hdr(&self) -> Option<bool> {
            *self.hdr.borrow()
        }
        fn set_hdr(&self, on: bool) -> bool {
            *self.hdr.borrow_mut() = Some(on);
            true
        }
        fn output(&self) -> Option<String> {
            Some(self.out.borrow().clone())
        }
        fn outputs(&self) -> Vec<String> {
            self.outs.clone()
        }
        fn set_output(&self, id: &str) -> bool {
            *self.out.borrow_mut() = id.into();
            true
        }
        fn volume(&self) -> Option<u32> {
            Some(*self.vol.borrow())
        }
        fn set_volume(&self, pct: u32) -> bool {
            *self.vol.borrow_mut() = pct;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::*;
    use super::*;

    fn game() -> Profile {
        Profile { res: Some((2560, 1440)), hz: Some(120), hdr: Some(true), audio: Some("headset".into()), vol: Some(70), ..Profile::default() }
    }

    #[test]
    fn nearest_rate() {
        let f = Fake::new();
        let base = m(3840, 2160, 60);
        assert_eq!(wanted_mode(None, Some(120), base, &f.modes), Some(m(3840, 2160, 120)));
        // 1080p only has 60: 144 asked, 60 given.
        assert_eq!(wanted_mode(Some((1920, 1080)), Some(144), base, &f.modes), Some(m(1920, 1080, 60)));
        // Only a resolution: the usual rate if it has it.
        assert_eq!(wanted_mode(Some((2560, 1440)), None, base, &f.modes), Some(m(2560, 1440, 60)));
        // No such resolution.
        assert_eq!(wanted_mode(Some((1280, 720)), None, base, &f.modes), None);
        // Tie goes to the higher rate: 90 is between 60 and 120.
        assert_eq!(wanted_mode(None, Some(90), base, &f.modes), Some(m(3840, 2160, 120)));
    }

    #[test]
    fn apply_then_restore() {
        let f = Fake::new();
        let mut note = Profile::default();
        let n = apply(&f, &game(), &mut note, true);
        assert_eq!(n, 4);
        assert_eq!(*f.mode.borrow(), m(2560, 1440, 120));
        assert_eq!(*f.hdr.borrow(), Some(true));
        assert_eq!(*f.out.borrow(), "headset");
        assert_eq!(*f.vol.borrow(), 70);
        // The usual values are noted.
        assert_eq!(note.res, Some((3840, 2160)));
        assert_eq!(note.hz, Some(60));
        assert_eq!(note.hdr, Some(false));
        assert_eq!(note.audio.as_deref(), Some("tv"));
        assert_eq!(note.vol, Some(40));
        // Applying again changes nothing and keeps the usual values.
        assert_eq!(apply(&f, &game(), &mut note, true), 0);
        assert_eq!(note.res, Some((3840, 2160)));
        assert!(restore(&f, &note));
        assert_eq!(*f.mode.borrow(), m(3840, 2160, 60));
        assert_eq!(*f.hdr.borrow(), Some(false));
        assert_eq!(*f.out.borrow(), "tv");
        assert_eq!(*f.vol.borrow(), 40);
    }

    #[test]
    fn editing_while_running_leaves_the_screen() {
        let f = Fake::new();
        let mut note = Profile::default();
        apply(&f, &game(), &mut note, false);
        assert_eq!(*f.mode.borrow(), m(3840, 2160, 60));
        assert_eq!(note.res, None);
        assert_eq!(*f.out.borrow(), "headset");
    }

    #[test]
    fn dropped_overrides_go_back() {
        let f = Fake::new();
        let mut note = Profile::default();
        apply(&f, &game(), &mut note, true);
        let only_hdr = Profile { hdr: Some(true), ..Profile::default() };
        apply(&f, &only_hdr, &mut note, true);
        assert_eq!(*f.mode.borrow(), m(3840, 2160, 60));
        assert_eq!(*f.out.borrow(), "tv");
        assert_eq!(*f.vol.borrow(), 40);
        assert_eq!(*f.hdr.borrow(), Some(true));
        assert!(note.res.is_none() && note.audio.is_none() && note.vol.is_none());
        assert_eq!(note.hdr, Some(false));
    }

    #[test]
    fn refused_modes_and_missing_devices_are_safe() {
        let f = Fake::new();
        f.refuse.borrow_mut().push(m(2560, 1440, 120));
        let mut note = Profile::default();
        let p = Profile { res: Some((2560, 1440)), hz: Some(120), audio: Some("unplugged".into()), ..Profile::default() };
        assert_eq!(apply(&f, &p, &mut note, true), 0);
        assert_eq!(*f.mode.borrow(), m(3840, 2160, 60));
        assert_eq!(*f.out.borrow(), "tv");
        assert_eq!(note.audio, None);
        // A usual mode the screen now refuses: the saved mode.
        let g = Fake::new();
        *g.mode.borrow_mut() = m(1920, 1080, 60);
        g.refuse.borrow_mut().push(m(2560, 1440, 60));
        let before = Profile { res: Some((2560, 1440)), hz: Some(60), ..Profile::default() };
        restore(&g, &before);
        assert_eq!(*g.mode.borrow(), g.saved);
    }
}

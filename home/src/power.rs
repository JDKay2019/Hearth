//! Sleep timers: sleep when nobody has touched the PC for a while, and a
//! "sleep in N minutes" countdown. Also the one place that asks Windows to
//! sleep or hibernate (behind the `Power` trait, so tests use a fake and a test
//! or dry run can never reach the real call).
//!
//! A background thread (started only in a real run) looks every 5 s at the
//! keyboard / mouse idle time and the controllers' packet numbers, feeds the
//! pure `Timer`, and sends what it decides to the home screen, which goes
//! through the cloud-save warning before sleeping. Nothing here sleeps by itself.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::Duration;

/// Warning lead time before an automatic sleep.
pub const WARN_SECS: u64 = 30;
/// A gap this long between two looks means the PC slept (or stalled): start over.
const RESUME_GAP: u64 = 90;
/// After a held sleep (cloud sync), look again this long after.
const RETRY_AFTER: u64 = 60;

/// "Sleep when idle" choices: (label, seconds; 0 = off).
pub const IDLE_CHOICES: &[(&str, u64)] = &[("Never", 0), ("15 minutes", 900), ("30 minutes", 1800), ("1 hour", 3600), ("2 hours", 7200), ("3 hours", 10800)];
/// "Sleep in" choices: (label, seconds; 0 = off).
pub const IN_CHOICES: &[(&str, u64)] = &[("Not set", 0), ("15 minutes", 900), ("30 minutes", 1800), ("45 minutes", 2700), ("1 hour", 3600), ("90 minutes", 5400), ("2 hours", 7200)];

/// Idle limit in seconds (0 = off), set from the settings.
static IDLE_LIMIT: AtomicU64 = AtomicU64::new(0);
/// Unix time the "sleep in" countdown ends (0 = none).
static IN_DEADLINE: AtomicU64 = AtomicU64::new(0);

pub fn set_idle_limit(secs: u64) {
    IDLE_LIMIT.store(secs, Ordering::Relaxed);
}

pub fn idle_limit() -> u64 {
    IDLE_LIMIT.load(Ordering::Relaxed)
}

/// Start (or with 0 cancel) the "sleep in" countdown.
pub fn set_sleep_in(secs: u64, now: u64) {
    IN_DEADLINE.store(if secs == 0 { 0 } else { now + secs }, Ordering::Relaxed);
}

pub fn sleep_in_deadline() -> u64 {
    IN_DEADLINE.load(Ordering::Relaxed)
}

/// What the "Sleep in" row shows: Off, or the time left.
pub fn sleep_in_text(deadline: u64, now: u64) -> String {
    if deadline == 0 || deadline <= now {
        return "Not set".into();
    }
    let left = deadline - now;
    if left >= 3600 {
        format!("{} h {} min left", left / 3600, (left % 3600).div_ceil(60))
    } else if left > 60 {
        format!("{} min left", left.div_ceil(60))
    } else {
        format!("{left} s left")
    }
}

/// The choice (index) nearest to `secs`, for a stored value.
pub fn nearest(choices: &[(&str, u64)], secs: u64) -> usize {
    choices.iter().position(|c| c.1 == secs).unwrap_or(0)
}

/// What the timer decided.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Out {
    None,
    /// Going to sleep in this many seconds (`countdown`: the "sleep in" timer,
    /// which no button press cancels).
    Warn { secs: u64, countdown: bool },
    Sleep,
}

/// The pure timer: all times are seconds on any steady clock, given by the caller.
pub struct Timer {
    last_active: u64,
    last_tick: u64,
    idle_warned: bool,
    in_warned: bool,
}

impl Timer {
    pub fn new(now: u64) -> Timer {
        Timer { last_active: now, last_tick: now, idle_warned: false, in_warned: false }
    }

    /// One look. `sys_idle`: seconds since the last keyboard or mouse input;
    /// `pad_moved`: a controller changed since the last look; `idle_limit`: 0 = off;
    /// `game`: a game is running (no idle sleep then); `deadline`: the countdown's
    /// end in the same clock (0 = none; cleared by the caller when it returns `Sleep`).
    pub fn step(&mut self, now: u64, sys_idle: u64, pad_moved: bool, idle_limit: u64, game: bool, deadline: u64) -> Out {
        if now.saturating_sub(self.last_tick) > RESUME_GAP {
            // Woke from sleep (or the thread stalled): whatever was running is stale.
            self.last_active = now;
            self.idle_warned = false;
            self.in_warned = false;
        }
        self.last_tick = now;
        if pad_moved {
            self.last_active = now;
        }
        self.last_active = self.last_active.max(now.saturating_sub(sys_idle));
        let idle = now.saturating_sub(self.last_active);

        if deadline != 0 {
            if now >= deadline {
                self.in_warned = false;
                return Out::Sleep;
            }
            let left = deadline - now;
            if left <= WARN_SECS && !self.in_warned {
                self.in_warned = true;
                return Out::Warn { secs: left, countdown: true };
            }
        } else {
            self.in_warned = false;
        }

        if idle_limit == 0 || game {
            self.idle_warned = false;
            return Out::None;
        }
        if idle >= idle_limit {
            // Look again after RETRY_AFTER if the sleep gets held back; a real
            // sleep is followed by the resume gap anyway.
            self.last_active = now.saturating_sub(idle_limit) + RETRY_AFTER;
            self.idle_warned = false;
            return Out::Sleep;
        }
        let left = idle_limit - idle;
        if left <= WARN_SECS && idle_limit > WARN_SECS {
            if !self.idle_warned {
                self.idle_warned = true;
                return Out::Warn { secs: left, countdown: false };
            }
        } else {
            self.idle_warned = false;
        }
        Out::None
    }
}

/// What may be asked of Windows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Sleep,
    Hibernate,
}

/// The system calls, injectable.
pub trait Power {
    fn sleep(&self);
    fn hibernate(&self);
}

pub struct Real;

impl Power for Real {
    fn sleep(&self) {
        crate::system::sleep();
    }
    fn hibernate(&self) {
        crate::system::hibernate();
    }
}

/// Do it, unless this is a dry run or a test run. True when it was asked of the system.
pub fn perform(p: &dyn Power, act: Act, dry: bool) -> bool {
    perform_in(p, act, dry, crate::system::TEST_MODE.load(Ordering::Relaxed))
}

fn perform_in(p: &dyn Power, act: Act, dry: bool, test_mode: bool) -> bool {
    if dry || test_mode {
        return false;
    }
    match act {
        Act::Sleep => p.sleep(),
        Act::Hibernate => p.hibernate(),
    }
    true
}

/// Seconds since the last keyboard or mouse input (this session).
fn sys_idle_secs() -> u64 {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut li = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if unsafe { GetLastInputInfo(&mut li) } == 0 {
        return 0;
    }
    (unsafe { GetTickCount() }.wrapping_sub(li.dwTime) / 1000) as u64
}

/// The sum of the connected controllers' packet numbers: changes whenever one is touched.
fn pad_packets() -> u64 {
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    let mut sum = 0u64;
    for i in 0..4 {
        let mut s: XINPUT_STATE = unsafe { std::mem::zeroed() };
        if unsafe { XInputGetState(i, &mut s) } == 0 {
            sum = sum.wrapping_add(s.dwPacketNumber as u64 + 1);
        }
    }
    sum
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Start the watching thread (a real run only). The home screen gets what the
/// timer decides, and is woken to read it.
pub fn start(ctx: eframe::egui::Context, running: Arc<AtomicU32>) -> Receiver<Out> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("power-timer".into()).spawn(move || {
        let clock = std::time::Instant::now();
        let mut timer = Timer::new(0);
        let mut last_pad = pad_packets();
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let now = clock.elapsed().as_secs();
            let pad = pad_packets();
            let moved = pad != last_pad;
            last_pad = pad;
            // The countdown is kept in unix time; the timer wants the steady clock.
            let d = sleep_in_deadline();
            let unix = unix_now();
            let deadline = if d == 0 { 0 } else { now + d.saturating_sub(unix).max(1) };
            let out = timer.step(now, sys_idle_secs(), moved, idle_limit(), running.load(Ordering::Relaxed) != 0, deadline);
            if out == Out::Sleep && d != 0 && unix >= d.saturating_sub(1) {
                IN_DEADLINE.store(0, Ordering::Relaxed);
            }
            if out != Out::None {
                let _ = tx.send(out);
                ctx.request_repaint();
            }
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake(RefCell<Vec<Act>>);
    impl Power for Fake {
        fn sleep(&self) {
            self.0.borrow_mut().push(Act::Sleep);
        }
        fn hibernate(&self) {
            self.0.borrow_mut().push(Act::Hibernate);
        }
    }

    #[test]
    fn dry_run_never_calls_the_system() {
        let f = Fake(RefCell::new(vec![]));
        assert!(!perform(&f, Act::Sleep, true));
        assert!(!perform(&f, Act::Hibernate, true));
        assert!(f.0.borrow().is_empty());
    }

    #[test]
    fn test_mode_never_calls_the_system() {
        let f = Fake(RefCell::new(vec![]));
        assert!(!perform_in(&f, Act::Hibernate, false, true));
        assert!(perform_in(&f, Act::Sleep, false, false));
        f.0.borrow_mut().clear();
        assert!(f.0.borrow().is_empty());
    }

    #[test]
    fn idle_warns_then_sleeps() {
        let mut t = Timer::new(0);
        // 15 minutes limit; looks every 5 s with no input at all.
        let mut warned = None;
        let mut slept = None;
        for s in (5..=1000).step_by(5) {
            match t.step(s, s, false, 900, false, 0) {
                Out::Warn { secs, countdown } => {
                    assert!(!countdown);
                    warned = Some((s, secs));
                }
                Out::Sleep => {
                    slept = Some(s);
                    break;
                }
                Out::None => {}
            }
        }
        assert_eq!(warned, Some((870, 30)));
        assert_eq!(slept, Some(900));
    }

    /// Look every 5 s, as the thread does, with no input at all, up to `upto`.
    fn quiet(t: &mut Timer, upto: u64) {
        for s in (5..=upto).step_by(5) {
            t.step(s, s, false, 900, false, 0);
        }
    }

    #[test]
    fn input_resets_the_idle_timer() {
        let mut t = Timer::new(0);
        quiet(&mut t, 865);
        assert_eq!(t.step(870, 870, false, 900, false, 0), Out::Warn { secs: 30, countdown: false });
        // Mouse touched at 880 (idle 0): no sleep at 900, and it can warn again later.
        assert_eq!(t.step(885, 5, false, 900, false, 0), Out::None);
        assert_eq!(t.step(900, 20, false, 900, false, 0), Out::None);
        // Quiet from 880 on: it warns again at 1750 (870 s idle), looking every 5 s.
        let mut again = None;
        for s in (905..=1750).step_by(5) {
            let o = t.step(s, s - 880, false, 900, false, 0);
            if o != Out::None {
                again = Some((s, o));
                break;
            }
        }
        assert_eq!(again, Some((1750, Out::Warn { secs: 30, countdown: false })));
    }

    #[test]
    fn controller_counts_as_activity() {
        let mut t = Timer::new(0);
        assert_eq!(t.step(890, 890, true, 900, false, 0), Out::None);
        assert_eq!(t.step(900, 900, false, 900, false, 0), Out::None);
        // Pad last touched at 890: sleeps at 1790 (looking every 5 s).
        let mut slept = None;
        for s in (905..=1800).step_by(5) {
            if t.step(s, s, false, 900, false, 0) == Out::Sleep {
                slept = Some(s);
                break;
            }
        }
        assert_eq!(slept, Some(1790));
    }

    #[test]
    fn no_idle_sleep_during_a_game_or_when_off() {
        let mut t = Timer::new(0);
        assert_eq!(t.step(5000, 5000, false, 900, true, 0), Out::None);
        assert_eq!(t.step(5005, 5005, false, 0, false, 0), Out::None);
    }

    #[test]
    fn waking_up_starts_over() {
        let mut t = Timer::new(0);
        assert_eq!(t.step(100, 100, false, 900, false, 0), Out::None);
        // The PC slept for hours: the next look must not sleep it again.
        assert_eq!(t.step(20000, 20000, false, 900, false, 0), Out::None);
        assert_eq!(t.step(20005, 20005, false, 900, false, 0), Out::None);
    }

    #[test]
    fn a_held_sleep_is_tried_again_after_a_minute() {
        let mut t = Timer::new(0);
        // (quiet stops short of the warning's 30 s lead: it would use it up)
        for s in (5..=895).step_by(5) {
            let o = t.step(s, s, false, 900, false, 0);
            assert!(o == Out::None || matches!(o, Out::Warn { .. }));
        }
        assert_eq!(t.step(900, 900, false, 900, false, 0), Out::Sleep);
        assert_eq!(t.step(905, 905, false, 900, false, 0), Out::None);
        // idle looks like limit - 60 after the retry delay: warns at +30, sleeps at +60.
        assert_eq!(t.step(930, 930, false, 900, false, 0), Out::Warn { secs: 30, countdown: false });
        assert_eq!(t.step(960, 960, false, 900, false, 0), Out::Sleep);
    }

    #[test]
    fn countdown_warns_and_ignores_input() {
        let mut t = Timer::new(0);
        assert_eq!(t.step(10, 0, true, 0, true, 100), Out::None);
        assert_eq!(t.step(70, 0, true, 0, true, 100), Out::Warn { secs: 30, countdown: true });
        assert_eq!(t.step(75, 0, true, 0, true, 100), Out::None);
        assert_eq!(t.step(100, 0, true, 0, true, 100), Out::Sleep);
    }

    #[test]
    fn choices_text_and_nearest() {
        assert_eq!(sleep_in_text(0, 50), "Not set");
        assert_eq!(sleep_in_text(50, 100), "Not set");
        assert_eq!(sleep_in_text(1100, 100), "17 min left");
        assert_eq!(sleep_in_text(100 + 3700, 100), "1 h 2 min left");
        assert_eq!(sleep_in_text(130, 100), "30 s left");
        assert_eq!(nearest(IDLE_CHOICES, 3600), 3);
        assert_eq!(nearest(IDLE_CHOICES, 1234), 0);
    }
}

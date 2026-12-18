//! Controller input via XInput, read on its own thread only while the home
//! screen has focus (it sleeps on a condition variable otherwise, so a running
//! game costs nothing). Keyboard input is handled in the UI.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use windows_sys::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_BACK, XINPUT_GAMEPAD_DPAD_DOWN,
    XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_START,
    XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_Y, XINPUT_STATE,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
    Menu,
    /// Shoulder buttons: previous / next launcher filter.
    PrevTab,
    NextTab,
    /// Triggers: previous / next section (Games, Media, Apps).
    PrevSection,
    NextSection,
    /// View: Quick Settings.
    Quick,
    /// The Xbox (Guide) button.
    Home,
    /// X: favourite (library grid and game card).
    X,
    /// Y: find games on the home screen's rows (elsewhere it is Menu).
    Y,
}

pub struct Pad {
    pub rx: Receiver<Nav>,
    active: Arc<(Mutex<bool>, Condvar)>,
    /// Milliseconds since `epoch` of the last controller navigation.
    last_nav_ms: Arc<AtomicU64>,
    epoch: Instant,
}

const STICK_DEADZONE: i16 = 16000;
const REPEAT_DELAY: Duration = Duration::from_millis(380);
const REPEAT_RATE: Duration = Duration::from_millis(110);

impl Pad {
    pub fn start(ctx: &egui::Context) -> Pad {
        let (tx, rx) = channel();
        let active = Arc::new((Mutex::new(false), Condvar::new()));
        let last_nav_ms = Arc::new(AtomicU64::new(0));
        let epoch = Instant::now();
        let (a2, l2, ctx) = (active.clone(), last_nav_ms.clone(), ctx.clone());
        std::thread::Builder::new()
            .name("pad".into())
            .spawn(move || {
                let mut prev_buttons = 0u32;
                let mut held: Option<(Nav, Instant, Instant)> = None; // (dir, since, last repeat)
                let mut scan = Scan { connected: [false; 4], last_full: None };
                loop {
                    {
                        let (m, cv) = &*a2;
                        let mut on = m.lock().unwrap();
                        while !*on {
                            prev_buttons = u32::MAX; // ignore buttons held while refocusing
                            held = None;
                            on = cv.wait(on).unwrap();
                        }
                    }
                    let (buttons, lx, ly) = read_pads(&mut scan);
                    let mut out = Vec::new();
                    let pressed = buttons & !prev_buttons;
                    if prev_buttons == u32::MAX {
                        // first poll after refocus: only remember what is held
                    } else {
                        if pressed & XINPUT_GAMEPAD_A as u32 != 0 {
                            out.push(Nav::Accept);
                        }
                        if pressed & XINPUT_GAMEPAD_B as u32 != 0 {
                            out.push(Nav::Back);
                        }
                        if pressed & XINPUT_GAMEPAD_X as u32 != 0 {
                            out.push(Nav::X);
                        }
                        if pressed & XINPUT_GAMEPAD_START as u32 != 0 {
                            out.push(Nav::Menu);
                        }
                        if pressed & XINPUT_GAMEPAD_Y as u32 != 0 {
                            out.push(Nav::Y);
                        }
                        if pressed & XINPUT_GAMEPAD_BACK as u32 != 0 {
                            out.push(Nav::Quick);
                        }
                        if pressed & crate::remote::GUIDE as u32 != 0 {
                            out.push(Nav::Home);
                        }
                        if pressed & XINPUT_GAMEPAD_LEFT_SHOULDER as u32 != 0 {
                            out.push(Nav::PrevTab);
                        }
                        if pressed & XINPUT_GAMEPAD_RIGHT_SHOULDER as u32 != 0 {
                            out.push(Nav::NextTab);
                        }
                        if pressed & LT != 0 {
                            out.push(Nav::PrevSection);
                        }
                        if pressed & RT != 0 {
                            out.push(Nav::NextSection);
                        }
                    }
                    prev_buttons = buttons;

                    // Direction from D-pad or left stick, with key-repeat.
                    let dir = if buttons & XINPUT_GAMEPAD_DPAD_UP as u32 != 0 || ly > STICK_DEADZONE {
                        Some(Nav::Up)
                    } else if buttons & XINPUT_GAMEPAD_DPAD_DOWN as u32 != 0 || ly < -STICK_DEADZONE {
                        Some(Nav::Down)
                    } else if buttons & XINPUT_GAMEPAD_DPAD_LEFT as u32 != 0 || lx < -STICK_DEADZONE {
                        Some(Nav::Left)
                    } else if buttons & XINPUT_GAMEPAD_DPAD_RIGHT as u32 != 0 || lx > STICK_DEADZONE {
                        Some(Nav::Right)
                    } else {
                        None
                    };
                    let now = Instant::now();
                    match (dir, held) {
                        (None, _) => held = None,
                        (Some(d), Some((h, since, last))) if d == h => {
                            if now - since >= REPEAT_DELAY && now - last >= REPEAT_RATE {
                                out.push(d);
                                held = Some((d, since, now));
                            }
                        }
                        (Some(d), _) => {
                            out.push(d);
                            held = Some((d, now, now));
                        }
                    }

                    if !out.is_empty() {
                        l2.store(epoch.elapsed().as_millis() as u64, Ordering::Relaxed);
                        for n in out {
                            if tx.send(n).is_err() {
                                return;
                            }
                        }
                        ctx.request_repaint();
                    }
                    // 60 Hz with a controller connected, otherwise just a slow connection check.
                    let ms = if scan.connected.iter().any(|c| *c) { 16 } else { 250 };
                    std::thread::sleep(Duration::from_millis(ms));
                }
            })
            .expect("pad thread");
        Pad { rx, active, last_nav_ms, epoch }
    }

    /// Poll the controller only while the home screen is in front.
    pub fn set_active(&self, on: bool) {
        let (m, cv) = &*self.active;
        let mut v = m.lock().unwrap();
        if *v != on {
            *v = on;
            cv.notify_all();
        }
    }

    /// True if the controller navigated in the last `ms` milliseconds. Steam's
    /// desktop controller layout also sends arrow keys for the D-pad; this lets
    /// the UI ignore those duplicates.
    pub fn recently_used(&self, ms: u64) -> bool {
        let last = self.last_nav_ms.load(Ordering::Relaxed);
        last != 0 && (self.epoch.elapsed().as_millis() as u64).saturating_sub(last) < ms
    }
}

struct Scan {
    connected: [bool; 4],
    last_full: Option<Instant>,
}

/// Buttons OR-ed across all connected controllers, plus the strongest stick.
/// Empty slots are slow to query, so they are re-checked only once a second.
/// The triggers, pressed past halfway, as two extra button bits.
const LT: u32 = 1 << 16;
const RT: u32 = 1 << 17;

fn read_pads(scan: &mut Scan) -> (u32, i16, i16) {
    let full = scan.last_full.map_or(true, |t| t.elapsed() >= Duration::from_secs(1));
    if full {
        scan.last_full = Some(Instant::now());
    }
    let mut buttons = 0u32;
    let (mut lx, mut ly) = (0i16, 0i16);
    for i in 0..4u32 {
        if !full && !scan.connected[i as usize] {
            continue;
        }
        // With the Xbox button, where Windows reports it (remote.rs).
        let st = crate::remote::state(i);
        let ok = st.is_some();
        let s: XINPUT_STATE = st.unwrap_or(unsafe { std::mem::zeroed() });
        scan.connected[i as usize] = ok;
        if ok {
            buttons |= s.Gamepad.wButtons as u32;
            if s.Gamepad.bLeftTrigger > 128 {
                buttons |= LT;
            }
            if s.Gamepad.bRightTrigger > 128 {
                buttons |= RT;
            }
            if s.Gamepad.sThumbLX.unsigned_abs() > lx.unsigned_abs() {
                lx = s.Gamepad.sThumbLX;
            }
            if s.Gamepad.sThumbLY.unsigned_abs() > ly.unsigned_abs() {
                ly = s.Gamepad.sThumbLY;
            }
        }
    }
    (buttons, lx, ly)
}

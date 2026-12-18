//! Wireless controller batteries (XInputGetBatteryInformation, pads 1-4):
//! the level by the clock, a row in Quick settings and a toast when a pad
//! gets low. Wired pads, and Steam's virtual pad, report "wired" and are
//! left out of the top bar.

use std::sync::Mutex;
use windows_sys::Win32::UI::Input::XboxController::{XInputGetBatteryInformation, XINPUT_BATTERY_INFORMATION};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Charge {
    Wired,
    Unknown,
    /// 0 empty, 1 low, 2 medium, 3 full.
    Level(u8),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PadBat {
    /// Slot 1-4, as the owner counts the pads.
    pub slot: u8,
    pub charge: Charge,
}

impl PadBat {
    pub fn wireless(&self) -> bool {
        self.charge != Charge::Wired
    }
    pub fn low(&self) -> bool {
        matches!(self.charge, Charge::Level(0 | 1))
    }
    pub fn text(&self) -> &'static str {
        match self.charge {
            Charge::Wired => "Wired",
            Charge::Unknown => "Battery unknown",
            Charge::Level(0) => "Critical",
            Charge::Level(1) => "Low",
            Charge::Level(2) => "Medium",
            Charge::Level(_) => "Full",
        }
    }
}

/// Map XInput's (type, level) to a charge; None when the slot is empty.
pub fn classify(kind: u8, level: u8) -> Option<Charge> {
    match kind {
        0 => None,
        1 => Some(Charge::Wired),
        2 | 3 => Some(Charge::Level(level.min(3))),
        _ => Some(Charge::Unknown),
    }
}

/// Every connected pad's battery, in slot order.
pub fn read() -> Vec<PadBat> {
    (0..4u32)
        .filter_map(|i| {
            let mut b: XINPUT_BATTERY_INFORMATION = unsafe { std::mem::zeroed() };
            let r = unsafe { XInputGetBatteryInformation(i, 0, &mut b) };
            if r != 0 {
                return None;
            }
            classify(b.BatteryType, b.BatteryLevel).map(|charge| PadBat { slot: i as u8 + 1, charge })
        })
        .collect()
}

static CACHE: Mutex<Vec<PadBat>> = Mutex::new(Vec::new());

/// What the last read found (for the menu rows).
pub fn cached() -> Vec<PadBat> {
    CACHE.lock().map(|c| c.clone()).unwrap_or_default()
}

/// Read again; the toasts for pads that have just got low or critical.
/// `test` shows a made-up pad (--windowed has no controller to ask).
pub fn refresh(test: Option<&str>) -> Vec<String> {
    let now = match test {
        Some(spec) => fake(spec),
        None => read(),
    };
    let mut old = CACHE.lock().unwrap();
    let many = now.iter().filter(|p| p.wireless()).count() > 1;
    let mut toasts = Vec::new();
    for p in now.iter().filter(|p| p.low()) {
        let was_low = old.iter().any(|o| o.slot == p.slot && o.low());
        let worse = old.iter().any(|o| o.slot == p.slot && o.charge == Charge::Level(1)) && p.charge == Charge::Level(0);
        if !was_low || worse {
            let who = if many { format!("Controller {}", p.slot) } else { "Controller".into() };
            toasts.push(if p.charge == Charge::Level(0) { format!("{who} battery is critical") } else { format!("{who} battery is low") });
        }
    }
    *old = now;
    toasts
}

/// `--pad-battery=2,1:wired` style test input: "level" per pad, comma separated.
fn fake(spec: &str) -> Vec<PadBat> {
    spec.split(',')
        .enumerate()
        .filter_map(|(i, s)| {
            let charge = match s.trim() {
                "wired" => Charge::Wired,
                "unknown" => Charge::Unknown,
                n => Charge::Level(n.parse::<u8>().ok()?.min(3)),
            };
            Some(PadBat { slot: i as u8 + 1, charge })
        })
        .collect()
}

/// The pad to show by the clock: the lowest wireless one.
pub fn lowest(pads: &[PadBat]) -> Option<PadBat> {
    pads.iter().copied().filter(|p| p.wireless()).min_by_key(|p| match p.charge {
        Charge::Level(l) => l as i32,
        _ => 9,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_types() {
        assert_eq!(classify(0, 3), None);
        assert_eq!(classify(1, 0), Some(Charge::Wired));
        assert_eq!(classify(2, 1), Some(Charge::Level(1)));
        assert_eq!(classify(0xFF, 0), Some(Charge::Unknown));
    }

    #[test]
    fn toast_once_when_low() {
        assert!(refresh(Some("3")).is_empty());
        assert_eq!(refresh(Some("1")), vec!["Controller battery is low"]);
        assert!(refresh(Some("1")).is_empty());
        assert_eq!(refresh(Some("0")), vec!["Controller battery is critical"]);
        assert!(refresh(Some("0")).is_empty());
        assert_eq!(refresh(Some("3,1")), vec!["Controller 2 battery is low"]);
        assert!(refresh(Some("wired")).is_empty());
    }

    #[test]
    fn lowest_ignores_wired() {
        let v = fake("wired,2,1,unknown");
        assert_eq!(lowest(&v).map(|p| p.slot), Some(3));
    }
}

//! Parse hotkey strings like "Ctrl+Shift+F12" for RegisterHotKey.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};

/// Returns (modifiers, virtual-key code).
pub fn parse(s: &str) -> Option<(u32, u32)> {
    let mut mods = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;
    for part in s.split('+') {
        let p = part.trim().to_ascii_lowercase();
        match p.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "shift" => mods |= MOD_SHIFT,
            "alt" => mods |= MOD_ALT,
            "win" | "windows" | "super" => mods |= MOD_WIN,
            "" => return None,
            key => {
                if vk.is_some() {
                    return None;
                }
                vk = Some(key_code(key)?);
            }
        }
    }
    vk.map(|v| (mods, v))
}

fn key_code(k: &str) -> Option<u32> {
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x70 + n - 1);
        }
    }
    if k.len() == 1 {
        let c = k.as_bytes()[0].to_ascii_uppercase();
        if c.is_ascii_uppercase() || c.is_ascii_digit() {
            return Some(c as u32);
        }
    }
    Some(match k {
        "space" => 0x20,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "end" => 0x23,
        "home" => 0x24,
        "insert" | "ins" => 0x2D,
        "delete" | "del" => 0x2E,
        "pause" => 0x13,
        "tab" => 0x09,
        "enter" | "return" => 0x0D,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "scrolllock" => 0x91,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_default() {
        let (m, vk) = parse("Ctrl+Shift+F12").unwrap();
        assert_eq!(vk, 0x7B);
        assert_eq!(m, MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT);
    }
    #[test]
    fn rejects_bad() {
        assert!(parse("Ctrl+").is_none());
        assert!(parse("Ctrl+A+B").is_none());
        assert!(parse("Ctrl+Nope").is_none());
    }
}

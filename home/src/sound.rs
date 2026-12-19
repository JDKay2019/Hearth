//! Navigation sounds: short tones made at start-up and played from memory.
//! Quiet by design; Settings › Interface › Navigation sounds turns them off.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use crate::input::Nav;

static ON: AtomicBool = AtomicBool::new(true);

pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
enum Kind {
    Move,
    Select,
    Back,
}

const RATE: u32 = 44_100;

/// A 16-bit mono WAV of `notes` (frequency, length in ms) played one after
/// another, each with a quick attack and an exponential fade.
fn wav(notes: &[(f32, f32)], volume: f32) -> Vec<u8> {
    let mut samples: Vec<i16> = Vec::new();
    for &(freq, ms) in notes {
        let n = (RATE as f32 * ms / 1000.0) as usize;
        let tau = ms / 1000.0 / 4.0;
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            let attack = (t / 0.002).min(1.0);
            let env = attack * (-t / tau).exp();
            let w = (std::f32::consts::TAU * freq * t).sin() + 0.25 * (std::f32::consts::TAU * freq * 2.0 * t).sin();
            samples.push((w * env * volume * i16::MAX as f32 * 0.8) as i16);
        }
    }
    let data = samples.len() as u32 * 2;
    let mut v = Vec::with_capacity(44 + data as usize);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes()); // PCM
    v.extend_from_slice(&1u16.to_le_bytes()); // mono
    v.extend_from_slice(&RATE.to_le_bytes());
    v.extend_from_slice(&(RATE * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        v.extend_from_slice(&s.to_le_bytes());
    }
    v
}

/// A sound pack: Hearth\sounds\move.wav, select.wav and back.wav (any of them) replace the made tones.
/// Only a plain WAV under 2 MB is taken; anything else falls back to the tone.
fn pick(custom: Option<Vec<u8>>, made: impl FnOnce() -> Vec<u8>) -> Vec<u8> {
    match custom {
        Some(b) if b.len() > 44 && b.len() < 2_000_000 && &b[0..4] == b"RIFF" && &b[8..12] == b"WAVE" => b,
        _ => made(),
    }
}

fn sounds() -> &'static [Vec<u8>; 3] {
    static S: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
    S.get_or_init(|| {
        let dir = crate::prefs::data_dir().map(|d| d.join("sounds"));
        let custom = |name: &str| dir.as_ref().and_then(|d| std::fs::read(d.join(name)).ok());
        [
            pick(custom("move.wav"), || wav(&[(1320.0, 30.0)], 0.10)),                // move: a soft tick
            pick(custom("select.wav"), || wav(&[(880.0, 40.0), (1320.0, 70.0)], 0.13)), // select: up
            pick(custom("back.wav"), || wav(&[(990.0, 40.0), (660.0, 70.0)], 0.12)),   // back: down
        ]
    })
}

fn play(k: Kind) {
    if !ON.load(Ordering::Relaxed) || crate::system::TEST_MODE.load(Ordering::Relaxed) {
        return;
    }
    let bytes = &sounds()[k as usize];
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    // SAFETY: the WAV lives for the whole run (a static), as SND_ASYNC needs.
    unsafe {
        PlaySoundW(bytes.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

/// The sound for a move.
pub fn nav(n: Nav) {
    match n {
        Nav::Up | Nav::Down | Nav::Left | Nav::Right | Nav::PrevTab | Nav::NextTab | Nav::PrevSection | Nav::NextSection => play(Kind::Move),
        Nav::Accept | Nav::Menu | Nav::Quick | Nav::X | Nav::Y => play(Kind::Select),
        Nav::Back => play(Kind::Back),
        Nav::Home => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_pack_files_are_checked() {
        let good = wav(&[(500.0, 10.0)], 0.1);
        assert_eq!(pick(Some(good.clone()), || vec![1]), good);
        assert_eq!(pick(Some(b"not a wav at all, certainly not one".to_vec()), || vec![1]), vec![1]);
        assert_eq!(pick(Some(vec![0; 3_000_000]), || vec![2]), vec![2]);
        assert_eq!(pick(None, || vec![3]), vec![3]);
    }

    #[test]
    fn wav_header_matches_data() {
        let w = wav(&[(1000.0, 10.0)], 0.1);
        assert_eq!(&w[0..4], b"RIFF");
        let data = u32::from_le_bytes(w[40..44].try_into().unwrap()) as usize;
        assert_eq!(w.len(), 44 + data);
        assert_eq!(data, 441 * 2);
    }
}

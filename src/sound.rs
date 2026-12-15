//! Soft two-note chimes, generated in memory (no sound files, no system beeps).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

use crate::settings;

const RATE: u32 = 44_100;

/// notes: (frequency Hz, start s, length s); gain 0.0–1.0
fn chime(notes: &[(f32, f32, f32)], gain: f32) -> Vec<u8> {
    let total = notes.iter().map(|n| n.1 + n.2).fold(0.0, f32::max) + 0.03;
    let len = (total * RATE as f32) as usize;
    let mut mix = vec![0f32; len];
    for &(f, start, dur) in notes {
        let s0 = (start * RATE as f32) as usize;
        let n = (dur * RATE as f32) as usize;
        for i in 0..n {
            let t = i as f32 / RATE as f32;
            let attack = (t / 0.008).min(1.0);
            let release = (1.0 - t / dur).max(0.0).powi(3); // smooth tail
            let w = std::f32::consts::TAU * f * t;
            let v = (w.sin() + 0.12 * (2.0 * w).sin()) * attack * release * 0.22 * gain;
            if let Some(m) = mix.get_mut(s0 + i) {
                *m += v;
            }
        }
    }
    let data_len = (len * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for v in mix {
        wav.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    wav
}

/// Generated sounds, kept alive for the whole run (Windows reads them while playing).
/// Keyed by (kind, volume); volume moves in steps of 5, so this stays tiny.
static CACHE: LazyLock<Mutex<HashMap<(u8, u8), &'static [u8]>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The chimes MuteSense plays.
#[derive(Clone, Copy)]
pub enum Chime {
    /// two falling notes
    Muted,
    /// two rising notes
    Unmuted,
    /// one low note twice: no game found / nothing to mute
    Missing,
    /// three slow falling notes: controller battery low or out
    LowBattery,
    /// one soft low note: controller disconnected
    Disconnected,
    /// one soft higher note: controller connected
    Connected,
}

impl Chime {
    /// Chime for a mute result: Some(true) muted, Some(false) unmuted, None nothing found.
    pub fn for_mute(state: Option<bool>) -> Chime {
        match state {
            Some(true) => Chime::Muted,
            Some(false) => Chime::Unmuted,
            None => Chime::Missing,
        }
    }

    fn notes(self) -> &'static [(f32, f32, f32)] {
        match self {
            Chime::Muted => &[(659.3, 0.0, 0.16), (493.9, 0.08, 0.22)],
            Chime::Unmuted => &[(493.9, 0.0, 0.16), (659.3, 0.08, 0.22)],
            Chime::Missing => &[(392.0, 0.0, 0.12), (392.0, 0.13, 0.12)],
            Chime::LowBattery => &[(523.3, 0.0, 0.18), (440.0, 0.15, 0.18), (349.2, 0.30, 0.30)],
            Chime::Disconnected => &[(329.6, 0.0, 0.34)],
            Chime::Connected => &[(493.9, 0.0, 0.30)],
        }
    }
}

pub fn play(chime_kind: Chime) {
    let volume = settings::get().volume;
    if volume == 0 {
        return;
    }
    let wav: &'static [u8] = *CACHE.lock().unwrap().entry((chime_kind as u8, volume)).or_insert_with(|| {
        let g = (volume as f32 / 100.0).powf(1.6); // feels linear to the ear
        Box::leak(chime(chime_kind.notes(), g).into_boxed_slice())
    });
    unsafe {
        let _ = PlaySoundW(PCWSTR(wav.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

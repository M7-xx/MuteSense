//! Settings, saved as plain text in %APPDATA%\MuteSense\settings.ini

use std::path::PathBuf;
use std::sync::Mutex;

use crate::estimate::{self, Rates};

#[derive(Clone)]
pub struct Settings {
    pub hold_ms: u32,
    pub while_held: bool,
    /// popups for low battery, battery out, and disconnects
    pub controller_alerts: bool,
    pub dark_mode: bool,
    pub popup: bool,
    pub sounds: bool,
    /// chime volume, 0–100
    pub volume: u8,
    /// lower-case exe names MuteSense is allowed to mute
    pub games: Vec<String>,
    /// how long this controller takes per 10% of battery, learned over time
    pub rates: Rates,
}

static SETTINGS: Mutex<Settings> = Mutex::new(Settings {
    hold_ms: 500,
    while_held: false,
    controller_alerts: true,
    dark_mode: false,
    popup: true,
    sounds: true,
    volume: 30,
    games: Vec::new(),
    rates: Rates {
        drain: estimate::DEFAULT_DRAIN_MIN,
        drain_n: 0,
        charge: estimate::DEFAULT_CHARGE_MIN,
        charge_n: 0,
    },
});

fn dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("MuteSense")
}

pub fn get() -> Settings {
    SETTINGS.lock().unwrap().clone()
}

pub fn update(f: impl FnOnce(&mut Settings)) {
    let mut s = SETTINGS.lock().unwrap();
    f(&mut s);
    save(&s);
}

pub fn is_game(exe: &str) -> bool {
    SETTINGS.lock().unwrap().games.iter().any(|g| g == exe)
}

pub fn toggle_game(exe: &str) {
    update(|s| {
        if let Some(i) = s.games.iter().position(|g| g == exe) {
            s.games.remove(i);
        } else {
            s.games.push(exe.to_string());
        }
    });
}

fn save(s: &Settings) {
    let mut out = format!(
        "hold_ms={}\r\nwhile_held={}\r\ncontroller_alerts={}\r\ndark_mode={}\r\npopup={}\r\nsounds={}\r\nvolume={}\r\n",
        s.hold_ms, s.while_held as u8, s.controller_alerts as u8, s.dark_mode as u8, s.popup as u8, s.sounds as u8, s.volume
    );
    let r = &s.rates;
    out.push_str(&format!(
        "battery_drain_min={:.1}\r\nbattery_drain_steps={}\r\nbattery_charge_min={:.1}\r\nbattery_charge_steps={}\r\n",
        r.drain, r.drain_n, r.charge, r.charge_n
    ));
    for g in &s.games {
        out.push_str(&format!("game={g}\r\n"));
    }
    let _ = std::fs::create_dir_all(dir());
    let _ = std::fs::write(dir().join("settings.ini"), out);
}

/// Loads settings. Returns true on first run.
pub fn load() -> bool {
    let mut s = SETTINGS.lock().unwrap();
    let Ok(text) = std::fs::read_to_string(dir().join("settings.ini")) else {
        // First run: take the game list from PadMute (the old version) if it exists.
        let old = dir().parent().map(|p| p.join("PadMute").join("games.txt"));
        s.games = old
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| t.lines().map(|l| l.trim().to_ascii_lowercase()).filter(|l| !l.is_empty()).collect())
            .unwrap_or_else(|| vec!["remoteplay.exe".to_string()]);
        save(&s);
        return true;
    };
    s.games.clear();
    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "hold_ms" => s.hold_ms = v.parse().unwrap_or(500).clamp(100, 3000),
            "while_held" => s.while_held = v == "1",
            // "low_battery_alert" is the older name of the same switch
            "controller_alerts" | "low_battery_alert" => s.controller_alerts = v == "1",
            "dark_mode" => s.dark_mode = v == "1",
            "popup" => s.popup = v == "1",
            "sounds" => s.sounds = v == "1",
            "volume" => s.volume = v.parse().unwrap_or(30).min(100),
            "game" if !v.is_empty() => s.games.push(v.to_ascii_lowercase()),
            "battery_drain_min" => s.rates.drain = v.parse().unwrap_or(estimate::DEFAULT_DRAIN_MIN).clamp(5.0, 120.0),
            "battery_drain_steps" => s.rates.drain_n = v.parse().unwrap_or(0),
            "battery_charge_min" => s.rates.charge = v.parse().unwrap_or(estimate::DEFAULT_CHARGE_MIN).clamp(3.0, 60.0),
            "battery_charge_steps" => s.rates.charge_n = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    false
}

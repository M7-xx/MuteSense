//! DualSense reading + deciding which game to mute.

use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use hidapi::{BusType, HidApi};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::{audio, settings, Notice, CONN, WM_STATUS};

const SONY: u16 = 0x054C;
const DUALSENSE: u16 = 0x0CE6;
const DUALSENSE_EDGE: u16 = 0x0DF2;

/// The ticked game that was most recently in front.
pub static LAST_GAME: Mutex<Option<String>> = Mutex::new(None);

/// Mute button state from an input report, or None if it's not a full report.
fn mute_pressed(buf: &[u8], n: usize) -> Option<bool> {
    match buf[0] {
        0x01 if n >= 64 => Some(buf[10] & 0x04 != 0), // USB
        0x31 if n >= 12 => Some(buf[11] & 0x04 != 0), // Bluetooth (full report)
        _ => None,
    }
}

fn set_conn(v: u8) {
    if CONN.swap(v, Ordering::Relaxed) != v {
        crate::post(WM_STATUS, 0);
    }
}

pub fn run() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut api = loop {
        match HidApi::new() {
            Ok(a) => break a,
            Err(_) => thread::sleep(Duration::from_secs(5)),
        }
    };
    loop {
        let _ = api.refresh_devices();
        let found = api
            .device_list()
            .find(|d| d.vendor_id() == SONY && matches!(d.product_id(), DUALSENSE | DUALSENSE_EDGE))
            .map(|d| (d.bus_type(), d.open_device(&api)));
        let Some((bus, Ok(dev))) = found else {
            set_conn(0);
            thread::sleep(Duration::from_secs(2));
            continue;
        };
        set_conn(if matches!(bus, BusType::Bluetooth) { 2 } else { 1 });

        // Reading feature report 0x05 makes a Bluetooth DualSense switch to
        // full reports (0x31), which include the mute button. Harmless on USB.
        let mut feat = [0u8; 64];
        feat[0] = 0x05;
        let _ = dev.get_feature_report(&mut feat);

        let mut buf = [0u8; 128];
        let mut down_since: Option<Instant> = None;
        let mut fired = false;
        let mut held_target: Option<String> = None;

        loop {
            let n = match dev.read_timeout(&mut buf, 250) {
                Ok(n) => n,
                Err(_) => break, // unplugged / Bluetooth dropped
            };
            if n == 0 {
                continue;
            }
            let Some(pressed) = mute_pressed(&buf, n) else { continue };

            match (pressed, down_since) {
                (true, None) => {
                    down_since = Some(Instant::now());
                    fired = false;
                }
                (true, Some(t)) if !fired => {
                    let s = settings::get();
                    if t.elapsed() < Duration::from_millis(s.hold_ms as u64) {
                        continue;
                    }
                    fired = true;
                    match pick_target(&s.games) {
                        Some(exe) => {
                            let force = if s.while_held { Some(true) } else { None };
                            let result = audio::apply(&exe, force);
                            if s.while_held && result.is_some() {
                                held_target = Some(exe.clone());
                            }
                            announce(&exe, result);
                        }
                        None => announce("", None),
                    }
                }
                (false, Some(_)) => {
                    down_since = None;
                    if let Some(exe) = held_target.take() {
                        let result = audio::apply(&exe, Some(false));
                        announce(&exe, result);
                    }
                }
                _ => {}
            }
        }
        set_conn(0);
        thread::sleep(Duration::from_millis(500));
    }
}

fn announce(exe: &str, result: Option<bool>) {
    let name = if exe.is_empty() { String::new() } else { audio::display_name(exe) };
    crate::notify(Notice { muted: result, name, monitor: monitor_for(exe) });
}

/// Which game to mute right now (exe name), or None.
fn pick_target(games: &[String]) -> Option<String> {
    // 1. the window in front, if it's one of your games
    let fg = unsafe { window_exe(GetForegroundWindow()) };
    if let Some(exe) = fg {
        if games.contains(&exe) {
            return Some(exe);
        }
    }
    let running = audio::audio_apps();
    // 2. the game you used most recently, if it still has audio
    if let Some(last) = LAST_GAME.lock().unwrap().clone() {
        if running.contains(&last) {
            return Some(last);
        }
    }
    // 3. any ticked game that's running
    games.iter().find(|g| running.contains(g)).cloned()
}

pub fn window_exe(hwnd: HWND) -> Option<String> {
    unsafe {
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        audio::exe_info(pid).map(|(exe, _)| exe)
    }
}

// ---- which monitor the game is on (so the popup shows on that screen)

struct Search {
    exe: String,
    found: isize,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lp: LPARAM) -> BOOL {
    let s = &mut *(lp.0 as *mut Search);
    if IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() {
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        if r.right - r.left > 200 && r.bottom - r.top > 150 && window_exe(hwnd).as_deref() == Some(s.exe.as_str()) {
            s.found = hwnd.0 as isize;
            return BOOL(0); // stop
        }
    }
    BOOL(1)
}

fn monitor_for(exe: &str) -> isize {
    unsafe {
        let mut hwnd = GetForegroundWindow();
        if !exe.is_empty() {
            let mut s = Search { exe: exe.to_string(), found: 0 };
            let _ = EnumWindows(Some(enum_cb), LPARAM(&mut s as *mut _ as isize));
            if s.found != 0 {
                hwnd = HWND(s.found as *mut _);
            }
        }
        MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize
    }
}

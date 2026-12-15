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

use crate::{audio, settings, Battery, Notice, NoticeKind, BATTERY, CONN, WM_STATUS};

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

/// Battery percentage and charging flag from DualSense `status[0]` byte
/// (USB report 0x01 byte 53, Bluetooth full report 0x31 byte 54).
fn parse_battery(buf: &[u8], n: usize) -> Option<(u8, bool)> {
    let status = match buf[0] {
        0x01 if n >= 54 => buf[53],
        0x31 if n >= 55 => buf[54],
        _ => return None,
    };
    let level = status & 0x0F;
    let state = status >> 4;
    match state {
        0x0 => Some(((level * 10 + 5).min(100), false)), // discharging
        0x1 => Some(((level * 10 + 5).min(100), true)),  // charging
        0x2 => Some((100, false)),                       // full
        _ => None,
    }
}

fn set_conn(v: u8) {
    let mut changed = CONN.swap(v, Ordering::Relaxed) != v;
    if v == 0 && BATTERY.swap(u16::MAX, Ordering::Relaxed) != u16::MAX {
        changed = true;
    }
    if changed {
        crate::post(WM_STATUS, 0);
    }
}

/// Redraw throttle for battery changes: the level can flicker between two steps,
/// so percentage-only changes redraw at most every 2 s. A change that arrives inside
/// that window is kept `pending` and delivered once the window is over, never dropped.
struct BatteryPosts {
    last: Instant,
    pending: bool,
}

fn set_battery(b: Option<(u8, bool)>, posts: &mut BatteryPosts) {
    let encoded = match b {
        Some((pct, charging)) => pct as u16 | if charging { 0x0100 } else { 0 },
        None => return,
    };
    let prev = BATTERY.swap(encoded, Ordering::Relaxed);
    if prev != encoded {
        // first reading and plug/unplug show at once; percentage changes wait their turn
        let urgent = prev == u16::MAX || (prev & 0x0100) != (encoded & 0x0100);
        posts.pending = true;
        if urgent {
            posts.last = Instant::now() - Duration::from_secs(10);
        }
    }
    if posts.pending && posts.last.elapsed() >= Duration::from_secs(2) {
        posts.pending = false;
        posts.last = Instant::now();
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
    // Kept across reconnects, so a flaky connection can't repeat the low-battery alert.
    let mut low_alerted = false;
    // A disconnect alert waits a moment: unplugging the cable often hands the
    // controller straight over to Bluetooth, and that isn't a disconnect.
    let mut pending: Option<(NoticeKind, Option<Battery>, Instant)> = None;

    loop {
        let _ = api.refresh_devices();
        let found = api
            .device_list()
            .find(|d| d.vendor_id() == SONY && matches!(d.product_id(), DUALSENSE | DUALSENSE_EDGE))
            .map(|d| (d.bus_type(), d.open_device(&api)));
        let Some((bus, Ok(dev))) = found else {
            set_conn(0);
            if let Some((kind, battery, at)) = pending {
                if at.elapsed() >= RECONNECT_GRACE {
                    pending = None;
                    if settings::get().controller_alerts {
                        announce_battery(kind, battery);
                    }
                }
            }
            thread::sleep(Duration::from_millis(if pending.is_some() { 500 } else { 2000 }));
            continue;
        };
        pending = None; // back within the grace period: nothing to report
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
        let mut bat_posts = BatteryPosts { last: Instant::now() - Duration::from_secs(10), pending: false };
        let mut last_bat: Option<(u8, bool)> = None;
        let connected_at = Instant::now();

        loop {
            let n = match dev.read_timeout(&mut buf, 250) {
                Ok(n) => n,
                Err(_) => break, // unplugged / Bluetooth dropped
            };
            if n == 0 {
                continue;
            }
            if let Some(bat) = parse_battery(&buf, n) {
                last_bat = Some(bat);
                set_battery(Some(bat), &mut bat_posts);
                if should_notify_low_battery(bat, connected_at.elapsed() >= Duration::from_secs(1), &mut low_alerted) {
                    if settings::get().controller_alerts {
                        announce_battery(NoticeKind::BatteryLow(bat.0), Some(Battery { pct: bat.0, charging: false }));
                    }
                }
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
        // The controller went away: decide which alert it gets (sent after the grace period).
        if connected_at.elapsed() >= Duration::from_secs(2) {
            let kind = disconnect_kind(bus, last_bat);
            let battery = match kind {
                NoticeKind::BatteryOut => Some(Battery { pct: 0, charging: false }),
                _ => last_bat.map(|(pct, charging)| Battery { pct, charging }),
            };
            pending = Some((kind, battery, Instant::now()));
        }
        set_conn(0);
        thread::sleep(Duration::from_millis(500));
    }
}

/// Warn once when the battery reaches its last two steps (the controller reports 10 % steps:
/// 5, 15, 25 …), and again only after it has charged back to 25 % or more.
const LOW_AT: u8 = 15;
const REARM_AT: u8 = 25;

fn should_notify_low_battery((pct, charging): (u8, bool), steady: bool, alerted: &mut bool) -> bool {
    if charging || pct >= REARM_AT {
        *alerted = false;
        return false;
    }
    if steady && pct <= LOW_AT && !*alerted {
        *alerted = true;
        return true;
    }
    false
}

/// How long a disconnect waits before it's announced (see `pending` in `run`).
const RECONNECT_GRACE: Duration = Duration::from_secs(3);

/// Which alert a disconnect gets. On its very last step (5 %, not charging) a Bluetooth
/// controller that drops has almost surely run out; anything else was unplugged or switched off.
fn disconnect_kind(bus: BusType, last_bat: Option<(u8, bool)>) -> NoticeKind {
    let usb = !matches!(bus, BusType::Bluetooth);
    match last_bat {
        Some((pct, false)) if !usb && pct <= 5 => NoticeKind::BatteryOut,
        _ => NoticeKind::Disconnected { usb },
    }
}

fn announce(exe: &str, result: Option<bool>) {
    let name = if exe.is_empty() { String::new() } else { audio::display_name(exe) };
    crate::notify(Notice { kind: NoticeKind::Mute(result), name, monitor: monitor_for(exe), battery: crate::battery() });
}

fn announce_battery(kind: NoticeKind, battery: Option<Battery>) {
    let target = LAST_GAME.lock().unwrap().clone().unwrap_or_default();
    crate::notify(Notice { kind, name: String::new(), monitor: monitor_for(&target), battery });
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

#[cfg(test)]
mod tests {
    use super::{disconnect_kind, parse_battery, should_notify_low_battery};
    use crate::NoticeKind;
    use hidapi::BusType;

    #[test]
    fn usb_battery_levels_and_states() {
        let mut buf = [0u8; 64];
        buf[0] = 0x01;
        buf[53] = 0x00; // discharging, level 0 -> 5%
        assert_eq!(parse_battery(&buf, 64), Some((5, false)));

        buf[53] = 0x08; // discharging, level 8 -> 85%
        assert_eq!(parse_battery(&buf, 64), Some((85, false)));

        buf[53] = 0x15; // charging, level 5 -> 55%
        assert_eq!(parse_battery(&buf, 64), Some((55, true)));

        buf[53] = 0x20; // full -> 100%, not actively charging
        assert_eq!(parse_battery(&buf, 64), Some((100, false)));

        buf[53] = 0xFA; // charging fault -> None
        assert_eq!(parse_battery(&buf, 64), None);

        assert_eq!(parse_battery(&buf, 53), None); // too short
    }

    #[test]
    fn bluetooth_battery_levels_and_states() {
        let mut buf = [0u8; 78];
        buf[0] = 0x31;
        buf[54] = 0x0A; // discharging, level 10 -> clamped to 100%
        assert_eq!(parse_battery(&buf, 78), Some((100, false)));

        buf[54] = 0x12; // charging, level 2 -> 25%
        assert_eq!(parse_battery(&buf, 78), Some((25, true)));

        assert_eq!(parse_battery(&buf, 54), None); // too short
    }

    #[test]
    fn alert_rules() {
        let mut alerted = false;
        // Healthy or charging does not fire
        assert!(!should_notify_low_battery((25, false), true, &mut alerted));
        assert!(!should_notify_low_battery((15, true), true, &mut alerted));
        // Not before the connection has settled
        assert!(!should_notify_low_battery((15, false), false, &mut alerted));
        // The 15 % step fires once, and the 5 % step after it doesn't fire again
        assert!(should_notify_low_battery((15, false), true, &mut alerted));
        assert!(!should_notify_low_battery((15, false), true, &mut alerted));
        assert!(!should_notify_low_battery((5, false), true, &mut alerted));
        // Re-arms only after charging back to 25 % (or plugging in)
        assert!(!should_notify_low_battery((25, false), true, &mut alerted));
        assert!(should_notify_low_battery((15, false), true, &mut alerted));
        assert!(!should_notify_low_battery((5, true), true, &mut alerted));
        assert!(should_notify_low_battery((5, false), true, &mut alerted));

        // Disconnects: battery out only for Bluetooth on its last step while discharging
        assert!(matches!(disconnect_kind(BusType::Bluetooth, Some((5, false))), NoticeKind::BatteryOut));
        assert!(matches!(disconnect_kind(BusType::Bluetooth, Some((15, false))), NoticeKind::Disconnected { usb: false }));
        assert!(matches!(disconnect_kind(BusType::Bluetooth, Some((5, true))), NoticeKind::Disconnected { usb: false }));
        assert!(matches!(disconnect_kind(BusType::Bluetooth, None), NoticeKind::Disconnected { usb: false }));
        assert!(matches!(disconnect_kind(BusType::Usb, Some((5, false))), NoticeKind::Disconnected { usb: true }));
    }
}

//! DualSense reading + deciding which game to mute.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use hidapi::{BusType, HidApi, HidDevice};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::estimate::{Power, Tracker};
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

/// Battery level (0–10) and state from the DualSense `status[0]` byte
/// (USB report 0x01 byte 53, Bluetooth full report 0x31 byte 54).
fn power_status(buf: &[u8], n: usize) -> Option<(u8, Power)> {
    let status = match buf[0] {
        0x01 if n >= 54 => buf[53],
        0x31 if n >= 55 => buf[54],
        _ => return None,
    };
    let power = match status >> 4 {
        0x0 => Power::Draining,
        0x1 => Power::Charging,
        0x2 => Power::Full,
        _ => return None,
    };
    Some(((status & 0x0F).min(10), power))
}

/// Battery percentage and charging flag.
fn parse_battery(buf: &[u8], n: usize) -> Option<(u8, bool)> {
    let (level, power) = power_status(buf, n)?;
    Some(match power {
        Power::Draining => ((level * 10 + 5).min(100), false),
        Power::Charging => ((level * 10 + 5).min(100), true),
        Power::Full => (100, false),
    })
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
    let mut link = Link { pending: None, announce_connect: false };

    loop {
        let _ = api.refresh_devices();
        let found = api
            .device_list()
            .find(|d| d.vendor_id() == SONY && matches!(d.product_id(), DUALSENSE | DUALSENSE_EDGE))
            .map(|d| (d.bus_type(), d.open_device(&api)));
        let Some((bus, Ok(dev))) = found else {
            set_conn(0);
            // not there: the next time it shows up gets a "connected" popup
            if link.pending.is_none() {
                link.announce_connect = true;
            }
            link.tick();
            thread::sleep(Duration::from_millis(if link.pending.is_some() { 250 } else { 1000 }));
            continue;
        };
        let usb = !matches!(bus, BusType::Bluetooth);
        full_reports(&dev);

        let mut buf = [0u8; 128];
        let mut down_since: Option<Instant> = None;
        let mut fired = false;
        let mut held_target: Option<String> = None;
        let mut bat_posts = BatteryPosts { last: Instant::now() - Duration::from_secs(10), pending: false };
        let mut last_bat: Option<(u8, bool)> = None;
        let mut light = Light { bt: !usb, seq: 0, lit: false };
        // `alive`: reports are coming in. They stop the moment the controller is switched off
        // or unplugged, while Windows can take several seconds to drop the device.
        let mut alive = false;
        let mut was_alive = false;
        let mut last_report = Instant::now();
        let mut alive_at = Instant::now();
        // the "connected" popup waits a moment for the first battery reading
        let mut connect_due: Option<Instant> = None;
        // After the button is let go, the light is put back to the real mute state: the controller
        // (and sometimes Steam) toggles it on every press as its own mic mute. Checked twice,
        // shortly after and a bit later, in case Steam's change arrives late.
        let mut light_check: Option<(Instant, u8)> = None;
        // times each 10% battery step, for the estimate a tap of mute shows
        let mut tracker = Tracker::default();

        loop {
            let n = match dev.read_timeout(&mut buf, 250) {
                Ok(n) => n,
                Err(_) => break, // the device is gone
            };
            if QUITTING.load(Ordering::Relaxed) && light.lit {
                light.set(&dev, false);
            }
            if let Some((at, step)) = light_check {
                if alive && at.elapsed() >= Duration::from_millis(if step == 0 { 150 } else { 600 }) {
                    light_check = if step == 0 { Some((at, 1)) } else { None };
                    light.set(&dev, audio::any_muted(&settings::get().games));
                }
            }
            if n == 0 {
                if alive && last_report.elapsed() >= SILENT {
                    alive = false;
                    connect_due = None;
                    light.lit = false;
                    LIT.store(false, Ordering::Relaxed);
                    set_conn(0);
                    link.disconnected(bus, last_bat, alive_at.elapsed());
                }
                if !alive {
                    link.tick();
                }
                continue;
            }
            last_report = Instant::now();
            if !alive {
                alive = true;
                alive_at = Instant::now();
                connect_due = Some(alive_at);
                last_bat = None;
                tracker = Tracker::default();
                down_since = None;
                set_conn(if usb { 1 } else { 2 });
                if was_alive {
                    full_reports(&dev); // a controller back on the same handle starts in short reports
                }
                was_alive = true;
                light.sync(&dev);
            }
            if let Some((level, power)) = power_status(&buf, n) {
                if let Some((power, step)) = tracker.observe(level, power, Instant::now()) {
                    settings::update(|s| {
                        s.rates.learn(power, step);
                    });
                }
            }
            if let Some(bat) = parse_battery(&buf, n) {
                last_bat = Some(bat);
                set_battery(Some(bat), &mut bat_posts);
                if should_notify_low_battery(bat, alive_at.elapsed() >= Duration::from_secs(1), &mut low_alerted) {
                    if settings::get().controller_alerts {
                        announce_battery(NoticeKind::BatteryLow(bat.0), Some(Battery { pct: bat.0, charging: false }));
                    }
                }
            }
            if let Some(t) = connect_due {
                if last_bat.is_some() || t.elapsed() >= Duration::from_millis(500) {
                    connect_due = None;
                    link.connected(usb);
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
                            light.sync(&dev);
                        }
                        None => announce("", None),
                    }
                }
                (false, Some(t)) => {
                    down_since = None;
                    light_check = Some((Instant::now(), 0));
                    // a short tap (not a hold): show the battery and how long it will last
                    if !fired && t.elapsed() >= Duration::from_millis(30) {
                        if let Some(e) = last_bat.and_then(|(pct, _)| tracker.estimate(pct, &settings::get().rates, Instant::now())) {
                            announce_battery(NoticeKind::BatteryInfo(e), None);
                        }
                    }
                    if let Some(exe) = held_target.take() {
                        let result = audio::apply(&exe, Some(false));
                        announce(&exe, result);
                        light.sync(&dev);
                    }
                }
                _ => {}
            }
        }
        // read error: Windows dropped the device
        LIT.store(false, Ordering::Relaxed);
        if alive {
            set_conn(0);
            link.disconnected(bus, last_bat, alive_at.elapsed());
        }
        thread::sleep(Duration::from_millis(250));
    }
}

/// Reading feature report 0x05 makes a Bluetooth DualSense switch to
/// full reports (0x31), which include the mute button. Harmless on USB.
fn full_reports(dev: &HidDevice) {
    let mut feat = [0u8; 64];
    feat[0] = 0x05;
    let _ = dev.get_feature_report(&mut feat);
}

// ---- connect / disconnect popups

/// A controller that sends nothing for this long is gone (it normally sends hundreds of reports a second).
const SILENT: Duration = Duration::from_millis(700);
/// How long a disconnect waits before it's announced: unplugging the cable often hands
/// the controller straight over to Bluetooth, and that isn't a disconnect.
const RECONNECT_GRACE: Duration = Duration::from_millis(1000);

struct Link {
    /// a disconnect waiting out its grace period
    pending: Option<(NoticeKind, Option<Battery>, Instant)>,
    /// the next connection gets a "connected" popup (not when MuteSense starts with it already on)
    announce_connect: bool,
}

impl Link {
    fn disconnected(&mut self, bus: BusType, last_bat: Option<(u8, bool)>, was_up: Duration) {
        if was_up < Duration::from_secs(2) {
            // a connection that flickered: no popup, but the next one is announced
            self.announce_connect = true;
            return;
        }
        let kind = disconnect_kind(bus, last_bat);
        let battery = match kind {
            NoticeKind::BatteryOut => Some(Battery { pct: 0, charging: false }),
            _ => last_bat.map(|(pct, charging)| Battery { pct, charging }),
        };
        self.pending = Some((kind, battery, Instant::now()));
    }

    /// Announces a disconnect once its grace period is over.
    fn tick(&mut self) {
        if !self.pending.as_ref().is_some_and(|p| p.2.elapsed() >= RECONNECT_GRACE) {
            return;
        }
        let Some((kind, battery, _)) = self.pending.take() else { return };
        self.announce_connect = true;
        if settings::get().controller_alerts {
            announce_battery(kind, battery);
        }
    }

    fn connected(&mut self, usb: bool) {
        // back within the grace period (like a cable handing over to Bluetooth): nothing to say
        let quiet = self.pending.take().is_some();
        if !quiet && self.announce_connect && settings::get().controller_alerts {
            announce_battery(NoticeKind::Connected { usb }, crate::battery());
        }
        self.announce_connect = false;
    }
}

// ---- the light on the mute button: on while a game is muted, like on a PS5

/// The app is closing: turn the light off first.
static QUITTING: AtomicBool = AtomicBool::new(false);
/// The light is on right now.
static LIT: AtomicBool = AtomicBool::new(false);

struct Light {
    bt: bool,
    /// Bluetooth reports carry a 4-bit sequence number
    seq: u8,
    lit: bool,
}

impl Light {
    /// Lights up when a ticked game is muted, and goes off when none is.
    fn sync(&mut self, dev: &HidDevice) {
        let on = audio::any_muted(&settings::get().games);
        if on != self.lit {
            self.set(dev, on);
        }
    }

    fn set(&mut self, dev: &HidDevice, on: bool) {
        let sent = if self.bt {
            let r = bt_light_report(on, self.seq);
            self.seq = (self.seq + 1) & 0x0F;
            dev.write(&r)
        } else {
            dev.write(&usb_light_report(on))
        };
        if sent.is_ok() {
            self.lit = on;
            LIT.store(on, Ordering::Relaxed);
        }
    }
}

/// Output report that changes only the mute light: the flag byte enables just that
/// one field, so rumble, the light bar and player lights are left alone.
fn usb_light_report(on: bool) -> [u8; 48] {
    let mut r = [0u8; 48];
    r[0] = 0x02;
    r[2] = 0x01; // valid flag 1: mute light
    r[9] = on as u8;
    r
}

fn bt_light_report(on: bool, seq: u8) -> [u8; 78] {
    let mut r = [0u8; 78];
    r[0] = 0x31;
    r[1] = seq << 4;
    r[2] = 0x10;
    r[4] = 0x01; // valid flag 1: mute light
    r[11] = on as u8;
    let crc = crc32(&r[..74]);
    r[74..].copy_from_slice(&crc.to_le_bytes());
    r
}

/// CRC-32 of 0xA2 (the Bluetooth output header) followed by `data`.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in std::iter::once(&0xA2).chain(data) {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// Called on quit: if the light is on, wait (briefly) for the controller thread to turn it off.
pub fn light_off_before_quit() {
    if !LIT.load(Ordering::Relaxed) {
        return;
    }
    QUITTING.store(true, Ordering::Relaxed);
    let start = Instant::now();
    while LIT.load(Ordering::Relaxed) && start.elapsed() < Duration::from_millis(500) {
        thread::sleep(Duration::from_millis(20));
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
    use super::{bt_light_report, crc32, disconnect_kind, parse_battery, should_notify_low_battery, usb_light_report};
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

    #[test]
    fn mute_light_reports() {
        // CRC-32 check value ("123456789" without the 0xA2 header is 0xCBF43926)
        let mut c = !0u32;
        for &b in b"123456789" {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            }
        }
        assert_eq!(!c, 0xCBF4_3926);

        let u = usb_light_report(true);
        assert_eq!((u[0], u[1], u[2], u[9]), (0x02, 0, 0x01, 1));
        assert_eq!(usb_light_report(false)[9], 0);

        let b = bt_light_report(true, 3);
        assert_eq!((b[0], b[1], b[2], b[3], b[4], b[11]), (0x31, 0x30, 0x10, 0, 0x01, 1));
        assert_eq!(u32::from_le_bytes([b[74], b[75], b[76], b[77]]), crc32(&b[..74]));
    }
}

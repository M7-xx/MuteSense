//! The small popup in the top-right corner of the game's screen:
//! "Muted · EA SPORTS FC 27". Never takes focus, clicks pass through, fades in and out.

use std::cell::RefCell;
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{rgb, Align, Surface, R};
use crate::view::{battery_badge, battery_color, battery_icon, speaker};
use crate::{hwnd_of, Battery, Notice, NoticeKind};

const TIMER: usize = 7;
const FADE_IN: f32 = 160.0;
const HOLD: f32 = 1500.0;
const FADE_OUT: f32 = 380.0;
const W: f32 = 332.0;
const H: f32 = 64.0;

#[derive(Default)]
struct State {
    hwnd: isize,
    surface: Surface,
    title: String,
    sub: String,
    kind: Option<NoticeKind>,
    battery: Option<Battery>,
    start: Option<Instant>,
}

thread_local! {
    static P: RefCell<State> = RefCell::new(State::default());
}

pub fn create(hinst: HINSTANCE) {
    unsafe {
        let class = w!("MuteSensePopup");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
        let Ok(hwnd) = CreateWindowExW(ex, class, w!("MuteSense"), WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst), None) else {
            return;
        };
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, 4);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        P.with(|p| p.borrow_mut().hwnd = hwnd.0 as isize);
    }
}

pub fn show(n: Notice) {
    let (title, sub) = match n.kind {
        NoticeKind::Mute(Some(true)) => ("Muted".to_string(), n.name),
        NoticeKind::Mute(Some(false)) => ("Sound on".to_string(), n.name),
        NoticeKind::Mute(None) if n.name.is_empty() => ("No game found".to_string(), "Turn on your game in MuteSense".to_string()),
        NoticeKind::Mute(None) => ("Nothing to mute".to_string(), format!("{} isn't playing sound", n.name)),
        NoticeKind::BatteryLow(_) => ("Controller battery low".to_string(), "Plug it in soon".to_string()),
        NoticeKind::BatteryOut => ("Controller battery ran out".to_string(), "Plug it in to charge".to_string()),
        NoticeKind::Disconnected { usb: true } => ("Controller disconnected".to_string(), "The USB cable was unplugged".to_string()),
        NoticeKind::Disconnected { usb: false } => ("Controller disconnected".to_string(), "Bluetooth: switched off or out of range".to_string()),
        NoticeKind::Connected { usb: true } => ("Controller connected".to_string(), "With the USB cable".to_string()),
        NoticeKind::Connected { usb: false } => ("Controller connected".to_string(), "Over Bluetooth".to_string()),
        NoticeKind::BatteryInfo(e) => crate::estimate::describe(&e),
    };
    // the battery popup shows the battery in its icon, so no second one on the right
    let battery = if matches!(n.kind, NoticeKind::BatteryInfo(_)) { None } else { n.battery };
    unsafe {
        let hmon = HMONITOR(n.monitor as *mut _);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hmon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let s = dx as f32 / 96.0;
        let (w, h, m) = ((W * s) as i32, (H * s) as i32, (20.0 * s) as i32);
        let x = mi.rcWork.right - w - m;
        let y = mi.rcWork.top + m;

        let hwnd = P.with(|p| {
            let mut p = p.borrow_mut();
            p.title = title;
            p.sub = sub;
            p.kind = Some(n.kind);
            p.battery = battery;
            p.start = Some(Instant::now());
            hwnd_of(p.hwnd)
        });
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let _ = InvalidateRect(Some(hwnd), None, false);
        SetTimer(Some(hwnd), TIMER, 15, None);
    }
}

fn paint(hwnd: HWND) {
    P.with(|p| {
        let mut p = p.borrow_mut();
        let State { surface, title, sub, kind, battery, .. } = &mut *p;
        surface.draw(hwnd, true, |c, w, h| {
            c.clear(rgb(0x262421));
            let (accent, state) = match *kind {
                Some(NoticeKind::Mute(Some(true))) => (rgb(0xE8735E), Some(true)),
                Some(NoticeKind::Mute(Some(false))) => (rgb(0x6CC08E), Some(false)),
                Some(NoticeKind::BatteryLow(_)) | Some(NoticeKind::BatteryOut) => (rgb(0xE8735E), None),
                Some(NoticeKind::Disconnected { .. }) => (rgb(0xA8A29A), None),
                Some(NoticeKind::Connected { .. }) => (rgb(0x6CC08E), None),
                Some(NoticeKind::BatteryInfo(e)) => (battery_color(e.pct, true), None),
                _ => (rgb(0xE3B55B), None),
            };
            // soft tinted circle with the speaker
            let cy = h / 2.0;
            c.circle(34.0, cy, 18.0, accent.alpha(0.16));
            if state.is_some() {
                speaker(c, 36.0, cy, 22.0, rgb(0xF4F2EF), state, accent);
            } else if let Some(NoticeKind::BatteryInfo(e)) = *kind {
                battery_icon(c, 24.0, cy - 5.5, 18.0, 11.0, e.pct, true);
            } else if matches!(kind, Some(NoticeKind::Connected { .. })) {
                c.text("\u{2713}", R::new(16.0, cy - 12.0, 36.0, 24.0), 17.0, 700, accent, Align::Center);
            } else {
                c.text("!", R::new(16.0, cy - 12.0, 36.0, 24.0), 17.0, 700, accent, Align::Center);
            }
            let right_pad = match *battery {
                Some(b) => battery_badge(c, w - 14.0, cy, b, false, true) + 24.0,
                None => 14.0,
            };
            c.text(title, R::new(66.0, cy - 20.0, w - 66.0 - right_pad, 20.0), 14.0, 600, rgb(0xF4F2EF), Align::Left);
            c.text(sub, R::new(66.0, cy, w - 66.0 - right_pad, 20.0), 12.5, 400, rgb(0xA8A29A), Align::Left);
        });
    });
    unsafe {
        let _ = ValidateRect(Some(hwnd), None);
    }
}

/// Smooth ease for the fades.
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_TIMER => {
            let elapsed = P.with(|p| p.borrow().start.map(|s| s.elapsed().as_secs_f32() * 1000.0));
            let Some(ms) = elapsed else { return LRESULT(0) };
            let a = if ms < FADE_IN {
                ease(ms / FADE_IN)
            } else if ms < FADE_IN + HOLD {
                1.0
            } else if ms < FADE_IN + HOLD + FADE_OUT {
                1.0 - ease((ms - FADE_IN - HOLD) / FADE_OUT)
            } else {
                let _ = KillTimer(Some(hwnd), TIMER);
                let _ = ShowWindow(hwnd, SW_HIDE);
                P.with(|p| p.borrow_mut().start = None);
                return LRESULT(0);
            };
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (a * 248.0) as u8, LWA_ALPHA);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

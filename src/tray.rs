//! Tray icon + the tray panel (a small card above the taskbar with every setting).
//! Click the icon: panel. Double-click: the app window.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::{ValidateRect, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::Surface;
use crate::view::{self, Interact, PANEL_W};
use crate::{app_icon, hwnd_of, CONN, HINST, WM_TRAY};

static PANEL: AtomicIsize = AtomicIsize::new(0);

#[derive(Default)]
struct Panel {
    surface: Surface,
    ui: Interact,
    hidden_at: Option<Instant>,
}

thread_local! {
    static P: RefCell<Panel> = RefCell::new(Panel::default());
}

// ---------------------------------------------------------------- tray icon

fn icon_data(owner: HWND) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: owner,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: app_icon(unsafe { GetSystemMetrics(SM_CXSMICON) }),
        ..Default::default()
    };
    let tip = match (CONN.load(Ordering::Relaxed), crate::battery()) {
        (0, _) => "MuteSense - waiting for DualSense",
        (_, Some(b)) if b.charging => "MuteSense - DualSense connected (charging)",
        (_, _) => "MuteSense - DualSense connected",
    };
    let cap = nid.szTip.len() - 1;
    for (d, s) in nid.szTip.iter_mut().zip(tip.encode_utf16().take(cap)) {
        *d = s;
    }
    nid
}

pub fn add_icon(owner: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &icon_data(owner));
    }
}

pub fn update_icon(owner: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &icon_data(owner));
    }
    redraw();
}

pub fn remove_icon(owner: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(owner));
    }
}

/// Mouse events on the tray icon.
pub fn on_icon_event(owner: HWND, event: u32) {
    match event {
        WM_LBUTTONUP | WM_RBUTTONUP => {
            // A click on the icon while the panel is open first closes it (focus
            // leaves the panel); don't reopen it straight away.
            let just_hidden = P.with(|p| p.borrow().hidden_at.map(|t| t.elapsed().as_millis() < 250).unwrap_or(false));
            if !just_hidden {
                show_panel(owner);
            }
        }
        WM_LBUTTONDBLCLK => {
            hide_panel();
            crate::app::open();
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- panel

pub fn redraw() {
    let h = PANEL.load(Ordering::Relaxed);
    if h != 0 {
        view::redraw(hwnd_of(h));
    }
}

pub fn create_panel() {
    unsafe {
        let hinst = HINSTANCE(HINST.load(Ordering::Relaxed) as *mut _);
        let class = w!("MuteSensePanel");
        let wc = WNDCLASSW {
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(proc_),
            hInstance: hinst,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST, class, w!("MuteSense"), WS_POPUP,
            0, 0, 10, 10, None, None, Some(hinst), None,
        ) else {
            return;
        };
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, 4);
        PANEL.store(hwnd.0 as isize, Ordering::Relaxed);
    }
}

/// Where the tray icon was clicked, and the window it was clicked in (the taskbar,
/// or the hidden-icons flyout). The panel opens next to that window, never over it.
static ANCHOR: std::sync::Mutex<(POINT, RECT)> = std::sync::Mutex::new((POINT { x: 0, y: 0 }, RECT { left: 0, top: 0, right: 0, bottom: 0 }));

fn place(hwnd: HWND) {
    unsafe {
        let s = crate::gfx::scale(hwnd);
        let w = (PANEL_W * s) as i32;
        let h = (view::panel_height() * s) as i32;
        let (anchor, avoid) = *ANCHOR.lock().unwrap();
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST), &mut mi);
        let (work, full) = (mi.rcWork, mi.rcMonitor);
        let gap = (8.0 * s) as i32;
        let clamp_x = |x: i32| x.clamp(work.left + gap, (work.right - w - gap).max(work.left + gap));

        let top_taskbar = work.top > full.top && avoid.bottom <= work.top + 2;
        let (mut x, mut y) = if top_taskbar {
            (clamp_x(anchor.x - w / 2), avoid.bottom + gap) // taskbar at the top: open below it
        } else {
            (clamp_x(anchor.x - w / 2), avoid.top - h - gap) // open above what was clicked
        };
        if y < work.top + gap || y + h > work.bottom - gap {
            // no room: sit beside it instead (left side first)
            y = (avoid.bottom - h).clamp(work.top + gap, (work.bottom - h - gap).max(work.top + gap));
            x = avoid.left - w - gap;
            if x < work.left + gap {
                x = avoid.right + gap;
            }
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
    }
}

/// Remembers the click point and the window under it, before the panel shows.
fn remember_anchor() {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p); // the cursor is on the tray icon right now
        let mut r = RECT { left: p.x, top: p.y, right: p.x, bottom: p.y };
        let under = WindowFromPoint(p);
        if !under.is_invalid() {
            let root = GetAncestor(under, GA_ROOT);
            if !root.is_invalid() {
                let _ = GetWindowRect(root, &mut r);
            }
        }
        *ANCHOR.lock().unwrap() = (p, r);
    }
}

pub fn show_panel(owner: HWND) {
    let hwnd = hwnd_of(PANEL.load(Ordering::Relaxed));
    if hwnd.is_invalid() {
        return;
    }
    let _ = owner;
    view::refresh_games();
    P.with(|p| p.borrow_mut().ui.list_scroll = 0.0);
    remember_anchor();
    place(hwnd);
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd); // so clicking elsewhere closes it
    }
    redraw();
}

pub fn hide_panel() {
    let hwnd = hwnd_of(PANEL.load(Ordering::Relaxed));
    unsafe {
        if !hwnd.is_invalid() && IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

fn paint(hwnd: HWND) {
    P.with(|p| {
        let mut p = p.borrow_mut();
        let Panel { surface, ui, .. } = &mut *p;
        surface.draw(hwnd, false, |c, w, _h| {
            c.clear(view::bg_color());
            ui.hits.clear();
            view::draw_panel(c, ui, w);
        });
    });
    unsafe {
        let _ = ValidateRect(Some(hwnd), None);
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some((r, fx)) = P.with(|p| p.borrow_mut().ui.handle(hwnd, msg, lp)) {
        let changed = fx.iter().any(|e| matches!(e, view::Effect::Activate(_)));
        view::apply(hwnd, fx);
        // the panel's height depends on the settings (volume row, game count)
        if changed && IsWindowVisible(hwnd).as_bool() {
            place(hwnd);
        }
        return r;
    }
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            P.with(|p| {
                let mut p = p.borrow_mut();
                p.ui.list_scroll = (p.ui.list_scroll - delta / 120.0 * 42.0).clamp(0.0, view::panel_scroll_max());
            });
            view::redraw(hwnd);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                let _ = ShowWindow(hwnd, SW_HIDE);
                P.with(|p| p.borrow_mut().hidden_at = Some(Instant::now()));
            }
            LRESULT(0)
        }
        WM_KEYDOWN if wp.0 == 0x1B => {
            // Esc
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

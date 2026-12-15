//! The MuteSense window. Optional: everything here is also in the tray panel.
//! Closing it keeps MuteSense running in the tray.

use std::cell::RefCell;
use std::sync::atomic::Ordering;

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, UpdateWindow, ValidateRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{scale, Surface};
use crate::view::{self, Interact};
use crate::{hwnd_of, HINST};

const WIDTH: f32 = 420.0;

#[derive(Default)]
struct App {
    surface: Surface,
    ui: Interact,
    content_h: f32,
    /// sized to the content once, on open; after that the size is yours
    fitted: bool,
}

thread_local! {
    static A: RefCell<App> = RefCell::new(App::default());
}

/// The window handle, kept outside the RefCell so it can be read from anywhere.
static HWND_APP: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub fn redraw() {
    let h = HWND_APP.load(Ordering::Relaxed);
    if h != 0 {
        view::redraw(hwnd_of(h));
    }
}

pub fn apply_theme() {
    let h = HWND_APP.load(Ordering::Relaxed);
    if h == 0 {
        return;
    }
    let hwnd = hwnd_of(h);
    let dark = crate::settings::get().dark_mode;
    unsafe {
        let dark_val: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark_val as *const _ as *const _, 4);
        let (cap, txt) = if dark {
            (COLORREF(0x00181A1B), COLORREF(0x00EAEFF2)) // BGR of #1B1A18 and #F2EFEA
        } else {
            (COLORREF(0x00F1F4F6), COLORREF(0x001D2022)) // BGR of #F6F4F1 and #22201D
        };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &cap as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &cap as *const _ as *const _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TEXT_COLOR, &txt as *const _ as *const _, 4);
    }
}

pub fn set_volume_timer(on: bool) {
    let h = HWND_APP.load(Ordering::Relaxed);
    if h == 0 {
        return;
    }
    unsafe {
        if on {
            SetTimer(Some(hwnd_of(h)), view::VOL_TIMER, 250, None);
        } else {
            let _ = KillTimer(Some(hwnd_of(h)), view::VOL_TIMER);
        }
    }
}

pub fn close() {
    let h = HWND_APP.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = DestroyWindow(hwnd_of(h));
        }
    }
}

/// Opens the window, or brings it to the front.
pub fn open() {
    unsafe {
        let existing = HWND_APP.load(Ordering::Relaxed);
        if existing != 0 {
            let h = hwnd_of(existing);
            let _ = ShowWindow(h, SW_RESTORE);
            let _ = SetForegroundWindow(h);
            return;
        }
        view::refresh_games();
        crate::startup::refresh(); // it may have been changed in Windows Settings
        let hinst = HINSTANCE(HINST.load(Ordering::Relaxed) as *mut _);
        let class = w!("MuteSenseWindow");
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(proc_),
                hInstance: hinst,
                lpszClassName: class,
                hIcon: crate::app_icon(32),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            RegisterClassW(&wc);
        });
        let style = WS_OVERLAPPEDWINDOW; // resizable, with minimize and maximize
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(), class, w!("MuteSense"), style,
            CW_USEDEFAULT, CW_USEDEFAULT, 440, 700, None, None, Some(hinst), None,
        ) else {
            return;
        };
        HWND_APP.store(hwnd.0 as isize, Ordering::Relaxed);
        apply_theme();

        fit(hwnd, 760.0); // refined to the real content height after the first paint
        center(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Sizes the window to its content, capped to 88% of the screen height (the rest scrolls).
fn fit(hwnd: HWND, content_h: f32) {
    unsafe {
        let s = scale(hwnd);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
        let max_h = (mi.rcWork.bottom - mi.rcWork.top) as f32 * 0.88;
        let mut r = RECT { left: 0, top: 0, right: (WIDTH * s) as i32, bottom: ((content_h * s).min(max_h)) as i32 };
        let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        let _ = AdjustWindowRectEx(&mut r, style, false, WINDOW_EX_STYLE::default());
        let _ = SetWindowPos(hwnd, None, 0, 0, r.right - r.left, r.bottom - r.top, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn center(hwnd: HWND) {
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
        let mut wr = RECT::default();
        let _ = GetWindowRect(hwnd, &mut wr);
        let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
        let x = mi.rcWork.left + (mi.rcWork.right - mi.rcWork.left - w) / 2;
        let y = mi.rcWork.top + (mi.rcWork.bottom - mi.rcWork.top - h) / 2;
        let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn paint(hwnd: HWND) {
    let mut resize_to = None;
    A.with(|a| {
        let mut a = a.borrow_mut();
        let first = !a.fitted;
        a.fitted = true;
        let App { surface, ui, content_h, .. } = &mut *a;
        surface.draw(hwnd, false, |c, w, h| {
            c.clear(view::bg_color());
            ui.hits.clear();
            // keep scroll in range
            ui.scroll = ui.scroll.clamp(0.0, (*content_h - h).max(0.0));
            c.translate(0.0, -ui.scroll);
            *content_h = view::draw_app(c, ui, w);
            c.translate(0.0, 0.0);
            let max = (*content_h - h).max(0.0);
            if max > 0.0 && !first {
                let bar_h = (h * h / *content_h).max(24.0);
                let bar_y = 4.0 + (h - 8.0 - bar_h) * (ui.scroll / max);
                c.fill(crate::gfx::R::new(w - 6.0, bar_y, 3.0, bar_h), 1.5, view::scrollbar_color());
            }
            if first {
                resize_to = Some(*content_h);
            }
        });
    });
    unsafe {
        let _ = ValidateRect(Some(hwnd), None);
    }
    if let Some(h) = resize_to {
        fit(hwnd, h);
        center(hwnd);
        view::redraw(hwnd);
        unsafe {
            let _ = UpdateWindow(hwnd);
        }
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some((r, fx)) = A.with(|a| a.borrow_mut().ui.handle(hwnd, msg, lp)) {
        view::apply(hwnd, fx);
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
            A.with(|a| a.borrow_mut().ui.scroll -= delta / 120.0 * 48.0);
            view::redraw(hwnd);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            view::redraw(hwnd);
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let s = scale(hwnd);
            let mm = &mut *(lp.0 as *mut MINMAXINFO);
            mm.ptMinTrackSize = POINT { x: (360.0 * s) as i32, y: (360.0 * s) as i32 };
            LRESULT(0)
        }
        WM_TIMER if wp.0 == view::VOL_TIMER => {
            view::on_volume_timer(hwnd);
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            HWND_APP.store(0, Ordering::Relaxed);
            view::hide_volume();
            A.with(|a| *a.borrow_mut() = App::default());
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

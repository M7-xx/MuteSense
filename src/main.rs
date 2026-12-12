//! MuteSense — hold the DualSense mute button to mute the game you're playing.
//!
//! * Reads the DualSense (USB or Bluetooth) in shared mode, so Steam and
//!   PS Remote Play keep working normally.
//! * Only mutes the games you turn on. Picks the game in front, or the one you
//!   used last (so it works with the game behind other windows or on another screen).
//! * Shows a small popup on the game's screen, with an optional soft chime.
//! * Lives in the tray. Click the icon for the panel, double-click for the window.

#![windows_subsystem = "windows"]

mod app;
mod audio;
mod controller;
mod gfx;
mod popup;
mod settings;
mod sound;
mod tray;
mod view;

use std::sync::atomic::{AtomicIsize, AtomicU32, AtomicU8, Ordering};
use std::sync::Mutex;
use std::thread;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_TRAY: u32 = WM_APP + 1;
pub const WM_STATUS: u32 = WM_APP + 2;
pub const WM_POPUP: u32 = WM_APP + 3;
pub const WM_OPEN_UI: u32 = WM_APP + 4;

/// Hidden main window (owns the tray icon, receives messages from other threads).
pub static MAIN: AtomicIsize = AtomicIsize::new(0);
pub static HINST: AtomicIsize = AtomicIsize::new(0);
/// 0 = no controller, 1 = USB, 2 = Bluetooth
pub static CONN: AtomicU8 = AtomicU8::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

pub fn hwnd_of(v: isize) -> HWND {
    HWND(v as *mut _)
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Sends a message to the main window from any thread.
pub fn post(msg: u32, wp: usize) {
    let h = MAIN.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hwnd_of(h)), msg, WPARAM(wp), LPARAM(0));
        }
    }
}

pub fn app_icon(size: i32) -> HICON {
    unsafe {
        let hinst = HINSTANCE(HINST.load(Ordering::Relaxed) as *mut _);
        LoadImageW(Some(hinst), PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR)
            .map(|h| HICON(h.0))
            .unwrap_or_default()
    }
}

// ---------------------------------------------------------------- feedback

pub struct Notice {
    /// Some(true) muted, Some(false) unmuted, None = nothing found
    pub muted: Option<bool>,
    pub name: String,
    pub monitor: isize,
}

static NOTICE: Mutex<Option<Notice>> = Mutex::new(None);

/// Popup and/or chime, depending on settings. Safe to call from any thread.
pub fn notify(n: Notice) {
    let s = settings::get();
    if s.sounds {
        sound::play(n.muted);
    }
    if s.popup {
        *NOTICE.lock().unwrap() = Some(n);
        post(WM_POPUP, 0);
    }
}

/// "Preview" button: shows the popup on the screen of `hwnd` and plays the chime.
pub fn preview(hwnd: HWND) {
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize };
    let s = settings::get();
    if s.sounds {
        sound::play(Some(true));
    }
    // always show the popup here, even if it's turned off, so you can see it
    *NOTICE.lock().unwrap() = Some(Notice { muted: Some(true), name: "Preview".into(), monitor });
    post(WM_POPUP, 0);
}

/// Quit: hide everything right away, then close. (Without the hide, the panel
/// sat frozen on screen while the app shut down.)
pub fn quit() {
    tray::hide_panel();
    app::close();
    post(WM_CLOSE, 0);
}

// ---------------------------------------------------------------- start with Windows

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn autostart_enabled() -> bool {
    unsafe {
        let mut size = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("MuteSense"), RRF_RT_REG_SZ, None, None, Some(&mut size)).is_ok()
    }
}

pub fn set_autostart(on: bool) {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key).is_err() {
            return;
        }
        if on {
            let exe = std::env::current_exe().unwrap_or_default();
            let cmd = wide(&format!("\"{}\" --tray", exe.display()));
            let bytes = std::slice::from_raw_parts(cmd.as_ptr() as *const u8, cmd.len() * 2);
            let _ = RegSetValueExW(key, w!("MuteSense"), None, REG_SZ, Some(bytes));
        } else {
            let _ = RegDeleteValueW(key, w!("MuteSense"));
        }
        let _ = RegCloseKey(key);
    }
}

/// Older builds (PadMute, HushPad) may have left a startup entry behind.
fn remove_old_autostart() {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key).is_ok() {
            let _ = RegDeleteValueW(key, w!("PadMute"));
            let _ = RegDeleteValueW(key, w!("HushPad"));
            let _ = RegCloseKey(key);
        }
    }
}

// ---------------------------------------------------------------- main window (hidden)

/// Remembers which turned-on game was last in front. Event-driven, no polling.
unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    if let Some(exe) = controller::window_exe(hwnd) {
        if settings::is_game(&exe) {
            *controller::LAST_GAME.lock().unwrap() = Some(exe);
        }
    }
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            tray::on_icon_event(hwnd, (lp.0 & 0xFFFF) as u32);
            LRESULT(0)
        }
        WM_STATUS => {
            tray::update_icon(hwnd);
            app::redraw();
            LRESULT(0)
        }
        WM_POPUP => {
            if let Some(n) = NOTICE.lock().unwrap().take() {
                popup::show(n);
            }
            LRESULT(0)
        }
        WM_OPEN_UI => {
            app::open();
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            tray::remove_icon(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
            tray::add_icon(hwnd); // Explorer restarted: put the icon back
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    unsafe {
        // One instance only. Starting it again just opens the window.
        let _mutex = CreateMutexW(None, true, w!("Local\\MuteSense.SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(h) = FindWindowW(w!("MuteSenseMain"), None) {
                let _ = PostMessageW(Some(h), WM_OPEN_UI, WPARAM(0), LPARAM(0));
            }
            return;
        }

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let first_run = settings::load();
        remove_old_autostart();

        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        HINST.store(hinst.0 as isize, Ordering::Relaxed);

        let class = w!("MuteSenseMain");
        let wc = WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: hinst, lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE::default(), class, w!("MuteSense"), WINDOW_STYLE::default(),
            0, 0, 0, 0, None, None, Some(hinst), None,
        ) else {
            return;
        };
        MAIN.store(hwnd.0 as isize, Ordering::Relaxed);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);

        tray::add_icon(hwnd);
        tray::create_panel();
        popup::create(hinst);

        let _hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground),
            0, 0, WINEVENT_OUTOFCONTEXT,
        );
        on_foreground(HWINEVENTHOOK::default(), 0, GetForegroundWindow(), 0, 0, 0, 0);

        thread::spawn(controller::run);

        // Started by Windows at login -> stay in the tray. Started by you -> open the window.
        let from_startup = std::env::args().any(|a| a == "--tray");
        if first_run || !from_startup {
            app::open();
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // Exit straight away. The controller thread may be waiting on a read, and
    // there's nothing to save: settings are written the moment they change.
    std::process::exit(0);
}

//! Start with Windows.
//!
//! The plain exe (GitHub download) uses the classic `HKCU\...\CurrentVersion\Run` entry.
//! The Microsoft Store version runs inside an MSIX package, where that entry is
//! virtualized and ignored at login, so it uses Windows' StartupTask instead
//! (declared in `msix/AppxManifest.xml`). The switch in the app works the same either way.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use std::thread;

use windows::core::{w, HSTRING, PCWSTR};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Foundation::APPMODEL_ERROR_NO_PACKAGE;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::{post, wide, WM_STATUS};

/// Must match `TaskId` in `msix/AppxManifest.xml`.
const TASK_ID: &str = "MuteSenseStartup";
const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

/// Running from the Store (MSIX) package?
pub fn packaged() -> bool {
    static P: OnceLock<bool> = OnceLock::new();
    *P.get_or_init(|| unsafe {
        let mut len = 0u32;
        GetCurrentPackageFullName(&mut len, None) != APPMODEL_ERROR_NO_PACKAGE
    })
}

// The Store task's state is read off the UI thread (the call waits on Windows),
// cached here, and the window redraws when it changes.
const UNKNOWN: u8 = 0;
const OFF: u8 = 1;
const ON: u8 = 2;
const OFF_BY_USER: u8 = 3;
const OFF_BY_POLICY: u8 = 4;
static TASK: AtomicU8 = AtomicU8::new(UNKNOWN);

fn encode(s: StartupTaskState) -> u8 {
    match s {
        StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy => ON,
        StartupTaskState::DisabledByUser => OFF_BY_USER,
        StartupTaskState::DisabledByPolicy => OFF_BY_POLICY,
        _ => OFF,
    }
}

/// Runs `f` on the Store startup task in the background, then stores the new state.
fn with_task(f: impl FnOnce(&StartupTask) -> windows::core::Result<StartupTaskState> + Send + 'static) {
    thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = StartupTask::GetAsync(&HSTRING::from(TASK_ID)).and_then(|op| op.get()).and_then(|task| f(&task));
        if let Ok(state) = result {
            TASK.store(encode(state), Ordering::Relaxed);
            post(WM_STATUS, 0); // redraw the window and the panel
        }
    });
}

/// Re-reads the Store task (the user may have changed it in Windows Settings).
/// For the plain exe: if Start with Windows points at another copy (an older download
/// somewhere else), it's moved to this one, so the newest copy is what starts.
pub fn refresh() {
    if packaged() {
        with_task(|t| t.State());
    } else if enabled() && registry_command().as_deref() != Some(run_command().as_str()) {
        set_registry(true);
    }
}

/// What the Run entry should hold for this exe.
fn run_command() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\" --tray", exe.display())
}

/// What the Run entry holds now.
fn registry_command() -> Option<String> {
    unsafe {
        let mut buf = [0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            w!("MuteSense"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
        .ok()
        .ok()?;
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

pub fn enabled() -> bool {
    if packaged() {
        return TASK.load(Ordering::Relaxed) == ON;
    }
    unsafe {
        let mut size = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, RUN_KEY, w!("MuteSense"), RRF_RT_REG_SZ, None, None, Some(&mut size)).is_ok()
    }
}

/// A note under the switch when Windows won't let the app change it, or None.
pub fn hint() -> Option<&'static str> {
    if !packaged() {
        return None;
    }
    match TASK.load(Ordering::Relaxed) {
        OFF_BY_USER => Some("Turned off in Windows. Click to open Startup apps"),
        OFF_BY_POLICY => Some("Blocked by your organization's settings"),
        _ => None,
    }
}

/// What the switch does when clicked.
pub fn toggle() {
    if packaged() {
        match TASK.load(Ordering::Relaxed) {
            // Windows only lets the user undo their own choice, so take them there
            OFF_BY_USER => open_startup_settings(),
            OFF_BY_POLICY => {}
            ON => with_task(|t| t.Disable().and_then(|_| t.State())),
            _ => with_task(|t| t.RequestEnableAsync().and_then(|op| op.get())),
        }
        return;
    }
    set_registry(!enabled());
}

/// On the very first run, Start with Windows is turned on. The Store version also has
/// `Enabled="true"` in its manifest; asking here as well makes sure, and only a plain
/// "off" is changed: a choice the user made in Windows Settings is left alone.
pub fn enable_on_first_run() {
    if packaged() {
        with_task(|t| match t.State()? {
            StartupTaskState::Disabled => t.RequestEnableAsync()?.get(),
            other => Ok(other),
        });
    } else if !enabled() {
        set_registry(true);
    }
}

fn set_registry(on: bool) {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key).is_err() {
            return;
        }
        if on {
            let cmd = wide(&run_command());
            let bytes = std::slice::from_raw_parts(cmd.as_ptr() as *const u8, cmd.len() * 2);
            let _ = RegSetValueExW(key, w!("MuteSense"), None, REG_SZ, Some(bytes));
        } else {
            let _ = RegDeleteValueW(key, w!("MuteSense"));
        }
        let _ = RegCloseKey(key);
    }
}

fn open_startup_settings() {
    unsafe {
        ShellExecuteW(None, w!("open"), w!("ms-settings:startupapps"), None, None, SW_SHOWNORMAL);
    }
}

/// Older builds (PadMute, HushPad) may have left a startup entry behind.
pub fn remove_old_entries() {
    if packaged() {
        return;
    }
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_SET_VALUE, &mut key).is_ok() {
            let _ = RegDeleteValueW(key, w!("PadMute"));
            let _ = RegDeleteValueW(key, w!("HushPad"));
            let _ = RegCloseKey(key);
        }
    }
}

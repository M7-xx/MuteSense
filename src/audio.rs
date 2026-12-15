//! Windows volume mixer: find app audio sessions and mute/unmute them.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use windows::core::{w, Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Threading::*;

/// (lower-case exe name, full path) of a process.
pub fn exe_info(pid: u32) -> Option<(String, String)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let exe = path.rsplit('\\').next()?.to_ascii_lowercase();
        Some((exe, path))
    }
}

// ---- friendly names ("fc27.exe" -> "EA SPORTS FC 27") from the exe's file description

static NAMES: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn file_description(path: &str) -> Option<String> {
    unsafe {
        let wpath = crate::wide(path);
        let p = PCWSTR(wpath.as_ptr());
        let size = GetFileVersionInfoSizeW(p, None);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        GetFileVersionInfoW(p, None, size, buf.as_mut_ptr() as *mut _).ok()?;
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(buf.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() || len < 4 {
            return None;
        }
        let lang = *(ptr as *const u16);
        let cp = *(ptr as *const u16).add(1);
        let q = crate::wide(&format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\FileDescription"));
        if !VerQueryValueW(buf.as_ptr() as *const _, PCWSTR(q.as_ptr()), &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, len as usize));
        let s = s.trim_matches(char::from(0)).trim().to_string();
        (!s.is_empty() && s.len() <= 48).then_some(s)
    }
}

pub fn remember_name(exe: &str, path: &str) {
    let mut names = NAMES.lock().unwrap();
    if !names.contains_key(exe) {
        let name = file_description(path).unwrap_or_else(|| fallback_name(exe));
        names.insert(exe.to_string(), name);
    }
}

fn fallback_name(exe: &str) -> String {
    let base = exe.trim_end_matches(".exe");
    let mut c = base.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => exe.to_string(),
    }
}

pub fn display_name(exe: &str) -> String {
    if exe == "remoteplay.exe" {
        return "PS Remote Play".into();
    }
    NAMES.lock().unwrap().get(exe).cloned().unwrap_or_else(|| fallback_name(exe))
}

// ---- sessions

/// Calls `f(exe, session)` for every app audio session on every active output device.
fn for_each_session(mut f: impl FnMut(&str, &ISimpleAudioVolume)) {
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else {
            return;
        };
        let Ok(devs) = en.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return };
        for i in 0..devs.GetCount().unwrap_or(0) {
            let Ok(dev) = devs.Item(i) else { continue };
            let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { continue };
            let Ok(list) = mgr.GetSessionEnumerator() else { continue };
            for j in 0..list.GetCount().unwrap_or(0) {
                let Ok(ctl) = list.GetSession(j) else { continue };
                let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
                let pid = ctl2.GetProcessId().unwrap_or(0);
                if pid == 0 || pid == std::process::id() {
                    continue;
                }
                let Some((exe, path)) = exe_info(pid) else { continue };
                remember_name(&exe, &path);
                if let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() {
                    f(&exe, &vol);
                }
            }
        }
    }
}

/// Exe names of every app that currently has audio in the volume mixer.
pub fn audio_apps() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for_each_session(|exe, _| {
        if !v.iter().any(|x| x == exe) {
            v.push(exe.to_string());
        }
    });
    v
}

/// `force = Some(x)` sets mute to x; `None` toggles. Only touches sessions of `exe`.
/// Returns the new state, or None if the app has no audio session.
pub fn apply(exe: &str, force: Option<bool>) -> Option<bool> {
    let mut sessions = Vec::new();
    for_each_session(|e, s| {
        if e == exe {
            sessions.push(s.clone());
        }
    });
    if sessions.is_empty() {
        return None;
    }
    unsafe {
        let mute = force.unwrap_or_else(|| {
            // everything already muted -> unmute, otherwise mute
            !sessions.iter().all(|s| s.GetMute().map(|b| b.as_bool()).unwrap_or(false))
        });
        for s in &sessions {
            let _ = s.SetMute(mute, &GUID::zeroed());
        }
        Some(mute)
    }
}

/// True if any of `games` has a muted audio session.
pub fn any_muted(games: &[String]) -> bool {
    let mut muted = false;
    for_each_session(|exe, s| {
        if !muted && games.iter().any(|g| g == exe) {
            muted = unsafe { s.GetMute() }.map(|b| b.as_bool()).unwrap_or(false);
        }
    });
    muted
}

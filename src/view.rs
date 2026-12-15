//! Shared look and controls for the app window and the tray panel:
//! colors, toggles, sliders, rows, and the settings content itself.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT};
use windows::Win32::Graphics::Gdi::InvalidateRect;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::gfx::{rgb, scale, text_width, Align, Canvas, Color, R};
use crate::{audio, settings, CONN};

const WM_MOUSELEAVE: u32 = 0x02A3;

// ---------------------------------------------------------------- palette (warm light / dark)

#[derive(Clone, Copy)]
struct Theme {
    dark: bool,
    bg: Color,
    card: Color,
    line: Color,
    ink: Color,
    muted: Color,
    faint: Color,
    track: Color,
    hover: Color,
    hover_strong: Color,
    off_hover: Color,
    thumb: Color,
    knob_on: Color,
    knob_off: Color,
    green: Color,
    coral: Color,
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme {
            dark: true,
            bg: rgb(0x1B1A18),
            card: rgb(0x252320),
            line: rgb(0x34312D),
            ink: rgb(0xF2EFEA),
            muted: rgb(0x9E9890),
            faint: rgb(0x6E6962),
            track: rgb(0x3A3631),
            hover: rgb(0x302D29),
            hover_strong: rgb(0x3E3A35),
            off_hover: rgb(0x47423C),
            thumb: rgb(0x45413C),
            knob_on: rgb(0x1B1A18),
            knob_off: rgb(0xDCD7D0),
            green: rgb(0x6CC08E),
            coral: rgb(0xE8735E),
        }
    } else {
        Theme {
            dark: false,
            bg: rgb(0xF6F4F1),
            card: rgb(0xFFFFFF),
            line: rgb(0xECE8E2),
            ink: rgb(0x22201D),
            muted: rgb(0x857F78),
            faint: rgb(0xB0AAA2),
            track: rgb(0xE5E0D9),
            hover: rgb(0xF1EEEA),
            hover_strong: rgb(0xE3DED7),
            off_hover: rgb(0xDAD4CC),
            thumb: rgb(0xD5CFC7),
            knob_on: rgb(0xFFFFFF),
            knob_off: rgb(0xFFFFFF),
            green: rgb(0x4C9A6A),
            coral: rgb(0xDE6650),
        }
    }
}

pub fn bg_color() -> Color {
    theme(settings::get().dark_mode).bg
}

pub fn scrollbar_color() -> Color {
    theme(settings::get().dark_mode).thumb
}

// ---------------------------------------------------------------- actions

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Popup,
    ControllerAlerts,
    DarkMode,
    Sound,
    SoundVolume,
    WhileHeld,
    Autostart,
    Hold,
    Volume,
    Game(String),
    Refresh,
    Preview,
    OpenApp,
    Quit,
}

pub const VOL_TIMER: usize = 9;
const VOL_HIDE_AFTER: Duration = Duration::from_secs(3);

thread_local! {
    static VOLUME_UNTIL: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

pub fn volume_visible() -> bool {
    VOLUME_UNTIL.with(|v| v.borrow().map(|t| Instant::now() < t).unwrap_or(false))
}

fn show_volume_temporarily() {
    VOLUME_UNTIL.with(|v| *v.borrow_mut() = Some(Instant::now() + VOL_HIDE_AFTER));
    crate::app::set_volume_timer(true);
}

pub fn hide_volume() {
    VOLUME_UNTIL.with(|v| *v.borrow_mut() = None);
    crate::app::set_volume_timer(false);
}

pub fn on_volume_timer(hwnd: HWND) {
    let expired = VOLUME_UNTIL.with(|v| v.borrow().map(|t| Instant::now() >= t).unwrap_or(true));
    if expired {
        hide_volume();
        redraw(hwnd);
    }
}

impl Act {
    fn is_slider(&self) -> bool {
        matches!(self, Act::Hold | Act::Volume)
    }
}

/// Mouse state + clickable areas of one window.
#[derive(Default)]
pub struct Interact {
    pub hits: Vec<(R, Act)>,
    pub hover: Option<Act>,
    pressed: Option<Act>,
    drag: Option<(Act, R)>,
    tracking: bool,
    /// whole-window scroll (app window)
    pub scroll: f32,
    /// scroll of the game list (tray panel)
    pub list_scroll: f32,
    /// while set, clickable areas are cut to this rect
    clip: Option<R>,
}

impl Interact {
    pub fn hit(&mut self, r: R, a: Act) {
        let r = match self.clip {
            Some(c) => match r.intersect(&c) {
                Some(r) => r,
                None => return,
            },
            None => r,
        };
        self.hits.push((r, a));
    }
    fn at(&self, x: f32, y: f32) -> Option<(R, Act)> {
        self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).cloned()
    }
    pub fn is_hover(&self, a: &Act) -> bool {
        self.hover.as_ref() == Some(a) || self.drag.as_ref().map(|d| &d.0) == Some(a)
    }

    /// Handles mouse messages. Returns Some if the message was used, plus any
    /// follow-up work. That work must run after the window's state is released
    /// (see `apply`), because it can send messages back to the same window.
    pub fn handle(&mut self, hwnd: HWND, msg: u32, lp: LPARAM) -> Option<(LRESULT, Vec<Effect>)> {
        let s = scale(hwnd);
        let x = (lp.0 & 0xFFFF) as i16 as f32 / s;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s + self.scroll;
        let mut fx = Vec::new();
        match msg {
            WM_MOUSEMOVE => {
                if !self.tracking {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut t);
                    }
                    self.tracking = true;
                }
                if let Some((act, r)) = self.drag.clone() {
                    set_slider(&act, (x - r.x) / r.w);
                    if act == Act::Volume {
                        fx.push(Effect::TouchVolume);
                    }
                    fx.push(Effect::RedrawAll);
                } else {
                    let h = self.at(x, y).map(|h| h.1);
                    if h == Some(Act::Volume) {
                        fx.push(Effect::TouchVolume);
                    }
                    if h != self.hover {
                        self.hover = h;
                        fx.push(Effect::Redraw);
                    }
                }
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                if self.hover.take().is_some() {
                    fx.push(Effect::Redraw);
                }
            }
            WM_LBUTTONDOWN => {
                if let Some((r, act)) = self.at(x, y) {
                    if act.is_slider() {
                        set_slider(&act, (x - r.x) / r.w);
                        if act == Act::Volume {
                            fx.push(Effect::TouchVolume);
                        }
                        self.drag = Some((act, r));
                        fx.push(Effect::Capture(true));
                        fx.push(Effect::RedrawAll);
                    } else {
                        self.pressed = Some(act);
                    }
                }
            }
            WM_LBUTTONUP => {
                if let Some((act, _)) = self.drag.take() {
                    fx.push(Effect::Capture(false));
                    if act == Act::Volume {
                        fx.push(Effect::TouchVolume);
                        fx.push(Effect::Chime); // let them hear the new level
                    }
                    fx.push(Effect::RedrawAll);
                } else if let Some(p) = self.pressed.take() {
                    if self.at(x, y).map(|h| h.1).as_ref() == Some(&p) {
                        fx.push(Effect::Activate(p));
                    }
                }
            }
            // only inside the window's content: the edges keep Windows' own resize arrows
            WM_SETCURSOR if (lp.0 & 0xFFFF) as u32 != HTCLIENT => return None,
            WM_SETCURSOR => {
                let over = self.hover.is_some() || self.drag.is_some();
                unsafe {
                    let cur = LoadCursorW(None, if over { IDC_HAND } else { IDC_ARROW }).unwrap_or_default();
                    SetCursor(Some(cur));
                }
                return Some((LRESULT(1), fx));
            }
            _ => return None,
        }
        Some((LRESULT(0), fx))
    }
}

pub enum Effect {
    Redraw,
    RedrawAll,
    Capture(bool),
    Chime,
    TouchVolume,
    Activate(Act),
}

/// Runs the follow-up work from `Interact::handle`.
pub fn apply(hwnd: HWND, fx: Vec<Effect>) {
    for e in fx {
        match e {
            Effect::Redraw => redraw(hwnd),
            Effect::RedrawAll => redraw_all(),
            Effect::Capture(true) => unsafe {
                SetCapture(hwnd);
            },
            Effect::Capture(false) => unsafe {
                let _ = ReleaseCapture();
            },
            Effect::Chime => crate::sound::play(crate::sound::Chime::Unmuted),
            Effect::TouchVolume => {
                if volume_visible() {
                    show_volume_temporarily();
                }
            }
            Effect::Activate(a) => activate(a, hwnd),
        }
    }
}

pub fn redraw(hwnd: HWND) {
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Both the app window and the tray panel show the same settings.
pub fn redraw_all() {
    crate::app::redraw();
    crate::tray::redraw();
}

fn set_slider(act: &Act, t: f32) {
    let t = t.clamp(0.0, 1.0);
    match act {
        Act::Hold => {
            let ms = 200 + ((t * 13.0).round() as u32) * 100; // 0.2 – 1.5 s
            settings::update(|s| s.hold_ms = ms);
        }
        Act::Volume => {
            let vol = ((t * 20.0).round() as u32 * 5) as u8; // 0 – 100 %, steps of 5
            settings::update(|s| s.volume = vol);
        }
        _ => {}
    }
}

fn activate(act: Act, hwnd: HWND) {
    match act {
        Act::Popup => settings::update(|s| s.popup = !s.popup),
        Act::ControllerAlerts => settings::update(|s| s.controller_alerts = !s.controller_alerts),
        Act::DarkMode => {
            settings::update(|s| s.dark_mode = !s.dark_mode);
            crate::app::apply_theme();
        }
        Act::Sound => {
            settings::update(|s| s.sounds = !s.sounds);
            if settings::get().sounds {
                show_volume_temporarily();
                crate::sound::play(crate::sound::Chime::Unmuted);
            } else {
                hide_volume();
            }
        }
        Act::SoundVolume => {
            if settings::get().sounds {
                if volume_visible() {
                    hide_volume();
                } else {
                    show_volume_temporarily();
                }
            }
        }
        Act::WhileHeld => settings::update(|s| s.while_held = !s.while_held),
        Act::Autostart => crate::startup::toggle(),
        Act::Game(exe) => settings::toggle_game(&exe),
        Act::Refresh => refresh_games(),
        Act::Preview => crate::preview(hwnd),
        Act::OpenApp => {
            crate::tray::hide_panel();
            crate::app::open();
        }
        Act::Quit => crate::quit(),
        Act::Hold | Act::Volume => {}
    }
    redraw_all();
}

// ---------------------------------------------------------------- game list

pub struct GameRow {
    pub exe: String,
    pub name: String,
    pub running: bool,
}

thread_local! {
    static GAMES: RefCell<Vec<GameRow>> = const { RefCell::new(Vec::new()) };
}

/// Windows' own audio processes: never a game, so not listed.
const SYSTEM: &[&str] = &["audiodg.exe", "svchost.exe", "systemsettings.exe", "shellexperiencehost.exe"];

/// Turned-on games first, then every other app that currently has sound.
pub fn refresh_games() {
    let running = audio::audio_apps();
    let mut rows: Vec<GameRow> = Vec::new();
    for exe in settings::get().games.iter().chain(running.iter()) {
        if rows.iter().any(|r| &r.exe == exe) || SYSTEM.contains(&exe.as_str()) {
            continue;
        }
        rows.push(GameRow { exe: exe.clone(), name: audio::display_name(exe), running: running.contains(exe) });
    }
    rows.truncate(20);
    GAMES.with(|g| *g.borrow_mut() = rows);
}

pub fn games_len() -> usize {
    GAMES.with(|g| g.borrow().len())
}

/// Rows the tray panel shows without scrolling: every game that's on, plus the next one.
fn panel_rows() -> usize {
    let total = games_len();
    let on = GAMES.with(|g| g.borrow().iter().filter(|r| settings::is_game(&r.exe)).count());
    let want = if on == 0 { 3 } else { on + 1 };
    want.min(total).min(5)
}

// ---------------------------------------------------------------- small pieces

/// The MuteSense mark: dark rounded square, white speaker, coral cross.
fn mark(c: &mut Canvas, x: f32, y: f32, size: f32, t: Theme) {
    let bg = if t.dark { rgb(0x2E2B27) } else { rgb(0x1E1D1B) };
    c.fill(R::new(x, y, size, size), size * 0.24, bg);
    if t.dark {
        c.stroke(R::new(x, y, size, size), size * 0.24, t.line, 1.0);
    }
    speaker(c, x + size * 0.44, y + size / 2.0, size * 0.62, rgb(0xFFFFFF), Some(true), t.coral);
}

/// Speaker icon centered near (cx, cy). state: Some(true) muted (cross), Some(false) sound waves.
pub fn speaker(c: &mut Canvas, cx: f32, cy: f32, size: f32, color: Color, state: Option<bool>, accent: Color) {
    let u = size / 24.0;
    let bx = cx - 4.0 * u;
    c.polygon(
        &[
            (bx - 6.0 * u, cy - 3.2 * u),
            (bx - 2.0 * u, cy - 3.2 * u),
            (bx + 3.5 * u, cy - 8.0 * u),
            (bx + 3.5 * u, cy + 8.0 * u),
            (bx - 2.0 * u, cy + 3.2 * u),
            (bx - 6.0 * u, cy + 3.2 * u),
        ],
        color,
    );
    let w = (2.0 * u).max(1.2);
    match state {
        Some(true) => {
            let (x0, x1) = (bx + 7.5 * u, bx + 13.5 * u);
            c.line(x0, cy - 3.0 * u, x1, cy + 3.0 * u, accent, w);
            c.line(x1, cy - 3.0 * u, x0, cy + 3.0 * u, accent, w);
        }
        Some(false) => {
            c.arc(bx + 3.5 * u, cy, 5.0 * u, -45.0, 45.0, accent, w);
            c.arc(bx + 3.5 * u, cy, 9.5 * u, -50.0, 50.0, accent, w);
        }
        None => {}
    }
}

fn toggle(c: &mut Canvas, x: f32, y: f32, on: bool, hover: bool, t: Theme) {
    let track = if on { t.ink } else if hover { t.off_hover } else { t.track };
    c.fill(R::new(x, y, 36.0, 20.0), 10.0, track);
    let kx = if on { x + 26.0 } else { x + 10.0 };
    c.circle(kx, y + 10.5, 8.0, rgb(0x000000).alpha(if t.dark { 0.25 } else { 0.08 }));
    c.circle(kx, y + 10.0, 8.0, if on { t.knob_on } else { t.knob_off });
}

fn slider(c: &mut Canvas, r: R, v: f32, hover: bool, t: Theme) {
    let cy = r.y + r.h / 2.0;
    let v = v.clamp(0.0, 1.0);
    c.fill(R::new(r.x, cy - 2.0, r.w, 4.0), 2.0, t.track);
    c.fill(R::new(r.x, cy - 2.0, r.w * v, 4.0), 2.0, t.ink);
    let kx = r.x + r.w * v;
    let rad = if hover { 8.0 } else { 7.0 };
    c.circle(kx, cy + 0.6, rad, rgb(0x000000).alpha(if t.dark { 0.28 } else { 0.10 }));
    c.circle(kx, cy, rad, rgb(0xFFFFFF));
    c.circle(kx, cy, rad - 2.5, if t.dark { rgb(0x1B1A18) } else { t.ink });
}

/// Small pill button. Returns its rect.
fn pill(c: &mut Canvas, ui: &mut Interact, label: &str, right: f32, cy: f32, act: Act, t: Theme) -> R {
    let w = text_width(label, 12.5, 500) + 24.0;
    let r = R::new(right - w, cy - 14.0, w, 28.0);
    let bg = if ui.is_hover(&act) { t.hover_strong } else { t.hover };
    c.fill(r, 14.0, bg);
    c.text(label, r, 12.5, 500, t.ink, Align::Center);
    ui.hit(r, act);
    r
}

/// Plain text button (used in the tray panel footer). Returns its width.
fn text_button(c: &mut Canvas, ui: &mut Interact, label: &str, x: f32, cy: f32, align_right: bool, act: Act, t: Theme) -> f32 {
    let w = text_width(label, 12.0, 500) + 18.0;
    let r = if align_right { R::new(x - w, cy - 13.0, w, 26.0) } else { R::new(x, cy - 13.0, w, 26.0) };
    let hover = ui.is_hover(&act);
    if hover {
        c.fill(r, 7.0, t.hover);
    }
    c.text(label, r, 12.0, 500, if hover { t.ink } else { t.muted }, Align::Center);
    ui.hit(r, act);
    w
}

/// Moon (in light mode) or Sun (in dark mode) icon button in the tray panel footer.
fn theme_button(c: &mut Canvas, ui: &mut Interact, right: f32, cy: f32, t: Theme) {
    let r = R::new(right - 26.0, cy - 13.0, 26.0, 26.0);
    let hover = ui.is_hover(&Act::DarkMode);
    let btn_bg = if hover {
        c.fill(r, 7.0, t.hover);
        t.hover
    } else {
        t.bg
    };
    let fg = if hover { t.ink } else { t.muted };
    let (cx, icy) = (r.x + 13.0, r.y + 13.0);
    if t.dark {
        c.circle(cx, icy, 2.7, fg);
        for k in 0..8 {
            let a = (k as f32) * std::f32::consts::FRAC_PI_4;
            let (ca, sa) = (a.cos(), a.sin());
            c.line(cx + ca * 4.3, icy + sa * 4.3, cx + ca * 5.8, icy + sa * 5.8, fg, 1.3);
        }
    } else {
        c.circle(cx - 0.5, icy + 0.3, 5.2, fg);
        c.circle(cx + 2.1, icy - 1.6, 4.5, btn_bg);
    }
    ui.hit(r, Act::DarkMode);
}

fn status() -> (&'static str, bool) {
    match CONN.load(std::sync::atomic::Ordering::Relaxed) {
        1 => ("DualSense connected · USB", true),
        2 => ("DualSense connected · Bluetooth", true),
        _ => ("Waiting for DualSense", false),
    }
}

fn status_line(c: &mut Canvas, x: f32, y: f32, w: f32, size: f32, t: Theme) {
    let (text, ok) = status();
    c.circle(x + 4.0, y + 9.0, 3.5, if ok { t.green } else { t.faint });
    c.text(text, R::new(x + 14.0, y, (w - 14.0).max(0.0), 18.0), size, 400, t.muted, Align::Left);
}

/// Fill color for a battery percentage, tuned for light (`dark_bg = false`) or dark (`dark_bg = true`) surfaces.
pub fn battery_color(pct: u8, dark_bg: bool) -> Color {
    if dark_bg {
        if pct <= 20 { rgb(0xE8735E) } else if pct <= 45 { rgb(0xE3B55B) } else { rgb(0x6CC08E) }
    } else if pct <= 20 {
        rgb(0xDE6650)
    } else if pct <= 45 {
        rgb(0xD49B35)
    } else {
        rgb(0x4C9A6A)
    }
}

/// Draws a horizontal battery icon at (x, y) of body size (w, h) plus a 2px terminal nub on the right.
/// Uses an inner empty track and proportional fill without a large minimum floor so each 10% step is distinct.
pub fn battery_icon(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, pct: u8, dark_bg: bool) {
    let frame = if dark_bg { rgb(0xF4F2EF).alpha(0.58) } else { rgb(0x857F78).alpha(0.78) };
    let track = if dark_bg { rgb(0xFFFFFF).alpha(0.10) } else { rgb(0x000000).alpha(0.08) };
    let r = (h * 0.23).max(2.0);
    c.stroke(R::new(x, y, w, h), r, frame, 1.3);
    let nub_h = h * 0.44;
    c.fill(R::new(x + w + 0.8, y + (h - nub_h) / 2.0, 2.0, nub_h), 0.9, frame);
    let pad = if w >= 22.0 { 2.0 } else { 1.8 };
    let max_fw = (w - pad * 2.0).max(0.0);
    let inner_h = (h - pad * 2.0).max(0.0);
    if max_fw > 0.0 && inner_h > 0.0 {
        c.fill(R::new(x + pad, y + pad, max_fw, inner_h), 1.0, track);
        if pct > 0 {
            let fw = (max_fw * (pct as f32 / 100.0)).clamp(1.0_f32.min(max_fw), max_fw);
            c.fill(R::new(x + pad, y + pad, fw, inner_h), 1.0, battery_color(pct, dark_bg));
        }
    }
}

/// Small lightning bolt centered at (cx, cy) with height `h`.
pub fn bolt_icon(c: &mut Canvas, cx: f32, cy: f32, h: f32, color: Color) {
    let u = h / 10.0;
    c.polygon(
        &[
            (cx + 0.9 * u, cy - 5.0 * u),
            (cx - 2.8 * u, cy + 0.5 * u),
            (cx + 0.1 * u, cy + 0.5 * u),
            (cx - 0.9 * u, cy + 5.0 * u),
            (cx + 2.8 * u, cy - 0.5 * u),
            (cx - 0.1 * u, cy - 0.5 * u),
        ],
        color,
    );
}

/// Battery pill showing a colored level icon (plus charging bolt when plugged in). Returns pill width.
pub fn battery_badge(c: &mut Canvas, right: f32, cy: f32, b: crate::Battery, compact: bool, dark_bg: bool) -> f32 {
    let (pad_x, h, bw, bh, bolt_w) = if compact {
        (9.0, 24.0, 24.0, 12.5, 8.5)
    } else {
        (11.0, 30.0, 30.0, 15.0, 11.0)
    };
    let bw_bolt = if b.charging { bolt_w } else { 0.0 };
    let nub_w = 2.8;
    let w = pad_x * 2.0 + bw_bolt + bw + nub_w;
    let r = R::new(right - w, cy - h / 2.0, w, h);
    let (bg, border) = if dark_bg {
        (rgb(0x2B2926), rgb(0x3D3934))
    } else {
        (rgb(0xFFFFFF), rgb(0xECE8E2))
    };
    c.fill(r, h / 2.0, bg);
    c.stroke(r, h / 2.0, border, 1.0);
    let mut cx = r.x + pad_x;
    if b.charging {
        bolt_icon(c, cx + bolt_w * 0.35, cy, bh - 1.5, battery_color(b.pct, dark_bg));
        cx += bolt_w;
    }
    battery_icon(c, cx, cy - bh / 2.0, bw, bh, b.pct, dark_bg);
    w
}

// ---------------------------------------------------------------- rows

struct Rows {
    x: f32,
    w: f32,
    y: f32,
    first: bool,
    /// tighter rows for the tray panel
    compact: bool,
    t: Theme,
}

impl Rows {
    fn new(x: f32, y: f32, w: f32, t: Theme) -> Rows {
        Rows { x, w, y, first: true, compact: false, t }
    }
    fn compact(x: f32, y: f32, w: f32, t: Theme) -> Rows {
        Rows { x, w, y, first: true, compact: true, t }
    }
    fn inset(&self) -> f32 {
        if self.compact { 12.0 } else { 16.0 }
    }
    fn divider(&mut self, c: &mut Canvas) {
        if !self.first {
            let i = self.inset();
            c.fill(R::new(self.x + i, self.y, self.w - 2.0 * i, 1.0), 0.0, self.t.line);
        }
        self.first = false;
    }

    /// Title (+ optional description) with a toggle on the right; the whole row is clickable.
    fn toggle(&mut self, c: &mut Canvas, ui: &mut Interact, title: &str, desc: Option<&str>, on: bool, act: Act) {
        self.divider(c);
        let h = match (desc.is_some(), self.compact) {
            (true, _) => ROW_DESC,
            (false, false) => ROW,
            (false, true) => P_ROW,
        };
        let r = R::new(self.x, self.y, self.w, h);
        let hover = ui.is_hover(&act);
        let i = self.inset();
        let tx = self.x + i;
        let tw = self.w - 2.0 * i - 48.0;
        let size = if self.compact { 13.0 } else { 13.5 };
        match desc {
            Some(d) => {
                c.text(title, R::new(tx, self.y + 10.0, tw, 20.0), size, 500, self.t.ink, Align::Left);
                c.text(d, R::new(tx, self.y + 29.0, tw, 18.0), 12.0, 400, self.t.muted, Align::Left);
            }
            None => c.text(title, R::new(tx, self.y, tw, h), size, 500, self.t.ink, Align::Left),
        }
        toggle(c, self.x + self.w - i - 36.0, self.y + (h - 20.0) / 2.0, on, hover, self.t);
        ui.hit(r, act);
        self.y += h;
    }

    /// Label + value text on top, slider underneath.
    fn slider(&mut self, c: &mut Canvas, ui: &mut Interact, title: &str, value: &str, v: f32, act: Act, compact: bool) {
        self.divider(c);
        let tx = self.x + 16.0;
        let tw = self.w - 32.0;
        let (size, weight, color) = if compact { (12.5, 400, self.t.muted) } else { (13.5, 500, self.t.ink) };
        c.text(title, R::new(tx, self.y + 10.0, tw, 20.0), size, weight, color, Align::Left);
        c.text(value, R::new(tx, self.y + 10.0, tw, 20.0), 12.5, 500, self.t.muted, Align::Right);
        let sr = R::new(tx + 7.0, self.y + 32.0, tw - 14.0, 22.0);
        let hover = ui.is_hover(&act);
        slider(c, sr, v, hover, self.t);
        ui.hit(R::new(sr.x - 8.0, sr.y - 4.0, sr.w + 16.0, sr.h + 8.0), act);
        self.y += 62.0;
    }

    fn game(&mut self, c: &mut Canvas, ui: &mut Interact, g: &GameRow) {
        self.divider(c);
        let compact = self.compact;
        let on = settings::is_game(&g.exe);
        let act = Act::Game(g.exe.clone());
        let h = if compact { P_GAME } else { 54.0 };
        let r = R::new(self.x, self.y, self.w, h);
        let hover = ui.is_hover(&act);
        let i = self.inset();
        let tx = self.x + i;
        let tw = self.w - 2.0 * i - 48.0;
        let sub = if g.running { g.exe.clone() } else { format!("{} · not running", g.exe) };
        if compact {
            c.text(&g.name, R::new(tx, self.y + 5.0, tw, 19.0), 12.5, 500, self.t.ink, Align::Left);
            c.text(&sub, R::new(tx, self.y + 22.0, tw, 15.0), 11.0, 400, self.t.faint, Align::Left);
        } else {
            c.text(&g.name, R::new(tx, self.y + 9.0, tw, 20.0), 13.5, 500, self.t.ink, Align::Left);
            c.text(&sub, R::new(tx, self.y + 28.0, tw, 16.0), 12.0, 400, self.t.muted, Align::Left);
        }
        toggle(c, self.x + self.w - i - 36.0, self.y + (h - 20.0) / 2.0, on, hover, self.t);
        ui.hit(r, act);
        self.y += h;
    }

    fn custom(&mut self, c: &mut Canvas, h: f32) -> R {
        self.divider(c);
        let r = R::new(self.x, self.y, self.w, h);
        self.y += h;
        r
    }
}

/// Card with a hairline border; rows are drawn on top of it.
fn card(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, t: Theme) {
    c.fill(R::new(x, y, w, h), 12.0, t.card);
    c.stroke(R::new(x, y, w, h), 12.0, t.line, 1.0);
}

fn section(c: &mut Canvas, title: &str, x: f32, y: f32, w: f32, t: Theme) {
    c.text(title, R::new(x + 4.0, y, w, 20.0), 12.5, 600, t.muted, Align::Left);
}

// ---------------------------------------------------------------- the app window

const ROW_DESC: f32 = 58.0;
const ROW: f32 = 46.0;
const ROW_SLIDER: f32 = 62.0;

/// Draws the whole app window. Returns the content height.
pub fn draw_app(c: &mut Canvas, ui: &mut Interact, w: f32) -> f32 {
    let st = settings::get();
    let t = theme(st.dark_mode);
    // content stays a comfortable width and centered when the window is wide
    let cw = (w - 44.0).min(520.0);
    let pad = (w - cw) / 2.0;
    let mut y = 22.0;

    // header
    mark(c, pad, y, 40.0, t);
    let bat_w = crate::battery().map(|b| battery_badge(c, pad + cw, y + 20.0, b, false, t.dark) + 10.0).unwrap_or(0.0);
    c.text("MuteSense", R::new(pad + 54.0, y - 1.0, (cw - 54.0 - bat_w).max(40.0), 24.0), 19.0, 600, t.ink, Align::Left);
    status_line(c, pad + 54.0, y + 22.0, (cw - 54.0 - bat_w).max(40.0), 12.5, t);
    y += 64.0;

    // controller
    section(c, "Controller", pad, y, cw, t);
    y += 26.0;
    card(c, pad, y, cw, ROW_SLIDER + ROW_DESC, t);
    let mut rows = Rows::new(pad, y, cw, t);
    rows.slider(c, ui, "Hold time", &format!("{:.1} s", st.hold_ms as f32 / 1000.0), (st.hold_ms as f32 - 200.0) / 1300.0, Act::Hold, false);
    rows.toggle(c, ui, "Mute only while holding", Some("Let go of the button to unmute"), st.while_held, Act::WhileHeld);
    y = rows.y + 22.0;

    // feedback
    section(c, "Feedback", pad, y, cw, t);
    y += 26.0;
    let show_vol = st.sounds && volume_visible();
    let h = ROW_DESC * 3.0 + if show_vol { ROW_SLIDER } else { 0.0 };
    card(c, pad, y, cw, h, t);
    let mut rows = Rows::new(pad, y, cw, t);
    rows.toggle(c, ui, "Popup", Some("Top-right corner of the game's screen"), st.popup, Act::Popup);
    rows.toggle(c, ui, "Controller alerts", Some("Battery almost out, ran out, or disconnected"), st.controller_alerts, Act::ControllerAlerts);
    // Sound bar: when Sound is on, clicking the bar shows/hides Volume; clicking the switch toggles Sound.
    {
        rows.divider(c);
        let ry = rows.y;
        let i = rows.inset();
        let tx = rows.x + i;
        let switch_x = rows.x + rows.w - i - 36.0;
        let tw = switch_x - tx - 12.0;
        c.text("Sound", R::new(tx, ry + 10.0, tw, 20.0), 13.5, 500, t.ink, Align::Left);
        c.text("A soft chime when you mute and unmute", R::new(tx, ry + 29.0, tw, 18.0), 12.0, 400, t.muted, Align::Left);
        if st.sounds && !show_vol {
            let vc = if ui.is_hover(&Act::SoundVolume) { t.ink } else { t.muted };
            c.text(&format!("{}%", st.volume), R::new(tx, ry, tw, ROW_DESC), 12.5, 500, vc, Align::Right);
        }
        toggle(c, switch_x, ry + (ROW_DESC - 20.0) / 2.0, st.sounds, ui.is_hover(&Act::Sound), t);
        if st.sounds {
            ui.hit(R::new(rows.x, ry, switch_x - rows.x - 6.0, ROW_DESC), Act::SoundVolume);
            ui.hit(R::new(switch_x - 6.0, ry, rows.x + rows.w - (switch_x - 6.0), ROW_DESC), Act::Sound);
        } else {
            ui.hit(R::new(rows.x, ry, rows.w, ROW_DESC), Act::Sound);
        }
        rows.y += ROW_DESC;
    }
    if show_vol {
        rows.slider(c, ui, "Volume", &format!("{}%", st.volume), st.volume as f32 / 100.0, Act::Volume, true);
    }
    y = rows.y + 22.0;

    // games
    section(c, "Games", pad, y, cw, t);
    text_button(c, ui, "Refresh", pad + cw + 6.0, y + 9.0, true, Act::Refresh, t);
    y += 26.0;
    let n = games_len();
    let h = if n == 0 { 64.0 } else { n as f32 * 54.0 };
    card(c, pad, y, cw, h, t);
    if n == 0 {
        c.text("Start a game, then press Refresh.", R::new(pad, y, cw, h), 13.0, 400, t.muted, Align::Center);
        y += h + 22.0;
    } else {
        let mut rows = Rows::new(pad, y, cw, t);
        GAMES.with(|g| {
            for row in g.borrow().iter() {
                rows.game(c, ui, row);
            }
        });
        y = rows.y + 22.0;
    }

    // general
    section(c, "General", pad, y, cw, t);
    y += 26.0;
    let startup_hint = crate::startup::hint();
    let startup_h = if startup_hint.is_some() { ROW_DESC } else { ROW };
    card(c, pad, y, cw, startup_h + ROW + ROW_DESC, t);
    let mut rows = Rows::new(pad, y, cw, t);
    rows.toggle(c, ui, "Start with Windows", startup_hint, crate::startup::enabled(), Act::Autostart);
    rows.toggle(c, ui, "Dark mode", None, st.dark_mode, Act::DarkMode);
    let r = rows.custom(c, ROW_DESC);
    c.text("Try it", R::new(r.x + 16.0, r.y + 10.0, 200.0, 20.0), 13.5, 500, t.ink, Align::Left);
    c.text("Shows the popup and plays the sound", R::new(r.x + 16.0, r.y + 29.0, cw - 130.0, 18.0), 12.0, 400, t.muted, Align::Left);
    pill(c, ui, "Preview", r.x + r.w - 16.0, r.y + r.h / 2.0, Act::Preview, t);
    y = rows.y + 26.0;

    c.text("made with love by M7-xx", R::new(pad, y, cw, 18.0), 12.0, 400, t.faint, Align::Center);
    y + 18.0 + 20.0
}

// ---------------------------------------------------------------- the tray panel

pub const PANEL_W: f32 = 268.0;
const P_ROW: f32 = 40.0;
const P_GAME: f32 = 42.0;

/// Height of the tray panel for the current settings (must match draw_panel).
pub fn panel_height() -> f32 {
    let rows = panel_rows();
    let list = if rows == 0 { 44.0 } else { rows as f32 * P_GAME };
    12.0 + 34.0 + 12.0 // header
        + P_ROW * 2.0 + 14.0 // popup + sound
        + 22.0 + list + 10.0 // games
        + 38.0 // footer
}

pub fn panel_scroll_max() -> f32 {
    ((games_len() as f32 - panel_rows() as f32) * P_GAME).max(0.0)
}

pub fn draw_panel(c: &mut Canvas, ui: &mut Interact, w: f32) {
    let st = settings::get();
    let t = theme(st.dark_mode);
    let pad = 10.0;
    let cw = w - pad * 2.0;
    let mut y = 12.0;

    mark(c, pad + 2.0, y + 2.0, 26.0, t);
    let bat_w = crate::battery().map(|b| battery_badge(c, pad + cw, y + 6.0, b, true, t.dark) + 6.0).unwrap_or(0.0);
    c.text("MuteSense", R::new(pad + 36.0, y - 3.0, (cw - 36.0 - bat_w).max(40.0), 18.0), 13.5, 600, t.ink, Align::Left);
    status_line(c, pad + 36.0, y + 18.0, cw - 36.0, 11.0, t);
    y += 34.0 + 12.0;

    card(c, pad, y, cw, P_ROW * 2.0, t);
    let mut rows = Rows::compact(pad, y, cw, t);
    rows.toggle(c, ui, "Popup", None, st.popup, Act::Popup);
    rows.toggle(c, ui, "Sound", None, st.sounds, Act::Sound);
    y = rows.y + 14.0;

    c.text("Games", R::new(pad + 2.0, y - 2.0, cw, 18.0), 11.5, 600, t.muted, Align::Left);
    y += 22.0;
    let visible = panel_rows();
    let list_h = if visible == 0 { 44.0 } else { visible as f32 * P_GAME };
    card(c, pad, y, cw, list_h, t);
    if visible == 0 {
        c.text("Start a game to see it here", R::new(pad, y, cw, list_h), 12.0, 400, t.muted, Align::Center);
    } else {
        // scrollable list: games that are on first, then the rest
        ui.list_scroll = ui.list_scroll.clamp(0.0, panel_scroll_max());
        let view = R::new(pad + 1.0, y + 1.0, cw - 2.0, list_h - 2.0);
        c.clip(view);
        ui.clip = Some(view);
        let mut rows = Rows::compact(pad, y - ui.list_scroll, cw, t);
        GAMES.with(|g| {
            for row in g.borrow().iter() {
                rows.game(c, ui, row);
            }
        });
        ui.clip = None;
        c.unclip();
        let max = panel_scroll_max();
        if max > 0.0 {
            let total = list_h + max;
            let bar_h = (list_h * list_h / total).max(16.0);
            let bar_y = y + 4.0 + (list_h - 8.0 - bar_h) * (ui.list_scroll / max);
            c.fill(R::new(pad + cw - 4.5, bar_y, 2.5, bar_h), 1.25, t.thumb);
        }
    }
    y += list_h + 10.0;

    c.fill(R::new(0.0, y, w, 1.0), 0.0, t.line);
    text_button(c, ui, "Open MuteSense", pad - 4.0, y + 19.0, false, Act::OpenApp, t);
    let quit_w = text_button(c, ui, "Quit", w - pad + 4.0, y + 19.0, true, Act::Quit, t);
    theme_button(c, ui, w - pad + 4.0 - quit_w - 4.0, y + 19.0, t);
}

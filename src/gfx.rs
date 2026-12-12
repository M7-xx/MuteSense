//! Tiny drawing layer on top of Direct2D + DirectWrite (smooth edges, crisp text,
//! sharp at any display scale). Everything is drawn in DIPs (1 DIP = 1 px at 100%).

use std::cell::RefCell;
use std::collections::HashMap;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_numerics::Vector2;

// ---------------------------------------------------------------- colors

#[derive(Clone, Copy, PartialEq)]
pub struct Color(pub u32, pub f32); // 0xRRGGBB, alpha

pub const fn rgb(hex: u32) -> Color {
    Color(hex, 1.0)
}

impl Color {
    pub fn alpha(self, a: f32) -> Color {
        Color(self.0, a)
    }
    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: ((self.0 >> 16) & 0xFF) as f32 / 255.0,
            g: ((self.0 >> 8) & 0xFF) as f32 / 255.0,
            b: (self.0 & 0xFF) as f32 / 255.0,
            a: self.1,
        }
    }
}

// ---------------------------------------------------------------- rects

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R {
        R { x, y, w, h }
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }
    /// Overlap of two rects, if any.
    pub fn intersect(&self, o: &R) -> Option<R> {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = (self.x + self.w).min(o.x + o.w);
        let y1 = (self.y + self.h).min(o.y + o.h);
        (x1 > x0 && y1 > y0).then(|| R::new(x0, y0, x1 - x0, y1 - y0))
    }
    pub fn inset(&self, dx: f32, dy: f32) -> R {
        R::new(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

// ---------------------------------------------------------------- shared factories

struct Factories {
    d2d: ID2D1Factory,
    dw: IDWriteFactory,
    formats: HashMap<(u32, u32, u8), IDWriteTextFormat>,
}

thread_local! {
    static F: RefCell<Option<Factories>> = const { RefCell::new(None) };
}

fn with_f<T>(f: impl FnOnce(&mut Factories) -> T) -> T {
    F.with(|cell| {
        let mut opt = cell.borrow_mut();
        if opt.is_none() {
            unsafe {
                let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).expect("Direct2D");
                let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DirectWrite");
                *opt = Some(Factories { d2d, dw, formats: HashMap::new() });
            }
        }
        f(opt.as_mut().unwrap())
    })
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

fn text_format(size: f32, weight: u32, align: Align) -> IDWriteTextFormat {
    with_f(|f| {
        let key = ((size * 10.0) as u32, weight, align as u8);
        if let Some(t) = f.formats.get(&key) {
            return t.clone();
        }
        unsafe {
            let family = crate::wide("Segoe UI Variable Text");
            let t = f
                .dw
                .CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    DWRITE_FONT_WEIGHT(weight as i32),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    windows::core::w!("en-us"),
                )
                .expect("text format");
            let _ = t.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
            let sign = f.dw.CreateEllipsisTrimmingSign(&t).ok();
            let _ = t.SetTrimming(&trim, sign.as_ref());
            f.formats.insert(key, t.clone());
            t
        }
    })
}

// ---------------------------------------------------------------- canvas

/// A window's Direct2D surface. Recreated automatically if the GPU resets.
#[derive(Default)]
pub struct Surface {
    rt: Option<ID2D1HwndRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
}

pub struct Canvas<'a> {
    rt: &'a ID2D1HwndRenderTarget,
    brush: &'a ID2D1SolidColorBrush,
}

/// DPI scale of a window (1.0 at 100%).
pub fn scale(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd).max(96) as f32 / 96.0 }
}

impl Surface {
    /// Draws the window. `paint` gets a canvas and the client size in DIPs.
    /// `grayscale`: use grayscale text smoothing (needed on see-through windows).
    pub fn draw(&mut self, hwnd: HWND, grayscale: bool, paint: impl FnOnce(&mut Canvas, f32, f32)) {
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let size = D2D_SIZE_U { width: rc.right.max(1) as u32, height: rc.bottom.max(1) as u32 };
            if self.rt.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES::default();
                let hprops = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd, pixelSize: size, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                let Ok(rt) = with_f(|f| f.d2d.CreateHwndRenderTarget(&props, &hprops)) else { return };
                let white = rgb(0xFFFFFF).d2d();
                self.brush = rt.CreateSolidColorBrush(&white, None).ok();
                self.rt = Some(rt);
            }
            let (Some(rt), Some(brush)) = (self.rt.as_ref(), self.brush.as_ref()) else { return };
            let _ = rt.Resize(&size);
            let s = scale(hwnd);
            rt.SetDpi(96.0 * s, 96.0 * s);
            if grayscale {
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            }
            rt.BeginDraw();
            let mut c = Canvas { rt, brush };
            paint(&mut c, size.width as f32 / s, size.height as f32 / s);
            if rt.EndDraw(None, None).is_err() {
                // device lost: rebuild next frame
                self.rt = None;
                self.brush = None;
            }
        }
    }
}

impl Canvas<'_> {
    fn b(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&c.d2d()) };
        self.brush
    }

    pub fn clear(&mut self, c: Color) {
        unsafe { self.rt.Clear(Some(&c.d2d())) };
    }

    pub fn fill(&mut self, r: R, radius: f32, c: Color) {
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillRoundedRectangle(&rr, self.b(c)) };
    }

    pub fn stroke(&mut self, r: R, radius: f32, c: Color, width: f32) {
        let h = width / 2.0;
        let rr = D2D1_ROUNDED_RECT { rect: r.inset(h, h).d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.rt.DrawRoundedRectangle(&rr, self.b(c), width, None) };
    }

    pub fn circle(&mut self, cx: f32, cy: f32, radius: f32, c: Color) {
        let e = D2D1_ELLIPSE { point: v(cx, cy), radiusX: radius, radiusY: radius };
        unsafe { self.rt.FillEllipse(&e, self.b(c)) };
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color, width: f32) {
        unsafe { self.rt.DrawLine(v(x0, y0), v(x1, y1), self.b(c), width, &round_caps()) };
    }

    pub fn text(&mut self, s: &str, r: R, size: f32, weight: u32, c: Color, align: Align) {
        let fmt = text_format(size, weight, align);
        let t: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            self.rt.DrawText(&t, &fmt, &r.d2d(), self.b(c), D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Shifts everything drawn after this call (used for scrolling).
    pub fn translate(&mut self, x: f32, y: f32) {
        let m = windows_numerics::Matrix3x2::translation(x, y);
        unsafe { self.rt.SetTransform(&m) };
    }

    /// Only draw inside `r` until `unclip`.
    pub fn clip(&mut self, r: R) {
        unsafe { self.rt.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    }

    pub fn unclip(&mut self) {
        unsafe { self.rt.PopAxisAlignedClip() };
    }

    /// Fills a closed polygon.
    pub fn polygon(&mut self, pts: &[(f32, f32)], c: Color) {
        unsafe {
            let Ok(geo) = with_f(|f| f.d2d.CreatePathGeometry()) else { return };
            let Ok(sink) = geo.Open() else { return };
            sink.BeginFigure(v(pts[0].0, pts[0].1), D2D1_FIGURE_BEGIN_FILLED);
            for p in &pts[1..] {
                sink.AddLine(v(p.0, p.1));
            }
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            self.rt.FillGeometry(&geo, self.b(c), None);
        }
    }

    /// Open arc around (cx, cy), from angle a0 to a1 in degrees (0 = right, clockwise).
    pub fn arc(&mut self, cx: f32, cy: f32, radius: f32, a0: f32, a1: f32, c: Color, width: f32) {
        unsafe {
            let p = |a: f32| {
                let r = a.to_radians();
                v(cx + radius * r.cos(), cy + radius * r.sin())
            };
            let Ok(geo) = with_f(|f| f.d2d.CreatePathGeometry()) else { return };
            let Ok(sink) = geo.Open() else { return };
            sink.BeginFigure(p(a0), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p(a1),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: D2D1_ARC_SIZE_SMALL,
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            self.rt.DrawGeometry(&geo, self.b(c), width, &round_caps());
        }
    }
}

fn round_caps() -> ID2D1StrokeStyle {
    thread_local! {
        static S: RefCell<Option<ID2D1StrokeStyle>> = const { RefCell::new(None) };
    }
    S.with(|s| {
        s.borrow_mut()
            .get_or_insert_with(|| {
                let props = D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                };
                with_f(|f| unsafe { f.d2d.CreateStrokeStyle(&props, None) }).expect("stroke style")
            })
            .clone()
    })
}

/// Measures a string's width in DIPs.
pub fn text_width(s: &str, size: f32, weight: u32) -> f32 {
    let fmt = text_format(size, weight, Align::Left);
    let t: Vec<u16> = s.encode_utf16().collect();
    with_f(|f| unsafe {
        f.dw.CreateTextLayout(&t, &fmt, 10_000.0, 100.0)
            .and_then(|l| {
                let mut m = DWRITE_TEXT_METRICS::default();
                l.GetMetrics(&mut m).map(|_| m.widthIncludingTrailingWhitespace)
            })
            .unwrap_or(0.0)
    })
}
